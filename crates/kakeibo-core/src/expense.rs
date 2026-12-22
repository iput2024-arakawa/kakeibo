//! 支出明細の管理(手入力・更新・取り消し・月次一覧と合計)。

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::category::{get_category, CategoryKind};
use crate::error::{KakeiboError, Result};
use crate::shop_name::normalize_shop_name;
use crate::time::{
    format_date, format_datetime, month_date_range, now_jst, parse_date_db, parse_datetime_db,
};

/// 金額の下限(円)。
pub const MIN_EXPENSE_AMOUNT: i64 = 1;
/// 金額の上限(円)。
pub const MAX_EXPENSE_AMOUNT: i64 = 100_000_000;
/// 店名の最大文字数。
pub const MAX_SHOP_NAME_LEN: usize = 100;
/// メモの最大文字数。
pub const MAX_MEMO_LEN: usize = 500;

/// 支払方法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaymentMethod {
    Cash,
    Card,
}

impl PaymentMethod {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "CASH",
            Self::Card => "CARD",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "CASH" => Ok(Self::Cash),
            "CARD" => Ok(Self::Card),
            _ => Err(KakeiboError::DataIntegrity(
                "支払方法の値が不正です。".to_string(),
            )),
        }
    }
}

/// 明細の取り込み元。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransactionSource {
    Manual,
    Email,
    Csv,
}

impl TransactionSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "MANUAL",
            Self::Email => "EMAIL",
            Self::Csv => "CSV",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "MANUAL" => Ok(Self::Manual),
            "EMAIL" => Ok(Self::Email),
            "CSV" => Ok(Self::Csv),
            _ => Err(KakeiboError::DataIntegrity(
                "取り込み元の値が不正です。".to_string(),
            )),
        }
    }
}

/// 明細の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransactionStatus {
    Provisional,
    Confirmed,
    NeedsReview,
    Discarded,
}

impl TransactionStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Provisional => "PROVISIONAL",
            Self::Confirmed => "CONFIRMED",
            Self::NeedsReview => "NEEDS_REVIEW",
            Self::Discarded => "DISCARDED",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "PROVISIONAL" => Ok(Self::Provisional),
            "CONFIRMED" => Ok(Self::Confirmed),
            "NEEDS_REVIEW" => Ok(Self::NeedsReview),
            "DISCARDED" => Ok(Self::Discarded),
            _ => Err(KakeiboError::DataIntegrity(
                "明細の状態が不正です。".to_string(),
            )),
        }
    }
}

/// 支出明細(カテゴリ名・色を含む)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expense {
    pub id: i64,
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name: String,
    pub shop_name_normalized: String,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub payment_method: PaymentMethod,
    pub source: TransactionSource,
    pub status: TransactionStatus,
    pub memo: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub discarded_at: Option<DateTime<FixedOffset>>,
}

/// 手入力の支出を追加するための入力。
#[derive(Debug, Clone)]
pub struct CreateManualExpenseInput {
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 手入力の支出を更新するための入力。
#[derive(Debug, Clone)]
pub struct UpdateManualExpenseInput {
    pub id: i64,
    pub used_on: NaiveDate,
    pub amount: i64,
    pub shop_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 指定した月の支出一覧と合計。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyExpenses {
    pub year: i32,
    pub month: u32,
    pub total_amount: i64,
    pub items: Vec<Expense>,
}

#[derive(Debug, FromRow)]
struct ExpenseRow {
    id: i64,
    used_on: String,
    amount: i64,
    shop_name: String,
    shop_name_normalized: String,
    category_id: i64,
    category_name: String,
    category_color: String,
    payment_method: String,
    source: String,
    status: String,
    memo: Option<String>,
    created_at: String,
    updated_at: String,
    discarded_at: Option<String>,
}

impl TryFrom<ExpenseRow> for Expense {
    type Error = KakeiboError;

