//! 収入明細および定期収入の管理(手入力・編集・取り消し・定期収入予定の生成・月次一覧と集計)。

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::billing::YearMonth;
use crate::category::{get_category, CategoryKind};
use crate::error::{KakeiboError, Result};
use crate::holiday::{next_bank_business_day, previous_bank_business_day};
use crate::time::{
    format_date, format_datetime, month_date_range, now_jst, parse_date_db, parse_datetime_db,
};

/// 収入金額の下限(円)。
pub const MIN_INCOME_AMOUNT: i64 = 1;
/// 収入金額の上限(円)。
pub const MAX_INCOME_AMOUNT: i64 = 100_000_000;
/// 入金元名・定期収入名の最大文字数。
pub const MAX_INCOME_NAME_LEN: usize = 100;
/// 照合キーワードの最大文字数。
pub const MAX_MATCH_KEYWORD_LEN: usize = 100;
/// メモの最大文字数。
pub const MAX_INCOME_MEMO_LEN: usize = 500;

/// 収入の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IncomeStatus {
    Planned,
    Confirmed,
    Discarded,
}

impl IncomeStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Planned => "PLANNED",
            Self::Confirmed => "CONFIRMED",
            Self::Discarded => "DISCARDED",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "PLANNED" => Ok(Self::Planned),
            "CONFIRMED" => Ok(Self::Confirmed),
            "DISCARDED" => Ok(Self::Discarded),
            _ => Err(KakeiboError::DataIntegrity(
                "収入の状態が不正です。".to_string(),
            )),
        }
    }
}

/// 収入の取り込み元。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IncomeSource {
    Manual,
    Recurring,
    BankCsv,
}

impl IncomeSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "MANUAL",
            Self::Recurring => "RECURRING",
            Self::BankCsv => "BANK_CSV",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "MANUAL" => Ok(Self::Manual),
            "RECURRING" => Ok(Self::Recurring),
            "BANK_CSV" => Ok(Self::BankCsv),
            _ => Err(KakeiboError::DataIntegrity(
                "収入の取り込み元の値が不正です。".to_string(),
            )),
        }
    }
}

/// 銀行休業日のときの支払日調整ルール。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BusinessDayShiftRule {
    Before,
    After,
}

impl BusinessDayShiftRule {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Before => "BEFORE",
            Self::After => "AFTER",
        }
    }

    /// ユーザー入力から `BusinessDayShiftRule` を解釈する。
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "BEFORE" => Ok(Self::Before),
            "AFTER" => Ok(Self::After),
            _ => Err(KakeiboError::Validation(
                "休業日の扱いは前の営業日(BEFORE)または次の営業日(AFTER)を指定してください。"
                    .to_string(),
            )),
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "BEFORE" => Ok(Self::Before),
            "AFTER" => Ok(Self::After),
            _ => Err(KakeiboError::DataIntegrity(
                "休業日の扱いルールが不正です。".to_string(),
            )),
        }
    }
}

/// 定期収入の設定(カテゴリ名・色を含む)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringIncome {
    pub id: i64,
    pub name: String,
    pub amount: i64,
    pub day_of_month: u32,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub match_keyword: Option<String>,
    pub shift_rule: BusinessDayShiftRule,
    pub is_active: bool,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

/// 定期収入を追加するための入力。
#[derive(Debug, Clone)]
pub struct CreateRecurringIncomeInput {
    pub name: String,
    pub amount: i64,
    pub day_of_month: u32,
    pub category_id: i64,
    pub match_keyword: Option<String>,
    pub shift_rule: BusinessDayShiftRule,
}

/// 定期収入を更新するための入力。
#[derive(Debug, Clone)]
pub struct UpdateRecurringIncomeInput {
    pub id: i64,
    pub name: String,
    pub amount: i64,
    pub day_of_month: u32,
    pub category_id: i64,
    pub match_keyword: Option<String>,
    pub shift_rule: BusinessDayShiftRule,
}

