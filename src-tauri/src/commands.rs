//! Tauri コマンド定義。
//!
//! 各コマンドは引数・戻り値の変換と `kakeibo-core` への委譲だけを行う。

use kakeibo_core::category::{
    self, Category, CategoryKind, CreateCategoryInput, UpdateCategoryInput,
};
use kakeibo_core::expense::{
    self, CreateManualExpenseInput, Expense, MonthlyExpenses, PaymentMethod, TransactionSource,
    TransactionStatus, UpdateManualExpenseInput,
};
use kakeibo_core::time::{format_date, format_datetime, parse_date_input};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::AppState;

/// 画面に返すアプリの基本情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfoDto {
    pub app_version: String,
    pub schema_version: i64,
}

/// 画面とやり取りするカテゴリ情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: i64,
    pub name: String,
    pub kind: CategoryKind,
    pub color: String,
    pub sort_order: i64,
    pub is_active: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Category> for CategoryDto {
    fn from(value: Category) -> Self {
        Self {
            id: value.id,
            name: value.name,
            kind: value.kind,
            color: value.color,
            sort_order: value.sort_order,
            is_active: value.is_active,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// カテゴリ追加コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCategoryArgs {
    pub name: String,
    pub kind: String,
    pub color: String,
}

/// カテゴリ更新コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCategoryArgs {
    pub id: i64,
    pub name: String,
    pub color: String,
}

/// 画面に返す支出明細。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseDto {
    pub id: i64,
    pub used_on: String,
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
    pub created_at: String,
    pub updated_at: String,
    pub discarded_at: Option<String>,
}

impl From<Expense> for ExpenseDto {
    fn from(value: Expense) -> Self {
        Self {
            id: value.id,
            used_on: format_date(value.used_on),
            amount: value.amount,
            shop_name: value.shop_name,
            shop_name_normalized: value.shop_name_normalized,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            payment_method: value.payment_method,
            source: value.source,
            status: value.status,
            memo: value.memo,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
            discarded_at: value.discarded_at.map(format_datetime),
        }
    }
}

/// 月次支出一覧と合計の戻り値。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyExpensesDto {
    pub year: i32,
    pub month: u32,
    pub total_amount: i64,
    pub items: Vec<ExpenseDto>,
}

impl From<MonthlyExpenses> for MonthlyExpensesDto {
    fn from(value: MonthlyExpenses) -> Self {
        Self {
            year: value.year,
            month: value.month,
            total_amount: value.total_amount,
            items: value.items.into_iter().map(ExpenseDto::from).collect(),
        }
    }
}