    fn try_from(row: ExpenseRow) -> Result<Self> {
        let discarded_at = match row.discarded_at {
            Some(raw) => Some(parse_datetime_db(&raw)?),
            None => None,
        };
        Ok(Self {
            id: row.id,
            used_on: parse_date_db(&row.used_on)?,
            amount: row.amount,
            shop_name: row.shop_name,
            shop_name_normalized: row.shop_name_normalized,
            category_id: row.category_id,
            category_name: row.category_name,
            category_color: row.category_color,
            payment_method: PaymentMethod::parse_db(&row.payment_method)?,
            source: TransactionSource::parse_db(&row.source)?,
            status: TransactionStatus::parse_db(&row.status)?,
            memo: row.memo,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
            discarded_at,
        })
    }
}

/// 検査済みの支出入力フィールド。
struct ValidatedExpenseFields {
    amount: i64,
    shop_name: String,
    shop_name_normalized: String,
    category_id: i64,
    memo: Option<String>,
}

/// 金額・店名・カテゴリ・メモの入力検査を行う。
async fn validate_expense_fields(
    pool: &SqlitePool,
    amount: i64,
    shop_name: &str,
    category_id: i64,
    memo: Option<&str>,
) -> Result<ValidatedExpenseFields> {
    if !(MIN_EXPENSE_AMOUNT..=MAX_EXPENSE_AMOUNT).contains(&amount) {
        return Err(KakeiboError::Validation(
            "金額は 1 円〜100,000,000 円の範囲で入力してください。".to_string(),
        ));
    }

    let trimmed_shop = shop_name.trim();
    if trimmed_shop.is_empty() {
        return Err(KakeiboError::Validation(
            "店名を入力してください。".to_string(),
        ));
    }
    if trimmed_shop.chars().count() > MAX_SHOP_NAME_LEN {
        return Err(KakeiboError::Validation(format!(
            "店名は {MAX_SHOP_NAME_LEN} 文字以内で入力してください。"
        )));
    }
    let normalized = normalize_shop_name(trimmed_shop);
    if normalized.is_empty() {
        return Err(KakeiboError::Validation(
            "店名を入力してください。".to_string(),
        ));
    }

    let normalized_memo = match memo {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                if trimmed.chars().count() > MAX_MEMO_LEN {
                    return Err(KakeiboError::Validation(format!(
                        "メモは {MAX_MEMO_LEN} 文字以内で入力してください。"
                    )));
                }
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    let category = match get_category(pool, category_id).await {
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
            "支出のカテゴリを選んでください。".to_string(),
        ));
    }
    if !category.is_active {
        return Err(KakeiboError::Validation(
            "無効なカテゴリは選択できません。".to_string(),
        ));
    }

