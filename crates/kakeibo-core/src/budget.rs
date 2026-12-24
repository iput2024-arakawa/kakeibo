//! 予算の管理と月ごとの進み具合の集計。
//!
//! 支出の集計ルールは `analytics` と統一する:
//! - `CONFIRMED`(確定)と `PROVISIONAL`(暫定)を合算し、`DISCARDED` と `NEEDS_REVIEW` は除く。
//! - `count_as_expense = 1` の有効なローンは、実際の支払日(`actual_payment_on`)が
//!   対象月に属する回の返済額を「支出全体」およびカテゴリ「ローン返済」に加算する。

use std::collections::HashMap;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::analytics::{monthly_loan_repayment_total, LOAN_REPAYMENT_CATEGORY_NAME};
use crate::billing::YearMonth;
use crate::category::{get_category, CategoryKind};
use crate::error::{KakeiboError, Result};
use crate::expense::TransactionStatus;
use crate::time::{format_date, format_datetime, month_date_range, now_jst, parse_datetime_db};

/// 月間予算額の下限(円)。
pub const MIN_BUDGET_LIMIT: i64 = 1;
/// 月間予算額の上限(円)。
pub const MAX_BUDGET_LIMIT: i64 = 100_000_000;
/// 予算警告のしきい値(%)。
pub const BUDGET_WARNING_PERCENT: i64 = 80;
/// 予算超過のしきい値(%)。
pub const BUDGET_EXCEEDED_PERCENT: i64 = 100;
/// 支出全体の予算の表示名。
pub const OVERALL_BUDGET_LABEL: &str = "支出全体";

/// 予算の達成状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BudgetUsageStatus {
    /// 80% 未満。
    Normal,
    /// 80% 以上 100% 未満。
    Warning,
    /// 100% 以上(到達・超過)。
    Exceeded,
}

impl BudgetUsageStatus {
    /// 使った額と予算額から状態を整数演算で判定する。
    pub fn from_amounts(spent_amount: i64, monthly_limit: i64) -> Self {
        if monthly_limit <= 0 {
            return Self::Exceeded;
        }
        let spent = i128::from(spent_amount.max(0));
        let limit = i128::from(monthly_limit);
        if spent * 100 >= limit * i128::from(BUDGET_EXCEEDED_PERCENT) {
            Self::Exceeded
        } else if spent * 100 >= limit * i128::from(BUDGET_WARNING_PERCENT) {
            Self::Warning
        } else {
            Self::Normal
        }
    }
}

/// 登録済みの予算設定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    pub id: i64,
    /// `None` は「支出全体」の予算を表す。
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: Option<String>,
    pub monthly_limit: i64,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

/// 予算を追加するための入力。
#[derive(Debug, Clone)]
pub struct CreateBudgetInput {
    /// `None` のときは「支出全体」の予算。
    pub category_id: Option<i64>,
    pub monthly_limit: i64,
}

/// 予算を更新するための入力。
#[derive(Debug, Clone)]
pub struct UpdateBudgetInput {
    pub id: i64,
    pub monthly_limit: i64,
}

/// 指定月における 1 予算の進み具合。
#[derive(Debug, Clone, PartialEq)]
pub struct BudgetProgressItem {
    pub budget_id: i64,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: Option<String>,
    pub monthly_limit: i64,
    /// 指定月の使った額(確定 + 暫定 + ローン返済)。
    pub spent_amount: i64,
    /// 残り額(`monthly_limit - spent_amount`。超過時は負の値)。
    pub remaining_amount: i64,
    /// 使用割合(%)。
    pub usage_rate: f64,
    pub status: BudgetUsageStatus,
}

/// 指定月の全予算の進み具合一覧。
#[derive(Debug, Clone, PartialEq)]
pub struct MonthlyBudgetProgress {
    pub year: i32,
    pub month: u32,
    pub items: Vec<BudgetProgressItem>,
}

