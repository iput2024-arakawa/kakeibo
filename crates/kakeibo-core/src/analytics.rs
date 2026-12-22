//! 可視化(分析画面)向けの月次集計ロジック。
//!
//! 集計の共通ルール:
//! - `DISCARDED`(取り消し)はすべての集計から除く。
//! - 支出は `CONFIRMED`(確定)と `PROVISIONAL`(暫定)を数え、`NEEDS_REVIEW`(要確認)は
//!   合計に入れず別枠で返す。
//! - 収入は `CONFIRMED`(確定)と `PLANNED`(予定)を分けて返す。
//! - `count_as_expense = 1` の有効なローンは、実際の支払日(`actual_payment_on`)が
//!   その月に来る回の額を、カテゴリ「ローン返済」の支出として集計に加える
//!   (明細テーブルには登録しない)。

use std::collections::{BTreeMap, HashMap, HashSet};

use sqlx::{FromRow, SqlitePool};

use crate::billing::{generate_loan_schedule, YearMonth};
use crate::category::CategoryKind;
use crate::db::{get_setting, set_setting};
use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, TransactionStatus};
use crate::income::IncomeStatus;
use crate::loan::list_loan_records;
use crate::time::{format_date, month_date_range};

/// `app_settings` に保存する少額支出のしきい値(円)キー。
pub const SETTING_SMALL_EXPENSE_THRESHOLD: &str = "analytics_small_expense_threshold";
/// `app_settings` に保存する少額支出の対象カテゴリ ID 配列(JSON)キー。
pub const SETTING_SMALL_EXPENSE_CATEGORY_IDS: &str = "analytics_small_expense_category_ids";

/// 少額支出の既定しきい値(1,000円未満)。
pub const DEFAULT_SMALL_EXPENSE_THRESHOLD: i64 = 1_000;
/// 少額支出のしきい値の下限(円)。
pub const MIN_SMALL_EXPENSE_THRESHOLD: i64 = 1;
/// 少額支出のしきい値の上限(円)。
pub const MAX_SMALL_EXPENSE_THRESHOLD: i64 = 100_000_000;
/// 少額支出の既定対象カテゴリ名。
pub const DEFAULT_SMALL_EXPENSE_CATEGORY_NAMES: [&str; 3] = ["食費", "日用品", "その他"];

/// ローン返済を集計上割り当てる支出カテゴリ名。
pub const LOAN_REPAYMENT_CATEGORY_NAME: &str = "ローン返済";
/// 「ローン返済」カテゴリが改名等で見つからないときの代替表示色。
const LOAN_REPAYMENT_FALLBACK_COLOR: &str = "#9e4f4f";

/// 1か月分の収支内訳。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyBalancePeriod {
    pub year: i32,
    pub month: u32,
    /// 確定した収入合計(円)。
    pub confirmed_income: i64,
    /// 予定の収入合計(円)。
    pub planned_income: i64,
    /// 収入合計(確定 + 予定)(円)。
    pub total_income: i64,
    /// 確定した明細の支出合計(円、ローン返済は含まない)。
    pub confirmed_expense: i64,
    /// 暫定の明細の支出合計(円)。
    pub provisional_expense: i64,
    /// `count_as_expense = 1` の有効なローンの当月返済額合計(円)。
    pub loan_repayment: i64,
    /// 支出合計(確定 + 暫定 + ローン返済)(円)。
    pub total_expense: i64,
    /// 要確認(`NEEDS_REVIEW`)の支出合計(円、合計には含まない)。
    pub needs_review_expense: i64,
    /// 要確認(`NEEDS_REVIEW`)の明細件数。
    pub needs_review_count: i64,
    /// 収支(`total_income - total_expense`)(円)。
    pub balance: i64,
}

/// 指定月と前月の収支サマリー。
#[derive(Debug, Clone, PartialEq)]
pub struct MonthlyBalanceSummary {
    pub current: MonthlyBalancePeriod,
    pub previous: MonthlyBalancePeriod,
    pub income_diff: i64,
    pub income_change_rate: Option<f64>,
    pub expense_diff: i64,
    pub expense_change_rate: Option<f64>,
    pub balance_diff: i64,
    pub balance_change_rate: Option<f64>,
}

/// 月ごとの推移の1か月分。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyTrendPoint {
    pub year: i32,
    pub month: u32,
    pub year_month: String,
    pub confirmed_income: i64,
    pub planned_income: i64,
    pub total_income: i64,
    pub confirmed_expense: i64,
    pub provisional_expense: i64,
    pub loan_repayment: i64,
    pub total_expense: i64,
    pub needs_review_expense: i64,
    pub balance: i64,
}

/// カテゴリ別の月次支出項目(前月比つき)。
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryBreakdownItem {
    /// カテゴリ ID(「ローン返済」カテゴリが見つからない場合のみ `None`)。
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: String,
    /// 指定月の合計(確定 + 暫定 + ローン返済)(円)。
    pub amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub loan_amount: i64,
    /// 指定月の全支出に対する割合(%)。全支出が 0 円のときは `0.0`。
    pub share: f64,
    /// 前月の合計(確定 + 暫定 + ローン返済)(円)。
    pub previous_amount: i64,
    /// 前月からの増減額(`amount - previous_amount`)(円)。
    pub diff: i64,
    /// 前月からの増減率(%)。前月が 0 円のときは `None`。
    pub change_rate: Option<f64>,
}

/// 指定月のカテゴリ別支出集計。
#[derive(Debug, Clone, PartialEq)]
pub struct CategoryBreakdown {
    pub year: i32,
    pub month: u32,
    pub total_amount: i64,
    pub previous_total_amount: i64,
    pub items: Vec<CategoryBreakdownItem>,
}

/// 支払方法別の月次支出項目。
#[derive(Debug, Clone, PartialEq)]
pub struct PaymentMethodBreakdownItem {
    /// 一意な識別キー(`CASH`, `CARD:<id>`, `CARD:UNKNOWN`, `LOAN_DIRECT`)。
    pub key: String,
    /// 表示名(現金・カード名・ローン返済など)。
    pub label: String,
    pub payment_method: Option<PaymentMethod>,
    pub card_id: Option<i64>,
    pub amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub loan_amount: i64,
    pub count: i64,
    pub share: f64,
}

/// 指定月の支払方法別支出集計。
#[derive(Debug, Clone, PartialEq)]
pub struct PaymentMethodBreakdown {
    pub year: i32,
    pub month: u32,
    pub total_amount: i64,
    pub items: Vec<PaymentMethodBreakdownItem>,
}

/// 少額の支払いの設定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallExpenseSettings {
    /// しきい値(円)。この金額未満(`amount < threshold`)を少額の支払いとみなす。
    pub threshold: i64,
    /// 対象カテゴリの ID 一覧。
    pub category_ids: Vec<i64>,
}

/// 少額の支払いの対象カテゴリ情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallExpenseTargetCategory {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// 少額の支払いのカテゴリ別内訳。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallExpenseCategoryItem {
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub count: i64,
    pub total_amount: i64,
}

/// 指定月の少額の支払い集計。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmallExpenseSummary {
    pub year: i32,
    pub month: u32,
    pub threshold: i64,
    pub target_categories: Vec<SmallExpenseTargetCategory>,
    pub total_count: i64,
    pub total_amount: i64,
    pub by_category: Vec<SmallExpenseCategoryItem>,
}

