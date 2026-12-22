//! 年間まとめの集計ロジック。
//!
//! 集計の決まりは `analytics` と統一する:
//! - `DISCARDED`(取り消し)はすべての集計から除外する。
//! - 支出は `CONFIRMED`(確定) + `PROVISIONAL`(暫定) + `count_as_expense = 1` な有効ローンの
//!   実際の支払日(`actual_payment_on`)ベース返済額を合算する。
//! - `NEEDS_REVIEW`(要確認)は支出合計に入れず別枠で返す。
//! - 収入は `CONFIRMED`(確定) + `PLANNED`(予定)を分けて持ちつつ収支では合算する。
//! - 医療費は支出カテゴリ「医療・薬」の年間合計(`CONFIRMED` + `PROVISIONAL`)を集計する。
//! - 固定費の年間見込みは機能 8(`recurring::detect_recurring_overview`)の結果を用いる。

use chrono::NaiveDate;
use sqlx::{FromRow, SqlitePool};

use crate::analytics::{
    compute_loan_repayments_by_month, get_monthly_trend, MonthlyTrendPoint,
    LOAN_REPAYMENT_CATEGORY_NAME,
};
use crate::billing::YearMonth;
use crate::category::CategoryKind;
use crate::error::{KakeiboError, Result};
use crate::expense::TransactionStatus;
use crate::recurring::detect_recurring_overview;
use crate::time::format_date;

/// 医療費として集計する支出カテゴリ名。
pub const MEDICAL_CATEGORY_NAME: &str = "医療・薬";
/// 「ローン返済」カテゴリが見つからない場合の代替表示色。
const LOAN_REPAYMENT_FALLBACK_COLOR: &str = "#9e4f4f";

/// 年間のカテゴリ別支出項目。
#[derive(Debug, Clone, PartialEq)]
pub struct AnnualCategoryItem {
    /// カテゴリ ID(「ローン返済」カテゴリが見つからない場合のみ `None`)。
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: String,
    /// 年間合計(確定 + 暫定 + ローン返済)(円)。
    pub amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub loan_amount: i64,
    /// 年間支出合計に対する割合(%)。支出合計が 0 円のときは `0.0`。
    pub share: f64,
}

/// 医療費(カテゴリ「医療・薬」)の年間集計。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnualMedicalSummary {
    pub category_id: Option<i64>,
    pub total_amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub item_count: i64,
    pub needs_review_amount: i64,
    pub needs_review_count: i64,
}

/// 機能 8 に基づく固定費の年間見込みサマリー。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnualRecurringEstimate {
    pub as_of: NaiveDate,
    pub monthly_total: i64,
    pub annual_total: i64,
    pub cancel_planned_annual_total: i64,
    pub active_count: usize,
    pub cancel_planned_count: usize,
}

/// 指定した年の年間まとめ全体。
#[derive(Debug, Clone, PartialEq)]
pub struct AnnualSummary {
    pub year: i32,
    /// 1月〜12月の月別データ(12件固定)。
    pub months: Vec<MonthlyTrendPoint>,
    /// 年間の収入(確定)。
    pub total_confirmed_income: i64,
    /// 年間の収入(予定)。
    pub total_planned_income: i64,
    /// 年間の収入合計(確定 + 予定)。
    pub total_income: i64,
    /// 年間の支出(確定・ローン除く)。
    pub total_confirmed_expense: i64,
    /// 年間の支出(暫定)。
    pub total_provisional_expense: i64,
    /// 年間のローン返済合計。
    pub total_loan_repayment: i64,
    /// 年間の支出合計(確定 + 暫定 + ローン返済)。
    pub total_expense: i64,
    /// 年間の要確認支出合計(合計には含まない)。
    pub total_needs_review_expense: i64,
    /// 年間の要確認支出件数。
    pub total_needs_review_count: i64,
    /// 年間の収支(`total_income - total_expense`)。
    pub total_balance: i64,
    /// カテゴリ別の年間支出(金額の大きい順)。
    pub categories: Vec<AnnualCategoryItem>,
    /// 医療費(カテゴリ「医療・薬」)の年間合計。
    pub medical: AnnualMedicalSummary,
    /// 固定費の年間見込み(機能 8)。
    pub recurring_estimate: AnnualRecurringEstimate,
}

#[derive(Debug, FromRow)]
struct AnnualCategoryRow {
    category_id: i64,
    category_name: String,
    category_color: String,
    sort_order: i64,
    confirmed_amount: i64,
    provisional_amount: i64,
}

