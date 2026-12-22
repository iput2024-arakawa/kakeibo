//! 店名→カテゴリの自動分類ルールと学習・一括適用。
//!
//! 優先順:
//! 1. `EXACT` の一致
//! 2. `CONTAINS` のうちパターン文字数が一番長いもの
//! 3. 同じ長さなら `LEARNED` > `MANUAL` > `PRESET`
//! 4. 同点時は ID の小さい順
//!
//! 短すぎて部分一致だと誤一致しやすい語(`au` / `uq` / `jr` など英数字 3 文字以下、または 1 文字)は、
//! 正規化済み店名を空白・記号および英数字/日本語の境界で区切った語と一致したときだけ当てはめる。

use std::cmp::Reverse;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::category::{get_category, CategoryKind};
use crate::error::{KakeiboError, Result};
use crate::expense::{get_expense, Expense, TransactionStatus};
use crate::shop_name::normalize_shop_name;
use crate::time::{format_datetime, now_jst, parse_datetime_db};

/// ルールの店名パターンの最大文字数。
pub const MAX_RULE_PATTERN_LEN: usize = 100;

/// ルールの一致方法(`EXACT` / `CONTAINS`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleMatchType {
    Exact,
    Contains,
}

impl RuleMatchType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Exact => "EXACT",
            Self::Contains => "CONTAINS",
        }
    }

    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "EXACT" => Ok(Self::Exact),
            "CONTAINS" => Ok(Self::Contains),
            _ => Err(KakeiboError::Validation(
                "一致方法は完全一致(EXACT)または部分一致(CONTAINS)を指定してください。".to_string(),
            )),
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "EXACT" => Ok(Self::Exact),
            "CONTAINS" => Ok(Self::Contains),
            _ => Err(KakeiboError::DataIntegrity(
                "ルールの一致方法の値が不正です。".to_string(),
            )),
        }
    }

    const fn priority_rank(self) -> u8 {
        match self {
            Self::Exact => 0,
            Self::Contains => 1,
        }
    }
}

/// ルールの作成元(`PRESET` / `LEARNED` / `MANUAL`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleSource {
    Preset,
    Learned,
    Manual,
}

impl RuleSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preset => "PRESET",
            Self::Learned => "LEARNED",
            Self::Manual => "MANUAL",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "PRESET" => Ok(Self::Preset),
            "LEARNED" => Ok(Self::Learned),
            "MANUAL" => Ok(Self::Manual),
            _ => Err(KakeiboError::DataIntegrity(
                "ルールの種類の値が不正です。".to_string(),
            )),
        }
    }

    const fn priority_rank(self) -> u8 {
        match self {
            Self::Learned => 0,
            Self::Manual => 1,
            Self::Preset => 2,
        }
    }
}

/// 店名→カテゴリ分類ルール(カテゴリ名・色を含む)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopCategoryRule {
    pub id: i64,
    pub pattern_normalized: String,
    pub match_type: RuleMatchType,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub source: RuleSource,
    pub hit_count: i64,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

/// ルール追加時の入力。
#[derive(Debug, Clone)]
pub struct CreateCategoryRuleInput {
    pub pattern: String,
    pub match_type: RuleMatchType,
    pub category_id: i64,
}

/// ルール更新時の入力。
#[derive(Debug, Clone)]
pub struct UpdateCategoryRuleInput {
    pub id: i64,
    pub pattern: String,
    pub match_type: RuleMatchType,
    pub category_id: i64,
}

/// 明細のカテゴリ変更(学習・過去明細の一括更新つき)の入力。
#[derive(Debug, Clone)]
pub struct ChangeExpenseCategoryInput {
    pub id: i64,
    pub category_id: i64,
    /// 次から同じ店をこのカテゴリにする(EXACT・LEARNED ルールを作成/更新)。
    pub learn_rule: bool,
    /// 過去の同じ店の「その他」明細(DISCARDED を除く)もまとめて変える。
    pub apply_to_past_other: bool,
}

/// 明細のカテゴリ変更結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeExpenseCategoryResult {
    pub expense: Expense,
    pub learned_rule: Option<ShopCategoryRule>,
    /// 過去の同じ店の「その他」明細をまとめて更新した件数(対象明細そのものは含まない)。
    pub bulk_updated_count: usize,
}

#[derive(Debug, FromRow)]
struct ShopCategoryRuleRow {
    id: i64,
    pattern_normalized: String,
    match_type: String,
    category_id: i64,
    category_name: String,
    category_color: String,
    source: String,
    hit_count: i64,
    created_at: String,
    updated_at: String,
}