/// 前月からの増減率(%)を計算する。前月が 0 円のときは `None`。
///
/// 収支など前月が負になり得る項目でも「増えたら正・減ったら負」になるよう
/// 分母には `previous.abs()` を使う(収入・支出では `previous > 0` のためそのまま一致)。
pub fn calculate_change_rate(current: i64, previous: i64) -> Option<f64> {
    if previous == 0 {
        return None;
    }
    let diff = current - previous;
    Some((diff as f64 / previous.abs() as f64) * 100.0)
}

fn format_ym_key(ym: YearMonth) -> String {
    format!("{:04}-{:02}", ym.year, ym.month)
}

#[derive(Debug, Default)]
pub(crate) struct LoanMonthBucket {
    pub(crate) total_amount: i64,
    pub(crate) by_card: HashMap<Option<i64>, (Option<String>, i64, i64)>,
}

/// 指定した年月範囲 `[start_ym, end_ym]`(両端含む)における、
/// `count_as_expense = 1` の有効なローンの月別返済額を算出する。
///
/// 実際の支払日(`actual_payment_on`)が属する月に加算する。
pub(crate) async fn compute_loan_repayments_by_month(
    pool: &SqlitePool,
    start_ym: YearMonth,
    end_ym: YearMonth,
) -> Result<HashMap<YearMonth, LoanMonthBucket>> {
    let loans = list_loan_records(pool, false).await?;
    let mut by_month: HashMap<YearMonth, LoanMonthBucket> = HashMap::new();

    for loan in loans {
        if !loan.count_as_expense {
            continue;
        }
        let schedule = generate_loan_schedule(loan.schedule_rule())?;
        for inst in schedule {
            let ym = YearMonth::from_date(inst.actual_payment_on);
            if ym < start_ym || ym > end_ym {
                continue;
            }
            let bucket = by_month.entry(ym).or_default();
            bucket.total_amount += inst.amount;
            let card_entry = bucket
                .by_card
                .entry(loan.card_id)
                .or_insert_with(|| (loan.card_name.clone(), 0, 0));
            card_entry.1 += inst.amount;
            card_entry.2 += 1;
        }
    }

    Ok(by_month)
}

/// 指定した単月における、`count_as_expense = 1` の有効なローンの返済額合計を返す。
pub(crate) async fn monthly_loan_repayment_total(pool: &SqlitePool, ym: YearMonth) -> Result<i64> {
    let map = compute_loan_repayments_by_month(pool, ym, ym).await?;
    Ok(map.get(&ym).map(|b| b.total_amount).unwrap_or(0))
}

#[derive(Debug, FromRow)]
struct StatusAggregateRow {
    status: String,
    total_amount: i64,
    item_count: i64,
}