#[derive(Debug, FromRow)]
struct CategoryMetaRow {
    id: i64,
    name: String,
    color: String,
    sort_order: i64,
}

#[derive(Debug, FromRow)]
struct MedicalAggregateRow {
    confirmed_amount: i64,
    provisional_amount: i64,
    counted_item_count: i64,
    needs_review_amount: i64,
    needs_review_count: i64,
}

struct CategoryAccumulator {
    category_id: Option<i64>,
    category_name: String,
    category_color: String,
    sort_order: i64,
    confirmed_amount: i64,
    provisional_amount: i64,
    loan_amount: i64,
}

/// 指定した年の年間まとめを集計する。
pub async fn get_annual_summary(
    pool: &SqlitePool,
    year: i32,
    as_of: NaiveDate,
) -> Result<AnnualSummary> {
    if !(1900..=9999).contains(&year) {
        return Err(KakeiboError::Validation(
            "年の指定が正しくありません。".to_string(),
        ));
    }

    // 1. 1月〜12月の月別集計は analytics::get_monthly_trend と完全に同じルールを使う
    let months = get_monthly_trend(pool, year, 12, 12).await?;

    let mut total_confirmed_income: i64 = 0;
    let mut total_planned_income: i64 = 0;
    let mut total_confirmed_expense: i64 = 0;
    let mut total_provisional_expense: i64 = 0;
    let mut total_loan_repayment: i64 = 0;
    let mut total_needs_review_expense: i64 = 0;

    for point in &months {
        total_confirmed_income += point.confirmed_income;
        total_planned_income += point.planned_income;
        total_confirmed_expense += point.confirmed_expense;
        total_provisional_expense += point.provisional_expense;
        total_loan_repayment += point.loan_repayment;
        total_needs_review_expense += point.needs_review_expense;
    }

    let total_income = total_confirmed_income + total_planned_income;
    let total_expense = total_confirmed_expense + total_provisional_expense + total_loan_repayment;
    let total_balance = total_income - total_expense;

    let start_date = NaiveDate::from_ymd_opt(year, 1, 1)
        .ok_or_else(|| KakeiboError::Validation("年の指定が正しくありません。".to_string()))?;
    let end_date = NaiveDate::from_ymd_opt(year, 12, 31)
        .ok_or_else(|| KakeiboError::Validation("年の指定が正しくありません。".to_string()))?;
    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let total_needs_review_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) \
         FROM transactions \
         WHERE used_on >= ? AND used_on <= ? AND status = ?",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::NeedsReview.as_str())
    .fetch_one(pool)
    .await?;

    // 2. カテゴリ別の年間合計(確定 + 暫定 + ローン返済)
    let category_rows: Vec<AnnualCategoryRow> = sqlx::query_as(
        "SELECT \
            t.category_id, \
            c.name AS category_name, \
            c.color AS category_color, \
            c.sort_order AS sort_order, \
            COALESCE(SUM(CASE WHEN t.status = ? THEN t.amount ELSE 0 END), 0) AS confirmed_amount, \
            COALESCE(SUM(CASE WHEN t.status = ? THEN t.amount ELSE 0 END), 0) AS provisional_amount \
         FROM transactions t \
         INNER JOIN categories c ON c.id = t.category_id \
         WHERE t.used_on >= ? AND t.used_on <= ? \
           AND t.status IN (?, ?) \
         GROUP BY t.category_id, c.name, c.color, c.sort_order",
    )
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(TransactionStatus::Provisional.as_str())
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(TransactionStatus::Provisional.as_str())
    .fetch_all(pool)
    .await?;

    let mut buckets: Vec<CategoryAccumulator> = category_rows
        .into_iter()
        .map(|row| CategoryAccumulator {
            category_id: Some(row.category_id),
            category_name: row.category_name,
            category_color: row.category_color,
            sort_order: row.sort_order,
            confirmed_amount: row.confirmed_amount,
            provisional_amount: row.provisional_amount,
            loan_amount: 0,
        })
        .collect();

    // 年間のローン返済を「ローン返済」カテゴリに加算する
    let loan_map =
        compute_loan_repayments_by_month(pool, YearMonth::new(year, 1)?, YearMonth::new(year, 12)?)
            .await?;
    let annual_loan_total: i64 = loan_map.values().map(|b| b.total_amount).sum();

    if annual_loan_total > 0 {
        let loan_cat: Option<CategoryMetaRow> = sqlx::query_as(
            "SELECT id, name, color, sort_order \
             FROM categories \
             WHERE kind = ? AND name = ? \
             LIMIT 1",
        )
        .bind(CategoryKind::Expense.as_str())
        .bind(LOAN_REPAYMENT_CATEGORY_NAME)
        .fetch_optional(pool)
        .await?;

        if let Some(meta) = loan_cat {
            if let Some(existing) = buckets
                .iter_mut()
                .find(|item| item.category_id == Some(meta.id))
            {
                existing.loan_amount += annual_loan_total;
            } else {
                buckets.push(CategoryAccumulator {
                    category_id: Some(meta.id),
                    category_name: meta.name,
                    category_color: meta.color,
                    sort_order: meta.sort_order,
                    confirmed_amount: 0,
                    provisional_amount: 0,
                    loan_amount: annual_loan_total,
                });
            }
        } else {
            buckets.push(CategoryAccumulator {
                category_id: None,
                category_name: LOAN_REPAYMENT_CATEGORY_NAME.to_string(),
                category_color: LOAN_REPAYMENT_FALLBACK_COLOR.to_string(),
                sort_order: i64::MAX,
                confirmed_amount: 0,
                provisional_amount: 0,
                loan_amount: annual_loan_total,
            });
        }
    }

    buckets.sort_by(|a, b| {
        let a_total = a.confirmed_amount + a.provisional_amount + a.loan_amount;
        let b_total = b.confirmed_amount + b.provisional_amount + b.loan_amount;
        b_total
            .cmp(&a_total)
            .then_with(|| a.sort_order.cmp(&b.sort_order))
            .then_with(|| a.category_name.cmp(&b.category_name))
    });

    let categories: Vec<AnnualCategoryItem> = buckets
        .into_iter()
        .filter_map(|b| {
            let amount = b.confirmed_amount + b.provisional_amount + b.loan_amount;
            if amount == 0 {
                return None;
            }
            let share = if total_expense > 0 {
                (amount as f64 / total_expense as f64) * 100.0
            } else {
                0.0
            };
            Some(AnnualCategoryItem {
                category_id: b.category_id,
                category_name: b.category_name,
                category_color: b.category_color,
                amount,
                confirmed_amount: b.confirmed_amount,
                provisional_amount: b.provisional_amount,
                loan_amount: b.loan_amount,
                share,
            })
        })
        .collect();

    // 3. 医療費(カテゴリ「医療・薬」)の年間集計
    let medical_cat_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM categories WHERE kind = ? AND name = ? LIMIT 1")
            .bind(CategoryKind::Expense.as_str())
            .bind(MEDICAL_CATEGORY_NAME)
            .fetch_optional(pool)
            .await?;

    let medical = if let Some(cat_id) = medical_cat_id {
        let row: MedicalAggregateRow = sqlx::query_as(
            "SELECT \
                COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0) AS confirmed_amount, \
                COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0) AS provisional_amount, \
                COALESCE(SUM(CASE WHEN status IN (?, ?) THEN 1 ELSE 0 END), 0) AS counted_item_count, \
                COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0) AS needs_review_amount, \
                COALESCE(SUM(CASE WHEN status = ? THEN 1 ELSE 0 END), 0) AS needs_review_count \
             FROM transactions \
             WHERE used_on >= ? AND used_on <= ? \
               AND category_id = ? \
               AND status != ?",
        )
        .bind(TransactionStatus::Confirmed.as_str())
        .bind(TransactionStatus::Provisional.as_str())
        .bind(TransactionStatus::Confirmed.as_str())
        .bind(TransactionStatus::Provisional.as_str())
        .bind(TransactionStatus::NeedsReview.as_str())
        .bind(TransactionStatus::NeedsReview.as_str())
        .bind(&start_str)
        .bind(&end_str)
        .bind(cat_id)
        .bind(TransactionStatus::Discarded.as_str())
        .fetch_one(pool)
        .await?;

        AnnualMedicalSummary {
            category_id: Some(cat_id),
            total_amount: row.confirmed_amount + row.provisional_amount,
            confirmed_amount: row.confirmed_amount,
            provisional_amount: row.provisional_amount,
            item_count: row.counted_item_count,
            needs_review_amount: row.needs_review_amount,
            needs_review_count: row.needs_review_count,
        }
    } else {
        AnnualMedicalSummary {
            category_id: None,
            total_amount: 0,
            confirmed_amount: 0,
            provisional_amount: 0,
            item_count: 0,
            needs_review_amount: 0,
            needs_review_count: 0,
        }
    };

    // 4. 固定費の年間見込み(機能 8)
    let recurring = detect_recurring_overview(pool, as_of).await?;
    let recurring_estimate = AnnualRecurringEstimate {
        as_of: recurring.as_of,
        monthly_total: recurring.monthly_total,
        annual_total: recurring.annual_total,
        cancel_planned_annual_total: recurring.cancel_planned_annual_total,
        active_count: recurring.active_count,
        cancel_planned_count: recurring.cancel_planned_count,
    };

    Ok(AnnualSummary {
        year,
        months,
        total_confirmed_income,
        total_planned_income,
        total_income,
        total_confirmed_expense,
        total_provisional_expense,
        total_loan_repayment,
        total_expense,
        total_needs_review_expense,
        total_needs_review_count,
        total_balance,
        categories,
        medical,
        recurring_estimate,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{
        create_manual_expense, discard_expense, CreateManualExpenseInput, PaymentMethod,
    };
    use crate::income::{create_manual_income, discard_income, CreateManualIncomeInput};
    use crate::loan::{create_loan, CreateLoanInput, LoanKind};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    #[tokio::test]
    async fn summarizes_12_months_categories_medical_loans_and_recurring() {
        let pool = open_in_memory().await.expect("メモリDB");
        let expense_cats = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("支出カテゴリ");
        let income_cats = list_categories(&pool, Some(CategoryKind::Income), false)
            .await
            .expect("収入カテゴリ");

        let food = expense_cats
            .iter()
            .find(|c| c.name == "食費")
            .expect("食費");
        let medical = expense_cats
            .iter()
            .find(|c| c.name == "医療・薬")
            .expect("医療・薬");
        let sub = expense_cats
            .iter()
            .find(|c| c.name == "サブスク")
            .expect("サブスク");
        let salary = income_cats.iter().find(|c| c.name == "給料").expect("給料");

        // 1月・6月に収入(確定)
        create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 1, 25),
                amount: 300_000,
                source_name: "会社".to_string(),
                category_id: salary.id,
                memo: None,
            },
        )
        .await
        .expect("1月収入");
        create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 6, 25),
                amount: 300_000,
                source_name: "会社".to_string(),
                category_id: salary.id,
                memo: None,
            },
        )
        .await
        .expect("6月収入");
        // 取り消し収入は除外される
        let inc_disc = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 2, 25),
                amount: 999_999,
                source_name: "取消収入".to_string(),
                category_id: salary.id,
                memo: None,
            },
        )
        .await
        .expect("取消収入");
        discard_income(&pool, inc_disc.id).await.expect("収入取消");

        // 食費
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 1, 10),
                amount: 50_000,
                shop_name: "スーパー".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("食費");

        // 医療費: 2件 + DISCARDED 1件 + NEEDS_REVIEW 1件
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 3, 5),
                amount: 45_000,
                shop_name: "テスト病院".to_string(),
                category_id: medical.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("医療1");
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 8, 12),
                amount: 70_000,
                shop_name: "テスト薬局".to_string(),
                category_id: medical.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("医療2");
        let med_disc = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 9, 1),
                amount: 10_000,
                shop_name: "取消病院".to_string(),
                category_id: medical.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("取消医療");
        discard_expense(&pool, med_disc.id).await.expect("医療取消");

        // 要確認の医療費(直接挿入して別枠扱いを確認)
        sqlx::query(
            "INSERT INTO transactions \
                (used_on, amount, shop_name, shop_name_normalized, category_id, payment_method, source, status, review_reason, created_at, updated_at) \
             VALUES ('2026-04-10', 8000, '謎の薬局', '謎の薬局', ?, 'CARD', 'CSV', 'NEEDS_REVIEW', 'CSV_ONLY', '2026-04-10T10:00:00+09:00', '2026-04-10T10:00:00+09:00')",
        )
        .bind(medical.id)
        .execute(&pool)
        .await
        .expect("要確認明細");

        // 固定費検出用の3か月連続サブスク(10月・11月・12月 各1,500円 = 年4,500円、年見込み18,000円)
        for m in [10u32, 11, 12] {
            create_manual_expense(
                &pool,
                CreateManualExpenseInput {
                    used_on: ymd(2026, m, 15),
                    amount: 1_500,
                    shop_name: "MusicSub".to_string(),
                    category_id: sub.id,
                    payment_method: PaymentMethod::Cash,
                    card_id: None,
                    memo: None,
                },
            )
            .await
            .expect("サブスク");
        }

        // count_as_expense = 1 のローン(2026年1月〜3月に 20,000円 × 3回 = 60,000円)
        create_loan(
            &pool,
            CreateLoanInput {
                name: "免許ローン".to_string(),
                kind: LoanKind::Loan,
                card_id: None,
                total_amount: 60_000,
                monthly_amount: 20_000,
                first_payment_on: ymd(2026, 1, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: Some(true),
                memo: None,
            },
        )
        .await
        .expect("ローン作成");

        // count_as_expense = 0 の分割払い -> 集計には含まれない
        create_loan(
            &pool,
            CreateLoanInput {
                name: "分割払い".to_string(),
                kind: LoanKind::Installment,
                card_id: None,
                total_amount: 30_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 1, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: Some(false),
                memo: None,
            },
        )
        .await
        .expect("分割作成");

        let summary = get_annual_summary(&pool, 2026, ymd(2026, 12, 23))
            .await
            .expect("年間まとめ");

        assert_eq!(summary.year, 2026);
        assert_eq!(summary.months.len(), 12);
        assert_eq!(summary.total_income, 600_000);
        assert_eq!(
            summary.total_confirmed_expense,
            50_000 + 45_000 + 70_000 + 4_500
        );
        assert_eq!(summary.total_loan_repayment, 60_000);
        assert_eq!(summary.total_expense, 169_500 + 60_000);
        assert_eq!(summary.total_balance, 600_000 - 229_500);
        // 要確認は別枠
        assert_eq!(summary.total_needs_review_expense, 8_000);
        assert_eq!(summary.total_needs_review_count, 1);

        // 1月: 収入 300,000、支出 50,000 + ローン 20,000 = 70,000、収支 +230,000
        assert_eq!(summary.months[0].month, 1);
        assert_eq!(summary.months[0].total_income, 300_000);
        assert_eq!(summary.months[0].loan_repayment, 20_000);
        assert_eq!(summary.months[0].total_expense, 70_000);
        assert_eq!(summary.months[0].balance, 230_000);

        // カテゴリ別は金額順: 医療・薬(115,000) > ローン返済(60,000) > 食費(50,000) > サブスク(4,500)
        assert_eq!(summary.categories.len(), 4);
        assert_eq!(summary.categories[0].category_name, "医療・薬");
        assert_eq!(summary.categories[0].amount, 115_000);
        assert_eq!(summary.categories[1].category_name, "ローン返済");
        assert_eq!(summary.categories[1].amount, 60_000);
        assert_eq!(summary.categories[1].loan_amount, 60_000);
        assert_eq!(summary.categories[2].category_name, "食費");
        assert_eq!(summary.categories[2].amount, 50_000);
        assert_eq!(summary.categories[3].category_name, "サブスク");
        assert_eq!(summary.categories[3].amount, 4_500);

        let total_share: f64 = summary.categories.iter().map(|c| c.share).sum();
        assert!((total_share - 100.0).abs() < 0.01);

        // 医療費
        assert_eq!(summary.medical.total_amount, 115_000);
        assert_eq!(summary.medical.item_count, 2);
        assert_eq!(summary.medical.needs_review_amount, 8_000);
        assert_eq!(summary.medical.needs_review_count, 1);

        // 固定費の年間見込み(1,500 × 12 = 18,000)
        assert_eq!(summary.recurring_estimate.monthly_total, 1_500);
        assert_eq!(summary.recurring_estimate.annual_total, 18_000);
        assert_eq!(summary.recurring_estimate.active_count, 1);
    }

    #[tokio::test]
    async fn handles_empty_year_without_division_by_zero() {
        let pool = open_in_memory().await.expect("メモリDB");
        let summary = get_annual_summary(&pool, 2025, ymd(2026, 12, 23))
            .await
            .expect("空の年");
        assert_eq!(summary.months.len(), 12);
        assert_eq!(summary.total_income, 0);
        assert_eq!(summary.total_expense, 0);
        assert_eq!(summary.total_balance, 0);
        assert!(summary.categories.is_empty());
        assert_eq!(summary.medical.total_amount, 0);
        assert_eq!(summary.medical.item_count, 0);
        assert_eq!(summary.recurring_estimate.annual_total, 0);
    }
}