/// 手入力支出追加コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateManualExpenseArgs {
    pub used_on: String,
    pub amount: i64,
    pub shop_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 手入力支出更新コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateManualExpenseArgs {
    pub id: i64,
    pub used_on: String,
    pub amount: i64,
    pub shop_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// アプリのバージョンとデータベースのスキーマバージョンを返す。
#[tauri::command]
pub async fn app_info(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<AppInfoDto, String> {
    let schema_version = kakeibo_core::db::schema_version(&state.pool)
        .await
        .map_err(|err| err.user_message())?;

    Ok(AppInfoDto {
        app_version: app.package_info().version.to_string(),
        schema_version,
    })
}

/// カテゴリ一覧を取得する。
#[tauri::command]
pub async fn list_categories(
    state: State<'_, AppState>,
    kind: Option<String>,
    include_inactive: Option<bool>,
) -> Result<Vec<CategoryDto>, String> {
    let parsed_kind = match kind {
        Some(raw) => Some(CategoryKind::parse_input(&raw).map_err(|err| err.user_message())?),
        None => None,
    };
    let categories =
        category::list_categories(&state.pool, parsed_kind, include_inactive.unwrap_or(false))
            .await
            .map_err(|err| err.user_message())?;

    Ok(categories.into_iter().map(CategoryDto::from).collect())
}

/// カテゴリを追加する。
#[tauri::command]
pub async fn create_category(
    state: State<'_, AppState>,
    input: CreateCategoryArgs,
) -> Result<CategoryDto, String> {
    let kind = CategoryKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let created = category::create_category(
        &state.pool,
        CreateCategoryInput {
            name: input.name,
            kind,
            color: input.color,
        },
    )
    .await
    .map_err(|err| err.user_message())?;

    Ok(CategoryDto::from(created))
}

/// カテゴリの名前と色を変更する。
#[tauri::command]
pub async fn update_category(
    state: State<'_, AppState>,
    input: UpdateCategoryArgs,
) -> Result<CategoryDto, String> {
    let updated = category::update_category(
        &state.pool,
        UpdateCategoryInput {
            id: input.id,
            name: input.name,
            color: input.color,
        },
    )
    .await
    .map_err(|err| err.user_message())?;

    Ok(CategoryDto::from(updated))
}

/// 指定種類のカテゴリの並び順を更新する。
#[tauri::command]
pub async fn reorder_categories(
    state: State<'_, AppState>,
    kind: String,
    ordered_ids: Vec<i64>,
) -> Result<Vec<CategoryDto>, String> {
    let parsed_kind = CategoryKind::parse_input(&kind).map_err(|err| err.user_message())?;
    let reordered = category::reorder_categories(&state.pool, parsed_kind, &ordered_ids)
        .await
        .map_err(|err| err.user_message())?;

    Ok(reordered.into_iter().map(CategoryDto::from).collect())
}

/// カテゴリの有効/無効を切り替える。
#[tauri::command]
pub async fn set_category_active(
    state: State<'_, AppState>,
    id: i64,
    is_active: bool,
) -> Result<CategoryDto, String> {
    let updated = category::set_category_active(&state.pool, id, is_active)
        .await
        .map_err(|err| err.user_message())?;

    Ok(CategoryDto::from(updated))
}

/// 指定した月の支出一覧と合計を取得する。
#[tauri::command]
pub async fn list_monthly_expenses(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
    category_id: Option<i64>,
) -> Result<MonthlyExpensesDto, String> {
    let summary = expense::list_monthly_expenses(&state.pool, year, month, category_id)
        .await
        .map_err(|err| err.user_message())?;

    Ok(MonthlyExpensesDto::from(summary))
}

/// 指定した月の支出合計を取得する。
#[tauri::command]
pub async fn monthly_expense_total(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<i64, String> {
    expense::monthly_expense_total(&state.pool, year, month, None)
        .await
        .map_err(|err| err.user_message())
}

/// 手入力の支出を追加する。
#[tauri::command]
pub async fn create_manual_expense(
    state: State<'_, AppState>,
    input: CreateManualExpenseArgs,
) -> Result<ExpenseDto, String> {
    let used_on = parse_date_input(&input.used_on).map_err(|err| err.user_message())?;
    let created = expense::create_manual_expense(
        &state.pool,
        CreateManualExpenseInput {
            used_on,
            amount: input.amount,
            shop_name: input.shop_name,
            category_id: input.category_id,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;

    Ok(ExpenseDto::from(created))
}

/// 手入力の支出を更新する。
#[tauri::command]
pub async fn update_manual_expense(
    state: State<'_, AppState>,
    input: UpdateManualExpenseArgs,
) -> Result<ExpenseDto, String> {
    let used_on = parse_date_input(&input.used_on).map_err(|err| err.user_message())?;
    let updated = expense::update_manual_expense(
        &state.pool,
        UpdateManualExpenseInput {
            id: input.id,
            used_on,
            amount: input.amount,
            shop_name: input.shop_name,
            category_id: input.category_id,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;

    Ok(ExpenseDto::from(updated))
}

/// 支出明細を取り消す(論理削除)。
#[tauri::command]
pub async fn discard_expense(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    expense::discard_expense(&state.pool, id)
        .await
        .map_err(|err| err.user_message())?;
    Ok(())
}
