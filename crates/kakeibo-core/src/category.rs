//! 支出・収入カテゴリの管理。

use std::collections::HashSet;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::error::{KakeiboError, Result};
use crate::time::{format_datetime, now_jst, parse_datetime_db};

/// カテゴリ名の最大文字数。
pub const MAX_CATEGORY_NAME_LEN: usize = 50;

/// カテゴリの種類(支出 / 収入)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CategoryKind {
    Expense,
    Income,
}

impl CategoryKind {
    /// DB 保存用の文字列表現を返す。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "EXPENSE",
            Self::Income => "INCOME",
        }
    }

    /// 文字列から `CategoryKind` を解釈する(ユーザー入力向け)。
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "EXPENSE" => Ok(Self::Expense),
            "INCOME" => Ok(Self::Income),
            _ => Err(KakeiboError::Validation(
                "カテゴリの種類は支出(EXPENSE)または収入(INCOME)を指定してください。".to_string(),
            )),
        }
    }

    /// DB の値から `CategoryKind` を解釈する。
    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "EXPENSE" => Ok(Self::Expense),
            "INCOME" => Ok(Self::Income),
            _ => Err(KakeiboError::DataIntegrity(
                "カテゴリの種類が不正です。".to_string(),
            )),
        }
    }
}

/// カテゴリ情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub kind: CategoryKind,
    pub color: String,
    pub sort_order: i64,
    pub is_active: bool,
    pub created_at: DateTime<FixedOffset>,
    pub updated_at: DateTime<FixedOffset>,
}

/// カテゴリ追加時の入力。
#[derive(Debug, Clone)]
pub struct CreateCategoryInput {
    pub name: String,
    pub kind: CategoryKind,
    pub color: String,
}

/// カテゴリ更新時の入力(名前と色)。
#[derive(Debug, Clone)]
pub struct UpdateCategoryInput {
    pub id: i64,
    pub name: String,
    pub color: String,
}

#[derive(Debug, FromRow)]
struct CategoryRow {
    id: i64,
    name: String,
    kind: String,
    color: String,
    sort_order: i64,
    is_active: i64,
    created_at: String,
    updated_at: String,
}

impl TryFrom<CategoryRow> for Category {
    type Error = KakeiboError;

    fn try_from(row: CategoryRow) -> Result<Self> {
        Ok(Self {
            id: row.id,
            name: row.name,
            kind: CategoryKind::parse_db(&row.kind)?,
            color: row.color,
            sort_order: row.sort_order,
            is_active: row.is_active != 0,
            created_at: parse_datetime_db(&row.created_at)?,
            updated_at: parse_datetime_db(&row.updated_at)?,
        })
    }
}

/// カテゴリ名を検証して前後の空白を取り除いた値を返す。
fn validate_category_name(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(KakeiboError::Validation(
            "カテゴリ名を入力してください。".to_string(),
        ));
    }
    if trimmed.chars().count() > MAX_CATEGORY_NAME_LEN {
        return Err(KakeiboError::Validation(format!(
            "カテゴリ名は {MAX_CATEGORY_NAME_LEN} 文字以内で入力してください。"
        )));
    }
    Ok(trimmed.to_string())
}

/// `#rrggbb` 形式のカラーコードを検証し、小文字にそろえて返す。
fn validate_color(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' || !bytes[1..].iter().all(u8::is_ascii_hexdigit) {
        return Err(KakeiboError::Validation(
            "色は #rrggbb 形式で指定してください。".to_string(),
        ));
    }
    Ok(trimmed.to_ascii_lowercase())
}