    Ok(ValidatedExpenseFields {
        amount,
        shop_name: trimmed_shop.to_string(),
        shop_name_normalized: normalized,
        category_id: category.id,
        memo: normalized_memo,
    })
}

const SELECT_EXPENSE_COLUMNS: &str = "SELECT \
    t.id, t.used_on, t.amount, t.shop_name, t.shop_name_normalized, \
    t.category_id, c.name AS category_name, c.color AS category_color, \
    t.payment_method, t.source, t.status, t.memo, \
    t.created_at, t.updated_at, t.discarded_at \
FROM transactions t \
INNER JOIN categories c ON c.id = t.category_id";

/// ID で支出明細を 1 件取得する。
pub async fn get_expense(pool: &SqlitePool, id: i64) -> Result<Expense> {
    let query = format!("{SELECT_EXPENSE_COLUMNS} WHERE t.id = ?");
    let row: Option<ExpenseRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;

    let row =
        row.ok_or_else(|| KakeiboError::NotFound("指定された明細が見つかりません。".to_string()))?;
    Expense::try_from(row)
}

/// 手入力の支出を追加する(`source=MANUAL`, `status=CONFIRMED`, `payment_method=CASH`)。
pub async fn create_manual_expense(
    pool: &SqlitePool,
    input: CreateManualExpenseInput,
) -> Result<Expense> {
    let validated = validate_expense_fields(
        pool,
        input.amount,
        &input.shop_name,
        input.category_id,
        input.memo.as_deref(),
    )
    .await?;

    let used_on = format_date(input.used_on);
    let now = format_datetime(now_jst());

    let result = sqlx::query(
        "INSERT INTO transactions (\
            used_on, amount, shop_name, shop_name_normalized, category_id, \
            payment_method, source, status, memo, created_at, updated_at, discarded_at\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)",
    )
    .bind(&used_on)
    .bind(validated.amount)
    .bind(&validated.shop_name)
    .bind(&validated.shop_name_normalized)
    .bind(validated.category_id)
    .bind(PaymentMethod::Cash.as_str())
    .bind(TransactionSource::Manual.as_str())
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(&validated.memo)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_expense(pool, result.last_insert_rowid()).await
}

/// 手入力の支出を更新する(日付・金額・店名・カテゴリ・メモ)。
///
/// 手入力(`source=MANUAL`)以外の明細や、取り消し済みの明細は更新できない。
pub async fn update_manual_expense(
    pool: &SqlitePool,
    input: UpdateManualExpenseInput,
) -> Result<Expense> {
    let existing = get_expense(pool, input.id).await?;
    if existing.status == TransactionStatus::Discarded {
        return Err(KakeiboError::Conflict(
            "取り消し済みの明細は編集できません。".to_string(),
        ));
    }
    if existing.source != TransactionSource::Manual {
        return Err(KakeiboError::Conflict(
            "編集できるのは手入力の明細だけです。".to_string(),
        ));
    }

    let validated = validate_expense_fields(
        pool,
        input.amount,
        &input.shop_name,
        input.category_id,
        input.memo.as_deref(),
    )
    .await?;

    let used_on = format_date(input.used_on);
    let now = format_datetime(now_jst());

    sqlx::query(
        "UPDATE transactions \
         SET used_on = ?, amount = ?, shop_name = ?, shop_name_normalized = ?, \
             category_id = ?, memo = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&used_on)
    .bind(validated.amount)
    .bind(&validated.shop_name)
    .bind(&validated.shop_name_normalized)
    .bind(validated.category_id)
    .bind(&validated.memo)
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await?;

    get_expense(pool, input.id).await
}

/// 支出明細を取り消す(論理削除)。
///
/// 行は削除せず、`status = 'DISCARDED'` と `discarded_at` を記録する。
pub async fn discard_expense(pool: &SqlitePool, id: i64) -> Result<Expense> {
    let existing = get_expense(pool, id).await?;
    if existing.status == TransactionStatus::Discarded {
        return Err(KakeiboError::Conflict(
            "この明細はすでに取り消されています。".to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    sqlx::query(
        "UPDATE transactions \
         SET status = ?, discarded_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(TransactionStatus::Discarded.as_str())
    .bind(&now)
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;

    get_expense(pool, id).await
}

/// 指定した月の支出一覧(取り消し済みを除く、日付の新しい順)と合計を返す。
pub async fn list_monthly_expenses(
    pool: &SqlitePool,
    year: i32,
    month: u32,
    category_id: Option<i64>,
) -> Result<MonthlyExpenses> {
    let (start, end) = month_date_range(year, month)?;
    let start_str = format_date(start);
    let end_str = format_date(end);

    let rows: Vec<ExpenseRow> = match category_id {
        Some(cat_id) => {
            let query = format!(
                "{SELECT_EXPENSE_COLUMNS} \
                 WHERE t.used_on >= ? AND t.used_on <= ? \
                   AND t.status != ? AND t.category_id = ? \
                 ORDER BY t.used_on DESC, t.created_at DESC, t.id DESC"
            );
            sqlx::query_as(&query)
                .bind(&start_str)
                .bind(&end_str)
                .bind(TransactionStatus::Discarded.as_str())
                .bind(cat_id)
                .fetch_all(pool)
                .await?
        }
        None => {
            let query = format!(
                "{SELECT_EXPENSE_COLUMNS} \
                 WHERE t.used_on >= ? AND t.used_on <= ? \
                   AND t.status != ? \
                 ORDER BY t.used_on DESC, t.created_at DESC, t.id DESC"
            );
            sqlx::query_as(&query)
                .bind(&start_str)
                .bind(&end_str)
                .bind(TransactionStatus::Discarded.as_str())
                .fetch_all(pool)
                .await?
        }
    };

    let items: Vec<Expense> = rows
        .into_iter()
        .map(Expense::try_from)
        .collect::<Result<Vec<_>>>()?;

    let total_amount = monthly_expense_total(pool, year, month, category_id).await?;

    Ok(MonthlyExpenses {
        year,
        month,
        total_amount,
        items,
    })
}

/// 指定した月の支出合計(取り消し済みを除く)を返す。
pub async fn monthly_expense_total(
    pool: &SqlitePool,
    year: i32,
    month: u32,
    category_id: Option<i64>,
) -> Result<i64> {
    let (start, end) = month_date_range(year, month)?;
    let start_str = format_date(start);
    let end_str = format_date(end);

    let total: i64 = match category_id {
        Some(cat_id) => {
            sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount), 0) FROM transactions \
                 WHERE used_on >= ? AND used_on <= ? AND status != ? AND category_id = ?",
            )
            .bind(&start_str)
            .bind(&end_str)
            .bind(TransactionStatus::Discarded.as_str())
            .bind(cat_id)
            .fetch_one(pool)
            .await?
        }
        None => {
            sqlx::query_scalar(
                "SELECT COALESCE(SUM(amount), 0) FROM transactions \
                 WHERE used_on >= ? AND used_on <= ? AND status != ?",
            )
            .bind(&start_str)
            .bind(&end_str)
            .bind(TransactionStatus::Discarded.as_str())
            .fetch_one(pool)
            .await?
        }
    };

    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::{list_categories, set_category_active};
    use crate::db::open_in_memory;

    async fn first_category_id(pool: &SqlitePool, kind: CategoryKind) -> i64 {
        list_categories(pool, Some(kind), false)
            .await
            .expect("カテゴリ一覧取得")
            .first()
            .expect("初期カテゴリが存在すること")
            .id
    }

    #[tokio::test]
    async fn creates_updates_and_discards_manual_expense() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let categories = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("支出カテゴリ取得");
        let food_id = categories[0].id;
        let dining_id = categories[1].id;

        let created = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 15).expect("有効な日付"),
                amount: 1580,
                shop_name: "　ＳＵＰＥＲ　ﾏｰｹｯﾄ　".to_string(),
                category_id: food_id,
                memo: Some(" 夕飯の食材 ".to_string()),
            },
        )
        .await
        .expect("手入力の支出を追加できること");

