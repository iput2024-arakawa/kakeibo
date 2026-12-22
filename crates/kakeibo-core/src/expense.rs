//! 支出明細の管理(手入力・更新・取り消し・月次一覧と合計)。

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::card::get_card;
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

    /// ユーザー入力から `PaymentMethod` を解釈する。
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "CASH" => Ok(Self::Cash),
            "CARD" => Ok(Self::Card),
            _ => Err(KakeiboError::Validation(
                "支払方法は現金(CASH)またはカード(CARD)を指定してください。".to_string(),
            )),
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

/// 明細が要確認(`NEEDS_REVIEW`)になった理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReviewReason {
    /// 明細CSVにのみあり、利用通知メールが届いていない(不正利用の疑い)。
    CsvOnly,
    /// 利用通知メールはあるが、対象期間の明細CSVに見つからない。
    EmailOnly,
}

impl ReviewReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CsvOnly => "CSV_ONLY",
            Self::EmailOnly => "EMAIL_ONLY",
        }
    }

    pub(crate) fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "CSV_ONLY" => Ok(Self::CsvOnly),
            "EMAIL_ONLY" => Ok(Self::EmailOnly),
            _ => Err(KakeiboError::DataIntegrity(
                "要確認の理由の値が不正です。".to_string(),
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
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub source: TransactionSource,
    pub status: TransactionStatus,
    pub review_reason: Option<ReviewReason>,
    pub card_csv_import_id: Option<i64>,
    pub email_message_id: Option<i64>,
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
    pub payment_method: PaymentMethod,
    pub card_id: Option<i64>,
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
    pub payment_method: PaymentMethod,
    pub card_id: Option<i64>,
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
    card_id: Option<i64>,
    card_name: Option<String>,
    source: String,
    status: String,
    review_reason: Option<String>,
    card_csv_import_id: Option<i64>,
    email_message_id: Option<i64>,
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
        let review_reason = match row.review_reason {
            Some(raw) => Some(ReviewReason::parse_db(&raw)?),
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
            card_id: row.card_id,
            card_name: row.card_name,
            source: TransactionSource::parse_db(&row.source)?,
            status: TransactionStatus::parse_db(&row.status)?,
            review_reason,
            card_csv_import_id: row.card_csv_import_id,
            email_message_id: row.email_message_id,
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
    payment_method: PaymentMethod,
    card_id: Option<i64>,
    memo: Option<String>,
}

/// 金額・店名・カテゴリ・支払方法・メモの入力検査を行う。
async fn validate_expense_fields(
    pool: &SqlitePool,
    amount: i64,
    shop_name: &str,
    category_id: i64,
    payment_method: PaymentMethod,
    card_id: Option<i64>,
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

    let validated_card_id = match (payment_method, card_id) {
        (PaymentMethod::Cash, None) => None,
        (PaymentMethod::Cash, Some(_)) => {
            return Err(KakeiboError::Validation(
                "現金払いではカードを指定できません。".to_string(),
            ));
        }
        (PaymentMethod::Card, None) => {
            return Err(KakeiboError::Validation(
                "カード払いではカードを選択してください。".to_string(),
            ));
        }
        (PaymentMethod::Card, Some(cid)) => {
            let card = match get_card(pool, cid).await {
                Ok(c) => c,
                Err(KakeiboError::NotFound(_)) => {
                    return Err(KakeiboError::Validation(
                        "指定されたカードが見つかりません。".to_string(),
                    ));
                }
                Err(err) => return Err(err),
            };
            if !card.is_active {
                return Err(KakeiboError::Validation(
                    "無効なカードは選択できません。".to_string(),
                ));
            }
            Some(card.id)
        }
    };

    Ok(ValidatedExpenseFields {
        amount,
        shop_name: trimmed_shop.to_string(),
        shop_name_normalized: normalized,
        category_id: category.id,
        payment_method,
        card_id: validated_card_id,
        memo: normalized_memo,
    })
}

const SELECT_EXPENSE_COLUMNS: &str = "SELECT \
    t.id, t.used_on, t.amount, t.shop_name, t.shop_name_normalized, \
    t.category_id, c.name AS category_name, c.color AS category_color, \
    t.payment_method, t.card_id, card.name AS card_name, t.source, t.status, \
    t.review_reason, t.card_csv_import_id, t.email_message_id, t.memo, \
    t.created_at, t.updated_at, t.discarded_at \
FROM transactions t \
INNER JOIN categories c ON c.id = t.category_id \
LEFT JOIN cards card ON card.id = t.card_id";

/// ID で支出明細を 1 件取得する。
pub async fn get_expense(pool: &SqlitePool, id: i64) -> Result<Expense> {
    let query = format!("{SELECT_EXPENSE_COLUMNS} WHERE t.id = ?");
    let row: Option<ExpenseRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;

    let row =
        row.ok_or_else(|| KakeiboError::NotFound("指定された明細が見つかりません。".to_string()))?;
    Expense::try_from(row)
}

/// 手入力の支出を追加する(`source=MANUAL`, `status=CONFIRMED`)。
pub async fn create_manual_expense(
    pool: &SqlitePool,
    input: CreateManualExpenseInput,
) -> Result<Expense> {
    let validated = validate_expense_fields(
        pool,
        input.amount,
        &input.shop_name,
        input.category_id,
        input.payment_method,
        input.card_id,
        input.memo.as_deref(),
    )
    .await?;

    let used_on = format_date(input.used_on);
    let now = format_datetime(now_jst());

    let result = sqlx::query(
        "INSERT INTO transactions (\
            used_on, amount, shop_name, shop_name_normalized, category_id, \
            payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)",
    )
    .bind(&used_on)
    .bind(validated.amount)
    .bind(&validated.shop_name)
    .bind(&validated.shop_name_normalized)
    .bind(validated.category_id)
    .bind(validated.payment_method.as_str())
    .bind(validated.card_id)
    .bind(TransactionSource::Manual.as_str())
    .bind(TransactionStatus::Confirmed.as_str())
    .bind(&validated.memo)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_expense(pool, result.last_insert_rowid()).await
}

/// 手入力の支出を更新する(日付・金額・店名・カテゴリ・支払方法・メモ)。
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
        input.payment_method,
        input.card_id,
        input.memo.as_deref(),
    )
    .await?;

    let used_on = format_date(input.used_on);
    let now = format_datetime(now_jst());

    sqlx::query(
        "UPDATE transactions \
         SET used_on = ?, amount = ?, shop_name = ?, shop_name_normalized = ?, \
             category_id = ?, payment_method = ?, card_id = ?, memo = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&used_on)
    .bind(validated.amount)
    .bind(&validated.shop_name)
    .bind(&validated.shop_name_normalized)
    .bind(validated.category_id)
    .bind(validated.payment_method.as_str())
    .bind(validated.card_id)
    .bind(&validated.memo)
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await?;

    get_expense(pool, input.id).await
}

/// 支出明細のカテゴリだけを更新する。
///
/// 手入力(`MANUAL`)だけでなく、メール(`EMAIL`)・CSV(`CSV`)由来の明細も
/// カテゴリだけは変更できる(日付・金額・店名は変えない)。取り消し済みの明細は変更できない。
pub async fn update_expense_category(
    pool: &SqlitePool,
    id: i64,
    category_id: i64,
) -> Result<Expense> {
    let existing = get_expense(pool, id).await?;
    if existing.status == TransactionStatus::Discarded {
        return Err(KakeiboError::Conflict(
            "取り消し済みの明細はカテゴリを変更できません。".to_string(),
        ));
    }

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

    let now = format_datetime(now_jst());
    sqlx::query("UPDATE transactions SET category_id = ?, updated_at = ? WHERE id = ?")
        .bind(category.id)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;

    get_expense(pool, id).await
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

/// 要確認(`NEEDS_REVIEW`)の支出明細一覧を返す。
///
/// 不正利用の疑い(`CSV_ONLY`)を優先して上に並べ、その中は利用日の新しい順・ID 降順にする。
pub async fn list_needs_review_expenses(pool: &SqlitePool) -> Result<Vec<Expense>> {
    let query = format!(
        "{SELECT_EXPENSE_COLUMNS} \
         WHERE t.status = ? \
         ORDER BY CASE WHEN t.review_reason = ? THEN 0 ELSE 1 END ASC, \
                  t.used_on DESC, t.id DESC"
    );
    let rows: Vec<ExpenseRow> = sqlx::query_as(&query)
        .bind(TransactionStatus::NeedsReview.as_str())
        .bind(ReviewReason::CsvOnly.as_str())
        .fetch_all(pool)
        .await?;

    rows.into_iter().map(Expense::try_from).collect()
}

/// 要確認(`NEEDS_REVIEW`)の支出明細件数を返す。
pub async fn count_needs_review_expenses(pool: &SqlitePool) -> Result<i64> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE status = ?")
        .bind(TransactionStatus::NeedsReview.as_str())
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// 要確認(`NEEDS_REVIEW`)の支出明細を「確定(`CONFIRMED`)」にする。
pub async fn confirm_review_expense(pool: &SqlitePool, id: i64) -> Result<Expense> {
    let existing = get_expense(pool, id).await?;
    if existing.status != TransactionStatus::NeedsReview {
        return Err(KakeiboError::Conflict(
            "確定できるのは要確認の明細だけです。".to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    sqlx::query(
        "UPDATE transactions \
         SET status = ?, review_reason = NULL, updated_at = ? \
         WHERE id = ?",
    )
    .bind(TransactionStatus::Confirmed.as_str())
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
    use crate::card::{create_card, set_card_active, CardIssuer, CardKind, CreateCardInput};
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

    fn cash_input(
        used_on: NaiveDate,
        amount: i64,
        shop_name: &str,
        category_id: i64,
        memo: Option<String>,
    ) -> CreateManualExpenseInput {
        CreateManualExpenseInput {
            used_on,
            amount,
            shop_name: shop_name.to_string(),
            category_id,
            payment_method: PaymentMethod::Cash,
            card_id: None,
            memo,
        }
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
            cash_input(
                NaiveDate::from_ymd_opt(2026, 12, 15).expect("有効な日付"),
                1580,
                "　ＳＵＰＥＲ　ﾏｰｹｯﾄ　",
                food_id,
                Some(" 夕飯の食材 ".to_string()),
            ),
        )
        .await
        .expect("手入力の支出を追加できること");

        assert_eq!(created.amount, 1580);
        assert_eq!(created.shop_name, "ＳＵＰＥＲ　ﾏｰｹｯﾄ");
        assert_eq!(created.shop_name_normalized, "super マーケット");
        assert_eq!(created.category_id, food_id);
        assert_eq!(created.category_name, "食費");
        assert_eq!(created.payment_method, PaymentMethod::Cash);
        assert_eq!(created.card_id, None);
        assert_eq!(created.card_name, None);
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
                payment_method: PaymentMethod::Cash,
                card_id: None,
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
                payment_method: PaymentMethod::Cash,
                card_id: None,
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
    async fn supports_card_payment_on_manual_expense_and_validates_card() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let food_id = first_category_id(&pool, CategoryKind::Expense).await;
        let date = NaiveDate::from_ymd_opt(2026, 12, 10).expect("有効な日付");

        let rakuten = create_card(
            &pool,
            CreateCardInput {
                name: "楽天カード".to_string(),
                issuer: CardIssuer::Rakuten,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: Some("1111".to_string()),
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カード作成");

        // 有効なカードで手入力追加
        let created = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 4200,
                shop_name: "ドラッグストア".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("カード払いの手入力ができること");

        assert_eq!(created.payment_method, PaymentMethod::Card);
        assert_eq!(created.card_id, Some(rakuten.id));
        assert_eq!(created.card_name.as_deref(), Some("楽天カード"));
        assert_eq!(created.source, TransactionSource::Manual);
        assert_eq!(created.status, TransactionStatus::Confirmed);

        // 月次一覧にもカード名が入る
        let monthly = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("月次一覧");
        assert_eq!(monthly.items.len(), 1);
        assert_eq!(monthly.items[0].card_name.as_deref(), Some("楽天カード"));

        // 現金払いに戻せる
        let switched_cash = update_manual_expense(
            &pool,
            UpdateManualExpenseInput {
                id: created.id,
                used_on: date,
                amount: 4200,
                shop_name: "ドラッグストア".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("現金払いに変更できること");
        assert_eq!(switched_cash.payment_method, PaymentMethod::Cash);
        assert_eq!(switched_cash.card_id, None);
        assert_eq!(switched_cash.card_name, None);

        // 現金払いで card_id を指定するとエラー
        let cash_with_card = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "テスト".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect_err("現金払いでカード指定はエラー");
        assert!(matches!(cash_with_card, KakeiboError::Validation(_)));

        // カード払いで card_id が None だとエラー
        let card_without_id = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "テスト".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Card,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect_err("カード払いでカード未指定はエラー");
        assert!(matches!(card_without_id, KakeiboError::Validation(_)));

        // 無効なカードはエラー
        set_card_active(&pool, rakuten.id, false)
            .await
            .expect("無効化");
        let inactive_card = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: date,
                amount: 500,
                shop_name: "テスト".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect_err("無効カードはエラー");
        assert!(matches!(inactive_card, KakeiboError::Validation(_)));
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
                cash_input(date, invalid_amount, "テスト店", expense_cat, None),
            )
            .await
            .expect_err("範囲外の金額はエラー");
            assert!(matches!(err, KakeiboError::Validation(_)));
        }
        create_manual_expense(
            &pool,
            cash_input(date, MIN_EXPENSE_AMOUNT, "最小額", expense_cat, None),
        )
        .await
        .expect("1円は許可されること");
        create_manual_expense(
            &pool,
            cash_input(date, MAX_EXPENSE_AMOUNT, "最大額", expense_cat, None),
        )
        .await
        .expect("1億円は許可されること");

        // 店名: 空・空白のみ・101文字はエラー
        for bad_shop in ["", "   　 ", &"あ".repeat(MAX_SHOP_NAME_LEN + 1)] {
            let err =
                create_manual_expense(&pool, cash_input(date, 500, bad_shop, expense_cat, None))
                    .await
                    .expect_err("不正な店名はエラー");
            assert!(matches!(err, KakeiboError::Validation(_)));
        }

        // メモ: 501文字はエラー、500文字はOK
        let long_memo_err = create_manual_expense(
            &pool,
            cash_input(
                date,
                500,
                "メモテスト",
                expense_cat,
                Some("い".repeat(MAX_MEMO_LEN + 1)),
            ),
        )
        .await
        .expect_err("501文字のメモはエラー");
        assert!(matches!(long_memo_err, KakeiboError::Validation(_)));

        create_manual_expense(
            &pool,
            cash_input(
                date,
                500,
                "メモ境界",
                expense_cat,
                Some("い".repeat(MAX_MEMO_LEN)),
            ),
        )
        .await
        .expect("500文字のメモは許可されること");

        // 収入カテゴリはエラー
        let income_cat_err = create_manual_expense(
            &pool,
            cash_input(date, 500, "収入カテゴリ指定", income_cat, None),
        )
        .await
        .expect_err("収入カテゴリは指定不可");
        assert!(matches!(income_cat_err, KakeiboError::Validation(_)));

        // 存在しないカテゴリはエラー
        let missing_cat_err = create_manual_expense(
            &pool,
            cash_input(date, 500, "存在しないカテゴリ", 999_999, None),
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
            cash_input(date, 500, "無効カテゴリ指定", expense_cat, None),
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
                payment_method: PaymentMethod::Cash,
                card_id: None,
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
            cash_input(
                NaiveDate::from_ymd_opt(2026, 11, 30).expect("有効な日付"),
                9999,
                "先月の買い物",
                food_id,
                None,
            ),
        )
        .await
        .expect("11月明細");

        // 2026-12(対象月)
        create_manual_expense(
            &pool,
            cash_input(
                NaiveDate::from_ymd_opt(2026, 12, 1).expect("有効な日付"),
                1000,
                "月初スーパー",
                food_id,
                None,
            ),
        )
        .await
        .expect("12/1明細");

        create_manual_expense(
            &pool,
            cash_input(
                NaiveDate::from_ymd_opt(2026, 12, 20).expect("有効な日付"),
                2500,
                "レストラン",
                dining_id,
                None,
            ),
        )
        .await
        .expect("12/20明細");

        let to_discard = create_manual_expense(
            &pool,
            cash_input(
                NaiveDate::from_ymd_opt(2026, 12, 15).expect("有効な日付"),
                5000,
                "取り消し対象",
                food_id,
                None,
            ),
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

    #[tokio::test]
    async fn lists_counts_and_confirms_needs_review_expenses() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let food_id = first_category_id(&pool, CategoryKind::Expense).await;
        let now = format_datetime(now_jst());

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
        .expect("カード作成");

        // EMAIL_ONLY (日付が新しい)
        sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, review_reason, memo, \
                created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-20', 1500, 'メール店', 'メール店', ?, 'CARD', ?, 'EMAIL', 'NEEDS_REVIEW', 'EMAIL_ONLY', NULL, ?, ?, NULL)",
        )
        .bind(food_id)
        .bind(rakuten.id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("EMAIL_ONLY挿入");

        // CSV_ONLY (日付は少し古いが優先表示されること)
        let csv_only_res = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, review_reason, memo, \
                created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-10', 9800, '不明な店舗', '不明な店舗', ?, 'CARD', ?, 'CSV', 'NEEDS_REVIEW', 'CSV_ONLY', NULL, ?, ?, NULL)",
        )
        .bind(food_id)
        .bind(rakuten.id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("CSV_ONLY挿入");
        let csv_only_id = csv_only_res.last_insert_rowid();

        assert_eq!(count_needs_review_expenses(&pool).await.expect("件数"), 2);

        let list = list_needs_review_expenses(&pool).await.expect("要確認一覧");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, csv_only_id);
        assert_eq!(list[0].review_reason, Some(ReviewReason::CsvOnly));
        assert_eq!(list[1].review_reason, Some(ReviewReason::EmailOnly));

        let confirmed = confirm_review_expense(&pool, csv_only_id)
            .await
            .expect("確定にできること");
        assert_eq!(confirmed.status, TransactionStatus::Confirmed);
        assert_eq!(confirmed.review_reason, None);
        assert_eq!(count_needs_review_expenses(&pool).await.expect("件数"), 1);

        // すでに確定済みの明細は confirm_review_expense できない
        let err = confirm_review_expense(&pool, csv_only_id)
            .await
            .expect_err("確定済みはエラー");
        assert!(matches!(err, KakeiboError::Conflict(_)));
    }

    #[tokio::test]
    async fn updates_only_category_for_email_and_csv_expenses_while_blocking_full_edit() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let categories = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("支出カテゴリ一覧");
        let other_id = categories
            .iter()
            .find(|c| c.name == "その他")
            .expect("その他")
            .id;
        let dining_id = categories
            .iter()
            .find(|c| c.name == "外食")
            .expect("外食")
            .id;
        let now = format_datetime(now_jst());

        let email_tx_id: i64 = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-10', 1200, 'カフェA', 'カフェa', ?, 'CASH', NULL, 'EMAIL', 'PROVISIONAL', NULL, ?, ?, NULL)",
        )
        .bind(other_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("メール明細挿入")
        .last_insert_rowid();

        let csv_tx_id: i64 = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-11', 2500, 'レストランB', 'レストランb', ?, 'CASH', NULL, 'CSV', 'CONFIRMED', NULL, ?, ?, NULL)",
        )
        .bind(other_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("CSV明細挿入")
        .last_insert_rowid();

        // メール・CSV 由来は通常編集(日付・金額・店名)は拒否される
        let err_full = update_manual_expense(
            &pool,
            UpdateManualExpenseInput {
                id: email_tx_id,
                used_on: NaiveDate::from_ymd_opt(2026, 12, 12).expect("日付"),
                amount: 9999,
                shop_name: "別店".to_string(),
                category_id: dining_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect_err("メール明細の通常編集はエラー");
        assert!(matches!(err_full, KakeiboError::Conflict(_)));

        // カテゴリだけの更新はメール・CSV 由来でも成功し、日付・金額・店名は変わらない
        let updated_email = update_expense_category(&pool, email_tx_id, dining_id)
            .await
            .expect("メール明細のカテゴリ変更");
        assert_eq!(updated_email.category_id, dining_id);
        assert_eq!(updated_email.amount, 1200);
        assert_eq!(updated_email.shop_name, "カフェA");

        let updated_csv = update_expense_category(&pool, csv_tx_id, dining_id)
            .await
            .expect("CSV明細のカテゴリ変更");
        assert_eq!(updated_csv.category_id, dining_id);
        assert_eq!(updated_csv.amount, 2500);
        assert_eq!(updated_csv.shop_name, "レストランB");
    }
}