/// カテゴリ一覧を `sort_order` 順で返す。
///
/// - `kind` を指定するとその種類(支出/収入)に絞り込む
/// - `include_inactive` が `false` のときは有効なカテゴリだけを返す
pub async fn list_categories(
    pool: &SqlitePool,
    kind: Option<CategoryKind>,
    include_inactive: bool,
) -> Result<Vec<Category>> {
    let rows: Vec<CategoryRow> = match (kind, include_inactive) {
        (Some(k), true) => {
            sqlx::query_as(
                "SELECT id, name, kind, color, sort_order, is_active, created_at, updated_at \
                 FROM categories WHERE kind = ? ORDER BY sort_order ASC, id ASC",
            )
            .bind(k.as_str())
            .fetch_all(pool)
            .await?
        }
        (Some(k), false) => {
            sqlx::query_as(
                "SELECT id, name, kind, color, sort_order, is_active, created_at, updated_at \
                 FROM categories WHERE kind = ? AND is_active = 1 ORDER BY sort_order ASC, id ASC",
            )
            .bind(k.as_str())
            .fetch_all(pool)
            .await?
        }
        (None, true) => {
            sqlx::query_as(
                "SELECT id, name, kind, color, sort_order, is_active, created_at, updated_at \
                 FROM categories ORDER BY kind ASC, sort_order ASC, id ASC",
            )
            .fetch_all(pool)
            .await?
        }
        (None, false) => {
            sqlx::query_as(
                "SELECT id, name, kind, color, sort_order, is_active, created_at, updated_at \
                 FROM categories WHERE is_active = 1 ORDER BY kind ASC, sort_order ASC, id ASC",
            )
            .fetch_all(pool)
            .await?
        }
    };

    rows.into_iter().map(Category::try_from).collect()
}

/// ID でカテゴリを 1 件取得する。
pub async fn get_category(pool: &SqlitePool, id: i64) -> Result<Category> {
    let row: Option<CategoryRow> = sqlx::query_as(
        "SELECT id, name, kind, color, sort_order, is_active, created_at, updated_at \
         FROM categories WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;

    let row = row.ok_or_else(|| {
        KakeiboError::NotFound("指定されたカテゴリが見つかりません。".to_string())
    })?;
    Category::try_from(row)
}

/// 新しいカテゴリを追加する。
pub async fn create_category(pool: &SqlitePool, input: CreateCategoryInput) -> Result<Category> {
    let name = validate_category_name(&input.name)?;
    let color = validate_color(&input.color)?;

    let exists: i64 = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM categories WHERE name = ?)")
        .bind(&name)
        .fetch_one(pool)
        .await?;
    if exists != 0 {
        return Err(KakeiboError::Conflict(
            "同じ名前のカテゴリがすでに存在します。".to_string(),
        ));
    }

    let next_order: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(sort_order), 0) + 1 FROM categories WHERE kind = ?",
    )
    .bind(input.kind.as_str())
    .fetch_one(pool)
    .await?;

    let now = format_datetime(now_jst());
    let result = sqlx::query(
        "INSERT INTO categories (name, kind, color, sort_order, is_active, created_at, updated_at) \
         VALUES (?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&name)
    .bind(input.kind.as_str())
    .bind(&color)
    .bind(next_order)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .map_err(map_unique_name_error)?;

    get_category(pool, result.last_insert_rowid()).await
}

