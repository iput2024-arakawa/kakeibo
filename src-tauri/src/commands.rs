//! Tauri コマンド定義。
//!
//! 各コマンドは引数・戻り値の変換と `kakeibo-core` への委譲だけを行う。

use kakeibo_core::billing::{BillingCycle, YearMonth};
use kakeibo_core::card::{
    self, Card, CardIssuer, CardKind, CardPreset, CreateCardInput, UpdateCardInput,
};
use kakeibo_core::category::{
    self, Category, CategoryKind, CreateCategoryInput, UpdateCategoryInput,
};
use kakeibo_core::expense::{
    self, CreateManualExpenseInput, Expense, MonthlyExpenses, PaymentMethod, TransactionSource,
    TransactionStatus, UpdateManualExpenseInput,
};
use kakeibo_core::loan::{
    self, CreateLoanInput, Loan, LoanKind, LoanWithProgress, UpdateLoanInput,
};
use kakeibo_core::payment::{
    self, CardMonthlyBilling, CardRemainingPayment, CardSummary, UpcomingPayment,
    UpcomingPaymentKind,
};
use kakeibo_core::time::{format_date, format_datetime, parse_date_input, resolve_as_of_date};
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
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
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
            card_id: value.card_id,
            card_name: value.card_name,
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
    pub payment_method: String,
    pub card_id: Option<i64>,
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
    pub payment_method: String,
    pub card_id: Option<i64>,
    pub memo: Option<String>,
}

/// カード会社ごとの初期値プリセット。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardPresetDto {
    pub issuer: CardIssuer,
    pub default_name: String,
    pub kind: CardKind,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
}

impl From<CardPreset> for CardPresetDto {
    fn from(value: CardPreset) -> Self {
        Self {
            issuer: value.issuer,
            default_name: value.default_name.to_string(),
            kind: value.kind,
            closing_day: value.closing_day,
            payment_day: value.payment_day,
            payment_month_offset: value.payment_month_offset,
        }
    }
}

/// 画面に返すカード情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardDto {
    pub id: i64,
    pub name: String,
    pub issuer: CardIssuer,
    pub kind: CardKind,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    pub last4: Option<String>,
    pub is_active: bool,
    pub planned_cancel: bool,
    pub memo: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Card> for CardDto {
    fn from(value: Card) -> Self {
        Self {
            id: value.id,
            name: value.name,
            issuer: value.issuer,
            kind: value.kind,
            closing_day: value.closing_day,
            payment_day: value.payment_day,
            payment_month_offset: value.payment_month_offset,
            last4: value.last4,
            is_active: value.is_active,
            planned_cancel: value.planned_cancel,
            memo: value.memo,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// カード追加コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCardArgs {
    pub name: String,
    pub issuer: String,
    pub kind: String,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    pub last4: Option<String>,
    pub planned_cancel: bool,
    pub memo: Option<String>,
}

/// カード編集コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCardArgs {
    pub id: i64,
    pub name: String,
    pub issuer: String,
    pub kind: String,
    pub closing_day: u32,
    pub payment_day: u32,
    pub payment_month_offset: u32,
    pub last4: Option<String>,
    pub planned_cancel: bool,
    pub memo: Option<String>,
}

/// 請求期間・支払日情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BillingCycleDto {
    pub closing_year: i32,
    pub closing_month: u32,
    pub payment_year: i32,
    pub payment_month: u32,
    pub period_start: String,
    pub period_end: String,
    pub scheduled_payment_on: String,
    pub actual_payment_on: String,
    pub is_shifted: bool,
}

impl From<BillingCycle> for BillingCycleDto {
    fn from(value: BillingCycle) -> Self {
        Self {
            closing_year: value.closing_month.year,
            closing_month: value.closing_month.month,
            payment_year: value.payment_month.year,
            payment_month: value.payment_month.month,
            period_start: format_date(value.period_start),
            period_end: format_date(value.period_end),
            scheduled_payment_on: format_date(value.scheduled_payment_on),
            actual_payment_on: format_date(value.actual_payment_on),
            is_shifted: value.is_shifted(),
        }
    }
}

/// カードごと・支払月ごとの請求集計結果。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardMonthlyBillingDto {
    pub card_id: i64,
    pub card_name: String,
    pub cycle: BillingCycleDto,
    pub billed_amount: i64,
    pub needs_review_amount: i64,
    pub item_count: i64,
    pub needs_review_count: i64,
}