/// 収入明細(カテゴリ名・色を含む)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Income {
    pub id: i64,
    pub received_on: NaiveDate,
    pub amount: i64,
    pub source_name: String,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub status: IncomeStatus,
    pub source: IncomeSource,
    pub recurring_income_id: Option<i64>,
    pub bank_transaction_id: Option<i64>,
    pub memo: Option<String>,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
    pub discarded_at: Option<DateTime<FixedOffset>>,
}

/// 手入力の収入を追加するための入力。
#[derive(Debug, Clone)]
pub struct CreateManualIncomeInput {
    pub received_on: NaiveDate,
    pub amount: i64,
    pub source_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 収入を更新するための入力。
#[derive(Debug, Clone)]
pub struct UpdateIncomeInput {
    pub id: i64,
    pub received_on: NaiveDate,
    pub amount: i64,
    pub source_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 指定した月の収入一覧と集計(確定合計・予定合計)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthlyIncomes {
    pub year: i32,
    pub month: u32,
    pub confirmed_total: i64,
    pub planned_total: i64,
    pub items: Vec<Income>,
}

/// 指定した月の収入集計(ホーム画面用)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthlyIncomeSummary {
    pub year: i32,
    pub month: u32,
    pub confirmed_total: i64,
    pub planned_total: i64,
}

#[derive(Debug, FromRow)]
struct RecurringIncomeRow {
    id: i64,
    name: String,
    amount: i64,
    day_of_month: i64,
    category_id: i64,
    category_name: String,
    category_color: String,
    match_keyword: Option<String>,
    shift_rule: String,
    is_active: i64,
    created_at: String,
    updated_at: String,
}

impl TryFrom<RecurringIncomeRow> for RecurringIncome {
    type Error = KakeiboError;