        assert_eq!(created.amount, 1580);
        assert_eq!(created.shop_name, "ＳＵＰＥＲ　ﾏｰｹｯﾄ");
        assert_eq!(created.shop_name_normalized, "super マーケット");
        assert_eq!(created.category_id, food_id);
        assert_eq!(created.category_name, "食費");
        assert_eq!(created.payment_method, PaymentMethod::Cash);
        assert_eq!(created.source, TransactionSource::Manual);
        assert_eq!(created.status, TransactionStatus::Confirmed);
        assert_eq!(created.memo.as_deref(), Some("夕飯の食材"));
        assert!(created.discarded_at.is_none());

        // 更新
        let updated = update_manual_expense(
            &pool,
            UpdateManualExpenseInput {
                id: created.id,
                used_on: NaiveDate::from_ymd_opt(2026, 12, 16).expect("有効な日付"),
                amount: 2400,
                shop_name: "Cafe ABC".to_string(),
                category_id: dining_id,
                memo: Some("   ".to_string()),
            },
        )
        .await
        .expect("手入力の支出を更新できること");

        assert_eq!(
            updated.used_on,
            NaiveDate::from_ymd_opt(2026, 12, 16).expect("有効な日付")
        );
        assert_eq!(updated.amount, 2400);
        assert_eq!(updated.shop_name, "Cafe ABC");
        assert_eq!(updated.shop_name_normalized, "cafe abc");
        assert_eq!(updated.category_id, dining_id);
        assert_eq!(updated.category_name, "外食");
        assert_eq!(updated.memo, None);

        // 取り消し(論理削除)
        let discarded = discard_expense(&pool, created.id)
            .await
            .expect("取り消しできること");
        assert_eq!(discarded.status, TransactionStatus::Discarded);
        assert!(discarded.discarded_at.is_some());