impl From<CardMonthlyBilling> for CardMonthlyBillingDto {
    fn from(value: CardMonthlyBilling) -> Self {
        Self {
            card_id: value.card_id,
            card_name: value.card_name,
            cycle: BillingCycleDto::from(value.cycle),
            billed_amount: value.billed_amount,
            needs_review_amount: value.needs_review_amount,
            item_count: value.item_count,
            needs_review_count: value.needs_review_count,
        }
    }
}

/// カードごとの残りの支払い集計結果。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardRemainingPaymentDto {
    pub card_id: i64,
    pub remaining_billed_amount: i64,
    pub remaining_needs_review_amount: i64,
    pub remaining_loan_amount: i64,
    pub total_remaining_amount: i64,
    pub last_payment_on: Option<String>,
}

impl From<CardRemainingPayment> for CardRemainingPaymentDto {
    fn from(value: CardRemainingPayment) -> Self {
        Self {
            card_id: value.card_id,
            remaining_billed_amount: value.remaining_billed_amount,
            remaining_needs_review_amount: value.remaining_needs_review_amount,
            remaining_loan_amount: value.remaining_loan_amount,
            total_remaining_amount: value.total_remaining_amount,
            last_payment_on: value.last_payment_on.map(format_date),
        }
    }
}

/// カード画面向けのカード一覧サマリー。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSummaryDto {
    pub card: CardDto,
    pub next_billing: CardMonthlyBillingDto,
    pub remaining: CardRemainingPaymentDto,
}

impl From<CardSummary> for CardSummaryDto {
    fn from(value: CardSummary) -> Self {
        Self {
            card: CardDto::from(value.card),
            next_billing: CardMonthlyBillingDto::from(value.next_billing),
            remaining: CardRemainingPaymentDto::from(value.remaining),
        }
    }
}

/// 今後の支払い予定の 1 件。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingPaymentDto {
    pub kind: UpcomingPaymentKind,
    pub source_id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub scheduled_payment_on: String,
    pub actual_payment_on: String,
    pub is_shifted: bool,
    pub amount: i64,
    pub needs_review_amount: i64,
    pub installment_number: Option<u32>,
    pub payment_count: Option<u32>,
}

impl From<UpcomingPayment> for UpcomingPaymentDto {
    fn from(value: UpcomingPayment) -> Self {
        let is_shifted = value.actual_payment_on != value.scheduled_payment_on;
        Self {
            kind: value.kind,
            source_id: value.source_id,
            name: value.name,
            card_id: value.card_id,
            card_name: value.card_name,
            scheduled_payment_on: format_date(value.scheduled_payment_on),
            actual_payment_on: format_date(value.actual_payment_on),
            is_shifted,
            amount: value.amount,
            needs_review_amount: value.needs_review_amount,
            installment_number: value.installment_number,
            payment_count: value.payment_count,
        }
    }
}