#[derive(Debug, FromRow)]
struct BudgetRow {
    id: i64,
    category_id: Option<i64>,
    category_name: Option<String>,
    category_color: Option<String>,
    monthly_limit: i64,
    created_at: String,
    updated_at: String,
}

impl TryFrom<BudgetRow> for Budget {
    type Error = KakeiboError;

    fn try_from(row: BudgetRow) -> Result<Self> {
        let category_name = match row.category_id {
            None => OVERALL_BUDGET_LABEL.to_string(),
            Some(_) => row
                .category_name
                .unwrap_or_else(|| "不明なカテゴリ".to_string()),
        };

        Ok(Self {
            id: row.id,
            category_id: row.category_id,
            category_name,
            category_color: row.category_color,
            monthly_limit: row.monthly_limit,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

#[derive(Debug, FromRow)]
struct CategorySpentRow {
    category_id: i64,
    spent_amount: i64,
}

fn validate_monthly_limit(amount: i64) -> Result<i64> {
    if !(MIN_BUDGET_LIMIT..=MAX_BUDGET_LIMIT).contains(&amount) {
        return Err(KakeiboError::Validation(
            "予算額は 1 円〜100,000,000 円の範囲で入力してください。".to_string(),
        ));
    }
    Ok(amount)
}

const SELECT_BUDGET_COLUMNS: &str = "SELECT \
    b.id, b.category_id, c.name AS category_name, c.color AS category_color, \
    b.monthly_limit, b.created_at, b.updated_at \
FROM budgets b \
LEFT JOIN categories c ON c.id = b.category_id";

/// ID で予算を 1 件取得する。
pub async fn get_budget(pool: &SqlitePool, id: i64) -> Result<Budget> {
    let query = format!("{SELECT_BUDGET_COLUMNS} WHERE b.id = ?");
    let row: Option<BudgetRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row =
        row.ok_or_else(|| KakeiboError::NotFound("指定された予算が見つかりません。".to_string()))?;
    Budget::try_from(row)
}

/// 登録済みの予算一覧を取得する(「支出全体」を先頭、以降はカテゴリの並び順)。
pub async fn list_budgets(pool: &SqlitePool) -> Result<Vec<Budget>> {
    let query = format!(
        "{SELECT_BUDGET_COLUMNS} \
         ORDER BY CASE WHEN b.category_id IS NULL THEN 0 ELSE 1 END ASC, \
                  COALESCE(c.sort_order, 0) ASC, b.id ASC"
    );
    let rows: Vec<BudgetRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(Budget::try_from).collect()
}

/// 新しい予算を追加する。
pub async fn create_budget(pool: &SqlitePool, input: CreateBudgetInput) -> Result<Budget> {
    let monthly_limit = validate_monthly_limit(input.monthly_limit)?;

    if let Some(cid) = input.category_id {
        let category = match get_category(pool, cid).await {
            Ok(cat) => cat,
            Err(KakeiboError::NotFound(_)) => {
                return Err(KakeiboError::Validation(
                    "指定されたカテゴリが見つかりません。".to_string(),
                ));
            }
            Err(err) => return Err(err),
        };
        if category.kind != CategoryKind::Expense {
            return Err(KakeiboError::Validation(
                "予算には支出のカテゴリを選んでください。".to_string(),
            ));
        }
        if !category.is_active {
            return Err(KakeiboError::Validation(
                "無効なカテゴリには予算を設定できません。".to_string(),
            ));
        }

        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM budgets WHERE category_id = ? LIMIT 1")
                .bind(cid)
                .fetch_optional(pool)
                .await?;
        if exists.is_some() {
            return Err(KakeiboError::Conflict(
                "このカテゴリの予算はすでに設定されています。".to_string(),
            ));
        }
    } else {
        let exists: Option<i64> =
            sqlx::query_scalar("SELECT id FROM budgets WHERE category_id IS NULL LIMIT 1")
                .fetch_optional(pool)
                .await?;
        if exists.is_some() {
            return Err(KakeiboError::Conflict(
                "支出全体の予算はすでに設定されています。".to_string(),
            ));
        }
    }

    let now = format_datetime(now_jst());
    let result = sqlx::query(
        "INSERT INTO budgets (category_id, monthly_limit, created_at, updated_at) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(input.category_id)
    .bind(monthly_limit)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_budget(pool, result.last_insert_rowid()).await
}

/// 登録済み予算の月間上限額を更新する。
pub async fn update_budget(pool: &SqlitePool, input: UpdateBudgetInput) -> Result<Budget> {
    let _existing = get_budget(pool, input.id).await?;
    let monthly_limit = validate_monthly_limit(input.monthly_limit)?;
    let now = format_datetime(now_jst());

    sqlx::query("UPDATE budgets SET monthly_limit = ?, updated_at = ? WHERE id = ?")
        .bind(monthly_limit)
        .bind(&now)
        .bind(input.id)
        .execute(pool)
        .await?;

    get_budget(pool, input.id).await
}

/// 登録済み予算を削除する。
pub async fn delete_budget(pool: &SqlitePool, id: i64) -> Result<()> {
    let result = sqlx::query("DELETE FROM budgets WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    if result.rows_affected() == 0 {
        return Err(KakeiboError::NotFound(
            "指定された予算が見つかりません。".to_string(),
        ));
    }
    Ok(())
}

/// 指定月の予算ごとの使った額・割合・残りを集計する。
pub async fn get_monthly_budget_progress(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<MonthlyBudgetProgress> {
    let ym = YearMonth::new(year, month)?;
    let budgets = list_budgets(pool).await?;
    if budgets.is_empty() {
        return Ok(MonthlyBudgetProgress {
            year: ym.year,
            month: ym.month,
            items: Vec::new(),
        });
    }

    let (start_date, end_date) = month_date_range(ym.year, ym.month)?;
    let start_str = format_date(start_date);
    let end_str = format_date(end_date);

    let rows: Vec<CategorySpentRow> = sqlx::query_as(
        "SELECT \
            category_id, \
            COALESCE(SUM(amount), 0) AS spent_amount \
         FROM transactions \
         WHERE used_on >= ? AND used_on <= ? \
           AND status IN (?, ?) \
         GROUP BY category_id",
    )
    .bind(&start_str)
    .bind(&end_str)
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(TransactionStatus::Provisional.as_str())
    .fetch_all(pool)
    .await?;

    let mut spent_by_category: HashMap<i64, i64> = HashMap::new();
    let mut total_spent: i64 = 0;
    for row in rows {
        spent_by_category.insert(row.category_id, row.spent_amount);
        total_spent += row.spent_amount;
    }

    // ローン返済の加算ルールは analytics と同一にする
    let loan_repayment = monthly_loan_repayment_total(pool, ym).await?;
    if loan_repayment > 0 {
        total_spent += loan_repayment;
        let loan_category_id: Option<i64> =
            sqlx::query_scalar("SELECT id FROM categories WHERE kind = ? AND name = ? LIMIT 1")
                .bind(CategoryKind::Expense.as_str())
                .bind(LOAN_REPAYMENT_CATEGORY_NAME)
                .fetch_optional(pool)
                .await?;
        if let Some(cid) = loan_category_id {
            *spent_by_category.entry(cid).or_insert(0) += loan_repayment;
        }
    }

    let items = budgets
        .into_iter()
        .map(|budget| {
            let spent_amount = match budget.category_id {
                None => total_spent,
                Some(cid) => spent_by_category.get(&cid).copied().unwrap_or(0),
            };
            let remaining_amount = budget.monthly_limit - spent_amount;
            let usage_rate = (spent_amount as f64 / budget.monthly_limit as f64) * 100.0;
            let status = BudgetUsageStatus::from_amounts(spent_amount, budget.monthly_limit);

            BudgetProgressItem {
                budget_id: budget.id,
                category_id: budget.category_id,
                category_name: budget.category_name,
                category_color: budget.category_color,
                monthly_limit: budget.monthly_limit,
                spent_amount,
                remaining_amount,
                usage_rate,
                status,
            }
        })
        .collect();

    Ok(MonthlyBudgetProgress {
        year: ym.year,
        month: ym.month,
        items,
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::category::{list_categories, set_category_active};
    use crate::db::open_in_memory;
    use crate::expense::{
        create_manual_expense, discard_expense, CreateManualExpenseInput, PaymentMethod,
    };
    use crate::loan::{create_loan, CreateLoanInput, LoanKind};
    use crate::time::now_jst;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn find_category_id(pool: &SqlitePool, kind: CategoryKind, name: &str) -> i64 {
        list_categories(pool, Some(kind), true)
            .await
            .expect("カテゴリ一覧")
            .into_iter()
            .find(|c| c.name == name)
            .expect("対象カテゴリが存在すること")
            .id
    }

    #[tokio::test]
    async fn crud_budgets_and_enforces_uniqueness_including_overall_null() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;
        let salary_id = find_category_id(&pool, CategoryKind::Income, "給料").await;

        // 全体予算の作成
        let overall = create_budget(
            &pool,
            CreateBudgetInput {
                category_id: None,
                monthly_limit: 150_000,
            },
        )
        .await
        .expect("全体予算を作成できること");
        assert_eq!(overall.category_id, None);
        assert_eq!(overall.category_name, "支出全体");
        assert_eq!(overall.monthly_limit, 150_000);

        // 全体予算の重複はエラー
        let dup_overall = create_budget(
            &pool,
            CreateBudgetInput {
                category_id: None,
                monthly_limit: 200_000,
            },
        )
        .await
        .expect_err("全体予算の2件目はエラー");
        assert!(matches!(dup_overall, KakeiboError::Conflict(_)));

        // カテゴリ予算の作成
        let food = create_budget(
            &pool,
            CreateBudgetInput {
                category_id: Some(food_id),
                monthly_limit: 40_000,
            },
        )
        .await
        .expect("食費予算を作成できること");
        assert_eq!(food.category_name, "食費");

        // 同じカテゴリの重複はエラー
        let dup_food = create_budget(
            &pool,
            CreateBudgetInput {
                category_id: Some(food_id),
                monthly_limit: 50_000,
            },
        )
        .await
        .expect_err("重複カテゴリはエラー");
        assert!(matches!(dup_food, KakeiboError::Conflict(_)));

        // 収入カテゴリや0円以下はバリデーションエラー
        assert!(matches!(
            create_budget(
                &pool,
                CreateBudgetInput {
                    category_id: Some(salary_id),
                    monthly_limit: 10_000,
                },
            )
            .await,
            Err(KakeiboError::Validation(_))
        ));
        assert!(matches!(
            create_budget(
                &pool,
                CreateBudgetInput {
                    category_id: None,
                    monthly_limit: 0,
                },
            )
            .await,
            Err(KakeiboError::Validation(_))
        ));

        // 無効カテゴリは設定不可
        let other_id = find_category_id(&pool, CategoryKind::Expense, "その他").await;
        set_category_active(&pool, other_id, false)
            .await
            .expect("無効化");
        assert!(matches!(
            create_budget(
                &pool,
                CreateBudgetInput {
                    category_id: Some(other_id),
                    monthly_limit: 10_000,
                },
            )
            .await,
            Err(KakeiboError::Validation(_))
        ));

        // 一覧は全体予算が先頭
        let list = list_budgets(&pool).await.expect("一覧");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].category_id, None);
        assert_eq!(list[1].category_id, Some(food_id));

        // 更新・削除
        let updated = update_budget(
            &pool,
            UpdateBudgetInput {
                id: food.id,
                monthly_limit: 45_000,
            },
        )
        .await
        .expect("更新");
        assert_eq!(updated.monthly_limit, 45_000);

        delete_budget(&pool, food.id).await.expect("削除");
        assert_eq!(list_budgets(&pool).await.expect("一覧").len(), 1);
    }

    #[tokio::test]
    async fn calculates_monthly_budget_progress_matching_analytics_rules() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = find_category_id(&pool, CategoryKind::Expense, "食費").await;
        let loan_cat_id = find_category_id(&pool, CategoryKind::Expense, "ローン返済").await;

        create_budget(
            &pool,
            CreateBudgetInput {
                category_id: None,
                monthly_limit: 50_000,
            },
        )
        .await
        .expect("全体予算");
        create_budget(
            &pool,
            CreateBudgetInput {
                category_id: Some(food_id),
                monthly_limit: 10_000,
            },
        )
        .await
        .expect("食費予算");
        create_budget(
            &pool,
            CreateBudgetInput {
                category_id: Some(loan_cat_id),
                monthly_limit: 30_000,
            },
        )
        .await
        .expect("ローン返済予算");

        // 確定支出: 食費 8,000円
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 5),
                amount: 8_000,
                shop_name: "スーパー".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("確定食費");

        // 暫定支出: 食費 3,000円 (計11,000円で食費110%超過)
        let now = format_datetime(now_jst());
        sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-10', 3000, 'コンビニ', 'コンビニ', ?, 'CASH', NULL, 'EMAIL', 'PROVISIONAL', NULL, ?, ?, NULL)",
        )
        .bind(food_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("暫定挿入");

        // 要確認支出: 食費 9,000円 (集計に含めない)
        sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, review_reason, memo, created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-12', 9000, '要確認店', '要確認店', ?, 'CASH', NULL, 'CSV', 'NEEDS_REVIEW', 'CSV_ONLY', NULL, ?, ?, NULL)",
        )
        .bind(food_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("要確認挿入");

        // 取消支出: 食費 5,000円 (集計に含めない)
        let discarded = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 13),
                amount: 5_000,
                shop_name: "取消店".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("取消用");
        discard_expense(&pool, discarded.id).await.expect("取消");

        // ローン返済(count_as_expense=1): 2026-12-28 に 30,000円 (全体と「ローン返済」に加算)
        create_loan(
            &pool,
            CreateLoanInput {
                name: "免許ローン".to_string(),
                card_id: None,
                kind: LoanKind::Loan,
                total_amount: 90_000,
                monthly_amount: 30_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("ローン");

        // 分割払い(count_as_expense=0): 加算しない
        create_loan(
            &pool,
            CreateLoanInput {
                name: "分割払い".to_string(),
                card_id: None,
                kind: LoanKind::Installment,
                total_amount: 30_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 12, 27),
                payment_count: 3,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("分割払い");

        let progress = get_monthly_budget_progress(&pool, 2026, 12)
            .await
            .expect("進捗集計");
        assert_eq!(progress.items.len(), 3);

        // 支出全体: 8,000 + 3,000 + 30,000 = 41,000 / 50,000 (82% -> Warning)
        let overall = &progress.items[0];
        assert_eq!(overall.category_id, None);
        assert_eq!(overall.spent_amount, 41_000);
        assert_eq!(overall.remaining_amount, 9_000);
        assert_eq!(overall.status, BudgetUsageStatus::Warning);

        // 食費: 8,000 + 3,000 = 11,000 / 10,000 (110% -> Exceeded)
        let food = &progress.items[1];
        assert_eq!(food.category_id, Some(food_id));
        assert_eq!(food.spent_amount, 11_000);
        assert_eq!(food.remaining_amount, -1_000);
        assert_eq!(food.status, BudgetUsageStatus::Exceeded);

        // ローン返済: 30,000 / 30,000 (100% -> Exceeded)
        let loan = &progress.items[2];
        assert_eq!(loan.category_id, Some(loan_cat_id));
        assert_eq!(loan.spent_amount, 30_000);
        assert_eq!(loan.remaining_amount, 0);
        assert_eq!(loan.status, BudgetUsageStatus::Exceeded);
    }
}