        // 行自体は DB に残っている
        let fetched = get_expense(&pool, created.id)
            .await
            .expect("行が残っていること");
        assert_eq!(fetched.status, TransactionStatus::Discarded);

        // 取り消し後の更新・再取り消しはエラー
        let edit_err = update_manual_expense(
            &pool,
            UpdateManualExpenseInput {
                id: created.id,
                used_on: NaiveDate::from_ymd_opt(2026, 12, 16).expect("有効な日付"),
                amount: 100,
                shop_name: "テスト".to_string(),
                category_id: dining_id,
                memo: None,
            },
        )
        .await
        .expect_err("取り消し済みは編集不可");
        assert!(matches!(edit_err, KakeiboError::Conflict(_)));

        let second_discard = discard_expense(&pool, created.id)
            .await
            .expect_err("二重取り消しは不可");
        assert!(matches!(second_discard, KakeiboError::Conflict(_)));
    }

    #[tokio::test]
    async fn validates_amount_shop_name_category_and_memo() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let expense_cat = first_category_id(&pool, CategoryKind::Expense).await;
        let income_cat = first_category_id(&pool, CategoryKind::Income).await;
        let date = NaiveDate::from_ymd_opt(2026, 12, 1).expect("有効な日付");

        // 金額: 0円・負数・上限超えはエラー、境界値(1円・1億円)はOK
        for invalid_amount in [0, -500, MAX_EXPENSE_AMOUNT + 1] {
            let err = create_manual_expense(
                &pool,
                CreateManualExpenseInput {
                    used_on: date,
                    amount: invalid_amount,
                    shop_name: "テスト店".to_string(),
                    category_id: expense_cat,
                    memo: None,
                },
            )
            .await
            .expect_err("範囲外の金額はエラー");
            assert!(matches!(err, KakeiboError::Validation(_)));
        }
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: MIN_EXPENSE_AMOUNT,
                shop_name: "最小額".to_string(),
                category_id: expense_cat,
                memo: None,
            },
        )
        .await
        .expect("1円は許可されること");
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: MAX_EXPENSE_AMOUNT,
                shop_name: "最大額".to_string(),
                category_id: expense_cat,
                memo: None,
            },
        )
        .await
        .expect("1億円は許可されること");

        // 店名: 空・空白のみ・101文字はエラー
        for bad_shop in ["", "   　 ", &"あ".repeat(MAX_SHOP_NAME_LEN + 1)] {
            let err = create_manual_expense(
                &pool,
                CreateManualExpenseInput {
                    used_on: date,
                    amount: 500,
                    shop_name: bad_shop.to_string(),
                    category_id: expense_cat,
                    memo: None,
                },
            )
            .await
            .expect_err("不正な店名はエラー");
            assert!(matches!(err, KakeiboError::Validation(_)));
        }

        // メモ: 501文字はエラー、500文字はOK
        let long_memo_err = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "メモテスト".to_string(),
                category_id: expense_cat,
                memo: Some("い".repeat(MAX_MEMO_LEN + 1)),
            },
        )
        .await
        .expect_err("501文字のメモはエラー");
        assert!(matches!(long_memo_err, KakeiboError::Validation(_)));

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "メモ境界".to_string(),
                category_id: expense_cat,
                memo: Some("い".repeat(MAX_MEMO_LEN)),
            },
        )
        .await
        .expect("500文字のメモは許可されること");

        // 収入カテゴリはエラー
        let income_cat_err = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "収入カテゴリ指定".to_string(),
                category_id: income_cat,
                memo: None,
            },
        )
        .await
        .expect_err("収入カテゴリは指定不可");
        assert!(matches!(income_cat_err, KakeiboError::Validation(_)));

        // 存在しないカテゴリはエラー
        let missing_cat_err = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "存在しないカテゴリ".to_string(),
                category_id: 999_999,
                memo: None,
            },
        )
        .await
        .expect_err("存在しないカテゴリは指定不可");
        assert!(matches!(missing_cat_err, KakeiboError::Validation(_)));

        // 無効な支出カテゴリはエラー
        set_category_active(&pool, expense_cat, false)
            .await
            .expect("無効化");
        let inactive_cat_err = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "無効カテゴリ指定".to_string(),
                category_id: expense_cat,
                memo: None,
            },
        )
        .await
        .expect_err("無効なカテゴリは指定不可");
        assert!(matches!(inactive_cat_err, KakeiboError::Validation(_)));
    }

    #[tokio::test]
    async fn rejects_updating_non_manual_expense() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let cat_id = first_category_id(&pool, CategoryKind::Expense).await;
        let now = format_datetime(now_jst());

        let result = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-05', 3000, 'ネットショップ', 'ネットショップ', ?, \
                       'CARD', 'CSV', 'CONFIRMED', NULL, ?, ?, NULL)",
        )
        .bind(cat_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("CSV明細を直接挿入できること");

        let csv_id = result.last_insert_rowid();

        let err = update_manual_expense(
            &pool,
            UpdateManualExpenseInput {
                id: csv_id,
                used_on: NaiveDate::from_ymd_opt(2026, 12, 5).expect("有効な日付"),
                amount: 3500,
                shop_name: "書き換え".to_string(),
                category_id: cat_id,
                memo: None,
            },
        )
        .await
        .expect_err("手入力以外の明細は編集不可");
        assert!(matches!(err, KakeiboError::Conflict(_)));
    }

    #[tokio::test]
    async fn lists_monthly_expenses_sorted_filtered_and_totals() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let categories = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ取得");
        let food_id = categories[0].id;
        let dining_id = categories[1].id;

        // 2026-11(別月)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 11, 30).expect("有効な日付"),
                amount: 9999,
                shop_name: "先月の買い物".to_string(),
                category_id: food_id,
                memo: None,
            },
        )
        .await
        .expect("11月明細");

        // 2026-12(対象月)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 1).expect("有効な日付"),
                amount: 1000,
                shop_name: "月初スーパー".to_string(),
                category_id: food_id,
                memo: None,
            },
        )
        .await
        .expect("12/1明細");

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 20).expect("有効な日付"),
                amount: 2500,
                shop_name: "レストラン".to_string(),
                category_id: dining_id,
                memo: None,
            },
        )
        .await
        .expect("12/20明細");

        let to_discard = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 15).expect("有効な日付"),
                amount: 5000,
                shop_name: "取り消し対象".to_string(),
                category_id: food_id,
                memo: None,
            },
        )
        .await
        .expect("12/15明細");
        discard_expense(&pool, to_discard.id)
            .await
            .expect("取り消し");

        // 2026-12 全カテゴリ
        let dec = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("12月一覧");
        assert_eq!(dec.total_amount, 3500);
        assert_eq!(dec.items.len(), 2);
        // 日付の新しい順
        assert_eq!(dec.items[0].shop_name, "レストラン");
        assert_eq!(dec.items[1].shop_name, "月初スーパー");

        // カテゴリ絞り込み
        let dec_food = list_monthly_expenses(&pool, 2026, 12, Some(food_id))
            .await
            .expect("12月食費一覧");
        assert_eq!(dec_food.total_amount, 1000);
        assert_eq!(dec_food.items.len(), 1);
        assert_eq!(dec_food.items[0].shop_name, "月初スーパー");

        // 合計のみ取得
        let total = monthly_expense_total(&pool, 2026, 12, None)
            .await
            .expect("12月合計");
        assert_eq!(total, 3500);

        // 明細のない月は 0 円
        let empty_month = list_monthly_expenses(&pool, 2026, 1, None)
            .await
            .expect("1月一覧");
        assert_eq!(empty_month.total_amount, 0);
        assert!(empty_month.items.is_empty());

        // うるう年の2月も正常に範囲計算できる
        let leap = list_monthly_expenses(&pool, 2024, 2, None)
            .await
            .expect("うるう年2月");
        assert_eq!(leap.total_amount, 0);

        // 不正な月はエラー
        let bad_month = list_monthly_expenses(&pool, 2026, 13, None)
            .await
            .expect_err("13月はエラー");
        assert!(matches!(bad_month, KakeiboError::Validation(_)));
    }
}