    fn try_from(row: RecurringIncomeRow) -> Result<Self> {
        let day_of_month = u32::try_from(row.day_of_month).map_err(|_| {
            KakeiboError::DataIntegrity("定期収入の毎月の日の値が不正です。".to_string())
        })?;
        Ok(Self {
            id: row.id,
            name: row.name,
            amount: row.amount,
            day_of_month,
            category_id: row.category_id,
            category_name: row.category_name,
            category_color: row.category_color,
            match_keyword: row.match_keyword,
            shift_rule: BusinessDayShiftRule::parse_db(&row.shift_rule)?,
            is_active: row.is_active != 0,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

#[derive(Debug, FromRow)]
struct IncomeRow {
    id: i64,
    received_on: String,
    amount: i64,
    source_name: String,
    category_id: i64,
    category_name: String,
    category_color: String,
    status: String,
    source: String,
    recurring_income_id: Option<i64>,
    bank_transaction_id: Option<i64>,
    memo: Option<String>,
    created_at: String,
    updated_at: String,
    discarded_at: Option<String>,
}

impl TryFrom<IncomeRow> for Income {
    type Error = KakeiboError;

    fn try_from(row: IncomeRow) -> Result<Self> {
        let discarded_at = match row.discarded_at {
            Some(raw) => Some(parse_datetime_db(&raw)?),
            None => None,
        };
        Ok(Self {
            id: row.id,
            received_on: parse_date_db(&row.received_on)?,
            amount: row.amount,
            source_name: row.source_name,
            category_id: row.category_id,
            category_name: row.category_name,
            category_color: row.category_color,
            status: IncomeStatus::parse_db(&row.status)?,
            source: IncomeSource::parse_db(&row.source)?,
            recurring_income_id: row.recurring_income_id,
            bank_transaction_id: row.bank_transaction_id,
            memo: row.memo,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
            discarded_at,
        })
    }
}

const SELECT_RECURRING_INCOME_COLUMNS: &str = "SELECT \
    r.id, r.name, r.amount, r.day_of_month, r.category_id, \
    c.name AS category_name, c.color AS category_color, \
    r.match_keyword, r.shift_rule, r.is_active, r.created_at, r.updated_at \
FROM recurring_incomes r \
INNER JOIN categories c ON c.id = r.category_id";

const SELECT_INCOME_COLUMNS: &str = "SELECT \
    i.id, i.received_on, i.amount, i.source_name, \
    i.category_id, c.name AS category_name, c.color AS category_color, \
    i.status, i.source, i.recurring_income_id, i.bank_transaction_id, \
    i.memo, i.created_at, i.updated_at, i.discarded_at \
FROM incomes i \
INNER JOIN categories c ON c.id = i.category_id";

/// 収入カテゴリの妥当性(存在・収入種別・有効)を検証する。
pub(crate) async fn validate_income_category(pool: &SqlitePool, category_id: i64) -> Result<i64> {
    let category = match get_category(pool, category_id).await {
        Ok(cat) => cat,
        Err(KakeiboError::NotFound(_)) => {
            return Err(KakeiboError::Validation(
                "指定されたカテゴリが見つかりません。".to_string(),
            ));
        }
        Err(err) => return Err(err),
    };

    if category.kind != CategoryKind::Income {
        return Err(KakeiboError::Validation(
            "収入のカテゴリを選んでください。".to_string(),
        ));
    }
    if !category.is_active {
        return Err(KakeiboError::Validation(
            "無効なカテゴリは選択できません。".to_string(),
        ));
    }

    Ok(category.id)
}

/// 金額の範囲を検査する。
fn validate_income_amount(amount: i64) -> Result<i64> {
    if !(MIN_INCOME_AMOUNT..=MAX_INCOME_AMOUNT).contains(&amount) {
        return Err(KakeiboError::Validation(
            "金額は 1 円〜100,000,000 円の範囲で入力してください。".to_string(),
        ));
    }
    Ok(amount)
}

/// 入金元名・定期収入名を検査する。
fn validate_income_name(raw: &str, label: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(KakeiboError::Validation(format!(
            "{label}を入力してください。"
        )));
    }
    if trimmed.chars().count() > MAX_INCOME_NAME_LEN {
        return Err(KakeiboError::Validation(format!(
            "{label}は {MAX_INCOME_NAME_LEN} 文字以内で入力してください。"
        )));
    }
    Ok(trimmed.to_string())
}

/// 任意のメモを検査・正規化する。
pub(crate) fn validate_income_memo(memo: Option<&str>) -> Result<Option<String>> {
    match memo {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.chars().count() > MAX_INCOME_MEMO_LEN {
                Err(KakeiboError::Validation(format!(
                    "メモは {MAX_INCOME_MEMO_LEN} 文字以内で入力してください。"
                )))
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        None => Ok(None),
    }
}

/// 任意の照合キーワードを検査・正規化する。
fn validate_match_keyword(keyword: Option<&str>) -> Result<Option<String>> {
    match keyword {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.chars().count() > MAX_MATCH_KEYWORD_LEN {
                Err(KakeiboError::Validation(format!(
                    "入金の内容に含まれる文字は {MAX_MATCH_KEYWORD_LEN} 文字以内で入力してください。"
                )))
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        None => Ok(None),
    }
}

/// 指定した年月・日(1〜31)・銀行休業日調整ルールから、予定入金日を計算する。
pub fn calculate_planned_income_date(
    ym: YearMonth,
    day_of_month: u32,
    shift_rule: BusinessDayShiftRule,
) -> Result<NaiveDate> {
    let scheduled = ym.day_clamped(day_of_month)?;
    let actual = match shift_rule {
        BusinessDayShiftRule::Before => previous_bank_business_day(scheduled),
        BusinessDayShiftRule::After => next_bank_business_day(scheduled),
    };
    Ok(actual)
}

/// ID で収入明細を 1 件取得する。
pub async fn get_income(pool: &SqlitePool, id: i64) -> Result<Income> {
    let query = format!("{SELECT_INCOME_COLUMNS} WHERE i.id = ?");
    let row: Option<IncomeRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row =
        row.ok_or_else(|| KakeiboError::NotFound("指定された収入が見つかりません。".to_string()))?;
    Income::try_from(row)
}

/// 手入力の収入を追加する(`source=MANUAL`, `status=CONFIRMED`)。
pub async fn create_manual_income(
    pool: &SqlitePool,
    input: CreateManualIncomeInput,
) -> Result<Income> {
    let amount = validate_income_amount(input.amount)?;
    let source_name = validate_income_name(&input.source_name, "入金元")?;
    let category_id = validate_income_category(pool, input.category_id).await?;
    let memo = validate_income_memo(input.memo.as_deref())?;

    let received_on = format_date(input.received_on);
    let now = format_datetime(now_jst());

    let result = sqlx::query(
        "INSERT INTO incomes (\
            received_on, amount, source_name, category_id, status, source, \
            recurring_income_id, planned_year_month, bank_transaction_id, memo, \
            created_at, updated_at, discarded_at\
         ) VALUES (?, ?, ?, ?, ?, ?, NULL, NULL, NULL, ?, ?, ?, NULL)",
    )
    .bind(&received_on)
    .bind(amount)
    .bind(&source_name)
    .bind(category_id)
    .bind(IncomeStatus::Confirmed.as_str())
    .bind(IncomeSource::Manual.as_str())
    .bind(&memo)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_income(pool, result.last_insert_rowid()).await
}

/// 収入明細を更新する(日付・金額・入金元・カテゴリ・メモ)。
///
/// 取り消し済みの収入は編集できない。
pub async fn update_income(pool: &SqlitePool, input: UpdateIncomeInput) -> Result<Income> {
    let existing = get_income(pool, input.id).await?;
    if existing.status == IncomeStatus::Discarded {
        return Err(KakeiboError::Conflict(
            "取り消し済みの収入は編集できません。".to_string(),
        ));
    }

    let amount = validate_income_amount(input.amount)?;
    let source_name = validate_income_name(&input.source_name, "入金元")?;
    let category_id = validate_income_category(pool, input.category_id).await?;
    let memo = validate_income_memo(input.memo.as_deref())?;

    let received_on = format_date(input.received_on);
    let now = format_datetime(now_jst());

    sqlx::query(
        "UPDATE incomes \
         SET received_on = ?, amount = ?, source_name = ?, category_id = ?, \
             memo = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&received_on)
    .bind(amount)
    .bind(&source_name)
    .bind(category_id)
    .bind(&memo)
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await?;

    get_income(pool, input.id).await
}

/// 収入明細を取り消す(論理削除)。
///
/// 行は残し、`status = 'DISCARDED'` と `discarded_at` を記録する。
/// 定期収入の予定を取り消した場合も行が残るため、同じ月の予定は再生成されない。
pub async fn discard_income(pool: &SqlitePool, id: i64) -> Result<Income> {
    let existing = get_income(pool, id).await?;
    if existing.status == IncomeStatus::Discarded {
        return Err(KakeiboError::Conflict(
            "この収入はすでに取り消されています。".to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    sqlx::query(
        "UPDATE incomes \
         SET status = ?, discarded_at = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(IncomeStatus::Discarded.as_str())
    .bind(&now)
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;

    get_income(pool, id).await
}

/// ID で定期収入を 1 件取得する。
pub async fn get_recurring_income(pool: &SqlitePool, id: i64) -> Result<RecurringIncome> {
    let query = format!("{SELECT_RECURRING_INCOME_COLUMNS} WHERE r.id = ?");
    let row: Option<RecurringIncomeRow> =
        sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row = row.ok_or_else(|| {
        KakeiboError::NotFound("指定された定期収入が見つかりません。".to_string())
    })?;
    RecurringIncome::try_from(row)
}

/// 定期収入一覧を取得する。
pub async fn list_recurring_incomes(
    pool: &SqlitePool,
    include_inactive: bool,
) -> Result<Vec<RecurringIncome>> {
    let query = if include_inactive {
        format!("{SELECT_RECURRING_INCOME_COLUMNS} ORDER BY r.is_active DESC, r.day_of_month ASC, r.id ASC")
    } else {
        format!(
            "{SELECT_RECURRING_INCOME_COLUMNS} WHERE r.is_active = 1 \
             ORDER BY r.day_of_month ASC, r.id ASC"
        )
    };
    let rows: Vec<RecurringIncomeRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(RecurringIncome::try_from).collect()
}

/// 定期収入を追加する。
pub async fn create_recurring_income(
    pool: &SqlitePool,
    input: CreateRecurringIncomeInput,
) -> Result<RecurringIncome> {
    let name = validate_income_name(&input.name, "名前")?;
    let amount = validate_income_amount(input.amount)?;
    if !(1..=31).contains(&input.day_of_month) {
        return Err(KakeiboError::Validation(
            "毎月の日は 1〜31(31 は月末)の範囲で指定してください。".to_string(),
        ));
    }
    let category_id = validate_income_category(pool, input.category_id).await?;
    let match_keyword = validate_match_keyword(input.match_keyword.as_deref())?;
    let now = format_datetime(now_jst());

    let result = sqlx::query(
        "INSERT INTO recurring_incomes (\
            name, amount, day_of_month, category_id, match_keyword, shift_rule, \
            is_active, created_at, updated_at\
         ) VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&name)
    .bind(amount)
    .bind(i64::from(input.day_of_month))
    .bind(category_id)
    .bind(&match_keyword)
    .bind(input.shift_rule.as_str())
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await?;

    get_recurring_income(pool, result.last_insert_rowid()).await
}

/// 定期収入を更新する。
pub async fn update_recurring_income(
    pool: &SqlitePool,
    input: UpdateRecurringIncomeInput,
) -> Result<RecurringIncome> {
    let _existing = get_recurring_income(pool, input.id).await?;

    let name = validate_income_name(&input.name, "名前")?;
    let amount = validate_income_amount(input.amount)?;
    if !(1..=31).contains(&input.day_of_month) {
        return Err(KakeiboError::Validation(
            "毎月の日は 1〜31(31 は月末)の範囲で指定してください。".to_string(),
        ));
    }
    let category_id = validate_income_category(pool, input.category_id).await?;
    let match_keyword = validate_match_keyword(input.match_keyword.as_deref())?;
    let now = format_datetime(now_jst());

    sqlx::query(
        "UPDATE recurring_incomes \
         SET name = ?, amount = ?, day_of_month = ?, category_id = ?, \
             match_keyword = ?, shift_rule = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&name)
    .bind(amount)
    .bind(i64::from(input.day_of_month))
    .bind(category_id)
    .bind(&match_keyword)
    .bind(input.shift_rule.as_str())
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await?;

    get_recurring_income(pool, input.id).await
}

/// 定期収入の有効/無効を切り替える。
pub async fn set_recurring_income_active(
    pool: &SqlitePool,
    id: i64,
    is_active: bool,
) -> Result<RecurringIncome> {
    let _existing = get_recurring_income(pool, id).await?;
    let now = format_datetime(now_jst());

    sqlx::query("UPDATE recurring_incomes SET is_active = ?, updated_at = ? WHERE id = ?")
        .bind(if is_active { 1 } else { 0 })
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;

    get_recurring_income(pool, id).await
}

/// 指定した年月について、有効な定期収入ごとに予定(`PLANNED`)の収入を生成する。
///
/// 同じ定期収入・同じ年月の収入がすでにある場合(取り消し済みを含む)は作らない。
/// 新たに作成した収入の一覧を返す。
pub async fn generate_planned_incomes_for_month(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<Vec<Income>> {
    let ym = YearMonth::new(year, month)?;
    let planned_ym = format!("{:04}-{:02}", ym.year, ym.month);
    let recurring_list = list_recurring_incomes(pool, false).await?;

    if recurring_list.is_empty() {
        return Ok(Vec::new());
    }

    let now = format_datetime(now_jst());
    let mut created_ids = Vec::new();
    let mut tx = pool.begin().await?;

    for item in &recurring_list {
        let existing_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM incomes \
             WHERE recurring_income_id = ? AND planned_year_month = ?",
        )
        .bind(item.id)
        .bind(&planned_ym)
        .fetch_one(&mut *tx)
        .await?;

        if existing_count > 0 {
            continue;
        }

        let planned_date = calculate_planned_income_date(ym, item.day_of_month, item.shift_rule)?;
        let received_on = format_date(planned_date);

        let result = sqlx::query(
            "INSERT INTO incomes (\
                received_on, amount, source_name, category_id, status, source, \
                recurring_income_id, planned_year_month, bank_transaction_id, memo, \
                created_at, updated_at, discarded_at\
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, ?, ?, NULL)",
        )
        .bind(&received_on)
        .bind(item.amount)
        .bind(&item.name)
        .bind(item.category_id)
        .bind(IncomeStatus::Planned.as_str())
        .bind(IncomeSource::Recurring.as_str())
        .bind(item.id)
        .bind(&planned_ym)
        .bind(&now)
        .bind(&now)
        .execute(&mut *tx)
        .await?;

        created_ids.push(result.last_insert_rowid());
    }

    tx.commit().await?;

    let mut created = Vec::with_capacity(created_ids.len());
    for id in created_ids {
        created.push(get_income(pool, id).await?);
    }
    Ok(created)
}

/// 基準日の月と翌月の 2 か月分について定期収入の予定を生成し、作成件数を返す。
pub async fn ensure_planned_incomes_for_current_and_next_month(
    pool: &SqlitePool,
    as_of: NaiveDate,
) -> Result<usize> {
    let current = YearMonth::from_date(as_of);
    let next = current.add_months(1)?;
    let first = generate_planned_incomes_for_month(pool, current.year, current.month).await?;
    let second = generate_planned_incomes_for_month(pool, next.year, next.month).await?;
    Ok(first.len() + second.len())
}

/// 指定した月の収入一覧(`PLANNED` と `CONFIRMED`、`DISCARDED` は除く)と合計を返す。
pub async fn list_monthly_incomes(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<MonthlyIncomes> {
    let (start, end) = month_date_range(year, month)?;
    let start_str = format_date(start);
    let end_str = format_date(end);

    let query = format!(
        "{SELECT_INCOME_COLUMNS} \
         WHERE i.received_on >= ? AND i.received_on <= ? \
           AND i.status IN (?, ?) \
         ORDER BY i.received_on DESC, i.id DESC"
    );
    let rows: Vec<IncomeRow> = sqlx::query_as(&query)
        .bind(&start_str)
        .bind(&end_str)
        .bind(IncomeStatus::Planned.as_str())
        .bind(IncomeStatus::Confirmed.as_str())
        .fetch_all(pool)
        .await?;

    let items: Vec<Income> = rows
        .into_iter()
        .map(Income::try_from)
        .collect::<Result<Vec<_>>>()?;

    let mut confirmed_total: i64 = 0;
    let mut planned_total: i64 = 0;
    for item in &items {
        match item.status {
            IncomeStatus::Confirmed => confirmed_total += item.amount,
            IncomeStatus::Planned => planned_total += item.amount,
            IncomeStatus::Discarded => {}
        }
    }

    Ok(MonthlyIncomes {
        year,
        month,
        confirmed_total,
        planned_total,
        items,
    })
}

/// 指定した月の収入合計(確定・予定)を返す。
pub async fn monthly_income_summary(
    pool: &SqlitePool,
    year: i32,
    month: u32,
) -> Result<MonthlyIncomeSummary> {
    let (start, end) = month_date_range(year, month)?;
    let start_str = format_date(start);
    let end_str = format_date(end);

    let (confirmed_total, planned_total): (i64, i64) = sqlx::query_as(
        "SELECT \
            COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0), \
            COALESCE(SUM(CASE WHEN status = ? THEN amount ELSE 0 END), 0) \
         FROM incomes \
         WHERE received_on >= ? AND received_on <= ?",
    )
    .bind(IncomeStatus::Confirmed.as_str())
    .bind(IncomeStatus::Planned.as_str())
    .bind(&start_str)
    .bind(&end_str)
    .fetch_one(pool)
    .await?;

    Ok(MonthlyIncomeSummary {
        year,
        month,
        confirmed_total,
        planned_total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::{list_categories, set_category_active};
    use crate::db::open_in_memory;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn first_category_id(pool: &SqlitePool, kind: CategoryKind) -> i64 {
        list_categories(pool, Some(kind), false)
            .await
            .expect("カテゴリ一覧取得")
            .first()
            .expect("初期カテゴリが存在すること")
            .id
    }

    #[tokio::test]
    async fn creates_updates_and_discards_manual_income() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let income_cats = list_categories(&pool, Some(CategoryKind::Income), false)
            .await
            .expect("収入カテゴリ一覧");
        let salary_id = income_cats[0].id;
        let side_id = income_cats[2].id;

        let created = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 12, 25),
                amount: 250_000,
                source_name: " テスト株式会社 ".to_string(),
                category_id: salary_id,
                memo: Some(" 12月分給与 ".to_string()),
            },
        )
        .await
        .expect("手入力の収入を追加できること");

        assert_eq!(created.received_on, ymd(2026, 12, 25));
        assert_eq!(created.amount, 250_000);
        assert_eq!(created.source_name, "テスト株式会社");
        assert_eq!(created.category_id, salary_id);
        assert_eq!(created.status, IncomeStatus::Confirmed);
        assert_eq!(created.source, IncomeSource::Manual);
        assert_eq!(created.memo.as_deref(), Some("12月分給与"));

        let updated = update_income(
            &pool,
            UpdateIncomeInput {
                id: created.id,
                received_on: ymd(2026, 12, 26),
                amount: 30_000,
                source_name: "副業案件".to_string(),
                category_id: side_id,
                memo: Some("  ".to_string()),
            },
        )
        .await
        .expect("収入を更新できること");

        assert_eq!(updated.received_on, ymd(2026, 12, 26));
        assert_eq!(updated.amount, 30_000);
        assert_eq!(updated.source_name, "副業案件");
        assert_eq!(updated.category_id, side_id);
        assert_eq!(updated.memo, None);

        let discarded = discard_income(&pool, created.id)
            .await
            .expect("取り消しできること");
        assert_eq!(discarded.status, IncomeStatus::Discarded);
        assert!(discarded.discarded_at.is_some());

        // 取り消し後は一覧に含まれず、編集・再取り消しも不可
        let monthly = list_monthly_incomes(&pool, 2026, 12)
            .await
            .expect("月次一覧");
        assert!(monthly.items.is_empty());
        assert_eq!(monthly.confirmed_total, 0);

        let edit_err = update_income(
            &pool,
            UpdateIncomeInput {
                id: created.id,
                received_on: ymd(2026, 12, 26),
                amount: 1000,
                source_name: "再編集".to_string(),
                category_id: side_id,
                memo: None,
            },
        )
        .await
        .expect_err("取り消し済みは編集不可");
        assert!(matches!(edit_err, KakeiboError::Conflict(_)));

        let second_discard = discard_income(&pool, created.id)
            .await
            .expect_err("二重取り消しは不可");
        assert!(matches!(second_discard, KakeiboError::Conflict(_)));
    }

    #[tokio::test]
    async fn validates_income_inputs_and_category_kind() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let income_id = first_category_id(&pool, CategoryKind::Income).await;
        let expense_id = first_category_id(&pool, CategoryKind::Expense).await;

        // 金額 0 / 負数 / 上限超
        for bad_amount in [0, -100, MAX_INCOME_AMOUNT + 1] {
            let err = create_manual_income(
                &pool,
                CreateManualIncomeInput {
                    received_on: ymd(2026, 12, 1),
                    amount: bad_amount,
                    source_name: "テスト".to_string(),
                    category_id: income_id,
                    memo: None,
                },
            )
            .await
            .expect_err("不正な金額はエラー");
            assert!(matches!(err, KakeiboError::Validation(_)));
        }

        // 名前が空
        let err = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 12, 1),
                amount: 1000,
                source_name: "   ".to_string(),
                category_id: income_id,
                memo: None,
            },
        )
        .await
        .expect_err("空の名前はエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        // 支出カテゴリは拒否
        let err = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 12, 1),
                amount: 1000,
                source_name: "テスト".to_string(),
                category_id: expense_id,
                memo: None,
            },
        )
        .await
        .expect_err("支出カテゴリはエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        // 無効化した収入カテゴリも拒否
        set_category_active(&pool, income_id, false)
            .await
            .expect("無効化");
        let err = create_manual_income(
            &pool,
            CreateManualIncomeInput {
                received_on: ymd(2026, 12, 1),
                amount: 1000,
                source_name: "テスト".to_string(),
                category_id: income_id,
                memo: None,
            },
        )
        .await
        .expect_err("無効カテゴリはエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));
    }

    #[tokio::test]
    async fn generates_planned_incomes_with_holiday_shift_and_does_not_recreate_discarded() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let salary_id = first_category_id(&pool, CategoryKind::Income).await;

        // 毎月25日、休業日は前倒し(BEFORE)
        let salary = create_recurring_income(
            &pool,
            CreateRecurringIncomeInput {
                name: "基本給".to_string(),
                amount: 240_000,
                day_of_month: 25,
                category_id: salary_id,
                match_keyword: Some("ｷﾕｳﾖ".to_string()),
                shift_rule: BusinessDayShiftRule::Before,
            },
        )
        .await
        .expect("定期収入作成");

        // 毎月月末(31)、休業日は後倒し(AFTER)
        let allowance = create_recurring_income(
            &pool,
            CreateRecurringIncomeInput {
                name: "月末手当".to_string(),
                amount: 20_000,
                day_of_month: 31,
                category_id: salary_id,
                match_keyword: None,
                shift_rule: BusinessDayShiftRule::After,
            },
        )
        .await
        .expect("定期収入作成");

        // 2026年10月: 25日(日) -> BEFOREで 10/23(金)、31日(土) -> AFTERで 11/2(月)
        let created_oct = generate_planned_incomes_for_month(&pool, 2026, 10)
            .await
            .expect("10月予定生成");
        assert_eq!(created_oct.len(), 2);

        let oct_salary = created_oct
            .iter()
            .find(|i| i.recurring_income_id == Some(salary.id))
            .expect("基本給の予定");
        assert_eq!(oct_salary.received_on, ymd(2026, 10, 23));
        assert_eq!(oct_salary.status, IncomeStatus::Planned);
        assert_eq!(oct_salary.source, IncomeSource::Recurring);

        let oct_allowance = created_oct
            .iter()
            .find(|i| i.recurring_income_id == Some(allowance.id))
            .expect("月末手当の予定");
        assert_eq!(oct_allowance.received_on, ymd(2026, 11, 2));

        // 再度同じ月を呼んでも二重作成されない
        let second_oct = generate_planned_incomes_for_month(&pool, 2026, 10)
            .await
            .expect("再生成");
        assert!(second_oct.is_empty());

        // 予定を取り消しても作り直されない
        discard_income(&pool, oct_salary.id)
            .await
            .expect("予定取り消し");
        let after_discard = generate_planned_incomes_for_month(&pool, 2026, 10)
            .await
            .expect("取り消し後の再生成");
        assert!(after_discard.is_empty());

        // 無効化した定期収入は新しい月の予定を作らない
        set_recurring_income_active(&pool, allowance.id, false)
            .await
            .expect("無効化");
        let created_dec =
            ensure_planned_incomes_for_current_and_next_month(&pool, ymd(2026, 12, 5))
                .await
                .expect("今月と来月の予定生成");
        // 有効な基本給のみ 12月(12/25金) と 1月(2027/1/25月) の 2 件が作られる
        assert_eq!(created_dec, 2);

        let dec_list = list_monthly_incomes(&pool, 2026, 12)
            .await
            .expect("12月一覧");
        assert_eq!(dec_list.items.len(), 1);
        assert_eq!(dec_list.planned_total, 240_000);
        assert_eq!(dec_list.confirmed_total, 0);
        assert_eq!(dec_list.items[0].received_on, ymd(2026, 12, 25));

        let jan_summary = monthly_income_summary(&pool, 2027, 1)
            .await
            .expect("1月サマリー");
        assert_eq!(jan_summary.planned_total, 240_000);
        assert_eq!(jan_summary.confirmed_total, 0);
    }
}