impl TryFrom<ShopCategoryRuleRow> for ShopCategoryRule {
    type Error = KakeiboError;

    fn try_from(row: ShopCategoryRuleRow) -> Result<Self> {
        Ok(Self {
            id: row.id,
            pattern_normalized: row.pattern_normalized,
            match_type: RuleMatchType::parse_db(&row.match_type)?,
            category_id: row.category_id,
            category_name: row.category_name,
            category_color: row.category_color,
            source: RuleSource::parse_db(&row.source)?,
            hit_count: row.hit_count,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

const SELECT_RULE_COLUMNS: &str = "SELECT \
    r.id, r.pattern_normalized, r.match_type, r.category_id, \
    c.name AS category_name, c.color AS category_color, \
    r.source, r.hit_count, r.created_at, r.updated_at \
FROM shop_category_rules r \
INNER JOIN categories c ON c.id = r.category_id";

/// 短すぎて部分一致だと誤一致しやすいパターンかを判定する。
///
/// - 1 文字のパターン
/// - ASCII 英数字のみで 3 文字以下のパターン(`au` / `uq` / `jr` など)
pub fn is_short_word_pattern(pattern_normalized: &str) -> bool {
    let char_count = pattern_normalized.chars().count();
    if char_count <= 1 {
        return true;
    }
    char_count <= 3
        && pattern_normalized
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TokenCharClass {
    Separator,
    AsciiAlnum,
    NonAsciiAlnum,
}

fn classify_token_char(ch: char) -> TokenCharClass {
    if !ch.is_alphanumeric() {
        TokenCharClass::Separator
    } else if ch.is_ascii_alphanumeric() {
        TokenCharClass::AsciiAlnum
    } else {
        TokenCharClass::NonAsciiAlnum
    }
}

/// 短語一致のために、正規化済み店名を空白・記号および英数字/非英数字の境界で語に分割する。
pub fn tokenize_shop_name(shop_normalized: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut current_start: Option<usize> = None;
    let mut current_class = TokenCharClass::Separator;

    for (idx, ch) in shop_normalized.char_indices() {
        let cls = classify_token_char(ch);
        match cls {
            TokenCharClass::Separator => {
                if let Some(start) = current_start.take() {
                    tokens.push(&shop_normalized[start..idx]);
                }
                current_class = TokenCharClass::Separator;
            }
            TokenCharClass::AsciiAlnum | TokenCharClass::NonAsciiAlnum => {
                if let Some(start) = current_start {
                    if current_class != cls {
                        tokens.push(&shop_normalized[start..idx]);
                        current_start = Some(idx);
                        current_class = cls;
                    }
                } else {
                    current_start = Some(idx);
                    current_class = cls;
                }
            }
        }
    }

    if let Some(start) = current_start {
        tokens.push(&shop_normalized[start..]);
    }
    tokens
}

/// 1 つのルールが正規化済み店名に一致するかを判定する(純粋関数)。
fn rule_matches(rule: &ShopCategoryRule, shop_normalized: &str, tokens: &[&str]) -> bool {
    if rule.pattern_normalized.is_empty() || shop_normalized.is_empty() {
        return false;
    }
    match rule.match_type {
        RuleMatchType::Exact => shop_normalized == rule.pattern_normalized,
        RuleMatchType::Contains => {
            if is_short_word_pattern(&rule.pattern_normalized) {
                tokens.iter().any(|&tok| tok == rule.pattern_normalized)
            } else {
                shop_normalized.contains(&rule.pattern_normalized)
            }
        }
    }
}

/// 正規化済み店名に対して優先順で最も強く一致するルールを選ぶ(純粋関数)。
///
/// 優先順:
/// 1. `EXACT` の一致
/// 2. `CONTAINS` のうち一番長いパターン(文字数)
/// 3. 同じ長さなら `LEARNED` > `MANUAL` > `PRESET`
/// 4. それでも同じなら ID の小さい順
pub fn find_matching_rule<'a>(
    shop_name_normalized: &str,
    rules: &'a [ShopCategoryRule],
) -> Option<&'a ShopCategoryRule> {
    if shop_name_normalized.is_empty() {
        return None;
    }

    let tokens = tokenize_shop_name(shop_name_normalized);
    rules
        .iter()
        .filter(|rule| rule_matches(rule, shop_name_normalized, &tokens))
        .min_by_key(|rule| {
            (
                rule.match_type.priority_rank(),
                Reverse(rule.pattern_normalized.chars().count()),
                rule.source.priority_rank(),
                rule.id,
            )
        })
}

fn validate_pattern(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(KakeiboError::Validation(
            "店名のパターンを入力してください。".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_RULE_PATTERN_LEN {
        return Err(KakeiboError::Validation(format!(
            "店名のパターンは {MAX_RULE_PATTERN_LEN} 文字以内で入力してください。"
        )));
    }
    let normalized = normalize_shop_name(trimmed);
    if normalized.is_empty() {
        return Err(KakeiboError::Validation(
            "店名のパターンを入力してください。".to_string(),
        ));
    }
    Ok(normalized)
}

async fn validate_expense_category(pool: &SqlitePool, category_id: i64) -> Result<i64> {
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
    Ok(category.id)
}

async fn validate_expense_category_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    category_id: i64,
) -> Result<i64> {
    let row: Option<(String, i64)> =
        sqlx::query_as("SELECT kind, is_active FROM categories WHERE id = ?")
            .bind(category_id)
            .fetch_optional(&mut **tx)
            .await?;

    let (kind, is_active) = row.ok_or_else(|| {
        KakeiboError::Validation("指定されたカテゴリが見つかりません。".to_string())
    })?;
    if kind != CategoryKind::Expense.as_str() {
        return Err(KakeiboError::Validation(
            "支出のカテゴリを選んでください。".to_string(),
        ));
    }
    if is_active == 0 {
        return Err(KakeiboError::Validation(
            "無効なカテゴリは選択できません。".to_string(),
        ));
    }
    Ok(category_id)
}

fn map_unique_rule_error(err: sqlx::Error) -> KakeiboError {
    if let sqlx::Error::Database(db_err) = &err {
        if db_err.is_unique_violation() {
            return KakeiboError::Conflict(
                "同じ店名パターンと一致方法のルールがすでに存在します。".to_string(),
            );
        }
    }
    KakeiboError::Database(err)
}

/// ID でルールを 1 件取得する。
pub async fn get_category_rule(pool: &SqlitePool, id: i64) -> Result<ShopCategoryRule> {
    let query = format!("{SELECT_RULE_COLUMNS} WHERE r.id = ?");
    let row: Option<ShopCategoryRuleRow> =
        sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row = row
        .ok_or_else(|| KakeiboError::NotFound("指定されたルールが見つかりません。".to_string()))?;
    ShopCategoryRule::try_from(row)
}

async fn get_category_rule_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: i64,
) -> Result<ShopCategoryRule> {
    let query = format!("{SELECT_RULE_COLUMNS} WHERE r.id = ?");
    let row: Option<ShopCategoryRuleRow> = sqlx::query_as(&query)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    let row = row
        .ok_or_else(|| KakeiboError::NotFound("指定されたルールが見つかりません。".to_string()))?;
    ShopCategoryRule::try_from(row)
}

/// ルール一覧を返す(学習 → 手動 → 初期、当てはまった回数降順、パターン昇順)。
pub async fn list_category_rules(pool: &SqlitePool) -> Result<Vec<ShopCategoryRule>> {
    let query = format!(
        "{SELECT_RULE_COLUMNS} \
         ORDER BY CASE r.source WHEN 'LEARNED' THEN 0 WHEN 'MANUAL' THEN 1 ELSE 2 END ASC, \
                  r.hit_count DESC, r.pattern_normalized ASC, r.id ASC"
    );
    let rows: Vec<ShopCategoryRuleRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(ShopCategoryRule::try_from).collect()
}

/// 有効な支出カテゴリに紐づくルール一覧をトランザクション内で取得する。
async fn list_active_rules_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<ShopCategoryRule>> {
    let query = format!(
        "{SELECT_RULE_COLUMNS} \
         WHERE c.kind = 'EXPENSE' AND c.is_active = 1 \
         ORDER BY r.id ASC"
    );
    let rows: Vec<ShopCategoryRuleRow> = sqlx::query_as(&query).fetch_all(&mut **tx).await?;
    rows.into_iter().map(ShopCategoryRule::try_from).collect()
}

/// 有効な支出カテゴリに紐づくルール一覧を取得する。
async fn list_active_rules(pool: &SqlitePool) -> Result<Vec<ShopCategoryRule>> {
    let query = format!(
        "{SELECT_RULE_COLUMNS} \
         WHERE c.kind = 'EXPENSE' AND c.is_active = 1 \
         ORDER BY r.id ASC"
    );
    let rows: Vec<ShopCategoryRuleRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(ShopCategoryRule::try_from).collect()
}

/// 正規化済み店名からカテゴリを決め、一致したルールの `hit_count` を 1 増やす。
///
/// 当てはまるルールがなければ `None` を返す(呼び出し側で「その他」を使う)。
pub async fn match_category_for_shop(
    pool: &SqlitePool,
    shop_name_normalized: &str,
) -> Result<Option<ShopCategoryRule>> {
    let mut tx = pool.begin().await?;
    let matched = match_category_for_shop_in_tx(&mut tx, shop_name_normalized).await?;
    tx.commit().await?;
    Ok(matched)
}

/// トランザクション内で正規化済み店名からカテゴリを決め、一致したルールの `hit_count` を 1 増やす。
pub async fn match_category_for_shop_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    shop_name_normalized: &str,
) -> Result<Option<ShopCategoryRule>> {
    let rules = list_active_rules_in_tx(tx).await?;
    let Some(mut matched) = find_matching_rule(shop_name_normalized, &rules).cloned() else {
        return Ok(None);
    };

    let now = format_datetime(now_jst());
    sqlx::query(
        "UPDATE shop_category_rules \
         SET hit_count = hit_count + 1, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&now)
    .bind(matched.id)
    .execute(&mut **tx)
    .await?;

    matched.hit_count += 1;
    Ok(Some(matched))
}

/// 手入力フォーム向けに、入力中の店名から一致するカテゴリの候補を返す(`hit_count` は増やさない)。
pub async fn suggest_category_for_shop(
    pool: &SqlitePool,
    raw_shop_name: &str,
) -> Result<Option<ShopCategoryRule>> {
    let normalized = normalize_shop_name(raw_shop_name);
    if normalized.is_empty() {
        return Ok(None);
    }
    let rules = list_active_rules(pool).await?;
    Ok(find_matching_rule(&normalized, &rules).cloned())
}

/// ルールを手動で追加する(`source = MANUAL`)。
pub async fn create_category_rule(
    pool: &SqlitePool,
    input: CreateCategoryRuleInput,
) -> Result<ShopCategoryRule> {
    let pattern_normalized = validate_pattern(&input.pattern)?;
    let category_id = validate_expense_category(pool, input.category_id).await?;

    let duplicate: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM shop_category_rules WHERE pattern_normalized = ? AND match_type = ?)",
    )
    .bind(&pattern_normalized)
    .bind(input.match_type.as_str())
    .fetch_one(pool)
    .await?;
    if duplicate != 0 {
        return Err(KakeiboError::Conflict(
            "同じ店名パターンと一致方法のルールがすでに存在します。".to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    let res = sqlx::query(
        "INSERT INTO shop_category_rules (\
            pattern_normalized, match_type, category_id, source, hit_count, created_at, updated_at\
         ) VALUES (?, ?, ?, ?, 0, ?, ?)",
    )
    .bind(&pattern_normalized)
    .bind(input.match_type.as_str())
    .bind(category_id)
    .bind(RuleSource::Manual.as_str())
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(map_unique_rule_error)?;

    get_category_rule(pool, res.last_insert_rowid()).await
}

/// 既存ルールを更新する(パターン・一致方法・カテゴリを変更する)。
pub async fn update_category_rule(
    pool: &SqlitePool,
    input: UpdateCategoryRuleInput,
) -> Result<ShopCategoryRule> {
    let _existing = get_category_rule(pool, input.id).await?;
    let pattern_normalized = validate_pattern(&input.pattern)?;
    let category_id = validate_expense_category(pool, input.category_id).await?;

    let duplicate: i64 = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM shop_category_rules WHERE pattern_normalized = ? AND match_type = ? AND id != ?)",
    )
    .bind(&pattern_normalized)
    .bind(input.match_type.as_str())
    .bind(input.id)
    .fetch_one(pool)
    .await?;
    if duplicate != 0 {
        return Err(KakeiboError::Conflict(
            "同じ店名パターンと一致方法のルールがすでに存在します。".to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    sqlx::query(
        "UPDATE shop_category_rules \
         SET pattern_normalized = ?, match_type = ?, category_id = ?, updated_at = ? \
         WHERE id = ?",
    )
    .bind(&pattern_normalized)
    .bind(input.match_type.as_str())
    .bind(category_id)
    .bind(&now)
    .bind(input.id)
    .execute(pool)
    .await
    .map_err(map_unique_rule_error)?;

    get_category_rule(pool, input.id).await
}

/// ルールを削除する(初期データ PRESET も含め削除できる)。
pub async fn delete_category_rule(pool: &SqlitePool, id: i64) -> Result<()> {
    let _existing = get_category_rule(pool, id).await?;
    sqlx::query("DELETE FROM shop_category_rules WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// 店名(正規化済み)に対する `EXACT` + `LEARNED` ルールを作成または更新する。
pub async fn upsert_learned_rule(
    pool: &SqlitePool,
    shop_name_normalized: &str,
    category_id: i64,
) -> Result<ShopCategoryRule> {
    let mut tx = pool.begin().await?;
    let rule = upsert_learned_rule_in_tx(&mut tx, shop_name_normalized, category_id).await?;
    tx.commit().await?;
    Ok(rule)
}

async fn upsert_learned_rule_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    shop_name_normalized: &str,
    category_id: i64,
) -> Result<ShopCategoryRule> {
    let pattern_normalized = validate_pattern(shop_name_normalized)?;
    let category_id = validate_expense_category_in_tx(tx, category_id).await?;
    let now = format_datetime(now_jst());

    sqlx::query(
        "INSERT INTO shop_category_rules (\
            pattern_normalized, match_type, category_id, source, hit_count, created_at, updated_at\
         ) VALUES (?, ?, ?, ?, 0, ?, ?) \
         ON CONFLICT(pattern_normalized, match_type) DO UPDATE SET \
            category_id = excluded.category_id, \
            source = excluded.source, \
            updated_at = excluded.updated_at",
    )
    .bind(&pattern_normalized)
    .bind(RuleMatchType::Exact.as_str())
    .bind(category_id)
    .bind(RuleSource::Learned.as_str())
    .bind(&now)
    .bind(&now)
    .execute(&mut **tx)
    .await?;

    let rule_id: i64 = sqlx::query_scalar(
        "SELECT id FROM shop_category_rules WHERE pattern_normalized = ? AND match_type = ?",
    )
    .bind(&pattern_normalized)
    .bind(RuleMatchType::Exact.as_str())
    .fetch_one(&mut **tx)
    .await?;

    get_category_rule_in_tx(tx, rule_id).await
}

/// 同じ正規化店名でカテゴリが「その他」の明細(DISCARDED を除く)をまとめて指定カテゴリへ変更し、更新件数を返す。
pub async fn bulk_update_other_category_for_shop(
    pool: &SqlitePool,
    shop_name_normalized: &str,
    category_id: i64,
) -> Result<usize> {
    let mut tx = pool.begin().await?;
    let count =
        bulk_update_other_category_for_shop_in_tx(&mut tx, shop_name_normalized, category_id)
            .await?;
    tx.commit().await?;
    Ok(count)
}

async fn bulk_update_other_category_for_shop_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    shop_name_normalized: &str,
    category_id: i64,
) -> Result<usize> {
    let pattern_normalized = validate_pattern(shop_name_normalized)?;
    let category_id = validate_expense_category_in_tx(tx, category_id).await?;

    let other_id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM categories WHERE kind = 'EXPENSE' AND name = 'その他' ORDER BY id ASC LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await?;

    let Some(other_category_id) = other_id else {
        return Ok(0);
    };
    if category_id == other_category_id {
        return Ok(0);
    }

    let now = format_datetime(now_jst());
    let res = sqlx::query(
        "UPDATE transactions \
         SET category_id = ?, updated_at = ? \
         WHERE shop_name_normalized = ? \
           AND category_id = ? \
           AND status != ?",
    )
    .bind(category_id)
    .bind(&now)
    .bind(&pattern_normalized)
    .bind(other_category_id)
    .bind(TransactionStatus::Discarded.as_str())
    .execute(&mut **tx)
    .await?;

    Ok(usize::try_from(res.rows_affected()).unwrap_or(0))
}

/// 明細のカテゴリを変更し、必要に応じて店名ルールを学習・過去の同じ店の「その他」明細もまとめて変更する。
///
/// 手入力だけでなくメール・CSV 由来の明細もカテゴリだけは変更できる(取り消し済みは不可)。
pub async fn change_expense_category(
    pool: &SqlitePool,
    input: ChangeExpenseCategoryInput,
) -> Result<ChangeExpenseCategoryResult> {
    let existing = get_expense(pool, input.id).await?;
    if existing.status == TransactionStatus::Discarded {
        return Err(KakeiboError::Conflict(
            "取り消し済みの明細はカテゴリを変更できません。".to_string(),
        ));
    }

    let mut tx = pool.begin().await?;
    let category_id = validate_expense_category_in_tx(&mut tx, input.category_id).await?;
    let now = format_datetime(now_jst());

    sqlx::query("UPDATE transactions SET category_id = ?, updated_at = ? WHERE id = ?")
        .bind(category_id)
        .bind(&now)
        .bind(existing.id)
        .execute(&mut *tx)
        .await?;

    let learned_rule = if input.learn_rule {
        Some(upsert_learned_rule_in_tx(&mut tx, &existing.shop_name_normalized, category_id).await?)
    } else {
        None
    };

    let bulk_updated_count = if input.apply_to_past_other {
        bulk_update_other_category_for_shop_in_tx(
            &mut tx,
            &existing.shop_name_normalized,
            category_id,
        )
        .await?
    } else {
        0
    };

    tx.commit().await?;

    let expense = get_expense(pool, existing.id).await?;
    Ok(ChangeExpenseCategoryResult {
        expense,
        learned_rule,
        bulk_updated_count,
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::category::list_categories;
    use crate::db::open_in_memory;
    use crate::expense::{
        create_manual_expense, discard_expense, CreateManualExpenseInput, PaymentMethod,
    };

    async fn category_id_by_name(pool: &SqlitePool, name: &str) -> i64 {
        list_categories(pool, Some(CategoryKind::Expense), true)
            .await
            .expect("カテゴリ一覧")
            .into_iter()
            .find(|c| c.name == name)
            .expect("指定カテゴリが存在すること")
            .id
    }

    #[tokio::test]
    async fn seeds_preset_rules_and_supports_crud() {
        let pool = open_in_memory().await.expect("メモリDB");
        let rules = list_category_rules(&pool).await.expect("ルール一覧");
        // 10 + 3 + 9 + 7 + 7 + 4 + 3 + 4 = 47 件
        assert_eq!(rules.len(), 47);
        assert!(rules.iter().all(|r| r.source == RuleSource::Preset));
        assert!(rules
            .iter()
            .all(|r| r.match_type == RuleMatchType::Contains));

        let food_id = category_id_by_name(&pool, "食費").await;
        let dining_id = category_id_by_name(&pool, "外食").await;

        // 追加(全角・大文字は正規化される)
        let created = create_category_rule(
            &pool,
            CreateCategoryRuleInput {
                pattern: "　ＣＡＦＥ　ＢＥＡＮＳ　".to_string(),
                match_type: RuleMatchType::Exact,
                category_id: dining_id,
            },
        )
        .await
        .expect("ルール追加");
        assert_eq!(created.pattern_normalized, "cafe beans");
        assert_eq!(created.match_type, RuleMatchType::Exact);
        assert_eq!(created.source, RuleSource::Manual);
        assert_eq!(created.category_id, dining_id);
        assert_eq!(created.hit_count, 0);

        // 重複追加は Conflict
        let dup = create_category_rule(
            &pool,
            CreateCategoryRuleInput {
                pattern: "cafe beans".to_string(),
                match_type: RuleMatchType::Exact,
                category_id: food_id,
            },
        )
        .await
        .expect_err("重複エラー");
        assert!(matches!(dup, KakeiboError::Conflict(_)));

        // 更新
        let updated = update_category_rule(
            &pool,
            UpdateCategoryRuleInput {
                id: created.id,
                pattern: "CAFE BEANS".to_string(),
                match_type: RuleMatchType::Contains,
                category_id: food_id,
            },
        )
        .await
        .expect("ルール更新");
        assert_eq!(updated.match_type, RuleMatchType::Contains);
        assert_eq!(updated.category_id, food_id);

        // 初期データ(PRESET)も編集・削除できる
        let preset_rule = rules
            .iter()
            .find(|r| r.pattern_normalized == "スーパー")
            .expect("スーパーの初期ルール");
        delete_category_rule(&pool, preset_rule.id)
            .await
            .expect("PRESET ルールを削除できること");
        assert!(matches!(
            get_category_rule(&pool, preset_rule.id).await,
            Err(KakeiboError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn prevents_short_word_false_positives_and_matches_bounded_words() {
        let pool = open_in_memory().await.expect("メモリDB");

        // 誤一致してはいけない例(部分文字列に au / uq / jr が含まれる別語)
        for false_positive in [
            "restaurant tokyo",
            "beauty salon",
            "auto parts shop",
            "laundry service",
            "boutique aoyama",
            "unique store",
            "jra horse",
            "sausage house",
        ] {
            let suggested = suggest_category_for_shop(&pool, false_positive)
                .await
                .expect("候補検索");
            assert!(
                suggested.is_none(),
                "{false_positive} に誤一致した: {suggested:?}"
            );
        }

        // 正しく一致すべき例(空白・記号区切り、英数字/日本語境界)
        for (shop, expected_category) in [
            ("au PAY", "通信費"),
            ("au-kantan", "通信費"),
            ("au/kddi", "通信費"),
            ("auかんたん決済", "通信費"),
            ("UQ mobile", "通信費"),
            ("UQモバイル", "通信費"),
            ("JR East", "交通費"),
            ("JR-WEST", "交通費"),
            ("JR東日本", "交通費"),
            ("東京電力エナジー", "ガス・光熱水費"),
            ("Netflix.com", "サブスク"),
            ("AMAZON PRIME VIDEO", "サブスク"),
            ("APPLE.COM/BILL", "サブスク"),
            ("スターバックス 渋谷店", "外食"),
        ] {
            let suggested = suggest_category_for_shop(&pool, shop)
                .await
                .expect("候補検索")
                .unwrap_or_else(|| panic!("{shop} にルールが一致するはず"));
            assert_eq!(
                suggested.category_name, expected_category,
                "{shop} の一致カテゴリが期待と異なる"
            );
        }

        // suggest は hit_count を増やさない
        let rules = list_category_rules(&pool).await.expect("ルール一覧");
        assert!(rules.iter().all(|r| r.hit_count == 0));
    }

    #[tokio::test]
    async fn respects_priority_order_and_increments_hit_count() {
        let pool = open_in_memory().await.expect("メモリDB");
        let food_id = category_id_by_name(&pool, "食費").await;
        let dining_id = category_id_by_name(&pool, "外食").await;
        let hobby_id = category_id_by_name(&pool, "趣味・娯楽").await;
        let daily_id = category_id_by_name(&pool, "日用品").await;

        // 1) CONTAINS 長いパターン優先: 「イオン」(3文字・PRESET・食費) vs 「イオンシネマ」(6文字・MANUAL・趣味)
        let cinema_rule = create_category_rule(
            &pool,
            CreateCategoryRuleInput {
                pattern: "イオンシネマ".to_string(),
                match_type: RuleMatchType::Contains,
                category_id: hobby_id,
            },
        )
        .await
        .expect("長い CONTAINS 追加");

        let matched = match_category_for_shop(&pool, &normalize_shop_name("イオンシネマ板橋"))
            .await
            .expect("マッチ")
            .expect("ルール一致");
        assert_eq!(matched.id, cinema_rule.id);
        assert_eq!(matched.category_id, hobby_id);
        assert_eq!(matched.hit_count, 1);

        // 2) 同じ長さの CONTAINS: LEARNED > MANUAL > PRESET
        // 「スーパー」(4文字・PRESET・食費) と同じ長さの MANUAL ルール「フード店」(4文字・外食)
        let manual_4 = create_category_rule(
            &pool,
            CreateCategoryRuleInput {
                pattern: "フード店".to_string(),
                match_type: RuleMatchType::Contains,
                category_id: dining_id,
            },
        )
        .await
        .expect("4文字 MANUAL");
        let matched_manual =
            match_category_for_shop(&pool, &normalize_shop_name("スーパーフード店"))
                .await
                .expect("マッチ")
                .expect("MANUAL 優先");
        assert_eq!(matched_manual.id, manual_4.id);
        assert_eq!(matched_manual.category_id, dining_id);

        // 同じ長さ 4 文字の LEARNED ルールを直接挿入して確認(LEARNED > MANUAL)
        let now = format_datetime(now_jst());
        sqlx::query(
            "INSERT INTO shop_category_rules (\
                pattern_normalized, match_type, category_id, source, hit_count, created_at, updated_at\
             ) VALUES ('テスト屋', 'CONTAINS', ?, 'LEARNED', 0, ?, ?)",
        )
        .bind(daily_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("4文字 LEARNED 挿入");

        let matched_learned =
            match_category_for_shop(&pool, &normalize_shop_name("フード店テスト屋"))
                .await
                .expect("マッチ")
                .expect("LEARNED 優先");
        assert_eq!(matched_learned.source, RuleSource::Learned);
        assert_eq!(matched_learned.category_id, daily_id);

        // 3) EXACT はより長い CONTAINS よりも優先される
        let exact_rule = upsert_learned_rule(&pool, "イオンシネマ板橋", food_id)
            .await
            .expect("EXACT 学習");
        let matched_exact =
            match_category_for_shop(&pool, &normalize_shop_name("イオンシネマ板橋"))
                .await
                .expect("マッチ")
                .expect("EXACT 優先");
        assert_eq!(matched_exact.id, exact_rule.id);
        assert_eq!(matched_exact.match_type, RuleMatchType::Exact);
        assert_eq!(matched_exact.category_id, food_id);
        assert_eq!(matched_exact.hit_count, 1);

        // もう 1 回マッチすると hit_count が 2 になる
        let matched_again =
            match_category_for_shop(&pool, &normalize_shop_name("イオンシネマ板橋"))
                .await
                .expect("2回目マッチ")
                .expect("一致");
        assert_eq!(matched_again.hit_count, 2);

        // 当てはまらなければ None
        let none = match_category_for_shop(&pool, &normalize_shop_name("未知の商店xyz"))
            .await
            .expect("未一致");
        assert!(none.is_none());
    }

    #[tokio::test]
    async fn learns_rule_and_bulk_updates_past_other_expenses_excluding_discarded() {
        let pool = open_in_memory().await.expect("メモリDB");
        let other_id = category_id_by_name(&pool, "その他").await;
        let dining_id = category_id_by_name(&pool, "外食").await;
        let food_id = category_id_by_name(&pool, "食費").await;

        let ymd = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付");

        // 同じ店の明細を 4 件用意(表記揺れあり):
        // 1) 変更対象(CSV 由来・その他)
        let now = format_datetime(now_jst());
        let csv_tx_id: i64 = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, memo, created_at, updated_at, discarded_at\
             ) VALUES ('2026-12-10', 980, 'カフェ　ミドリ', ?, ?, 'CASH', NULL, 'CSV', 'CONFIRMED', NULL, ?, ?, NULL)",
        )
        .bind(normalize_shop_name("カフェ　ミドリ"))
        .bind(other_id)
        .bind(&now)
        .bind(&now)
        .execute(&pool)
        .await
        .expect("CSV明細")
        .last_insert_rowid();

        // 2) 過去の「その他」明細(まとめて変わる対象)
        let past_other = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 5),
                amount: 650,
                shop_name: "ｶﾌｪ ミドリ".to_string(),
                category_id: other_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("過去その他明細");

        // 3) 過去のすでに「食費」の明細(「その他」ではないので変わらない)
        let past_food = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 10, 5),
                amount: 1200,
                shop_name: "カフェ ミドリ".to_string(),
                category_id: food_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("過去食費明細");

        // 4) 取り消し済みの「その他」明細(DISCARDED は変わらない)
        let discarded = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 9, 5),
                amount: 500,
                shop_name: "カフェ ミドリ".to_string(),
                category_id: other_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("取消用明細");
        discard_expense(&pool, discarded.id)
            .await
            .expect("取り消し");

        // CSV 由来明細のカテゴリを「外食」へ変更 + 学習オン + 過去まとめ変更オン
        let res = change_expense_category(
            &pool,
            ChangeExpenseCategoryInput {
                id: csv_tx_id,
                category_id: dining_id,
                learn_rule: true,
                apply_to_past_other: true,
            },
        )
        .await
        .expect("カテゴリ変更と学習・一括更新");

        assert_eq!(res.expense.category_id, dining_id);
        assert_eq!(res.expense.shop_name, "カフェ　ミドリ");
        assert_eq!(res.expense.amount, 980);
        assert_eq!(res.bulk_updated_count, 1);

        let learned = res.learned_rule.expect("学習ルールが作成されること");
        assert_eq!(learned.pattern_normalized, "カフェ ミドリ");
        assert_eq!(learned.match_type, RuleMatchType::Exact);
        assert_eq!(learned.source, RuleSource::Learned);
        assert_eq!(learned.category_id, dining_id);

        // 過去その他明細は外食へ、過去食費は食費のまま、DISCARDED はその他のまま
        assert_eq!(
            get_expense(&pool, past_other.id)
                .await
                .expect("再取得")
                .category_id,
            dining_id
        );
        assert_eq!(
            get_expense(&pool, past_food.id)
                .await
                .expect("再取得")
                .category_id,
            food_id
        );
        assert_eq!(
            get_expense(&pool, discarded.id)
                .await
                .expect("再取得")
                .category_id,
            other_id
        );

        // 再度別のカテゴリで学習すると既存の EXACT ルールが更新される
        let res2 = change_expense_category(
            &pool,
            ChangeExpenseCategoryInput {
                id: csv_tx_id,
                category_id: food_id,
                learn_rule: true,
                apply_to_past_other: false,
            },
        )
        .await
        .expect("2回目学習");
        let learned2 = res2.learned_rule.expect("学習ルール更新");
        assert_eq!(learned2.id, learned.id);
        assert_eq!(learned2.category_id, food_id);

        // 取り消し済み明細は変更できない
        let err = change_expense_category(
            &pool,
            ChangeExpenseCategoryInput {
                id: discarded.id,
                category_id: dining_id,
                learn_rule: false,
                apply_to_past_other: false,
            },
        )
        .await
        .expect_err("取り消し済みは変更不可");
        assert!(matches!(err, KakeiboError::Conflict(_)));
    }
}