/// ローン・分割払い情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanDto {
    pub id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub kind: LoanKind,
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub final_amount: i64,
    pub first_payment_on: String,
    pub payment_count: u32,
    pub payment_day: u32,
    pub count_as_expense: bool,
    pub is_active: bool,
    pub memo: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Loan> for LoanDto {
    fn from(value: Loan) -> Self {
        Self {
            id: value.id,
            name: value.name,
            card_id: value.card_id,
            card_name: value.card_name,
            kind: value.kind,
            total_amount: value.total_amount,
            monthly_amount: value.monthly_amount,
            final_amount: value.final_amount,
            first_payment_on: format_date(value.first_payment_on),
            payment_count: value.payment_count,
            payment_day: value.payment_day,
            count_as_expense: value.count_as_expense,
            is_active: value.is_active,
            memo: value.memo,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// ローン・分割払いと返済進捗。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoanWithProgressDto {
    pub loan: LoanDto,
    pub paid_count: u32,
    pub remaining_count: u32,
    pub paid_amount: i64,
    pub remaining_amount: i64,
    pub final_payment_on: String,
    pub next_scheduled_payment_on: Option<String>,
    pub next_actual_payment_on: Option<String>,
    pub next_payment_is_shifted: bool,
    pub next_payment_amount: Option<i64>,
}

impl From<LoanWithProgress> for LoanWithProgressDto {
    fn from(value: LoanWithProgress) -> Self {
        let next = value.progress.next_payment;
        Self {
            loan: LoanDto::from(value.loan),
            paid_count: value.progress.paid_count,
            remaining_count: value.progress.remaining_count,
            paid_amount: value.progress.paid_amount,
            remaining_amount: value.progress.remaining_amount,
            final_payment_on: format_date(value.progress.final_payment_on),
            next_scheduled_payment_on: next.map(|n| format_date(n.scheduled_payment_on)),
            next_actual_payment_on: next.map(|n| format_date(n.actual_payment_on)),
            next_payment_is_shifted: next.is_some_and(|n| n.is_shifted()),
            next_payment_amount: next.map(|n| n.amount),
        }
    }
}

/// ローン・分割払い追加コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateLoanArgs {
    pub name: String,
    pub card_id: Option<i64>,
    pub kind: String,
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub first_payment_on: String,
    pub payment_count: u32,
    pub payment_day: u32,
    pub count_as_expense: Option<bool>,
    pub memo: Option<String>,
}

/// ローン・分割払い編集コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLoanArgs {
    pub id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub kind: String,
    pub total_amount: i64,
    pub monthly_amount: i64,
    pub first_payment_on: String,
    pub payment_count: u32,
    pub payment_day: u32,
    pub count_as_expense: Option<bool>,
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
    let payment_method =
        PaymentMethod::parse_input(&input.payment_method).map_err(|err| err.user_message())?;
    let created = expense::create_manual_expense(
        &state.pool,
        CreateManualExpenseInput {
            used_on,
            amount: input.amount,
            shop_name: input.shop_name,
            category_id: input.category_id,
            payment_method,
            card_id: input.card_id,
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
    let payment_method =
        PaymentMethod::parse_input(&input.payment_method).map_err(|err| err.user_message())?;
    let updated = expense::update_manual_expense(
        &state.pool,
        UpdateManualExpenseInput {
            id: input.id,
            used_on,
            amount: input.amount,
            shop_name: input.shop_name,
            category_id: input.category_id,
            payment_method,
            card_id: input.card_id,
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

/// カード会社ごとの初期値プリセット一覧を返す。
#[tauri::command]
pub fn list_card_presets() -> Vec<CardPresetDto> {
    card::list_card_presets()
        .into_iter()
        .map(CardPresetDto::from)
        .collect()
}

/// カード一覧を取得する。
#[tauri::command]
pub async fn list_cards(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
) -> Result<Vec<CardDto>, String> {
    let cards = card::list_cards(&state.pool, include_inactive.unwrap_or(false))
        .await
        .map_err(|err| err.user_message())?;
    Ok(cards.into_iter().map(CardDto::from).collect())
}

/// カード一覧を次回請求・残りの支払い情報つきで取得する。
#[tauri::command]
pub async fn list_card_summaries(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
    as_of: Option<String>,
) -> Result<Vec<CardSummaryDto>, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let summaries =
        payment::list_card_summaries(&state.pool, include_inactive.unwrap_or(false), base_date)
            .await
            .map_err(|err| err.user_message())?;
    Ok(summaries.into_iter().map(CardSummaryDto::from).collect())
}

/// 新しいカードを登録する。
#[tauri::command]
pub async fn create_card(
    state: State<'_, AppState>,
    input: CreateCardArgs,
) -> Result<CardDto, String> {
    let issuer = CardIssuer::parse_input(&input.issuer).map_err(|err| err.user_message())?;
    let kind = CardKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let created = card::create_card(
        &state.pool,
        CreateCardInput {
            name: input.name,
            issuer,
            kind,
            closing_day: input.closing_day,
            payment_day: input.payment_day,
            payment_month_offset: input.payment_month_offset,
            last4: input.last4,
            planned_cancel: input.planned_cancel,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(CardDto::from(created))
}

/// カードの設定を更新する。
#[tauri::command]
pub async fn update_card(
    state: State<'_, AppState>,
    input: UpdateCardArgs,
) -> Result<CardDto, String> {
    let issuer = CardIssuer::parse_input(&input.issuer).map_err(|err| err.user_message())?;
    let kind = CardKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let updated = card::update_card(
        &state.pool,
        UpdateCardInput {
            id: input.id,
            name: input.name,
            issuer,
            kind,
            closing_day: input.closing_day,
            payment_day: input.payment_day,
            payment_month_offset: input.payment_month_offset,
            last4: input.last4,
            planned_cancel: input.planned_cancel,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(CardDto::from(updated))
}

/// カードの有効/無効を切り替える。
#[tauri::command]
pub async fn set_card_active(
    state: State<'_, AppState>,
    id: i64,
    is_active: bool,
) -> Result<CardDto, String> {
    let updated = card::set_card_active(&state.pool, id, is_active)
        .await
        .map_err(|err| err.user_message())?;
    Ok(CardDto::from(updated))
}

/// カードごと・支払月ごとの請求額を集計する。
#[tauri::command]
pub async fn get_card_monthly_billing(
    state: State<'_, AppState>,
    card_id: i64,
    year: i32,
    month: u32,
) -> Result<CardMonthlyBillingDto, String> {
    let ym = YearMonth::new(year, month).map_err(|err| err.user_message())?;
    let billing = payment::card_monthly_billing(&state.pool, card_id, ym)
        .await
        .map_err(|err| err.user_message())?;
    Ok(CardMonthlyBillingDto::from(billing))
}

/// カードごとの残りの支払いと最後の支払日を集計する。
#[tauri::command]
pub async fn get_card_remaining_payment(
    state: State<'_, AppState>,
    card_id: i64,
    as_of: Option<String>,
) -> Result<CardRemainingPaymentDto, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let remaining = payment::card_remaining_payment(&state.pool, card_id, base_date)
        .await
        .map_err(|err| err.user_message())?;
    Ok(CardRemainingPaymentDto::from(remaining))
}

/// 基準日から指定日数以内(既定 90 日)の支払い予定を日付順で取得する。
#[tauri::command]
pub async fn list_upcoming_payments(
    state: State<'_, AppState>,
    days: Option<i64>,
    as_of: Option<String>,
) -> Result<Vec<UpcomingPaymentDto>, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let upcoming = payment::list_upcoming_payments(&state.pool, base_date, days)
        .await
        .map_err(|err| err.user_message())?;
    Ok(upcoming.into_iter().map(UpcomingPaymentDto::from).collect())
}

/// ローン・分割払いの一覧を返済進捗つきで取得する。
#[tauri::command]
pub async fn list_loans(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
    as_of: Option<String>,
) -> Result<Vec<LoanWithProgressDto>, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let loans = loan::list_loans(&state.pool, include_inactive.unwrap_or(false), base_date)
        .await
        .map_err(|err| err.user_message())?;
    Ok(loans.into_iter().map(LoanWithProgressDto::from).collect())
}

/// ローン・分割払いを登録する。
#[tauri::command]
pub async fn create_loan(
    state: State<'_, AppState>,
    input: CreateLoanArgs,
) -> Result<LoanDto, String> {
    let kind = LoanKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let first_payment_on =
        parse_date_input(&input.first_payment_on).map_err(|err| err.user_message())?;
    let created = loan::create_loan(
        &state.pool,
        CreateLoanInput {
            name: input.name,
            card_id: input.card_id,
            kind,
            total_amount: input.total_amount,
            monthly_amount: input.monthly_amount,
            first_payment_on,
            payment_count: input.payment_count,
            payment_day: input.payment_day,
            count_as_expense: input.count_as_expense,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(LoanDto::from(created))
}

/// ローン・分割払いの内容を更新する。
#[tauri::command]
pub async fn update_loan(
    state: State<'_, AppState>,
    input: UpdateLoanArgs,
) -> Result<LoanDto, String> {
    let kind = LoanKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let first_payment_on =
        parse_date_input(&input.first_payment_on).map_err(|err| err.user_message())?;
    let updated = loan::update_loan(
        &state.pool,
        UpdateLoanInput {
            id: input.id,
            name: input.name,
            card_id: input.card_id,
            kind,
            total_amount: input.total_amount,
            monthly_amount: input.monthly_amount,
            first_payment_on,
            payment_count: input.payment_count,
            payment_day: input.payment_day,
            count_as_expense: input.count_as_expense,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(LoanDto::from(updated))
}

/// ローン・分割払いの有効/無効を切り替える。
#[tauri::command]
pub async fn set_loan_active(
    state: State<'_, AppState>,
    id: i64,
    is_active: bool,
) -> Result<LoanDto, String> {
    let updated = loan::set_loan_active(&state.pool, id, is_active)
        .await
        .map_err(|err| err.user_message())?;
    Ok(LoanDto::from(updated))
}