async fn load_monthly_balance_period(
    pool: &SqlitePool,
    ym: YearMonth,
    loan_repayment: i64,
) -> Result<MonthlyBalancePeriod> {
    let (start_date, end_date) = month_date_range(ym.year, ym.month)?;
    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let income_rows: Vec<StatusAggregateRow> = sqlx::query_as(
        "SELECT \
            status, \
            COALESCE(SUM(amount), 0) AS total_amount, \
            COUNT(*) AS item_count \
         FROM incomes \
         WHERE received_on >= ? AND received_on <= ? AND status != ? \
         GROUP BY status",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(IncomeStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let mut confirmed_income: i64 = 0;
    let mut planned_income: i64 = 0;
    for row in income_rows {
        if row.status == IncomeStatus::Confirmed.as_str() {
            confirmed_income += row.total_amount;
        } else if row.status == IncomeStatus::Planned.as_str() {
            planned_income += row.total_amount;
        }
    }

    let expense_rows: Vec<StatusAggregateRow> = sqlx::query_as(
        "SELECT \
            status, \
            COALESCE(SUM(amount), 0) AS total_amount, \
            COUNT(*) AS item_count \
         FROM transactions \
         WHERE used_on >= ? AND used_on <= ? AND status != ? \
         GROUP BY status",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let mut confirmed_expense: i64 = 0;
    let mut provisional_expense: i64 = 0;
    let mut needs_review_expense: i64 = 0;
    let mut needs_review_count: i64 = 0;
    for row in expense_rows {
        if row.status == TransactionStatus::Confirmed.as_str() {
            confirmed_expense += row.total_amount;
        } else if row.status == TransactionStatus::Provisional.as_str() {
            provisional_expense += row.total_amount;
        } else if row.status == TransactionStatus::NeedsReview.as_str() {
            needs_review_expense += row.total_amount;
            needs_review_count += row.item_count;
        }
    }

    let total_income = confirmed_income + planned_income;
    let total_expense = confirmed_expense + provisional_expense + loan_repayment;
    let balance = total_income - total_expense;

    Ok(MonthlyBalancePeriod {
        year: ym.year,
        month: ym.month,
        confirmed_income,
        planned_income,
        total_income,
        confirmed_expense,
        provisional_expense,
        loan_repayment,
        total_expense,
        needs_review_expense,
        needs_review_count,
        balance,
    })
}

/// 1. 指定月と前月の収支サマリーを集計する。
pub async fn get_monthly_balance_summary(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<MonthlyBalanceSummary> {
    let current_ym = YearMonth::new(year, month)?;
    let previous_ym = current_ym.add_months(-1)?;

    let loan_map = compute_loan_repayments_by_month(pool, previous_ym, current_ym).await?;
    let current_loan = loan_map
        .get(&current_ym)
        .map(|b| b.total_amount)
        .unwrap_or(0);
    let previous_loan = loan_map
        .get(&previous_ym)
        .map(|b| b.total_amount)
        .unwrap_or(0);

    let current = load_monthly_balance_period(pool, current_ym, current_loan).await?;
    let previous = load_monthly_balance_period(pool, previous_ym, previous_loan).await?;

    let income_diff = current.total_income - previous.total_income;
    let expense_diff = current.total_expense - previous.total_expense;
    let balance_diff = current.balance - previous.balance;

    Ok(MonthlyBalanceSummary {
        income_change_rate: calculate_change_rate(current.total_income, previous.total_income),
        expense_change_rate: calculate_change_rate(current.total_expense, previous.total_expense),
        balance_change_rate: calculate_change_rate(current.balance, previous.balance),
        current,
        previous,
        income_diff,
        expense_diff,
        balance_diff,
    })
}

#[derive(Debug, FromRow)]
struct MonthStatusAggregateRow {
    ym: String,
    status: String,
    total_amount: i64,
}

/// 2. 指定月までの N か月(6 または 12)の月ごとの収入・支出・収支の推移を集計する。
pub async fn get_monthly_trend(
    pool: &SqlitePool,
    end_year: i32,
    end_month: u32,
    months: u32,
) -> Result<Vec<MonthlyTrendPoint>> {
    if !matches!(months, 6 | 12) {
        return Err(KakeiboError::Validation(
            "表示期間は 6 か月または 12 か月を指定してください。".to_string(),
        ));
    }

    let end_ym = YearMonth::new(end_year, end_month)?;
    let span_offset = i32::try_from(months - 1)
        .map_err(|_| KakeiboError::Validation("表示期間の指定が不正です。".to_string()))?;
    let start_ym = end_ym.add_months(-span_offset)?;

    let (start_date, _) = month_date_range(start_ym.year, start_ym.month)?;
    let (_, end_date) = month_date_range(end_ym.year, end_ym.month)?;
    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let income_rows: Vec<MonthStatusAggregateRow> = sqlx::query_as(
        "SELECT \
            substr(received_on, 1, 7) AS ym, \
            status, \
            COALESCE(SUM(amount), 0) AS total_amount \
         FROM incomes \
         WHERE received_on >= ? AND received_on <= ? AND status != ? \
         GROUP BY substr(received_on, 1, 7), status",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(IncomeStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let expense_rows: Vec<MonthStatusAggregateRow> = sqlx::query_as(
        "SELECT \
            substr(used_on, 1, 7) AS ym, \
            status, \
            COALESCE(SUM(amount), 0) AS total_amount \
         FROM transactions \
         WHERE used_on >= ? AND used_on <= ? AND status != ? \
         GROUP BY substr(used_on, 1, 7), status",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Discarded.as_str())
    .fetch_all(pool)
    .await?;

    let loan_map = compute_loan_repayments_by_month(pool, start_ym, end_ym).await?;

    let mut income_by_ym: HashMap<String, (i64, i64)> = HashMap::new();
    for row in income_rows {
        let entry = income_by_ym.entry(row.ym).or_insert((0, 0));
        if row.status == IncomeStatus::Confirmed.as_str() {
            entry.0 += row.total_amount;
        } else if row.status == IncomeStatus::Planned.as_str() {
            entry.1 += row.total_amount;
        }
    }

    let mut expense_by_ym: HashMap<String, (i64, i64, i64)> = HashMap::new();
    for row in expense_rows {
        let entry = expense_by_ym.entry(row.ym).or_insert((0, 0, 0));
        if row.status == TransactionStatus::Confirmed.as_str() {
            entry.0 += row.total_amount;
        } else if row.status == TransactionStatus::Provisional.as_str() {
            entry.1 += row.total_amount;
        } else if row.status == TransactionStatus::NeedsReview.as_str() {
            entry.2 += row.total_amount;
        }
    }

    let mut points = Vec::with_capacity(months as usize);
    for idx in 0..months {
        let offset = i32::try_from(idx)
            .map_err(|_| KakeiboError::Validation("表示期間の計算に失敗しました。".to_string()))?;
        let ym = start_ym.add_months(offset)?;
        let key = format_ym_key(ym);

        let (confirmed_income, planned_income) = income_by_ym.get(&key).copied().unwrap_or((0, 0));
        let (confirmed_expense, provisional_expense, needs_review_expense) =
            expense_by_ym.get(&key).copied().unwrap_or((0, 0, 0));
        let loan_repayment = loan_map.get(&ym).map(|b| b.total_amount).unwrap_or(0);

        let total_income = confirmed_income + planned_income;
        let total_expense = confirmed_expense + provisional_expense + loan_repayment;
        let balance = total_income - total_expense;

        points.push(MonthlyTrendPoint {
            year: ym.year,
            month: ym.month,
            year_month: key,
            confirmed_income,
            planned_income,
            total_income,
            confirmed_expense,
            provisional_expense,
            loan_repayment,
            total_expense,
            needs_review_expense,
            balance,
        });
    }

    Ok(points)
}

#[derive(Debug, FromRow)]
struct CategoryAggregateRow {
    category_id: i64,
    category_name: String,
    category_color: String,
    sort_order: i64,
    curr_confirmed: i64,
    curr_provisional: i64,
    prev_total: i64,
}

#[derive(Debug, FromRow)]
struct CategoryMetaRow {
    id: i64,
    name: String,
    color: String,
    sort_order: i64,
}

struct CategoryAccumulator {
    category_id: Option<i64>,
    category_name: String,
    category_color: String,
    sort_order: i64,
    confirmed_amount: i64,
    provisional_amount: i64,
    loan_amount: i64,
    previous_amount: i64,
}

/// 3. 指定月のカテゴリ別支出(確定・暫定・ローン返済)と前月比を集計する。
///
/// 指定月または前月に金額があるカテゴリを、指定月の金額が多い順で返す。
pub async fn get_category_breakdown(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<CategoryBreakdown> {
    let current_ym = YearMonth::new(year, month)?;
    let previous_ym = current_ym.add_months(-1)?;

    let (curr_start, curr_end) = month_date_range(current_ym.year, current_ym.month)?;
    let (prev_start, prev_end) = month_date_range(previous_ym.year, previous_ym.month)?;
    let curr_start_str = format_date(curr_start);
    let curr_end_str = format_date(curr_end);
    let prev_start_str = format_date(prev_start);
    let prev_end_str = format_date(prev_end);

    let rows: Vec<CategoryAggregateRow> = sqlx::query_as(
        "SELECT \
            t.category_id, \
            c.name AS category_name, \
            c.color AS category_color, \
            c.sort_order AS sort_order, \
            COALESCE(SUM(CASE WHEN t.used_on >= ? AND t.used_on <= ? AND t.status = ? THEN t.amount ELSE 0 END), 0) AS curr_confirmed, \
            COALESCE(SUM(CASE WHEN t.used_on >= ? AND t.used_on <= ? AND t.status = ? THEN t.amount ELSE 0 END), 0) AS curr_provisional, \
            COALESCE(SUM(CASE WHEN t.used_on >= ? AND t.used_on <= ? THEN t.amount ELSE 0 END), 0) AS prev_total \
         FROM transactions t \
         INNER JOIN categories c ON c.id = t.category_id \
         WHERE t.used_on >= ? AND t.used_on <= ? \
           AND t.status IN (?, ?) \
         GROUP BY t.category_id, c.name, c.color, c.sort_order",
    )
    .bind(&curr_start_str)
    .bind(&curr_end_str)
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(&curr_start_str)
    .bind(&curr_end_str)
    .bind(TransactionStatus::Provisional.as_str())
    .bind(&prev_start_str)
    .bind(&prev_end_str)
    .bind(&prev_start_str)
    .bind(&curr_end_str)
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(TransactionStatus::Provisional.as_str())
    .fetch_all(pool)
    .await?;

    let mut buckets: Vec<CategoryAccumulator> = rows
        .into_iter()
        .map(|row| CategoryAccumulator {
            category_id: Some(row.category_id),
            category_name: row.category_name,
            category_color: row.category_color,
            sort_order: row.sort_order,
            confirmed_amount: row.curr_confirmed,
            provisional_amount: row.curr_provisional,
            loan_amount: 0,
            previous_amount: row.prev_total,
        })
        .collect();

    // ローン返済を「ローン返済」カテゴリに加算する
    let loan_map = compute_loan_repayments_by_month(pool, previous_ym, current_ym).await?;
    let curr_loan = loan_map
        .get(&current_ym)
        .map(|b| b.total_amount)
        .unwrap_or(0);
    let prev_loan = loan_map
        .get(&previous_ym)
        .map(|b| b.total_amount)
        .unwrap_or(0);

    if curr_loan > 0 || prev_loan > 0 {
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
                existing.loan_amount += curr_loan;
                existing.previous_amount += prev_loan;
            } else {
                buckets.push(CategoryAccumulator {
                    category_id: Some(meta.id),
                    category_name: meta.name,
                    category_color: meta.color,
                    sort_order: meta.sort_order,
                    confirmed_amount: 0,
                    provisional_amount: 0,
                    loan_amount: curr_loan,
                    previous_amount: prev_loan,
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
                loan_amount: curr_loan,
                previous_amount: prev_loan,
            });
        }
    }

    let total_amount: i64 = buckets
        .iter()
        .map(|b| b.confirmed_amount + b.provisional_amount + b.loan_amount)
        .sum();
    let previous_total_amount: i64 = buckets.iter().map(|b| b.previous_amount).sum();

    buckets.sort_by(|a, b| {
        let a_total = a.confirmed_amount + a.provisional_amount + a.loan_amount;
        let b_total = b.confirmed_amount + b.provisional_amount + b.loan_amount;
        b_total
            .cmp(&a_total)
            .then_with(|| b.previous_amount.cmp(&a.previous_amount))
            .then_with(|| a.sort_order.cmp(&b.sort_order))
            .then_with(|| a.category_name.cmp(&b.category_name))
    });

    let items = buckets
        .into_iter()
        .filter_map(|b| {
            let amount = b.confirmed_amount + b.provisional_amount + b.loan_amount;
            if amount == 0 && b.previous_amount == 0 {
                return None;
            }
            let share = if total_amount > 0 {
                (amount as f64 / total_amount as f64) * 100.0
            } else {
                0.0
            };
            let diff = amount - b.previous_amount;
            let change_rate = calculate_change_rate(amount, b.previous_amount);
            Some(CategoryBreakdownItem {
                category_id: b.category_id,
                category_name: b.category_name,
                category_color: b.category_color,
                amount,
                confirmed_amount: b.confirmed_amount,
                provisional_amount: b.provisional_amount,
                loan_amount: b.loan_amount,
                share,
                previous_amount: b.previous_amount,
                diff,
                change_rate,
            })
        })
        .collect();

    Ok(CategoryBreakdown {
        year: current_ym.year,
        month: current_ym.month,
        total_amount,
        previous_total_amount,
        items,
    })
}

#[derive(Debug, FromRow)]
struct PaymentMethodAggregateRow {
    payment_method: String,
    card_id: Option<i64>,
    card_name: Option<String>,
    confirmed_amount: i64,
    provisional_amount: i64,
    item_count: i64,
}

struct PaymentMethodAccumulator {
    key: String,
    label: String,
    payment_method: Option<PaymentMethod>,
    card_id: Option<i64>,
    confirmed_amount: i64,
    provisional_amount: i64,
    loan_amount: i64,
    count: i64,
}

/// 4. 指定月の支払方法別(現金・カードごと・未紐付けローン返済)の支出合計を集計する。
pub async fn get_payment_method_breakdown(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<PaymentMethodBreakdown> {
    let ym = YearMonth::new(year, month)?;
    let (start_date, end_date) = month_date_range(ym.year, ym.month)?;
    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let rows: Vec<PaymentMethodAggregateRow> = sqlx::query_as(
        "SELECT \
            t.payment_method, \
            t.card_id, \
            c.name AS card_name, \
            COALESCE(SUM(CASE WHEN t.status = ? THEN t.amount ELSE 0 END), 0) AS confirmed_amount, \
            COALESCE(SUM(CASE WHEN t.status = ? THEN t.amount ELSE 0 END), 0) AS provisional_amount, \
            COUNT(*) AS item_count \
         FROM transactions t \
         LEFT JOIN cards c ON c.id = t.card_id \
         WHERE t.used_on >= ? AND t.used_on <= ? \
           AND t.status IN (?, ?) \
         GROUP BY t.payment_method, t.card_id, c.name",
    )
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(TransactionStatus::Provisional.as_str())
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(TransactionStatus::Provisional.as_str())
    .fetch_all(pool)
    .await?;

    let mut map: BTreeMap<String, PaymentMethodAccumulator> = BTreeMap::new();

    for row in rows {
        let (key, label, method, card_id) = if row.payment_method == PaymentMethod::Cash.as_str() {
            (
                "CASH".to_string(),
                "現金".to_string(),
                Some(PaymentMethod::Cash),
                None,
            )
        } else if let Some(cid) = row.card_id {
            let name = row
                .card_name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| format!("カード #{cid}"));
            (
                format!("CARD:{cid}"),
                name,
                Some(PaymentMethod::Card),
                Some(cid),
            )
        } else {
            (
                "CARD:UNKNOWN".to_string(),
                "カード(未指定)".to_string(),
                Some(PaymentMethod::Card),
                None,
            )
        };

        let entry = map
            .entry(key.clone())
            .or_insert_with(|| PaymentMethodAccumulator {
                key,
                label,
                payment_method: method,
                card_id,
                confirmed_amount: 0,
                provisional_amount: 0,
                loan_amount: 0,
                count: 0,
            });
        entry.confirmed_amount += row.confirmed_amount;
        entry.provisional_amount += row.provisional_amount;
        entry.count += row.item_count;
    }

    // ローン返済(count_as_expense = 1)もカード紐付けに応じて加算する
    let loan_map = compute_loan_repayments_by_month(pool, ym, ym).await?;
    if let Some(bucket) = loan_map.get(&ym) {
        for (card_id, (card_name, loan_amt, loan_cnt)) in &bucket.by_card {
            if *loan_amt <= 0 {
                continue;
            }
            let (key, label, method, cid) = if let Some(id) = card_id {
                let name = card_name
                    .as_deref()
                    .filter(|n| !n.trim().is_empty())
                    .map(ToString::to_string)
                    .unwrap_or_else(|| format!("カード #{id}"));
                (
                    format!("CARD:{id}"),
                    name,
                    Some(PaymentMethod::Card),
                    Some(*id),
                )
            } else {
                (
                    "LOAN_DIRECT".to_string(),
                    "ローン返済(口座引落)".to_string(),
                    None,
                    None,
                )
            };

            let entry = map
                .entry(key.clone())
                .or_insert_with(|| PaymentMethodAccumulator {
                    key,
                    label,
                    payment_method: method,
                    card_id: cid,
                    confirmed_amount: 0,
                    provisional_amount: 0,
                    loan_amount: 0,
                    count: 0,
                });
            entry.loan_amount += *loan_amt;
            entry.count += *loan_cnt;
        }
    }

    let mut list: Vec<PaymentMethodAccumulator> = map.into_values().collect();
    let total_amount: i64 = list
        .iter()
        .map(|item| item.confirmed_amount + item.provisional_amount + item.loan_amount)
        .sum();

    list.sort_by(|a, b| {
        let a_total = a.confirmed_amount + a.provisional_amount + a.loan_amount;
        let b_total = b.confirmed_amount + b.provisional_amount + b.loan_amount;
        b_total.cmp(&a_total).then_with(|| a.key.cmp(&b.key))
    });

    let items = list
        .into_iter()
        .map(|item| {
            let amount = item.confirmed_amount + item.provisional_amount + item.loan_amount;
            let share = if total_amount > 0 {
                (amount as f64 / total_amount as f64) * 100.0
            } else {
                0.0
            };
            PaymentMethodBreakdownItem {
                key: item.key,
                label: item.label,
                payment_method: item.payment_method,
                card_id: item.card_id,
                amount,
                confirmed_amount: item.confirmed_amount,
                provisional_amount: item.provisional_amount,
                loan_amount: item.loan_amount,
                count: item.count,
                share,
            }
        })
        .collect();

    Ok(PaymentMethodBreakdown {
        year: ym.year,
        month: ym.month,
        total_amount,
        items,
    })
}

/// 少額の支払いの設定を `app_settings` から取得する。
///
/// 未設定の項目は既定値(しきい値 1,000 円、対象カテゴリ「食費」「日用品」「その他」)を返す。
pub async fn get_small_expense_settings(pool: &SqlitePool) -> Result<SmallExpenseSettings> {
    let threshold = match get_setting(pool, SETTING_SMALL_EXPENSE_THRESHOLD).await? {
        Some(raw) if !raw.trim().is_empty() => {
            let parsed = raw.trim().parse::<i64>().map_err(|_| {
                KakeiboError::DataIntegrity("少額の支払いのしきい値設定が不正です。".to_string())
            })?;
            if !(MIN_SMALL_EXPENSE_THRESHOLD..=MAX_SMALL_EXPENSE_THRESHOLD).contains(&parsed) {
                return Err(KakeiboError::DataIntegrity(
                    "少額の支払いのしきい値設定が許容範囲外です。".to_string(),
                ));
            }
            parsed
        }
        _ => DEFAULT_SMALL_EXPENSE_THRESHOLD,
    };

    let category_ids = match get_setting(pool, SETTING_SMALL_EXPENSE_CATEGORY_IDS).await? {
        Some(raw) if !raw.trim().is_empty() => {
            let parsed: Vec<i64> = serde_json::from_str(raw.trim()).map_err(|_| {
                KakeiboError::DataIntegrity(
                    "少額の支払いの対象カテゴリ設定が不正です。".to_string(),
                )
            })?;
            parsed
        }
        _ => {
            let placeholders = vec!["?"; DEFAULT_SMALL_EXPENSE_CATEGORY_NAMES.len()].join(", ");
            let sql = format!(
                "SELECT id FROM categories \
                 WHERE kind = ? AND name IN ({placeholders}) \
                 ORDER BY sort_order ASC, id ASC"
            );
            let mut query = sqlx::query_scalar::<_, i64>(&sql).bind(CategoryKind::Expense.as_str());
            for name in DEFAULT_SMALL_EXPENSE_CATEGORY_NAMES {
                query = query.bind(name);
            }
            query.fetch_all(pool).await?
        }
    };

    Ok(SmallExpenseSettings {
        threshold,
        category_ids,
    })
}

/// 少額の支払いの設定を検証して `app_settings` に保存する。
pub async fn update_small_expense_settings(
    pool: &SqlitePool,
    threshold: i64,
    category_ids: Vec<i64>,
) -> Result<SmallExpenseSettings> {
    if !(MIN_SMALL_EXPENSE_THRESHOLD..=MAX_SMALL_EXPENSE_THRESHOLD).contains(&threshold) {
        return Err(KakeiboError::Validation(format!(
            "しきい値は {MIN_SMALL_EXPENSE_THRESHOLD}〜{MAX_SMALL_EXPENSE_THRESHOLD} 円の範囲で入力してください。"
        )));
    }

    let mut seen = HashSet::new();
    let mut unique_ids = Vec::new();
    for id in category_ids {
        if seen.insert(id) {
            unique_ids.push(id);
        }
    }

    if unique_ids.is_empty() {
        return Err(KakeiboError::Validation(
            "対象カテゴリを 1 つ以上選んでください。".to_string(),
        ));
    }

    // すべて存在する支出カテゴリであることを確認する
    let placeholders = vec!["?"; unique_ids.len()].join(", ");
    let sql = format!(
        "SELECT id FROM categories \
         WHERE kind = ? AND id IN ({placeholders})"
    );
    let mut query = sqlx::query_scalar::<_, i64>(&sql).bind(CategoryKind::Expense.as_str());
    for id in &unique_ids {
        query = query.bind(*id);
    }
    let found_ids: HashSet<i64> = query.fetch_all(pool).await?.into_iter().collect();

    if found_ids.len() != unique_ids.len() {
        return Err(KakeiboError::Validation(
            "指定されたカテゴリに無効または収入カテゴリのものが含まれています。".to_string(),
        ));
    }

    let serialized_ids = serde_json::to_string(&unique_ids).map_err(|_| {
        KakeiboError::DataIntegrity(
            "対象カテゴリ設定の保存形式に変換できませんでした。".to_string(),
        )
    })?;

    set_setting(
        pool,
        SETTING_SMALL_EXPENSE_THRESHOLD,
        &threshold.to_string(),
    )
    .await?;
    set_setting(pool, SETTING_SMALL_EXPENSE_CATEGORY_IDS, &serialized_ids).await?;

    Ok(SmallExpenseSettings {
        threshold,
        category_ids: unique_ids,
    })
}

#[derive(Debug, FromRow)]
struct SmallExpenseCategoryRow {
    category_id: i64,
    category_name: String,
    category_color: String,
    item_count: i64,
    total_amount: i64,
}

#[derive(Debug, FromRow)]
struct TargetCategoryRow {
    id: i64,
    name: String,
    color: String,
}

/// 5. 指定月の少額の支払い(しきい値未満・対象カテゴリ)の回数と合計をカテゴリ別に集計する。
pub async fn get_small_expense_summary(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<SmallExpenseSummary> {
    let ym = YearMonth::new(year, month)?;
    let (start_date, end_date) = month_date_range(ym.year, ym.month)?;
    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let settings = get_small_expense_settings(pool).await?;

    if settings.category_ids.is_empty() {
        return Ok(SmallExpenseSummary {
            year: ym.year,
            month: ym.month,
            threshold: settings.threshold,
            target_categories: Vec::new(),
            total_count: 0,
            total_amount: 0,
            by_category: Vec::new(),
        });
    }

    let placeholders = vec!["?"; settings.category_ids.len()].join(", ");

    let meta_sql = format!(
        "SELECT id, name, color FROM categories \
         WHERE kind = ? AND id IN ({placeholders}) \
         ORDER BY sort_order ASC, id ASC"
    );
    let mut meta_query =
        sqlx::query_as::<_, TargetCategoryRow>(&meta_sql).bind(CategoryKind::Expense.as_str());
    for id in &settings.category_ids {
        meta_query = meta_query.bind(*id);
    }
    let target_categories: Vec<SmallExpenseTargetCategory> = meta_query
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| SmallExpenseTargetCategory {
            id: row.id,
            name: row.name,
            color: row.color,
        })
        .collect();

    let agg_sql = format!(
        "SELECT \
            t.category_id, \
            c.name AS category_name, \
            c.color AS category_color, \
            COUNT(*) AS item_count, \
            COALESCE(SUM(t.amount), 0) AS total_amount \
         FROM transactions t \
         INNER JOIN categories c ON c.id = t.category_id \
         WHERE t.used_on >= ? AND t.used_on <= ? \
           AND t.status IN (?, ?) \
           AND t.amount < ? \
           AND t.category_id IN ({placeholders}) \
         GROUP BY t.category_id, c.name, c.color \
         ORDER BY total_amount DESC, item_count DESC, t.category_id ASC"
    );

    let mut agg_query = sqlx::query_as::<_, SmallExpenseCategoryRow>(&agg_sql)
        .bind(&start_str)
        .bind(&end_str)
        .bind(TransactionStatus::Confirmed.as_str())
        .bind(TransactionStatus::Provisional.as_str())
        .bind(settings.threshold);
    for id in &settings.category_ids {
        agg_query = agg_query.bind(*id);
    }

    let rows = agg_query.fetch_all(pool).await?;
    let mut total_count: i64 = 0;
    let mut total_amount: i64 = 0;
    let by_category: Vec<SmallExpenseCategoryItem> = rows
        .into_iter()
        .map(|row| {
            total_count += row.item_count;
            total_amount += row.total_amount;
            SmallExpenseCategoryItem {
                category_id: row.category_id,
                category_name: row.category_name,
                category_color: row.category_color,
                count: row.item_count,
                total_amount: row.total_amount,
            }
        })
        .collect();

    Ok(SmallExpenseSummary {
        year: ym.year,
        month: ym.month,
        threshold: settings.threshold,
        target_categories,
        total_count,
        total_amount,
        by_category,
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{create_manual_expense, discard_expense, CreateManualExpenseInput};
    use crate::income::{create_manual_income, discard_income, CreateManualIncomeInput};
    use crate::loan::{create_loan, set_loan_active, CreateLoanInput, LoanKind};
    use crate::time::{format_datetime, now_jst};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn find_category_id(pool: &SqlitePool, kind: CategoryKind, name: &str) -> i64 {
        list_categories(pool, Some(kind), true)
            .await
            .expect("カテゴリ一覧")
            .into_iter()
            .find(|c| c.name == name)
            .expect("指定カテゴリが存在すること")
            .id
    }

    async fn insert_raw_tx(
        pool: &SqlitePool,
        used_on: NaiveDate,
        amount: i64,
        category_id: i64,
        payment_method: PaymentMethod,
        card_id: Option<i64>,
        status: TransactionStatus,
    ) {
        let now = format_datetime(now_jst());
        sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES (?, ?, 'テスト店', 'テスト店', ?, ?, ?, 'EMAIL', ?, NULL, ?, ?, NULL)",
        )
        .bind(format_date(used_on))
        .bind(amount)
        .bind(category_id)
        .bind(payment_method.as_str())
        .bind(card_id)
        .bind(status.as_str())
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("テスト明細挿入");
    }

    async fn insert_raw_income(
        pool: &SqlitePool,
        received_on: NaiveDate,
        amount: i64,
        category_id: i64,
        status: IncomeStatus,
    ) {
        let now = format_datetime(now_jst());
        sqlx::query(
            "INSERT INTO incomes (\
                received_on, amount, source_name, category_id, status, source, \
                recurring_income_id, planned_year_month, bank_transaction_id, memo, \
                created_at, updated_at, discarded_at\
             ) VALUES (?, ?, 'テスト給与', ?, ?, 'RECURRING', NULL, NULL, NULL, NULL, ?, ?, NULL)",
        )
        .bind(format_date(received_on))
        .bind(amount)
        .bind(category_id)
        .bind(status.as_str())
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("テスト収入挿入");
    }

    #[tokio::test]
    async fn handles_month_boundaries_and_excludes_discarded_and_separates_needs_review() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;
        let salary_id = find_category_id(&pool, CategoryKind::Income, "給料").await;

        // 2026-12(前月)と 2027-01(指定月)の年またぎ境界
        // 前月末 2026-12-31
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 31),
                amount: 10_000,
                shop_name: "大晦日スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("前月末支出");

        create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 12, 25),
                amount: 200_000,
                source_name: "12月給料".to_string(),
                category_id: salary_id,
                memo: None,
            },
        )
        .await
        .expect("12月確定収入");

        // 指定月初 2027-01-01(確定)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 1, 1),
                amount: 12_000,
                shop_name: "元旦スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("1月初支出");

        // 指定月末 2027-01-31(暫定)
        insert_raw_tx(
            &pool,
            ymd(2027, 1, 31),
            3_000,
            food_id,
            PaymentMethod::Cash,
            None,
            TransactionStatus::Provisional,
        )
        .await;

        // 要確認(合計に含めず別枠で返す)
        insert_raw_tx(
            &pool,
            ymd(2027, 1, 15),
            5_500,
            food_id,
            PaymentMethod::Cash,
            None,
            TransactionStatus::NeedsReview,
        )
        .await;

        // 取り消し(完全に除外)
        let discarded_tx = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 1, 10),
                amount: 99_999,
                shop_name: "取消分".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("取消支出作成");
        discard_expense(&pool, discarded_tx.id)
            .await
            .expect("取消実行");

        // 翌月 2027-02-01(含めない)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 2, 1),
                amount: 4_000,
                shop_name: "2月分".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("2月支出");

        // 2027-01 の収入: 確定 150,000 + 予定 100,000 + 取り消し 50,000(除外)
        create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2027, 1, 25),
                amount: 150_000,
                source_name: "1月給料".to_string(),
                category_id: salary_id,
                memo: None,
            },
        )
        .await
        .expect("1月確定収入");
        insert_raw_income(
            &pool,
            ymd(2027, 1, 28),
            100_000,
            salary_id,
            IncomeStatus::Planned,
        )
        .await;
        let discarded_inc = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2027, 1, 20),
                amount: 50_000,
                source_name: "取消収入".to_string(),
                category_id: salary_id,
                memo: None,
            },
        )
        .await
        .expect("取消収入");
        discard_income(&pool, discarded_inc.id)
            .await
            .expect("収入取消");

        let summary = get_monthly_balance_summary(&pool, 2027, 1)
            .await
            .expect("月次収支取得");

        assert_eq!(summary.current.confirmed_income, 150_000);
        assert_eq!(summary.current.planned_income, 100_000);
        assert_eq!(summary.current.total_income, 250_000);
        assert_eq!(summary.current.confirmed_expense, 12_000);
        assert_eq!(summary.current.provisional_expense, 3_000);
        assert_eq!(summary.current.loan_repayment, 0);
        assert_eq!(summary.current.total_expense, 15_000);
        assert_eq!(summary.current.needs_review_expense, 5_500);
        assert_eq!(summary.current.needs_review_count, 1);
        assert_eq!(summary.current.balance, 235_000);

        assert_eq!(summary.previous.total_income, 200_000);
        assert_eq!(summary.previous.total_expense, 10_000);
        assert_eq!(summary.previous.balance, 190_000);

        assert_eq!(summary.income_diff, 50_000);
        assert!((summary.income_change_rate.expect("収入増減率") - 25.0).abs() < 1e-9);
        assert_eq!(summary.expense_diff, 5_000);
        assert!((summary.expense_change_rate.expect("支出増減率") - 50.0).abs() < 1e-9);
        assert_eq!(summary.balance_diff, 45_000);
    }

    #[tokio::test]
    async fn adds_active_count_as_expense_loans_and_ignores_installments_and_inactive() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;

        let orico = create_card(
            &pool,
            CreateCardInput {
                name: "オリコ".to_string(),
                issuer: CardIssuer::Orico,
                kind: CardKind::Loan,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("オリコカード");

        // 有効かつ count_as_expense = 1 のローン
        // 1回目: 2026-11-27(金), 2回目: 2026-12-27(日)->2026-12-28(月), 3回目(最終回): 2027-01-27(水) 26,000円
        create_loan(
            &pool,
            CreateLoanInput {
                name: "免許ローン".to_string(),
                card_id: Some(orico.id),
                kind: LoanKind::Loan,
                total_amount: 76_000,
                monthly_amount: 25_000,
                first_payment_on: ymd(2026, 11, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: Some(true),
                memo: None,
            },
        )
        .await
        .expect("有効ローン");

        // 分割払い(count_as_expense = 0) -> 集計に含めない
        create_loan(
            &pool,
            CreateLoanInput {
                name: "PC分割".to_string(),
                card_id: None,
                kind: LoanKind::Installment,
                total_amount: 90_000,
                monthly_amount: 30_000,
                first_payment_on: ymd(2026, 11, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: Some(false),
                memo: None,
            },
        )
        .await
        .expect("分割払い");

        // 無効なローン(count_as_expense = 1 でも is_active = 0 なので除外)
        let inactive = create_loan(
            &pool,
            CreateLoanInput {
                name: "完済済ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 40_000,
                monthly_amount: 20_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 2,
                payment_day: 27,
                count_as_expense: Some(true),
                memo: None,
            },
        )
        .await
        .expect("無効対象ローン");
        set_loan_active(&pool, inactive.id, false)
            .await
            .expect("無効化");

        // 2027-01 に食費 14,000 円(現金)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 1, 10),
                amount: 14_000,
                shop_name: "スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("食費作成");

        // 2027-01 の収支: 支出 = 14,000 + ローン最終回 26,000 = 40,000
        // 前月(2026-12) の収支: 支出 = 0 + ローン2回目 25,000 = 25,000
        let summary = get_monthly_balance_summary(&pool, 2027, 1)
            .await
            .expect("月次収支");
        assert_eq!(summary.current.confirmed_expense, 14_000);
        assert_eq!(summary.current.loan_repayment, 26_000);
        assert_eq!(summary.current.total_expense, 40_000);
        assert_eq!(summary.previous.loan_repayment, 25_000);
        assert_eq!(summary.previous.total_expense, 25_000);

        // カテゴリ別: 「ローン返済」26,000(前月25,000)が先頭、「食費」14,000(前月0 -> change_rate=None)が2番目
        let breakdown = get_category_breakdown(&pool, 2027, 1)
            .await
            .expect("カテゴリ別");
        assert_eq!(breakdown.total_amount, 40_000);
        assert_eq!(breakdown.items.len(), 2);

        assert_eq!(breakdown.items[0].category_name, "ローン返済");
        assert_eq!(breakdown.items[0].amount, 26_000);
        assert_eq!(breakdown.items[0].loan_amount, 26_000);
        assert_eq!(breakdown.items[0].previous_amount, 25_000);
        assert_eq!(breakdown.items[0].diff, 1_000);
        assert!((breakdown.items[0].change_rate.expect("増減率") - 4.0).abs() < 1e-9);
        assert!((breakdown.items[0].share - 65.0).abs() < 1e-9);

        assert_eq!(breakdown.items[1].category_name, "食費");
        assert_eq!(breakdown.items[1].amount, 14_000);
        assert_eq!(breakdown.items[1].previous_amount, 0);
        assert_eq!(breakdown.items[1].change_rate, None);
        assert!((breakdown.items[1].share - 35.0).abs() < 1e-9);

        // 支払方法別: オリコ 26,000(ローン紐付け) と 現金 14,000
        let methods = get_payment_method_breakdown(&pool, 2027, 1)
            .await
            .expect("支払方法別");
        assert_eq!(methods.total_amount, 40_000);
        assert_eq!(methods.items.len(), 2);
        assert_eq!(methods.items[0].label, "オリコ");
        assert_eq!(methods.items[0].amount, 26_000);
        assert_eq!(methods.items[0].loan_amount, 26_000);
        assert_eq!(methods.items[1].label, "現金");
        assert_eq!(methods.items[1].amount, 14_000);

        // 月次推移(6か月): 2026-08..=2027-01
        let trend = get_monthly_trend(&pool, 2027, 1, 6)
            .await
            .expect("6か月推移");
        assert_eq!(trend.len(), 6);
        assert_eq!(trend[3].year_month, "2026-11");
        assert_eq!(trend[3].loan_repayment, 25_000);
        assert_eq!(trend[4].year_month, "2026-12");
        assert_eq!(trend[4].loan_repayment, 25_000);
        assert_eq!(trend[5].year_month, "2027-01");
        assert_eq!(trend[5].loan_repayment, 26_000);
        assert_eq!(trend[5].total_expense, 40_000);
    }

    #[tokio::test]
    async fn returns_none_change_rate_when_previous_month_is_zero() {
        let pool = open_in_memory().await.expect("メモリDB");
        let dining_id = find_category_id(&pool, CategoryKind::Expense, "外食").await;

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 6, 5),
                amount: 3_500,
                shop_name: "カフェ".to_string(),
                category_id: dining_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("外食支出");

        let summary = get_monthly_balance_summary(&pool, 2026, 6)
            .await
            .expect("月次収支");
        assert_eq!(summary.previous.total_income, 0);
        assert_eq!(summary.previous.total_expense, 0);
        assert_eq!(summary.income_change_rate, None);
        assert_eq!(summary.expense_change_rate, None);
        assert_eq!(summary.balance_change_rate, None);

        let breakdown = get_category_breakdown(&pool, 2026, 6)
            .await
            .expect("カテゴリ別");
        assert_eq!(breakdown.items.len(), 1);
        assert_eq!(breakdown.items[0].previous_amount, 0);
        assert_eq!(breakdown.items[0].diff, 3_500);
        assert_eq!(breakdown.items[0].change_rate, None);

        // 翌月(2026-07)は今月0円・先月3,500円 -> -100%
        let july = get_category_breakdown(&pool, 2026, 7)
            .await
            .expect("翌月カテゴリ別");
        assert_eq!(july.items.len(), 1);
        assert_eq!(july.items[0].amount, 0);
        assert_eq!(july.items[0].previous_amount, 3_500);
        assert_eq!(july.items[0].diff, -3_500);
        assert!((july.items[0].change_rate.expect("増減率") + 100.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn handles_leap_year_february_29_for_transactions_and_loans() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;

        // 2028年はうるう年(2028-02-29 は火曜日・銀行営業日)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2028, 2, 29),
                amount: 2_900,
                shop_name: "うるう日スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("2/29支出");

        // 3/1 は 2月に含めない
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2028, 3, 1),
                amount: 3_100,
                shop_name: "3月スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("3/1支出");

        // 月末(31日)払いのローン: 2028-01-31(月), 2028-02-29(火), 2028-03-31(金)
        create_loan(
            &pool,
            CreateLoanInput {
                name: "月末ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 30_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2028, 1, 31),
                payment_count: 3,
                payment_day: 31,
                count_as_expense: Some(true),
                memo: None,
            },
        )
        .await
        .expect("月末ローン");

        let feb = get_monthly_balance_summary(&pool, 2028, 2)
            .await
            .expect("うるう年2月収支");
        assert_eq!(feb.current.confirmed_expense, 2_900);
        assert_eq!(feb.current.loan_repayment, 10_000);
        assert_eq!(feb.current.total_expense, 12_900);

        let mar = get_monthly_balance_summary(&pool, 2028, 3)
            .await
            .expect("うるう年3月収支");
        assert_eq!(mar.current.confirmed_expense, 3_100);
        assert_eq!(mar.current.loan_repayment, 10_000);
        assert_eq!(mar.previous.total_expense, 12_900);
    }

    #[tokio::test]
    async fn aggregates_small_expenses_with_default_and_custom_settings() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;
        let daily_id = find_category_id(&pool, CategoryKind::Expense, "日用品").await;
        let dining_id = find_category_id(&pool, CategoryKind::Expense, "外食").await;

        // 既定設定(1,000円未満、食費・日用品・その他)
        let default_settings = get_small_expense_settings(&pool)
            .await
            .expect("既定設定取得");
        assert_eq!(default_settings.threshold, 1_000);
        assert_eq!(default_settings.category_ids.len(), 3);

        // 食費: 999円(対象), 1,000円(未満ではないので対象外), 500円(暫定・対象), 300円(要確認・除外)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 8, 1),
                amount: 999,
                shop_name: "コンビニ1".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("999円");
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 8, 2),
                amount: 1_000,
                shop_name: "コンビニ2".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("1000円");
        insert_raw_tx(
            &pool,
            ymd(2026, 8, 3),
            500,
            food_id,
            PaymentMethod::Cash,
            None,
            TransactionStatus::Provisional,
        )
        .await;
        insert_raw_tx(
            &pool,
            ymd(2026, 8, 4),
            300,
            food_id,
            PaymentMethod::Cash,
            None,
            TransactionStatus::NeedsReview,
        )
        .await;

        // 日用品: 400円(対象)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 8, 5),
                amount: 400,
                shop_name: "ドラッグストア".to_string(),
                category_id: daily_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("400円");

        // 外食: 600円(既定では対象外)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 8, 6),
                amount: 600,
                shop_name: "コーヒー店".to_string(),
                category_id: dining_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("600円");

        let default_summary = get_small_expense_summary(&pool, 2026, 8)
            .await
            .expect("既定少額集計");
        assert_eq!(default_summary.threshold, 1_000);
        assert_eq!(default_summary.total_count, 3); // 999 + 500 + 400
        assert_eq!(default_summary.total_amount, 1_899);
        assert_eq!(default_summary.by_category.len(), 2);
        assert_eq!(default_summary.by_category[0].category_name, "食費");
        assert_eq!(default_summary.by_category[0].count, 2);
        assert_eq!(default_summary.by_category[0].total_amount, 1_499);
        assert_eq!(default_summary.by_category[1].category_name, "日用品");
        assert_eq!(default_summary.by_category[1].count, 1);
        assert_eq!(default_summary.by_category[1].total_amount, 400);

        // 設定変更: しきい値 1,500 円、対象を外食のみに変更
        let updated = update_small_expense_settings(&pool, 1_500, vec![dining_id])
            .await
            .expect("設定変更");
        assert_eq!(updated.threshold, 1_500);
        assert_eq!(updated.category_ids, vec![dining_id]);

        let custom_summary = get_small_expense_summary(&pool, 2026, 8)
            .await
            .expect("変更後少額集計");
        assert_eq!(custom_summary.total_count, 1);
        assert_eq!(custom_summary.total_amount, 600);
        assert_eq!(custom_summary.by_category[0].category_name, "外食");
    }

    #[tokio::test]
    async fn validates_trend_months_and_small_expense_settings() {
        let pool = open_in_memory().await.expect("メモリDB");
        let salary_id = find_category_id(&pool, CategoryKind::Income, "給料").await;

        let err = get_monthly_trend(&pool, 2026, 12, 3)
            .await
            .expect_err("6/12以外はエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        let trend12 = get_monthly_trend(&pool, 2026, 12, 12)
            .await
            .expect("12か月推移");
        assert_eq!(trend12.len(), 12);
        assert_eq!(trend12[0].year_month, "2026-01");
        assert_eq!(trend12[11].year_month, "2026-12");

        let zero_threshold = update_small_expense_settings(&pool, 0, vec![1])
            .await
            .expect_err("しきい値0はエラー");
        assert!(matches!(zero_threshold, KakeiboError::Validation(_)));

        let empty_cats = update_small_expense_settings(&pool, 1_000, vec![])
            .await
            .expect_err("空カテゴリはエラー");
        assert!(matches!(empty_cats, KakeiboError::Validation(_)));

        let income_cat = update_small_expense_settings(&pool, 1_000, vec![salary_id])
            .await
            .expect_err("収入カテゴリはエラー");
        assert!(matches!(income_cat, KakeiboError::Validation(_)));
    }

    #[tokio::test]
    async fn shifts_loan_repayment_month_on_bank_holiday_and_breaks_down_payment_methods() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;

        let rakuten = create_card(
            &pool,
            CreateCardInput {
                name: "楽天カード".to_string(),
                issuer: CardIssuer::Rakuten,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("楽天カード");

        let jcb = create_card(
            &pool,
            CreateCardInput {
                name: "JCB".to_string(),
                issuer: CardIssuer::Jcb,
                kind: CardKind::Credit,
                closing_day: 15,
                payment_day: 10,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("JCBカード");

        // 2027-02-27(土) -> 銀行休業日のため実際の支払日は 2027-03-01(月) にずれる
        create_loan(
            &pool,
            CreateLoanInput {
                name: "銀行引落ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 40_000,
                monthly_amount: 20_000,
                first_payment_on: ymd(2027, 2, 27),
                payment_count: 2,
                payment_day: 27,
                count_as_expense: Some(true),
                memo: None,
            },
        )
        .await
        .expect("銀行引落ローン");

        // 2027-03 に複数支払方法の明細を作成
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 3, 5),
                amount: 15_000,
                shop_name: "楽天スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("楽天確定");
        insert_raw_tx(
            &pool,
            ymd(2027, 3, 10),
            5_000,
            food_id,
            PaymentMethod::Card,
            Some(rakuten.id),
            TransactionStatus::Provisional,
        )
        .await;
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 3, 12),
                amount: 8_000,
                shop_name: "JCBスーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(jcb.id),
                memo: None,
            },
        )
        .await
        .expect("JCB確定");
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 3, 15),
                amount: 3_000,
                shop_name: "八百屋".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("現金確定");

        // 要確認と取り消しは支払方法別に含めない
        insert_raw_tx(
            &pool,
            ymd(2027, 3, 20),
            50_000,
            food_id,
            PaymentMethod::Card,
            Some(jcb.id),
            TransactionStatus::NeedsReview,
        )
        .await;

        // 2027-02: 2/27(土) が 3/1(月) にずれたためローン返済は 0 円
        let feb = get_monthly_balance_summary(&pool, 2027, 2)
            .await
            .expect("2月収支");
        assert_eq!(feb.current.loan_repayment, 0);

        // 2027-03: 1回目(3/1) + 2回目(3/27土 -> 3/29月) の 2 回分 = 40,000 円が 3 月に計上される
        let mar = get_monthly_balance_summary(&pool, 2027, 3)
            .await
            .expect("3月収支");
        assert_eq!(mar.current.loan_repayment, 40_000);
        assert_eq!(mar.current.total_expense, 71_000);

        let methods = get_payment_method_breakdown(&pool, 2027, 3)
            .await
            .expect("支払方法別");
        assert_eq!(methods.total_amount, 71_000);
        assert_eq!(methods.items.len(), 4);
        assert_eq!(methods.items[0].label, "ローン返済(口座引落)");
        assert_eq!(methods.items[0].amount, 40_000);
        assert_eq!(methods.items[1].label, "楽天カード");
        assert_eq!(methods.items[1].amount, 20_000);
        assert_eq!(methods.items[1].confirmed_amount, 15_000);
        assert_eq!(methods.items[1].provisional_amount, 5_000);
        assert_eq!(methods.items[2].label, "JCB");
        assert_eq!(methods.items[2].amount, 8_000);
        assert_eq!(methods.items[3].label, "現金");
        assert_eq!(methods.items[3].amount, 3_000);
    }
}