/// カテゴリの名前と色を変更する。
pub async fn update_category(pool: &SqlitePool, input: UpdateCategoryInput) -> Result<Category> {
    let _existing = get_category(pool, input.id).await?;
    let name = validate_category_name(&input.name)?;
    let color = validate_color(&input.color)?;

    let duplicate: i64 =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM categories WHERE name = ? AND id != ?)")
            .bind(&name)
            .bind(input.id)
            .fetch_one(pool)
            .await?;
    if duplicate != 0 {
        return Err(KakeiboError::Conflict(
            "同じ名前のカテゴリがすでに存在します。".to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    sqlx::query("UPDATE categories SET name = ?, color = ?, updated_at = ? WHERE id = ?")
        .bind(&name)
        .bind(&color)
        .bind(&now)
        .bind(input.id)
        .execute(pool)
        .await
        .map_err(map_unique_name_error)?;

    get_category(pool, input.id).await
}

/// 指定した種類に属するカテゴリの並び順を更新する。
///
/// `ordered_ids` にはその種類の全カテゴリ ID を重複なく指定する。
pub async fn reorder_categories(
    pool: &SqlitePool,
    kind: CategoryKind,
    ordered_ids: &[i64],
) -> Result<Vec<Category>> {
    let mut tx = pool.begin().await?;

    let existing_ids: Vec<i64> = sqlx::query_scalar(
        "SELECT id FROM categories WHERE kind = ? ORDER BY sort_order ASC, id ASC",
    )
    .bind(kind.as_str())
    .fetch_all(&mut *tx)
    .await?;

    let expected: HashSet<i64> = existing_ids.iter().copied().collect();
    let provided: HashSet<i64> = ordered_ids.iter().copied().collect();

    if provided.len() != ordered_ids.len() || provided != expected {
        return Err(KakeiboError::Validation(
            "並べ替え対象のカテゴリ一覧が最新ではありません。画面を読み直してください。"
                .to_string(),
        ));
    }

    let now = format_datetime(now_jst());
    for (index, id) in ordered_ids.iter().enumerate() {
        let sort_order = i64::try_from(index + 1).map_err(|_| {
            KakeiboError::Validation("並び順の件数が上限を超えています。".to_string())
        })?;
        sqlx::query("UPDATE categories SET sort_order = ?, updated_at = ? WHERE id = ?")
            .bind(sort_order)
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    list_categories(pool, Some(kind), true).await
}

/// カテゴリの有効/無効を切り替える。
pub async fn set_category_active(pool: &SqlitePool, id: i64, is_active: bool) -> Result<Category> {
    let _existing = get_category(pool, id).await?;
    let now = format_datetime(now_jst());
    let flag: i64 = if is_active { 1 } else { 0 };

    sqlx::query("UPDATE categories SET is_active = ?, updated_at = ? WHERE id = ?")
        .bind(flag)
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;

    get_category(pool, id).await
}

/// カテゴリを削除する。
///
/// 明細から参照されているカテゴリ(取り消し済みの明細を含む)は削除できず、エラーを返す。
pub async fn delete_category(pool: &SqlitePool, id: i64) -> Result<()> {
    let _existing = get_category(pool, id).await?;

    let in_use: i64 =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM transactions WHERE category_id = ?)")
            .bind(id)
            .fetch_one(pool)
            .await?;
    if in_use != 0 {
        return Err(KakeiboError::Conflict(
            "このカテゴリは明細で使われているため削除できません。無効に切り替えてください。"
                .to_string(),
        ));
    }

    sqlx::query("DELETE FROM categories WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;

    Ok(())
}

/// SQLite の UNIQUE 制約違反を日本語の競合エラーへ変換する。
fn map_unique_name_error(err: sqlx::Error) -> KakeiboError {
    if let sqlx::Error::Database(db_err) = &err {
        if db_err.is_unique_violation() {
            return KakeiboError::Conflict("同じ名前のカテゴリがすでに存在します。".to_string());
        }
    }
    KakeiboError::Database(err)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::db::open_in_memory;
    use crate::expense::{
        create_manual_expense, discard_expense, CreateManualExpenseInput, PaymentMethod,
    };

    #[tokio::test]
    async fn seeds_initial_expense_and_income_categories() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let expenses = list_categories(&pool, Some(CategoryKind::Expense), true)
            .await
            .expect("支出カテゴリ一覧を取得できること");
        assert_eq!(expenses.len(), 15);
        assert_eq!(expenses[0].name, "食費");
        assert_eq!(expenses[14].name, "その他");
        assert!(expenses.iter().all(|c| c.is_active));

        let incomes = list_categories(&pool, Some(CategoryKind::Income), true)
            .await
            .expect("収入カテゴリ一覧を取得できること");
        assert_eq!(incomes.len(), 4);
        let income_names: Vec<&str> = incomes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(income_names, vec!["給料", "賞与", "副収入", "その他収入"]);
    }

    #[tokio::test]
    async fn create_update_and_reject_duplicate_name() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let created = create_category(
            &pool,
            CreateCategoryInput {
                name: " カフェ ".to_string(),
                kind: CategoryKind::Expense,
                color: "#AABBCC".to_string(),
            },
        )
        .await
        .expect("カテゴリを追加できること");

        assert_eq!(created.name, "カフェ");
        assert_eq!(created.color, "#aabbcc");
        assert_eq!(created.sort_order, 16);
        assert!(created.is_active);

        // 重複追加はエラー
        let dup_err = create_category(
            &pool,
            CreateCategoryInput {
                name: "カフェ".to_string(),
                kind: CategoryKind::Income,
                color: "#112233".to_string(),
            },
        )
        .await
        .expect_err("重複名はエラーになること");
        assert!(matches!(dup_err, KakeiboError::Conflict(_)));

        // 名前と色の更新
        let updated = update_category(
            &pool,
            UpdateCategoryInput {
                id: created.id,
                name: "喫茶店".to_string(),
                color: "#336699".to_string(),
            },
        )
        .await
        .expect("カテゴリを更新できること");
        assert_eq!(updated.name, "喫茶店");
        assert_eq!(updated.color, "#336699");

        // 既存カテゴリ名への変更はエラー
        let dup_update_err = update_category(
            &pool,
            UpdateCategoryInput {
                id: created.id,
                name: "食費".to_string(),
                color: "#336699".to_string(),
            },
        )
        .await
        .expect_err("既存名への変更はエラーになること");
        assert!(matches!(dup_update_err, KakeiboError::Conflict(_)));
    }

    #[tokio::test]
    async fn validates_name_and_color() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let empty_name = create_category(
            &pool,
            CreateCategoryInput {
                name: "   ".to_string(),
                kind: CategoryKind::Expense,
                color: "#123456".to_string(),
            },
        )
        .await
        .expect_err("空の名前はエラー");
        assert!(matches!(empty_name, KakeiboError::Validation(_)));

        let bad_color = create_category(
            &pool,
            CreateCategoryInput {
                name: "テスト".to_string(),
                kind: CategoryKind::Expense,
                color: "red".to_string(),
            },
        )
        .await
        .expect_err("不正な色はエラー");
        assert!(matches!(bad_color, KakeiboError::Validation(_)));
    }

    #[tokio::test]
    async fn toggles_active_and_filters_inactive_in_list() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let incomes = list_categories(&pool, Some(CategoryKind::Income), true)
            .await
            .expect("収入カテゴリ一覧");
        let target = incomes[0].id;

        let disabled = set_category_active(&pool, target, false)
            .await
            .expect("無効にできること");
        assert!(!disabled.is_active);

        let active_only = list_categories(&pool, Some(CategoryKind::Income), false)
            .await
            .expect("有効のみ一覧");
        assert_eq!(active_only.len(), 3);
        assert!(active_only.iter().all(|c| c.id != target));

        let all_incomes = list_categories(&pool, Some(CategoryKind::Income), true)
            .await
            .expect("無効含む一覧");
        assert_eq!(all_incomes.len(), 4);

        let reenabled = set_category_active(&pool, target, true)
            .await
            .expect("再度有効にできること");
        assert!(reenabled.is_active);
    }

    #[tokio::test]
    async fn reorders_categories_within_kind() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");
        let incomes = list_categories(&pool, Some(CategoryKind::Income), true)
            .await
            .expect("収入カテゴリ一覧");
        let reversed_ids: Vec<i64> = incomes.iter().rev().map(|c| c.id).collect();

        let reordered = reorder_categories(&pool, CategoryKind::Income, &reversed_ids)
            .await
            .expect("並べ替えに成功すること");
        let names: Vec<&str> = reordered.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, vec!["その他収入", "副収入", "賞与", "給料"]);
        assert_eq!(
            reordered.iter().map(|c| c.sort_order).collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );

        // 不足した ID リストはエラー
        let bad_reorder = reorder_categories(&pool, CategoryKind::Income, &reversed_ids[..2]).await;
        assert!(matches!(bad_reorder, Err(KakeiboError::Validation(_))));
    }

    #[tokio::test]
    async fn prevents_deleting_used_category_even_if_transaction_discarded() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let custom = create_category(
            &pool,
            CreateCategoryInput {
                name: "臨時".to_string(),
                kind: CategoryKind::Expense,
                color: "#557799".to_string(),
            },
        )
        .await
        .expect("カテゴリ作成");

        // 未使用カテゴリは削除できる
        let unused = create_category(
            &pool,
            CreateCategoryInput {
                name: "すぐ消す".to_string(),
                kind: CategoryKind::Expense,
                color: "#557799".to_string(),
            },
        )
        .await
        .expect("未使用カテゴリ作成");
        delete_category(&pool, unused.id)
            .await
            .expect("未使用カテゴリは削除できること");

        // 明細で使われているカテゴリは削除できない
        let expense = create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 10).expect("有効な日付"),
                amount: 1200,
                shop_name: "テスト商店".to_string(),
                category_id: custom.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("支出を作成できること");

        let err = delete_category(&pool, custom.id)
            .await
            .expect_err("使用中カテゴリは削除できないこと");
        assert!(matches!(err, KakeiboError::Conflict(_)));

        // 取り消し済み明細が残っている場合も削除できない
        discard_expense(&pool, expense.id)
            .await
            .expect("支出を取り消しできること");
        let err_after_discard = delete_category(&pool, custom.id)
            .await
            .expect_err("取り消し済み明細から参照されていても削除できないこと");
        assert!(matches!(err_after_discard, KakeiboError::Conflict(_)));

        // 代わりに無効にはできる
        let disabled = set_category_active(&pool, custom.id, false)
            .await
            .expect("無効には切り替えられること");
        assert!(!disabled.is_active);
    }
}
