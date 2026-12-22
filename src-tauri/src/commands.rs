//! Tauri コマンド定義。
//!
//! 各コマンドは引数・戻り値の変換と `kakeibo-core` への委譲だけを行う。

use std::fs::File;
use std::io::Read;
use std::path::Path;

use kakeibo_core::alert::{
    self, Alert, AlertFilter, AlertKind, AlertSeverity, EvaluateAlertsResult, NotificationSettings,
};
use kakeibo_core::analytics::{
    self, CategoryBreakdown, CategoryBreakdownItem, MonthlyBalancePeriod, MonthlyBalanceSummary,
    MonthlyTrendPoint, PaymentMethodBreakdown, PaymentMethodBreakdownItem,
    SmallExpenseCategoryItem, SmallExpenseSettings, SmallExpenseSummary,
    SmallExpenseTargetCategory,
};
use kakeibo_core::annual::{
    self, AnnualCategoryItem, AnnualMedicalSummary, AnnualRecurringEstimate, AnnualSummary,
};
use kakeibo_core::backup::{
    self, BackupEntry, BackupSettings, CreateBackupResult, PrepareRestoreResult, RestoreOutcome,
};
use kakeibo_core::bank_import::{
    self, BankAccount, BankCsvFoundBy, BankCsvPreview, BankImportResult, PendingBankCsvImport,
    PendingDeposit, ResolveDepositAsIncomeInput, MAX_BANK_CSV_BYTES,
};
use kakeibo_core::billing::{BillingCycle, YearMonth};
use kakeibo_core::budget::{
    self, Budget, BudgetProgressItem, BudgetUsageStatus, CreateBudgetInput, MonthlyBudgetProgress,
    UpdateBudgetInput,
};
use kakeibo_core::card::{
    self, Card, CardIssuer, CardKind, CardPreset, CreateCardInput, UpdateCardInput,
};
use kakeibo_core::card_import::{self, CardCsvCommitResult, CardCsvFoundBy, PendingCardCsvImport};
use kakeibo_core::category::{
    self, Category, CategoryKind, CreateCategoryInput, UpdateCategoryInput,
};
use kakeibo_core::category_rule::{
    self, ChangeExpenseCategoryInput, ChangeExpenseCategoryResult, CreateCategoryRuleInput,
    RuleMatchType, RuleSource, ShopCategoryRule, UpdateCategoryRuleInput,
};
use kakeibo_core::email_import::{self, EmailSyncState, EmailSyncSummary, FailedEmailMessage};
use kakeibo_core::expense::{
    self, CreateManualExpenseInput, Expense, MonthlyExpenses, PaymentMethod, ReviewReason,
    TransactionSource, TransactionStatus, UpdateManualExpenseInput,
};
use kakeibo_core::export::{self, ExportKind};
use kakeibo_core::forecast::{
    self, BalanceForecast, BalanceReliability, BalanceShortage, ForecastEvent, ForecastEventKind,
};
use kakeibo_core::income::{
    self, BusinessDayShiftRule, CreateManualIncomeInput, CreateRecurringIncomeInput, Income,
    IncomeSource, IncomeStatus, MonthlyIncomeSummary, MonthlyIncomes, RecurringIncome,
    UpdateIncomeInput, UpdateRecurringIncomeInput,
};
use kakeibo_core::loan::{
    self, CreateLoanInput, Loan, LoanKind, LoanWithProgress, UpdateLoanInput,
};
use kakeibo_core::payment::{
    self, CardMonthlyBilling, CardRemainingPayment, CardSummary, UpcomingPayment,
    UpcomingPaymentKind,
};
use kakeibo_core::recurring::{
    self, RecurringKind, RecurringMark, RecurringMarkStatus, RecurringPayment, RecurringSummary,
    UpsertRecurringMarkInput,
};
use kakeibo_core::time::{
    format_date, format_datetime, now_jst, parse_date_input, resolve_as_of_date,
};
use kakeibo_core::watch;
use kakeibo_core::withdrawal_check::{self, WithdrawalCheckItem, WithdrawalCheckStatus};
use serde::{Deserialize, Serialize};
use tauri::{Manager, State};

use crate::gmail::GmailStatus;
use crate::notifications;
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
    pub review_reason: Option<ReviewReason>,
    pub card_csv_import_id: Option<i64>,
    pub email_message_id: Option<i64>,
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
            review_reason: value.review_reason,
            card_csv_import_id: value.card_csv_import_id,
            email_message_id: value.email_message_id,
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
    pub default_bank_withdrawal_keyword: Option<String>,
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
            default_bank_withdrawal_keyword: value
                .default_bank_withdrawal_keyword
                .map(ToString::to_string),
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
    pub email_tracking_since: Option<String>,
    pub bank_withdrawal_keyword: Option<String>,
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
            email_tracking_since: value.email_tracking_since.map(format_date),
            bank_withdrawal_keyword: value.bank_withdrawal_keyword,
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
    pub email_tracking_since: Option<String>,
    pub bank_withdrawal_keyword: Option<String>,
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
    pub email_tracking_since: Option<String>,
    pub bank_withdrawal_keyword: Option<String>,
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
    app: tauri::AppHandle,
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

    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(ExpenseDto::from(created))
}

/// 手入力の支出を更新する。
#[tauri::command]
pub async fn update_manual_expense(
    app: tauri::AppHandle,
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

    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(ExpenseDto::from(updated))
}

/// 支出明細を取り消す(論理削除)。
#[tauri::command]
pub async fn discard_expense(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<(), String> {
    expense::discard_expense(&state.pool, id)
        .await
        .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(())
}

/// 要確認(`NEEDS_REVIEW`)の支出明細一覧を取得する。
#[tauri::command]
pub async fn list_needs_review_expenses(
    state: State<'_, AppState>,
) -> Result<Vec<ExpenseDto>, String> {
    let items = expense::list_needs_review_expenses(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(ExpenseDto::from).collect())
}

/// 要確認(`NEEDS_REVIEW`)の支出明細件数を取得する。
#[tauri::command]
pub async fn count_needs_review_expenses(state: State<'_, AppState>) -> Result<i64, String> {
    expense::count_needs_review_expenses(&state.pool)
        .await
        .map_err(|err| err.user_message())
}

/// 要確認(`NEEDS_REVIEW`)の支出明細を確定にする。
#[tauri::command]
pub async fn confirm_review_expense(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<ExpenseDto, String> {
    let updated = expense::confirm_review_expense(&state.pool, id)
        .await
        .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(ExpenseDto::from(updated))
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
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: CreateCardArgs,
) -> Result<CardDto, String> {
    let issuer = CardIssuer::parse_input(&input.issuer).map_err(|err| err.user_message())?;
    let kind = CardKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let email_tracking_since = input
        .email_tracking_since
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(parse_date_input)
        .transpose()
        .map_err(|err| err.user_message())?;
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
            email_tracking_since,
            bank_withdrawal_keyword: input.bank_withdrawal_keyword,
            planned_cancel: input.planned_cancel,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(CardDto::from(created))
}

/// カードの設定を更新する。
#[tauri::command]
pub async fn update_card(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: UpdateCardArgs,
) -> Result<CardDto, String> {
    let issuer = CardIssuer::parse_input(&input.issuer).map_err(|err| err.user_message())?;
    let kind = CardKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let email_tracking_since = input
        .email_tracking_since
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(parse_date_input)
        .transpose()
        .map_err(|err| err.user_message())?;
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
            email_tracking_since,
            bank_withdrawal_keyword: input.bank_withdrawal_keyword,
            planned_cancel: input.planned_cancel,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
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

/// 画面に返す収入明細。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomeDto {
    pub id: i64,
    pub received_on: String,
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
    pub created_at: String,
    pub updated_at: String,
    pub discarded_at: Option<String>,
}

impl From<Income> for IncomeDto {
    fn from(value: Income) -> Self {
        Self {
            id: value.id,
            received_on: format_date(value.received_on),
            amount: value.amount,
            source_name: value.source_name,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            status: value.status,
            source: value.source,
            recurring_income_id: value.recurring_income_id,
            bank_transaction_id: value.bank_transaction_id,
            memo: value.memo,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
            discarded_at: value.discarded_at.map(format_datetime),
        }
    }
}

/// 月次収入一覧と集計の戻り値。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyIncomesDto {
    pub year: i32,
    pub month: u32,
    pub confirmed_total: i64,
    pub planned_total: i64,
    pub items: Vec<IncomeDto>,
}

impl From<MonthlyIncomes> for MonthlyIncomesDto {
    fn from(value: MonthlyIncomes) -> Self {
        Self {
            year: value.year,
            month: value.month,
            confirmed_total: value.confirmed_total,
            planned_total: value.planned_total,
            items: value.items.into_iter().map(IncomeDto::from).collect(),
        }
    }
}

/// 月次収入集計(ホーム画面用)。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyIncomeSummaryDto {
    pub year: i32,
    pub month: u32,
    pub confirmed_total: i64,
    pub planned_total: i64,
}

impl From<MonthlyIncomeSummary> for MonthlyIncomeSummaryDto {
    fn from(value: MonthlyIncomeSummary) -> Self {
        Self {
            year: value.year,
            month: value.month,
            confirmed_total: value.confirmed_total,
            planned_total: value.planned_total,
        }
    }
}

/// 手入力収入追加コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateManualIncomeArgs {
    pub received_on: String,
    pub amount: i64,
    pub source_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 収入編集コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateIncomeArgs {
    pub id: i64,
    pub received_on: String,
    pub amount: i64,
    pub source_name: String,
    pub category_id: i64,
    pub memo: Option<String>,
}

/// 画面に返す定期収入設定。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringIncomeDto {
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
    pub created_at: String,
    pub updated_at: String,
}

impl From<RecurringIncome> for RecurringIncomeDto {
    fn from(value: RecurringIncome) -> Self {
        Self {
            id: value.id,
            name: value.name,
            amount: value.amount,
            day_of_month: value.day_of_month,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            match_keyword: value.match_keyword,
            shift_rule: value.shift_rule,
            is_active: value.is_active,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// 定期収入追加コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRecurringIncomeArgs {
    pub name: String,
    pub amount: i64,
    pub day_of_month: u32,
    pub category_id: i64,
    pub match_keyword: Option<String>,
    pub shift_rule: String,
}

/// 定期収入編集コマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRecurringIncomeArgs {
    pub id: i64,
    pub name: String,
    pub amount: i64,
    pub day_of_month: u32,
    pub category_id: i64,
    pub match_keyword: Option<String>,
    pub shift_rule: String,
}

/// 画面に返す銀行口座情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankAccountDto {
    pub id: i64,
    pub name: String,
    pub last_balance: Option<i64>,
    pub last_balance_on: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<BankAccount> for BankAccountDto {
    fn from(value: BankAccount) -> Self {
        Self {
            id: value.id,
            name: value.name,
            last_balance: value.last_balance,
            last_balance_on: value.last_balance_on.map(format_date),
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// CSV プレビューの戻り値。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankCsvPreviewDto {
    pub file_name: String,
    pub total_row_count: usize,
    pub new_row_count: usize,
    pub duplicate_row_count: usize,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub deposit_count: usize,
    pub deposit_total: i64,
    pub withdrawal_count: usize,
    pub withdrawal_total: i64,
    pub has_balance_column: bool,
    pub latest_balance: Option<i64>,
    pub latest_balance_on: Option<String>,
}

impl From<BankCsvPreview> for BankCsvPreviewDto {
    fn from(value: BankCsvPreview) -> Self {
        Self {
            file_name: value.file_name,
            total_row_count: value.total_row_count,
            new_row_count: value.new_row_count,
            duplicate_row_count: value.duplicate_row_count,
            period_start: value.period_start.map(format_date),
            period_end: value.period_end.map(format_date),
            deposit_count: value.deposit_count,
            deposit_total: value.deposit_total,
            withdrawal_count: value.withdrawal_count,
            withdrawal_total: value.withdrawal_total,
            has_balance_column: value.has_balance_column,
            latest_balance: value.latest_balance,
            latest_balance_on: value.latest_balance_on.map(format_date),
        }
    }
}

/// CSV 本取り込み結果の戻り値。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BankImportResultDto {
    pub import_id: i64,
    pub inserted_row_count: usize,
    pub skipped_row_count: usize,
    pub matched_planned_count: usize,
    pub rule_income_count: usize,
    pub rule_ignored_count: usize,
    pub confirmed_income_count: usize,
    pub pending_deposit_count: usize,
    pub updated_balance: Option<i64>,
    pub updated_balance_on: Option<String>,
}

impl From<BankImportResult> for BankImportResultDto {
    fn from(value: BankImportResult) -> Self {
        Self {
            import_id: value.import_id,
            inserted_row_count: value.inserted_row_count,
            skipped_row_count: value.skipped_row_count,
            matched_planned_count: value.matched_planned_count,
            rule_income_count: value.rule_income_count,
            rule_ignored_count: value.rule_ignored_count,
            confirmed_income_count: value.confirmed_income_count,
            pending_deposit_count: value.pending_deposit_count,
            updated_balance: value.updated_balance,
            updated_balance_on: value.updated_balance_on.map(format_date),
        }
    }
}

/// 未確認の入金明細。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingDepositDto {
    pub id: i64,
    pub bank_account_id: i64,
    pub bank_account_name: String,
    pub transacted_on: String,
    pub amount: i64,
    pub description: String,
    pub description_normalized: String,
    pub balance: Option<i64>,
}

impl From<PendingDeposit> for PendingDepositDto {
    fn from(value: PendingDeposit) -> Self {
        Self {
            id: value.id,
            bank_account_id: value.bank_account_id,
            bank_account_name: value.bank_account_name,
            transacted_on: format_date(value.transacted_on),
            amount: value.amount,
            description: value.description,
            description_normalized: value.description_normalized,
            balance: value.balance,
        }
    }
}

/// 未確認入金を収入にするコマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveDepositAsIncomeArgs {
    pub bank_transaction_id: i64,
    pub category_id: i64,
    pub source_name: Option<String>,
    pub memo: Option<String>,
    pub save_rule: bool,
}

/// 未確認入金を「収入ではない」にするコマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveDepositAsIgnoredArgs {
    pub bank_transaction_id: i64,
    pub save_rule: bool,
}

/// 指定パスの CSV ファイルを 10MB 上限付きで読み込む。
fn read_bank_csv_file(file_path: &str) -> Result<(String, Vec<u8>), String> {
    let trimmed = file_path.trim();
    if trimmed.is_empty() {
        return Err("ファイルが選択されていません。".to_string());
    }

    let path = Path::new(trimmed);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "ファイル名を取得できませんでした。".to_string())?;

    let file =
        File::open(path).map_err(|_| "選択された CSV ファイルを開けませんでした。".to_string())?;

    let metadata = file
        .metadata()
        .map_err(|_| "選択された CSV ファイルの情報を取得できませんでした。".to_string())?;
    if !metadata.is_file() {
        return Err("CSV ファイルを選択してください。".to_string());
    }
    if metadata.len() > MAX_BANK_CSV_BYTES as u64 {
        return Err("ファイルサイズが上限(10MB)を超えています。".to_string());
    }

    let mut buffer = Vec::new();
    let limit = (MAX_BANK_CSV_BYTES as u64) + 1;
    file.take(limit)
        .read_to_end(&mut buffer)
        .map_err(|_| "選択された CSV ファイルを読み込めませんでした。".to_string())?;

    if buffer.len() > MAX_BANK_CSV_BYTES {
        return Err("ファイルサイズが上限(10MB)を超えています。".to_string());
    }

    Ok((file_name, buffer))
}

/// 今月と来月の定期収入の予定を生成し、作成件数を返す。
#[tauri::command]
pub async fn ensure_planned_incomes(
    state: State<'_, AppState>,
    as_of: Option<String>,
) -> Result<usize, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    income::ensure_planned_incomes_for_current_and_next_month(&state.pool, base_date)
        .await
        .map_err(|err| err.user_message())
}

/// 指定した月の収入一覧と確定・予定合計を取得する。
#[tauri::command]
pub async fn list_monthly_incomes(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<MonthlyIncomesDto, String> {
    let monthly = income::list_monthly_incomes(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(MonthlyIncomesDto::from(monthly))
}

/// 指定した月の収入集計(確定・予定合計)を取得する。
#[tauri::command]
pub async fn monthly_income_summary(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<MonthlyIncomeSummaryDto, String> {
    let summary = income::monthly_income_summary(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(MonthlyIncomeSummaryDto::from(summary))
}

/// 手入力の収入を追加する。
#[tauri::command]
pub async fn create_manual_income(
    state: State<'_, AppState>,
    input: CreateManualIncomeArgs,
) -> Result<IncomeDto, String> {
    let received_on = parse_date_input(&input.received_on).map_err(|err| err.user_message())?;
    let created = income::create_manual_income(
        &state.pool,
        CreateManualIncomeInput {
            received_on,
            amount: input.amount,
            source_name: input.source_name,
            category_id: input.category_id,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(IncomeDto::from(created))
}

/// 収入明細を更新する。
#[tauri::command]
pub async fn update_income(
    state: State<'_, AppState>,
    input: UpdateIncomeArgs,
) -> Result<IncomeDto, String> {
    let received_on = parse_date_input(&input.received_on).map_err(|err| err.user_message())?;
    let updated = income::update_income(
        &state.pool,
        UpdateIncomeInput {
            id: input.id,
            received_on,
            amount: input.amount,
            source_name: input.source_name,
            category_id: input.category_id,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(IncomeDto::from(updated))
}

/// 収入明細を取り消す(論理削除)。
#[tauri::command]
pub async fn discard_income(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    income::discard_income(&state.pool, id)
        .await
        .map_err(|err| err.user_message())?;
    Ok(())
}

/// 定期収入一覧を取得する。
#[tauri::command]
pub async fn list_recurring_incomes(
    state: State<'_, AppState>,
    include_inactive: Option<bool>,
) -> Result<Vec<RecurringIncomeDto>, String> {
    let items = income::list_recurring_incomes(&state.pool, include_inactive.unwrap_or(false))
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(RecurringIncomeDto::from).collect())
}

/// 定期収入を追加する。
#[tauri::command]
pub async fn create_recurring_income(
    state: State<'_, AppState>,
    input: CreateRecurringIncomeArgs,
) -> Result<RecurringIncomeDto, String> {
    let shift_rule =
        BusinessDayShiftRule::parse_input(&input.shift_rule).map_err(|err| err.user_message())?;
    let created = income::create_recurring_income(
        &state.pool,
        CreateRecurringIncomeInput {
            name: input.name,
            amount: input.amount,
            day_of_month: input.day_of_month,
            category_id: input.category_id,
            match_keyword: input.match_keyword,
            shift_rule,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(RecurringIncomeDto::from(created))
}

/// 定期収入を更新する。
#[tauri::command]
pub async fn update_recurring_income(
    state: State<'_, AppState>,
    input: UpdateRecurringIncomeArgs,
) -> Result<RecurringIncomeDto, String> {
    let shift_rule =
        BusinessDayShiftRule::parse_input(&input.shift_rule).map_err(|err| err.user_message())?;
    let updated = income::update_recurring_income(
        &state.pool,
        UpdateRecurringIncomeInput {
            id: input.id,
            name: input.name,
            amount: input.amount,
            day_of_month: input.day_of_month,
            category_id: input.category_id,
            match_keyword: input.match_keyword,
            shift_rule,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(RecurringIncomeDto::from(updated))
}

/// 定期収入の有効/無効を切り替える。
#[tauri::command]
pub async fn set_recurring_income_active(
    state: State<'_, AppState>,
    id: i64,
    is_active: bool,
) -> Result<RecurringIncomeDto, String> {
    let updated = income::set_recurring_income_active(&state.pool, id, is_active)
        .await
        .map_err(|err| err.user_message())?;
    Ok(RecurringIncomeDto::from(updated))
}

/// 既定の銀行口座(ゆうちょ銀行)を取得する。
#[tauri::command]
pub async fn get_default_bank_account(
    state: State<'_, AppState>,
) -> Result<BankAccountDto, String> {
    let account = bank_import::get_default_bank_account(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(BankAccountDto::from(account))
}

/// 銀行 CSV を仮読み込み(プレビュー)する。
#[tauri::command]
pub async fn preview_bank_csv(
    state: State<'_, AppState>,
    file_path: String,
    bank_account_id: Option<i64>,
) -> Result<BankCsvPreviewDto, String> {
    let (file_name, bytes) = read_bank_csv_file(&file_path)?;
    let account_id = match bank_account_id {
        Some(id) => id,
        None => {
            bank_import::get_default_bank_account(&state.pool)
                .await
                .map_err(|err| err.user_message())?
                .id
        }
    };
    let preview = bank_import::preview_bank_csv(&state.pool, account_id, &file_name, &bytes)
        .await
        .map_err(|err| err.user_message())?;
    Ok(BankCsvPreviewDto::from(preview))
}

/// 銀行 CSV を取り込む。
#[tauri::command]
pub async fn import_bank_csv(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    file_path: String,
    bank_account_id: Option<i64>,
) -> Result<BankImportResultDto, String> {
    let (file_name, bytes) = read_bank_csv_file(&file_path)?;
    let account_id = match bank_account_id {
        Some(id) => id,
        None => {
            bank_import::get_default_bank_account(&state.pool)
                .await
                .map_err(|err| err.user_message())?
                .id
        }
    };
    let result = bank_import::import_bank_csv(&state.pool, account_id, &file_name, &bytes)
        .await
        .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(BankImportResultDto::from(result))
}

/// 未確認の入金一覧を取得する。
#[tauri::command]
pub async fn list_pending_deposits(
    state: State<'_, AppState>,
    bank_account_id: Option<i64>,
) -> Result<Vec<PendingDepositDto>, String> {
    let items = bank_import::list_pending_deposits(&state.pool, bank_account_id)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(PendingDepositDto::from).collect())
}

/// 未確認の入金件数を取得する。
#[tauri::command]
pub async fn count_pending_deposits(state: State<'_, AppState>) -> Result<i64, String> {
    bank_import::count_pending_deposits(&state.pool)
        .await
        .map_err(|err| err.user_message())
}

/// 未確認の入金を「収入にする」。
#[tauri::command]
pub async fn resolve_deposit_as_income(
    state: State<'_, AppState>,
    input: ResolveDepositAsIncomeArgs,
) -> Result<IncomeDto, String> {
    let created = bank_import::resolve_deposit_as_income(
        &state.pool,
        ResolveDepositAsIncomeInput {
            bank_transaction_id: input.bank_transaction_id,
            category_id: input.category_id,
            source_name: input.source_name,
            memo: input.memo,
            save_rule: input.save_rule,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(IncomeDto::from(created))
}

/// 未確認の入金を「収入ではない」にする。
#[tauri::command]
pub async fn resolve_deposit_as_ignored(
    state: State<'_, AppState>,
    input: ResolveDepositAsIgnoredArgs,
) -> Result<(), String> {
    bank_import::resolve_deposit_as_ignored(&state.pool, input.bank_transaction_id, input.save_rule)
        .await
        .map_err(|err| err.user_message())
}

/// 取り込み待ちの銀行 CSV DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingBankCsvImportDto {
    pub id: i64,
    pub bank_account_id: i64,
    pub found_by: BankCsvFoundBy,
    pub created_at: String,
    pub preview: BankCsvPreviewDto,
}

impl From<PendingBankCsvImport> for PendingBankCsvImportDto {
    fn from(value: PendingBankCsvImport) -> Self {
        Self {
            id: value.id,
            bank_account_id: value.bank_account_id,
            found_by: value.found_by,
            created_at: format_datetime(value.created_at),
            preview: BankCsvPreviewDto::from(value.preview),
        }
    }
}

/// 取り込み待ちの銀行 CSV 一覧を取得する。
#[tauri::command]
pub async fn list_pending_bank_csv_imports(
    state: State<'_, AppState>,
) -> Result<Vec<PendingBankCsvImportDto>, String> {
    let items = bank_import::list_pending_bank_csv_imports(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items
        .into_iter()
        .map(PendingBankCsvImportDto::from)
        .collect())
}

/// 取り込み待ちの銀行 CSV を本取り込みする。
#[tauri::command]
pub async fn commit_pending_bank_csv_import(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    pending_import_id: i64,
) -> Result<BankImportResultDto, String> {
    let result = bank_import::commit_pending_bank_csv_import(&state.pool, pending_import_id)
        .await
        .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(BankImportResultDto::from(result))
}

/// 取り込み待ちの銀行 CSV を取り消す。
#[tauri::command]
pub async fn cancel_pending_bank_csv_import(
    state: State<'_, AppState>,
    pending_import_id: i64,
) -> Result<(), String> {
    bank_import::cancel_pending_bank_csv_import(&state.pool, pending_import_id)
        .await
        .map_err(|err| err.user_message())
}

/// 取り込み待ちのカード明細 CSV DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCardCsvImportDto {
    pub id: i64,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub issuer: CardIssuer,
    pub file_name: String,
    pub found_by: CardCsvFoundBy,
    pub row_count: usize,
    pub total_amount: i64,
    pub skipped_row_count: usize,
    pub non_positive_row_count: usize,
    pub already_recorded_count: usize,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub created_at: String,
}

impl From<PendingCardCsvImport> for PendingCardCsvImportDto {
    fn from(value: PendingCardCsvImport) -> Self {
        Self {
            id: value.id,
            card_id: value.card_id,
            card_name: value.card_name,
            issuer: value.issuer,
            file_name: value.file_name,
            found_by: value.found_by,
            row_count: value.row_count,
            total_amount: value.total_amount,
            skipped_row_count: value.skipped_row_count,
            non_positive_row_count: value.non_positive_row_count,
            already_recorded_count: value.already_recorded_count,
            period_start: value.period_start.map(format_date),
            period_end: value.period_end.map(format_date),
            created_at: format_datetime(value.created_at),
        }
    }
}

/// カード明細 CSV 本取り込み結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardCsvCommitResultDto {
    pub import_id: i64,
    pub card_id: i64,
    pub confirmed_count: usize,
    pub matched_manual_count: usize,
    pub already_recorded_count: usize,
    pub created_confirmed_count: usize,
    pub created_needs_review_csv_only_count: usize,
    pub marked_needs_review_email_only_count: usize,
}

impl From<CardCsvCommitResult> for CardCsvCommitResultDto {
    fn from(value: CardCsvCommitResult) -> Self {
        Self {
            import_id: value.import_id,
            card_id: value.card_id,
            confirmed_count: value.confirmed_count,
            matched_manual_count: value.matched_manual_count,
            already_recorded_count: value.already_recorded_count,
            created_confirmed_count: value.created_confirmed_count,
            created_needs_review_csv_only_count: value.created_needs_review_csv_only_count,
            marked_needs_review_email_only_count: value.marked_needs_review_email_only_count,
        }
    }
}

/// カード明細 CSV ファイルを取り込み待ち(`PENDING`)として保存しプレビューを返す。
#[tauri::command]
pub async fn stage_card_csv(
    state: State<'_, AppState>,
    file_path: String,
) -> Result<PendingCardCsvImportDto, String> {
    let (file_name, bytes) = read_bank_csv_file(&file_path)?;
    let staged =
        card_import::stage_card_csv(&state.pool, &file_name, &bytes, CardCsvFoundBy::Manual)
            .await
            .map_err(|err| err.user_message())?;
    Ok(PendingCardCsvImportDto::from(staged))
}

/// 取り込み待ちのカード明細 CSV 一覧を取得する。
#[tauri::command]
pub async fn list_pending_card_csv_imports(
    state: State<'_, AppState>,
) -> Result<Vec<PendingCardCsvImportDto>, String> {
    let items = card_import::list_pending_card_csv_imports(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items
        .into_iter()
        .map(PendingCardCsvImportDto::from)
        .collect())
}

/// 取り込み待ちカード CSV について、選択したカードでの既取り込み推定件数を返す。
#[tauri::command]
pub async fn estimate_card_csv_already_recorded(
    state: State<'_, AppState>,
    import_id: i64,
    card_id: i64,
) -> Result<usize, String> {
    card_import::estimate_already_recorded_for_card(&state.pool, import_id, card_id)
        .await
        .map_err(|err| err.user_message())
}

/// 取り込み待ちのカード明細 CSV を本取り込み(突き合わせ反映)する。
#[tauri::command]
pub async fn commit_card_csv_import(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    import_id: i64,
    card_id: i64,
) -> Result<CardCsvCommitResultDto, String> {
    let result = card_import::commit_card_csv_import(&state.pool, import_id, card_id)
        .await
        .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(CardCsvCommitResultDto::from(result))
}

/// 取り込み待ちのカード明細 CSV を取り消す。
#[tauri::command]
pub async fn cancel_card_csv_import(
    state: State<'_, AppState>,
    import_id: i64,
) -> Result<(), String> {
    card_import::cancel_card_csv_import(&state.pool, import_id)
        .await
        .map_err(|err| err.user_message())
}

/// フォルダ監視設定 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchSettingsDto {
    pub enabled: bool,
    pub folder_path: Option<String>,
    pub default_folder_candidate: Option<String>,
    pub is_running: bool,
}

fn default_download_folder(app: &tauri::AppHandle) -> Option<String> {
    app.path()
        .download_dir()
        .ok()
        .and_then(|p| p.to_str().map(ToString::to_string))
}

/// フォルダ監視の現在の設定と稼働状態を取得する。
#[tauri::command]
pub async fn get_watch_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<WatchSettingsDto, String> {
    let settings = watch::get_watch_settings(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    let is_running = state.watcher.is_running().await;
    Ok(WatchSettingsDto {
        enabled: settings.enabled,
        folder_path: settings.folder_path,
        default_folder_candidate: default_download_folder(&app),
        is_running,
    })
}

/// フォルダ監視の設定を更新し、監視タスクを即座に開始または停止する。
#[tauri::command]
pub async fn update_watch_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
    folder_path: Option<String>,
) -> Result<WatchSettingsDto, String> {
    if enabled {
        let Some(ref path_str) = folder_path else {
            return Err("監視をオンにするには、監視するフォルダを選んでください。".to_string());
        };
        let path = Path::new(path_str.trim());
        if !path.is_dir() {
            return Err(
                "選択されたフォルダが存在しません。フォルダを選び直してください。".to_string(),
            );
        }
    }

    let saved = watch::save_watch_settings(&state.pool, enabled, folder_path)
        .await
        .map_err(|err| err.user_message())?;

    if let Err(err) = state
        .watcher
        .apply_settings(app.clone(), state.pool.clone(), &saved)
        .await
    {
        // 監視開始に失敗した場合は設定も安全のためオフに戻す
        let _ = watch::save_watch_settings(&state.pool, false, saved.folder_path.clone()).await;
        return Err(err);
    }

    let is_running = state.watcher.is_running().await;
    Ok(WatchSettingsDto {
        enabled: saved.enabled,
        folder_path: saved.folder_path,
        default_folder_candidate: default_download_folder(&app),
        is_running,
    })
}

/// Gmail 同期状態 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailSyncStateDto {
    pub last_synced_at: Option<String>,
    pub sync_start_on: String,
    pub last_error: Option<String>,
    pub last_imported_count: usize,
    pub last_ignored_count: usize,
    pub last_failed_count: usize,
    pub last_no_card_count: usize,
    pub last_transaction_count: usize,
}

impl From<EmailSyncState> for EmailSyncStateDto {
    fn from(value: EmailSyncState) -> Self {
        Self {
            last_synced_at: value.last_synced_at.map(format_datetime),
            sync_start_on: format_date(value.sync_start_on),
            last_error: value.last_error,
            last_imported_count: value.last_imported_count,
            last_ignored_count: value.last_ignored_count,
            last_failed_count: value.last_failed_count,
            last_no_card_count: value.last_no_card_count,
            last_transaction_count: value.last_transaction_count,
        }
    }
}

/// Gmail 即時取り込み実行結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailSyncRunResultDto {
    pub checked_count: usize,
    pub imported_count: usize,
    pub ignored_count: usize,
    pub failed_count: usize,
    pub no_card_count: usize,
    pub transaction_count: usize,
    pub sync_state: EmailSyncStateDto,
}

impl EmailSyncRunResultDto {
    fn from_parts(summary: EmailSyncSummary, state: EmailSyncState) -> Self {
        Self {
            checked_count: summary.checked_count,
            imported_count: summary.imported_count,
            ignored_count: summary.ignored_count,
            failed_count: summary.failed_count,
            no_card_count: summary.no_card_count,
            transaction_count: summary.transaction_count,
            sync_state: EmailSyncStateDto::from(state),
        }
    }
}

/// 解析できなかったメール DTO(本文は含めない)。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedEmailMessageDto {
    pub id: i64,
    pub gmail_message_id: String,
    pub issuer: Option<CardIssuer>,
    pub from_address: String,
    pub subject: String,
    pub received_at: String,
    pub failure_reason: Option<String>,
    pub created_at: String,
}

impl From<FailedEmailMessage> for FailedEmailMessageDto {
    fn from(value: FailedEmailMessage) -> Self {
        Self {
            id: value.id,
            gmail_message_id: value.gmail_message_id,
            issuer: value.issuer,
            from_address: value.from_address,
            subject: value.subject,
            received_at: format_datetime(value.received_at),
            failure_reason: value.failure_reason,
            created_at: format_datetime(value.created_at),
        }
    }
}

/// Google OAuth クライアント ID とシークレットを保存する。
#[tauri::command]
pub async fn save_gmail_credentials(
    state: State<'_, AppState>,
    client_id: String,
    client_secret: Option<String>,
) -> Result<GmailStatus, String> {
    state
        .gmail
        .save_credentials(&state.pool, &client_id, client_secret.as_deref())
        .await
}

/// Google OAuth (PKCE + ループバック) でブラウザ同意を行い Gmail に接続する。
#[tauri::command]
pub async fn connect_gmail(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<GmailStatus, String> {
    state.gmail.connect(&app, &state.pool).await
}

/// 現在の Gmail 接続状態を取得する。
#[tauri::command]
pub async fn get_gmail_status(state: State<'_, AppState>) -> Result<GmailStatus, String> {
    state.gmail.status(&state.pool).await
}

/// Gmail メール取り込みの開始日を更新する。
#[tauri::command]
pub async fn update_gmail_sync_start_on(
    state: State<'_, AppState>,
    sync_start_on: String,
) -> Result<EmailSyncStateDto, String> {
    let parsed = parse_date_input(&sync_start_on).map_err(|err| err.user_message())?;
    let updated = email_import::set_email_sync_start_on(&state.pool, parsed)
        .await
        .map_err(|err| err.user_message())?;
    Ok(EmailSyncStateDto::from(updated))
}

/// Gmail から利用通知メールを今すぐ取り込む。
#[tauri::command]
pub async fn sync_gmail_now(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<EmailSyncRunResultDto, String> {
    let (summary, sync_state) = state.gmail.sync_now(&app, &state.pool).await?;
    Ok(EmailSyncRunResultDto::from_parts(summary, sync_state))
}

/// 最後の Gmail 取り込み結果と同期設定を取得する。
#[tauri::command]
pub async fn get_gmail_sync_state(state: State<'_, AppState>) -> Result<EmailSyncStateDto, String> {
    let sync_state = email_import::get_email_sync_state(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(EmailSyncStateDto::from(sync_state))
}

/// 解析できなかったメールの一覧を取得する(本文は含めない)。
#[tauri::command]
pub async fn list_failed_email_messages(
    state: State<'_, AppState>,
) -> Result<Vec<FailedEmailMessageDto>, String> {
    let items = email_import::list_failed_email_messages(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(FailedEmailMessageDto::from).collect())
}

/// Gmail 連携を切断し、キーチェーンのトークン削除と Google 側への失効依頼を行う。
#[tauri::command]
pub async fn disconnect_gmail(state: State<'_, AppState>) -> Result<GmailStatus, String> {
    state.gmail.disconnect(&state.pool).await
}

// ============================================================
// 機能6: 可視化(分析画面)向け集計・設定コマンド
// ============================================================

/// 1か月分の収支内訳 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyBalancePeriodDto {
    pub year: i32,
    pub month: u32,
    pub confirmed_income: i64,
    pub planned_income: i64,
    pub total_income: i64,
    pub confirmed_expense: i64,
    pub provisional_expense: i64,
    pub loan_repayment: i64,
    pub total_expense: i64,
    pub needs_review_expense: i64,
    pub needs_review_count: i64,
    pub balance: i64,
}

impl From<MonthlyBalancePeriod> for MonthlyBalancePeriodDto {
    fn from(value: MonthlyBalancePeriod) -> Self {
        Self {
            year: value.year,
            month: value.month,
            confirmed_income: value.confirmed_income,
            planned_income: value.planned_income,
            total_income: value.total_income,
            confirmed_expense: value.confirmed_expense,
            provisional_expense: value.provisional_expense,
            loan_repayment: value.loan_repayment,
            total_expense: value.total_expense,
            needs_review_expense: value.needs_review_expense,
            needs_review_count: value.needs_review_count,
            balance: value.balance,
        }
    }
}

/// 指定月と前月の収支サマリー DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyBalanceSummaryDto {
    pub current: MonthlyBalancePeriodDto,
    pub previous: MonthlyBalancePeriodDto,
    pub income_diff: i64,
    pub income_change_rate: Option<f64>,
    pub expense_diff: i64,
    pub expense_change_rate: Option<f64>,
    pub balance_diff: i64,
    pub balance_change_rate: Option<f64>,
}

impl From<MonthlyBalanceSummary> for MonthlyBalanceSummaryDto {
    fn from(value: MonthlyBalanceSummary) -> Self {
        Self {
            current: MonthlyBalancePeriodDto::from(value.current),
            previous: MonthlyBalancePeriodDto::from(value.previous),
            income_diff: value.income_diff,
            income_change_rate: value.income_change_rate,
            expense_diff: value.expense_diff,
            expense_change_rate: value.expense_change_rate,
            balance_diff: value.balance_diff,
            balance_change_rate: value.balance_change_rate,
        }
    }
}

/// 月ごとの推移 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyTrendPointDto {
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

impl From<MonthlyTrendPoint> for MonthlyTrendPointDto {
    fn from(value: MonthlyTrendPoint) -> Self {
        Self {
            year: value.year,
            month: value.month,
            year_month: value.year_month,
            confirmed_income: value.confirmed_income,
            planned_income: value.planned_income,
            total_income: value.total_income,
            confirmed_expense: value.confirmed_expense,
            provisional_expense: value.provisional_expense,
            loan_repayment: value.loan_repayment,
            total_expense: value.total_expense,
            needs_review_expense: value.needs_review_expense,
            balance: value.balance,
        }
    }
}

/// カテゴリ別支出項目 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryBreakdownItemDto {
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: String,
    pub amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub loan_amount: i64,
    pub share: f64,
    pub previous_amount: i64,
    pub diff: i64,
    pub change_rate: Option<f64>,
}

impl From<CategoryBreakdownItem> for CategoryBreakdownItemDto {
    fn from(value: CategoryBreakdownItem) -> Self {
        Self {
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            amount: value.amount,
            confirmed_amount: value.confirmed_amount,
            provisional_amount: value.provisional_amount,
            loan_amount: value.loan_amount,
            share: value.share,
            previous_amount: value.previous_amount,
            diff: value.diff,
            change_rate: value.change_rate,
        }
    }
}

/// カテゴリ別支出集計 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryBreakdownDto {
    pub year: i32,
    pub month: u32,
    pub total_amount: i64,
    pub previous_total_amount: i64,
    pub items: Vec<CategoryBreakdownItemDto>,
}

impl From<CategoryBreakdown> for CategoryBreakdownDto {
    fn from(value: CategoryBreakdown) -> Self {
        Self {
            year: value.year,
            month: value.month,
            total_amount: value.total_amount,
            previous_total_amount: value.previous_total_amount,
            items: value
                .items
                .into_iter()
                .map(CategoryBreakdownItemDto::from)
                .collect(),
        }
    }
}

/// 支払方法別支出項目 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentMethodBreakdownItemDto {
    pub key: String,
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

impl From<PaymentMethodBreakdownItem> for PaymentMethodBreakdownItemDto {
    fn from(value: PaymentMethodBreakdownItem) -> Self {
        Self {
            key: value.key,
            label: value.label,
            payment_method: value.payment_method,
            card_id: value.card_id,
            amount: value.amount,
            confirmed_amount: value.confirmed_amount,
            provisional_amount: value.provisional_amount,
            loan_amount: value.loan_amount,
            count: value.count,
            share: value.share,
        }
    }
}

/// 支払方法別支出集計 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentMethodBreakdownDto {
    pub year: i32,
    pub month: u32,
    pub total_amount: i64,
    pub items: Vec<PaymentMethodBreakdownItemDto>,
}

impl From<PaymentMethodBreakdown> for PaymentMethodBreakdownDto {
    fn from(value: PaymentMethodBreakdown) -> Self {
        Self {
            year: value.year,
            month: value.month,
            total_amount: value.total_amount,
            items: value
                .items
                .into_iter()
                .map(PaymentMethodBreakdownItemDto::from)
                .collect(),
        }
    }
}

/// 少額の支払いの設定 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmallExpenseSettingsDto {
    pub threshold: i64,
    pub category_ids: Vec<i64>,
}

impl From<SmallExpenseSettings> for SmallExpenseSettingsDto {
    fn from(value: SmallExpenseSettings) -> Self {
        Self {
            threshold: value.threshold,
            category_ids: value.category_ids,
        }
    }
}

/// 少額の支払いの対象カテゴリ DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmallExpenseTargetCategoryDto {
    pub id: i64,
    pub name: String,
    pub color: String,
}

impl From<SmallExpenseTargetCategory> for SmallExpenseTargetCategoryDto {
    fn from(value: SmallExpenseTargetCategory) -> Self {
        Self {
            id: value.id,
            name: value.name,
            color: value.color,
        }
    }
}

/// 少額の支払いのカテゴリ別内訳 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmallExpenseCategoryItemDto {
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub count: i64,
    pub total_amount: i64,
}

impl From<SmallExpenseCategoryItem> for SmallExpenseCategoryItemDto {
    fn from(value: SmallExpenseCategoryItem) -> Self {
        Self {
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            count: value.count,
            total_amount: value.total_amount,
        }
    }
}

/// 少額の支払い集計 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmallExpenseSummaryDto {
    pub year: i32,
    pub month: u32,
    pub threshold: i64,
    pub target_categories: Vec<SmallExpenseTargetCategoryDto>,
    pub total_count: i64,
    pub total_amount: i64,
    pub by_category: Vec<SmallExpenseCategoryItemDto>,
}

impl From<SmallExpenseSummary> for SmallExpenseSummaryDto {
    fn from(value: SmallExpenseSummary) -> Self {
        Self {
            year: value.year,
            month: value.month,
            threshold: value.threshold,
            target_categories: value
                .target_categories
                .into_iter()
                .map(SmallExpenseTargetCategoryDto::from)
                .collect(),
            total_count: value.total_count,
            total_amount: value.total_amount,
            by_category: value
                .by_category
                .into_iter()
                .map(SmallExpenseCategoryItemDto::from)
                .collect(),
        }
    }
}

/// 指定月と前月の収支サマリーを取得する。
#[tauri::command]
pub async fn get_monthly_balance_summary(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<MonthlyBalanceSummaryDto, String> {
    let summary = analytics::get_monthly_balance_summary(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(MonthlyBalanceSummaryDto::from(summary))
}

/// 指定月までの N か月(6 または 12)の月次推移を取得する。
#[tauri::command]
pub async fn get_monthly_trend(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
    months: u32,
) -> Result<Vec<MonthlyTrendPointDto>, String> {
    let points = analytics::get_monthly_trend(&state.pool, year, month, months)
        .await
        .map_err(|err| err.user_message())?;
    Ok(points.into_iter().map(MonthlyTrendPointDto::from).collect())
}

/// 指定月のカテゴリ別支出(前月比つき)を取得する。
#[tauri::command]
pub async fn get_category_breakdown(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<CategoryBreakdownDto, String> {
    let breakdown = analytics::get_category_breakdown(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(CategoryBreakdownDto::from(breakdown))
}

/// 指定月の支払方法別支出を取得する。
#[tauri::command]
pub async fn get_payment_method_breakdown(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<PaymentMethodBreakdownDto, String> {
    let breakdown = analytics::get_payment_method_breakdown(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(PaymentMethodBreakdownDto::from(breakdown))
}

/// 指定月の少額の支払いを取得する。
#[tauri::command]
pub async fn get_small_expense_summary(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<SmallExpenseSummaryDto, String> {
    let summary = analytics::get_small_expense_summary(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(SmallExpenseSummaryDto::from(summary))
}

/// 少額の支払いの設定を取得する。
#[tauri::command]
pub async fn get_small_expense_settings(
    state: State<'_, AppState>,
) -> Result<SmallExpenseSettingsDto, String> {
    let settings = analytics::get_small_expense_settings(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(SmallExpenseSettingsDto::from(settings))
}

/// 少額の支払いの設定を保存する。
#[tauri::command]
pub async fn update_small_expense_settings(
    state: State<'_, AppState>,
    threshold: i64,
    category_ids: Vec<i64>,
) -> Result<SmallExpenseSettingsDto, String> {
    let settings = analytics::update_small_expense_settings(&state.pool, threshold, category_ids)
        .await
        .map_err(|err| err.user_message())?;
    Ok(SmallExpenseSettingsDto::from(settings))
}

// ============================================================
// 機能7: 予算・残高の見通し・引き落とし確認・通知コマンド
// ============================================================

/// 登録済み予算 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetDto {
    pub id: i64,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: Option<String>,
    pub monthly_limit: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl From<Budget> for BudgetDto {
    fn from(value: Budget) -> Self {
        Self {
            id: value.id,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            monthly_limit: value.monthly_limit,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// 予算追加の引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBudgetArgs {
    pub category_id: Option<i64>,
    pub monthly_limit: i64,
}

/// 予算更新の引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBudgetArgs {
    pub id: i64,
    pub monthly_limit: i64,
}

/// 予算進捗の 1 項目 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetProgressItemDto {
    pub budget_id: i64,
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: Option<String>,
    pub monthly_limit: i64,
    pub spent_amount: i64,
    pub remaining_amount: i64,
    pub usage_rate: f64,
    pub status: BudgetUsageStatus,
}

impl From<BudgetProgressItem> for BudgetProgressItemDto {
    fn from(value: BudgetProgressItem) -> Self {
        Self {
            budget_id: value.budget_id,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            monthly_limit: value.monthly_limit,
            spent_amount: value.spent_amount,
            remaining_amount: value.remaining_amount,
            usage_rate: value.usage_rate,
            status: value.status,
        }
    }
}

/// 指定月の予算進捗一覧 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyBudgetProgressDto {
    pub year: i32,
    pub month: u32,
    pub items: Vec<BudgetProgressItemDto>,
}

impl From<MonthlyBudgetProgress> for MonthlyBudgetProgressDto {
    fn from(value: MonthlyBudgetProgress) -> Self {
        Self {
            year: value.year,
            month: value.month,
            items: value
                .items
                .into_iter()
                .map(BudgetProgressItemDto::from)
                .collect(),
        }
    }
}

/// 残高の見通しイベント DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForecastEventDto {
    pub date: String,
    pub scheduled_date: Option<String>,
    pub is_shifted: bool,
    pub kind: ForecastEventKind,
    pub source_id: i64,
    pub name: String,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub delta: i64,
    pub projected_balance: Option<i64>,
    pub is_shortage: bool,
    pub installment_number: Option<u32>,
    pub payment_count: Option<u32>,
}

impl From<ForecastEvent> for ForecastEventDto {
    fn from(value: ForecastEvent) -> Self {
        let is_shifted = value
            .scheduled_date
            .is_some_and(|scheduled| scheduled != value.date);
        Self {
            date: format_date(value.date),
            scheduled_date: value.scheduled_date.map(format_date),
            is_shifted,
            kind: value.kind,
            source_id: value.source_id,
            name: value.name,
            card_id: value.card_id,
            card_name: value.card_name,
            delta: value.delta,
            projected_balance: value.projected_balance,
            is_shortage: value.is_shortage,
            installment_number: value.installment_number,
            payment_count: value.payment_count,
        }
    }
}

/// 最初の残高不足情報 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceShortageDto {
    pub date: String,
    pub payment_kind: UpcomingPaymentKind,
    pub source_id: i64,
    pub payment_name: String,
    pub card_id: Option<i64>,
    pub payment_amount: i64,
    pub balance_after: i64,
    pub shortage_amount: i64,
}

impl From<BalanceShortage> for BalanceShortageDto {
    fn from(value: BalanceShortage) -> Self {
        Self {
            date: format_date(value.date),
            payment_kind: value.payment_kind,
            source_id: value.source_id,
            payment_name: value.payment_name,
            card_id: value.card_id,
            payment_amount: value.payment_amount,
            balance_after: value.balance_after,
            shortage_amount: value.shortage_amount,
        }
    }
}

/// 残高の見通し全体 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceForecastDto {
    pub as_of: String,
    pub horizon_days: i64,
    pub end_date: String,
    pub bank_account_id: i64,
    pub bank_account_name: String,
    pub current_balance: Option<i64>,
    pub balance_on: Option<String>,
    pub balance_age_days: Option<i64>,
    pub reliability: BalanceReliability,
    pub events: Vec<ForecastEventDto>,
    pub first_shortage: Option<BalanceShortageDto>,
    pub lowest_balance: Option<i64>,
    pub ending_balance: Option<i64>,
}

impl From<BalanceForecast> for BalanceForecastDto {
    fn from(value: BalanceForecast) -> Self {
        Self {
            as_of: format_date(value.as_of),
            horizon_days: value.horizon_days,
            end_date: format_date(value.end_date),
            bank_account_id: value.bank_account_id,
            bank_account_name: value.bank_account_name,
            current_balance: value.current_balance,
            balance_on: value.balance_on.map(format_date),
            balance_age_days: value.balance_age_days,
            reliability: value.reliability,
            events: value
                .events
                .into_iter()
                .map(ForecastEventDto::from)
                .collect(),
            first_shortage: value.first_shortage.map(BalanceShortageDto::from),
            lowest_balance: value.lowest_balance,
            ending_balance: value.ending_balance,
        }
    }
}

/// 引き落とし確認結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WithdrawalCheckItemDto {
    pub card_id: i64,
    pub card_name: String,
    pub keyword: String,
    pub scheduled_payment_on: String,
    pub actual_payment_on: String,
    pub expected_amount: i64,
    pub needs_review_amount: i64,
    pub status: WithdrawalCheckStatus,
    pub actual_amount: Option<i64>,
    pub actual_transacted_on: Option<String>,
    pub bank_transaction_id: Option<i64>,
    pub bank_description: Option<String>,
}

impl From<WithdrawalCheckItem> for WithdrawalCheckItemDto {
    fn from(value: WithdrawalCheckItem) -> Self {
        Self {
            card_id: value.card_id,
            card_name: value.card_name,
            keyword: value.keyword,
            scheduled_payment_on: format_date(value.scheduled_payment_on),
            actual_payment_on: format_date(value.actual_payment_on),
            expected_amount: value.expected_amount,
            needs_review_amount: value.needs_review_amount,
            status: value.status,
            actual_amount: value.actual_amount,
            actual_transacted_on: value.actual_transacted_on.map(format_date),
            bank_transaction_id: value.bank_transaction_id,
            bank_description: value.bank_description,
        }
    }
}

/// 通知 1 件 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertDto {
    pub id: i64,
    pub kind: AlertKind,
    pub severity: AlertSeverity,
    pub title: String,
    pub message: String,
    pub dedupe_key: String,
    pub related_transaction_id: Option<i64>,
    pub related_card_id: Option<i64>,
    pub related_loan_id: Option<i64>,
    pub created_at: String,
    pub read_at: Option<String>,
    pub resolved_at: Option<String>,
    pub notified_at: Option<String>,
}

impl From<Alert> for AlertDto {
    fn from(value: Alert) -> Self {
        Self {
            id: value.id,
            kind: value.kind,
            severity: value.severity,
            title: value.title,
            message: value.message,
            dedupe_key: value.dedupe_key,
            related_transaction_id: value.related_transaction_id,
            related_card_id: value.related_card_id,
            related_loan_id: value.related_loan_id,
            created_at: format_datetime(value.created_at),
            read_at: value.read_at.map(format_datetime),
            resolved_at: value.resolved_at.map(format_datetime),
            notified_at: value.notified_at.map(format_datetime),
        }
    }
}

/// 通知評価実行結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateAlertsResultDto {
    pub created_count: usize,
    pub resolved_count: usize,
    pub unread_count: i64,
}

impl From<EvaluateAlertsResult> for EvaluateAlertsResultDto {
    fn from(value: EvaluateAlertsResult) -> Self {
        Self {
            created_count: value.created_alerts.len(),
            resolved_count: value.resolved_count,
            unread_count: value.unread_count,
        }
    }
}

/// 通知設定 DTO。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationSettingsDto {
    pub os_notifications_enabled: bool,
    pub include_details: bool,
}

impl From<NotificationSettings> for NotificationSettingsDto {
    fn from(value: NotificationSettings) -> Self {
        Self {
            os_notifications_enabled: value.os_notifications_enabled,
            include_details: value.include_details,
        }
    }
}

/// 予算一覧を取得する。
#[tauri::command]
pub async fn list_budgets(state: State<'_, AppState>) -> Result<Vec<BudgetDto>, String> {
    let items = budget::list_budgets(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(BudgetDto::from).collect())
}

/// 予算を追加する。
#[tauri::command]
pub async fn create_budget(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: CreateBudgetArgs,
) -> Result<BudgetDto, String> {
    let created = budget::create_budget(
        &state.pool,
        CreateBudgetInput {
            category_id: input.category_id,
            monthly_limit: input.monthly_limit,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(BudgetDto::from(created))
}

/// 予算を更新する。
#[tauri::command]
pub async fn update_budget(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: UpdateBudgetArgs,
) -> Result<BudgetDto, String> {
    let updated = budget::update_budget(
        &state.pool,
        UpdateBudgetInput {
            id: input.id,
            monthly_limit: input.monthly_limit,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(BudgetDto::from(updated))
}

/// 予算を削除する。
#[tauri::command]
pub async fn delete_budget(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    budget::delete_budget(&state.pool, id)
        .await
        .map_err(|err| err.user_message())
}

/// 指定月の予算ごとの進み具合を取得する。
#[tauri::command]
pub async fn get_monthly_budget_progress(
    state: State<'_, AppState>,
    year: i32,
    month: u32,
) -> Result<MonthlyBudgetProgressDto, String> {
    let progress = budget::get_monthly_budget_progress(&state.pool, year, month)
        .await
        .map_err(|err| err.user_message())?;
    Ok(MonthlyBudgetProgressDto::from(progress))
}

/// 引き落とし前の残高の見通し(既定 60 日)を取得する。
#[tauri::command]
pub async fn get_balance_forecast(
    state: State<'_, AppState>,
    days: Option<i64>,
    as_of: Option<String>,
) -> Result<BalanceForecastDto, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let forecast = forecast::get_balance_forecast(&state.pool, base_date, days)
        .await
        .map_err(|err| err.user_message())?;
    Ok(BalanceForecastDto::from(forecast))
}

/// 過去の引き落とし確認結果の一覧を取得する。
#[tauri::command]
pub async fn list_withdrawal_checks(
    state: State<'_, AppState>,
    as_of: Option<String>,
) -> Result<Vec<WithdrawalCheckItemDto>, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let items = withdrawal_check::check_withdrawals(&state.pool, base_date)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items
        .into_iter()
        .map(WithdrawalCheckItemDto::from)
        .collect())
}

/// カードごとの直近の引き落とし確認結果を取得する。
#[tauri::command]
pub async fn list_latest_card_withdrawal_checks(
    state: State<'_, AppState>,
    as_of: Option<String>,
) -> Result<Vec<WithdrawalCheckItemDto>, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let items = withdrawal_check::list_latest_card_withdrawal_checks(&state.pool, base_date)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items
        .into_iter()
        .map(WithdrawalCheckItemDto::from)
        .collect())
}

/// 絞り込み条件に従って通知一覧を取得する。
#[tauri::command]
pub async fn list_alerts(
    state: State<'_, AppState>,
    filter: Option<String>,
) -> Result<Vec<AlertDto>, String> {
    let parsed_filter = match filter.as_deref() {
        Some(raw) if !raw.trim().is_empty() => {
            AlertFilter::parse_input(raw).map_err(|err| err.user_message())?
        }
        _ => AlertFilter::All,
    };
    let items = alert::list_alerts(&state.pool, parsed_filter)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(AlertDto::from).collect())
}

/// 未読・未解決の通知件数を取得する。
#[tauri::command]
pub async fn count_unread_alerts(state: State<'_, AppState>) -> Result<i64, String> {
    alert::count_unread_alerts(&state.pool)
        .await
        .map_err(|err| err.user_message())
}

/// 通知を既読にする。
#[tauri::command]
pub async fn mark_alert_read(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<AlertDto, String> {
    let updated = alert::mark_alert_read(&state.pool, id)
        .await
        .map_err(|err| err.user_message())?;
    notifications::emit_alerts_updated(&app, &state.pool).await;
    Ok(AlertDto::from(updated))
}

/// 未読・未解決の通知をすべて既読にする。
#[tauri::command]
pub async fn mark_all_alerts_read(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let count = alert::mark_all_alerts_read(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    notifications::emit_alerts_updated(&app, &state.pool).await;
    Ok(count)
}

/// 通知を解決済みにする。
#[tauri::command]
pub async fn resolve_alert(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    id: i64,
) -> Result<AlertDto, String> {
    let updated = alert::resolve_alert(&state.pool, id)
        .await
        .map_err(|err| err.user_message())?;
    notifications::emit_alerts_updated(&app, &state.pool).await;
    Ok(AlertDto::from(updated))
}

/// 通知条件を今すぐ評価し、対象の新規通知について OS 通知を送る。
#[tauri::command]
pub async fn evaluate_alerts_now(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<EvaluateAlertsResultDto, String> {
    let result = notifications::evaluate_and_notify(&app, &state.pool).await?;
    Ok(EvaluateAlertsResultDto::from(result))
}

/// 通知設定を取得する。
#[tauri::command]
pub async fn get_notification_settings(
    state: State<'_, AppState>,
) -> Result<NotificationSettingsDto, String> {
    let settings = alert::get_notification_settings(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(NotificationSettingsDto::from(settings))
}

/// 通知設定を更新する。
#[tauri::command]
pub async fn update_notification_settings(
    state: State<'_, AppState>,
    os_notifications_enabled: bool,
    include_details: bool,
) -> Result<NotificationSettingsDto, String> {
    let updated = alert::update_notification_settings(
        &state.pool,
        NotificationSettings {
            os_notifications_enabled,
            include_details,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(NotificationSettingsDto::from(updated))
}

// ============================================================
// 機能8: 店名→カテゴリ学習ルール & 固定費・サブスク検出コマンド
// ============================================================

/// 店名→カテゴリ分類ルール DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopCategoryRuleDto {
    pub id: i64,
    pub pattern_normalized: String,
    pub match_type: RuleMatchType,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub source: RuleSource,
    pub hit_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

impl From<ShopCategoryRule> for ShopCategoryRuleDto {
    fn from(value: ShopCategoryRule) -> Self {
        Self {
            id: value.id,
            pattern_normalized: value.pattern_normalized,
            match_type: value.match_type,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            source: value.source,
            hit_count: value.hit_count,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// ルール追加の引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCategoryRuleArgs {
    pub pattern: String,
    pub match_type: String,
    pub category_id: i64,
}

/// ルール更新の引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCategoryRuleArgs {
    pub id: i64,
    pub pattern: String,
    pub match_type: String,
    pub category_id: i64,
}

/// 明細のカテゴリ変更(学習・一括更新つき)の引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeExpenseCategoryArgs {
    pub id: i64,
    pub category_id: i64,
    pub learn_rule: bool,
    pub apply_to_past_other: bool,
}

/// 明細のカテゴリ変更結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeExpenseCategoryResultDto {
    pub expense: ExpenseDto,
    pub learned_rule: Option<ShopCategoryRuleDto>,
    pub bulk_updated_count: usize,
}

impl From<ChangeExpenseCategoryResult> for ChangeExpenseCategoryResultDto {
    fn from(value: ChangeExpenseCategoryResult) -> Self {
        Self {
            expense: ExpenseDto::from(value.expense),
            learned_rule: value.learned_rule.map(ShopCategoryRuleDto::from),
            bulk_updated_count: value.bulk_updated_count,
        }
    }
}

/// 検出された定期的な支払い DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringPaymentDto {
    pub shop_key: String,
    pub shop_name: String,
    pub kind: RecurringKind,
    pub category_id: i64,
    pub category_name: String,
    pub category_color: String,
    pub payment_method: PaymentMethod,
    pub card_id: Option<i64>,
    pub card_name: Option<String>,
    pub monthly_average: i64,
    pub annual_estimate: i64,
    pub latest_date: String,
    pub next_expected_on: String,
    pub occurrence_months: usize,
    pub is_new: bool,
    pub is_possibly_stopped: bool,
    pub mark_status: RecurringMarkStatus,
    pub memo: Option<String>,
}

impl From<RecurringPayment> for RecurringPaymentDto {
    fn from(value: RecurringPayment) -> Self {
        Self {
            shop_key: value.shop_key,
            shop_name: value.shop_name,
            kind: value.kind,
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            payment_method: value.payment_method,
            card_id: value.card_id,
            card_name: value.card_name,
            monthly_average: value.monthly_average,
            annual_estimate: value.annual_estimate,
            latest_date: format_date(value.latest_date),
            next_expected_on: format_date(value.next_expected_on),
            occurrence_months: value.occurrence_months,
            is_new: value.is_new,
            is_possibly_stopped: value.is_possibly_stopped,
            mark_status: value.mark_status,
            memo: value.memo,
        }
    }
}

/// 固定費・サブスクの検出結果と集計 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringSummaryDto {
    pub as_of: String,
    pub monthly_total: i64,
    pub annual_total: i64,
    pub cancel_planned_monthly_total: i64,
    pub cancel_planned_annual_total: i64,
    pub active_count: usize,
    pub cancel_planned_count: usize,
    pub items: Vec<RecurringPaymentDto>,
    pub possibly_stopped_items: Vec<RecurringPaymentDto>,
}

impl From<RecurringSummary> for RecurringSummaryDto {
    fn from(value: RecurringSummary) -> Self {
        Self {
            as_of: format_date(value.as_of),
            monthly_total: value.monthly_total,
            annual_total: value.annual_total,
            cancel_planned_monthly_total: value.cancel_planned_monthly_total,
            cancel_planned_annual_total: value.cancel_planned_annual_total,
            active_count: value.active_count,
            cancel_planned_count: value.cancel_planned_count,
            items: value
                .items
                .into_iter()
                .map(RecurringPaymentDto::from)
                .collect(),
            possibly_stopped_items: value
                .possibly_stopped_items
                .into_iter()
                .map(RecurringPaymentDto::from)
                .collect(),
        }
    }
}

/// 固定費マーク DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringMarkDto {
    pub id: i64,
    pub shop_key: String,
    pub status: RecurringMarkStatus,
    pub memo: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<RecurringMark> for RecurringMarkDto {
    fn from(value: RecurringMark) -> Self {
        Self {
            id: value.id,
            shop_key: value.shop_key,
            status: value.status,
            memo: value.memo,
            created_at: format_datetime(value.created_at),
            updated_at: format_datetime(value.updated_at),
        }
    }
}

/// 固定費マーク保存の引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertRecurringMarkArgs {
    pub shop_key: String,
    pub status: String,
    pub memo: Option<String>,
}

/// 店名→カテゴリのルール一覧を取得する。
#[tauri::command]
pub async fn list_category_rules(
    state: State<'_, AppState>,
) -> Result<Vec<ShopCategoryRuleDto>, String> {
    let items = category_rule::list_category_rules(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(items.into_iter().map(ShopCategoryRuleDto::from).collect())
}

/// 店名→カテゴリのルールを追加する(手動)。
#[tauri::command]
pub async fn create_category_rule(
    state: State<'_, AppState>,
    input: CreateCategoryRuleArgs,
) -> Result<ShopCategoryRuleDto, String> {
    let match_type = RuleMatchType::parse_input(&input.match_type).map_err(|e| e.user_message())?;
    let created = category_rule::create_category_rule(
        &state.pool,
        CreateCategoryRuleInput {
            pattern: input.pattern,
            match_type,
            category_id: input.category_id,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(ShopCategoryRuleDto::from(created))
}

/// 店名→カテゴリのルールを更新する。
#[tauri::command]
pub async fn update_category_rule(
    state: State<'_, AppState>,
    input: UpdateCategoryRuleArgs,
) -> Result<ShopCategoryRuleDto, String> {
    let match_type = RuleMatchType::parse_input(&input.match_type).map_err(|e| e.user_message())?;
    let updated = category_rule::update_category_rule(
        &state.pool,
        UpdateCategoryRuleInput {
            id: input.id,
            pattern: input.pattern,
            match_type,
            category_id: input.category_id,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(ShopCategoryRuleDto::from(updated))
}

/// 店名→カテゴリのルールを削除する。
#[tauri::command]
pub async fn delete_category_rule(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    category_rule::delete_category_rule(&state.pool, id)
        .await
        .map_err(|err| err.user_message())
}

/// 手入力フォーム向けに、店名からカテゴリの候補を返す(`hit_count` は増やさない)。
#[tauri::command]
pub async fn suggest_category_for_shop(
    state: State<'_, AppState>,
    shop_name: String,
) -> Result<Option<ShopCategoryRuleDto>, String> {
    let matched = category_rule::suggest_category_for_shop(&state.pool, &shop_name)
        .await
        .map_err(|err| err.user_message())?;
    Ok(matched.map(ShopCategoryRuleDto::from))
}

/// 明細のカテゴリを変更し、必要に応じて学習・過去「その他」明細の一括更新を行う。
#[tauri::command]
pub async fn change_expense_category(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: ChangeExpenseCategoryArgs,
) -> Result<ChangeExpenseCategoryResultDto, String> {
    let result = category_rule::change_expense_category(
        &state.pool,
        ChangeExpenseCategoryInput {
            id: input.id,
            category_id: input.category_id,
            learn_rule: input.learn_rule,
            apply_to_past_other: input.apply_to_past_other,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    notifications::evaluate_and_notify_best_effort(&app, &state.pool).await;
    Ok(ChangeExpenseCategoryResultDto::from(result))
}

/// 固定費・サブスクの検出結果と集計サマリーを取得する。
#[tauri::command]
pub async fn get_recurring_summary(
    state: State<'_, AppState>,
    as_of: Option<String>,
) -> Result<RecurringSummaryDto, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let summary = recurring::detect_recurring_overview(&state.pool, base_date)
        .await
        .map_err(|err| err.user_message())?;
    Ok(RecurringSummaryDto::from(summary))
}

/// 固定費に対するマーク(必要 / 解約予定 / 固定費ではない)とメモを保存する。
#[tauri::command]
pub async fn upsert_recurring_mark(
    state: State<'_, AppState>,
    input: UpsertRecurringMarkArgs,
) -> Result<RecurringMarkDto, String> {
    let status = RecurringMarkStatus::parse_input(&input.status).map_err(|e| e.user_message())?;
    let saved = recurring::upsert_recurring_mark(
        &state.pool,
        UpsertRecurringMarkInput {
            shop_key: input.shop_key,
            status,
            memo: input.memo,
        },
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(RecurringMarkDto::from(saved))
}

// =========================================================================
// 機能9: バックアップ・CSVの書き出し・年間まとめ
// =========================================================================

/// バックアップ一覧の 1 件 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntryDto {
    pub file_name: String,
    pub created_at: String,
    pub size_bytes: u64,
}

impl From<BackupEntry> for BackupEntryDto {
    fn from(value: BackupEntry) -> Self {
        Self {
            file_name: value.file_name,
            created_at: format_datetime(value.created_at),
            size_bytes: value.size_bytes,
        }
    }
}

/// バックアップ追加保存先設定 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSettingsDto {
    pub extra_enabled: bool,
    pub extra_dir: Option<String>,
}

impl From<BackupSettings> for BackupSettingsDto {
    fn from(value: BackupSettings) -> Self {
        Self {
            extra_enabled: value.extra_enabled,
            extra_dir: value.extra_dir,
        }
    }
}

/// バックアップ画面向けの現在状態 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupOverviewDto {
    pub backups: Vec<BackupEntryDto>,
    pub settings: BackupSettingsDto,
    pub backups_dir: String,
    pub has_pending_restore: bool,
}

/// 手動バックアップ実行結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateBackupResultDto {
    pub entry: BackupEntryDto,
    pub pruned_count: usize,
    pub copied_to_extra: bool,
    pub extra_copy_error: Option<String>,
}

impl From<CreateBackupResult> for CreateBackupResultDto {
    fn from(value: CreateBackupResult) -> Self {
        Self {
            entry: BackupEntryDto::from(value.entry),
            pruned_count: value.pruned_count,
            copied_to_extra: value.copied_to_extra,
            extra_copy_error: value.extra_copy_error,
        }
    }
}

/// 復元予約結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareRestoreResultDto {
    pub safety_backup: BackupEntryDto,
    pub source_schema_version: i64,
    pub message: String,
}

/// 起動時復元の結果 DTO(一度だけ取得できる)。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupRestoreOutcomeDto {
    pub status: &'static str,
    pub reason: Option<String>,
}

impl From<PrepareRestoreResult> for PrepareRestoreResultDto {
    fn from(value: PrepareRestoreResult) -> Self {
        Self {
            safety_backup: BackupEntryDto::from(value.safety_backup),
            source_schema_version: value.source_schema_version,
            message: "アプリを再起動すると復元されます。".to_string(),
        }
    }
}

/// CSV 書き出しコマンドの引数。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCsvArgs {
    pub kind: String,
    pub start_date: String,
    pub end_date: String,
    pub destination_path: String,
}

/// CSV 書き出し結果 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCsvResultDto {
    pub row_count: usize,
    pub file_name: String,
}

/// 年間のカテゴリ別支出項目 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualCategoryItemDto {
    pub category_id: Option<i64>,
    pub category_name: String,
    pub category_color: String,
    pub amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub loan_amount: i64,
    pub share: f64,
}

impl From<AnnualCategoryItem> for AnnualCategoryItemDto {
    fn from(value: AnnualCategoryItem) -> Self {
        Self {
            category_id: value.category_id,
            category_name: value.category_name,
            category_color: value.category_color,
            amount: value.amount,
            confirmed_amount: value.confirmed_amount,
            provisional_amount: value.provisional_amount,
            loan_amount: value.loan_amount,
            share: value.share,
        }
    }
}

/// 年間の医療費集計 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualMedicalSummaryDto {
    pub category_id: Option<i64>,
    pub total_amount: i64,
    pub confirmed_amount: i64,
    pub provisional_amount: i64,
    pub item_count: i64,
    pub needs_review_amount: i64,
    pub needs_review_count: i64,
}

impl From<AnnualMedicalSummary> for AnnualMedicalSummaryDto {
    fn from(value: AnnualMedicalSummary) -> Self {
        Self {
            category_id: value.category_id,
            total_amount: value.total_amount,
            confirmed_amount: value.confirmed_amount,
            provisional_amount: value.provisional_amount,
            item_count: value.item_count,
            needs_review_amount: value.needs_review_amount,
            needs_review_count: value.needs_review_count,
        }
    }
}

/// 固定費の年間見込み DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualRecurringEstimateDto {
    pub as_of: String,
    pub monthly_total: i64,
    pub annual_total: i64,
    pub cancel_planned_annual_total: i64,
    pub active_count: usize,
    pub cancel_planned_count: usize,
}

impl From<AnnualRecurringEstimate> for AnnualRecurringEstimateDto {
    fn from(value: AnnualRecurringEstimate) -> Self {
        Self {
            as_of: format_date(value.as_of),
            monthly_total: value.monthly_total,
            annual_total: value.annual_total,
            cancel_planned_annual_total: value.cancel_planned_annual_total,
            active_count: value.active_count,
            cancel_planned_count: value.cancel_planned_count,
        }
    }
}

/// 年間まとめ全体 DTO。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualSummaryDto {
    pub year: i32,
    pub months: Vec<MonthlyTrendPointDto>,
    pub total_confirmed_income: i64,
    pub total_planned_income: i64,
    pub total_income: i64,
    pub total_confirmed_expense: i64,
    pub total_provisional_expense: i64,
    pub total_loan_repayment: i64,
    pub total_expense: i64,
    pub total_needs_review_expense: i64,
    pub total_needs_review_count: i64,
    pub total_balance: i64,
    pub categories: Vec<AnnualCategoryItemDto>,
    pub medical: AnnualMedicalSummaryDto,
    pub recurring_estimate: AnnualRecurringEstimateDto,
}

impl From<AnnualSummary> for AnnualSummaryDto {
    fn from(value: AnnualSummary) -> Self {
        Self {
            year: value.year,
            months: value
                .months
                .into_iter()
                .map(MonthlyTrendPointDto::from)
                .collect(),
            total_confirmed_income: value.total_confirmed_income,
            total_planned_income: value.total_planned_income,
            total_income: value.total_income,
            total_confirmed_expense: value.total_confirmed_expense,
            total_provisional_expense: value.total_provisional_expense,
            total_loan_repayment: value.total_loan_repayment,
            total_expense: value.total_expense,
            total_needs_review_expense: value.total_needs_review_expense,
            total_needs_review_count: value.total_needs_review_count,
            total_balance: value.total_balance,
            categories: value
                .categories
                .into_iter()
                .map(AnnualCategoryItemDto::from)
                .collect(),
            medical: AnnualMedicalSummaryDto::from(value.medical),
            recurring_estimate: AnnualRecurringEstimateDto::from(value.recurring_estimate),
        }
    }
}

/// バックアップ一覧・追加保存先設定・復元予約状態を取得する。
#[tauri::command]
pub async fn get_backup_overview(state: State<'_, AppState>) -> Result<BackupOverviewDto, String> {
    let backups_dir = backup::backups_dir_for(&state.data_dir);
    let backups = backup::list_backups(&backups_dir).map_err(|err| err.user_message())?;
    let settings = backup::get_backup_settings(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    Ok(BackupOverviewDto {
        backups: backups.into_iter().map(BackupEntryDto::from).collect(),
        settings: BackupSettingsDto::from(settings),
        backups_dir: backups_dir.to_string_lossy().to_string(),
        has_pending_restore: backup::has_pending_restore(&state.data_dir),
    })
}

/// 今すぐバックアップを作成する。
#[tauri::command]
pub async fn create_backup_now(
    state: State<'_, AppState>,
) -> Result<CreateBackupResultDto, String> {
    let backups_dir = backup::backups_dir_for(&state.data_dir);
    let settings = backup::get_backup_settings(&state.pool)
        .await
        .map_err(|err| err.user_message())?;
    let extra_dir = if settings.extra_enabled {
        settings.extra_dir.as_deref().map(Path::new)
    } else {
        None
    };

    let result = backup::create_backup(&state.pool, &backups_dir, now_jst(), extra_dir)
        .await
        .map_err(|err| err.user_message())?;
    Ok(CreateBackupResultDto::from(result))
}

/// バックアップの追加保存先設定を保存する。
#[tauri::command]
pub async fn update_backup_settings(
    state: State<'_, AppState>,
    extra_enabled: bool,
    extra_dir: Option<String>,
) -> Result<BackupSettingsDto, String> {
    let backups_dir = backup::backups_dir_for(&state.data_dir);
    let saved = backup::save_backup_settings(&state.pool, &backups_dir, extra_enabled, extra_dir)
        .await
        .map_err(|err| err.user_message())?;
    Ok(BackupSettingsDto::from(saved))
}

/// バックアップ一覧から選んだファイルで復元を予約する。
#[tauri::command]
pub async fn prepare_restore_from_backup(
    state: State<'_, AppState>,
    file_name: String,
) -> Result<PrepareRestoreResultDto, String> {
    let prepared = backup::prepare_restore_from_backup_name(
        &state.pool,
        &state.data_dir,
        &file_name,
        now_jst(),
    )
    .await
    .map_err(|err| err.user_message())?;
    Ok(PrepareRestoreResultDto::from(prepared))
}

/// ダイアログで選んだ任意のファイルから復元を予約する。
#[tauri::command]
pub async fn prepare_restore_from_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<PrepareRestoreResultDto, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("復元するファイルを選んでください。".to_string());
    }
    let prepared =
        backup::prepare_restore(&state.pool, &state.data_dir, Path::new(trimmed), now_jst())
            .await
            .map_err(|err| err.user_message())?;
    Ok(PrepareRestoreResultDto::from(prepared))
}

/// 復元予約ファイルを適用するため、Rust 側からアプリを再起動する。
///
/// 画面側には `process` プラグインの権限を与えず、復元予約があるときのみ再起動を許可する。
#[tauri::command]
pub async fn relaunch_for_restore(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if !backup::has_pending_restore(&state.data_dir) {
        return Err(
            "復元待ちのファイルが見つかりません。先に復元するバックアップを選んでください。"
                .to_string(),
        );
    }
    state.watcher.stop().await;
    state.pool.close().await;
    app.request_restart();
    Ok(())
}

/// 起動時の復元処理の結果を一度だけ取り出して返す。
///
/// 予約ファイルが無かった通常起動時や、すでに取得済みの場合は `None` を返す。
#[tauri::command]
pub async fn take_startup_restore_outcome(
    state: State<'_, AppState>,
) -> Result<Option<StartupRestoreOutcomeDto>, String> {
    let mut guard = state.startup_restore_outcome.lock().await;
    let outcome = guard.take();
    Ok(match outcome {
        Some(RestoreOutcome::Restored) => Some(StartupRestoreOutcomeDto {
            status: "RESTORED",
            reason: None,
        }),
        Some(RestoreOutcome::Failed { reason }) => Some(StartupRestoreOutcomeDto {
            status: "FAILED",
            reason: Some(reason),
        }),
        Some(RestoreOutcome::None) | None => None,
    })
}

/// 指定した期間・種類のデータを UTF-8(BOM つき) CSV として選択先パスに書き出す。
#[tauri::command]
pub async fn export_csv_to_file(
    state: State<'_, AppState>,
    input: ExportCsvArgs,
) -> Result<ExportCsvResultDto, String> {
    let kind = ExportKind::parse_input(&input.kind).map_err(|err| err.user_message())?;
    let start_date = parse_date_input(&input.start_date).map_err(|err| err.user_message())?;
    let end_date = parse_date_input(&input.end_date).map_err(|err| err.user_message())?;

    let dest_trimmed = input.destination_path.trim();
    if dest_trimmed.is_empty() {
        return Err("保存先のファイルを選んでください。".to_string());
    }
    let dest_path = Path::new(dest_trimmed);
    if dest_path.is_dir() {
        return Err("保存先にはファイル名を指定してください。".to_string());
    }

    let output = export::export_csv(&state.pool, kind, start_date, end_date)
        .await
        .map_err(|err| err.user_message())?;

    std::fs::write(dest_path, &output.bytes).map_err(|_| {
        "CSV ファイルの保存に失敗しました。保存先の権限などを確認してください。".to_string()
    })?;

    let file_name = dest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export.csv")
        .to_string();

    Ok(ExportCsvResultDto {
        row_count: output.row_count,
        file_name,
    })
}

/// 指定した年の年間まとめを取得する。
#[tauri::command]
pub async fn get_annual_summary(
    state: State<'_, AppState>,
    year: i32,
    as_of: Option<String>,
) -> Result<AnnualSummaryDto, String> {
    let base_date = resolve_as_of_date(as_of.as_deref()).map_err(|err| err.user_message())?;
    let summary = annual::get_annual_summary(&state.pool, year, base_date)
        .await
        .map_err(|err| err.user_message())?;
    Ok(AnnualSummaryDto::from(summary))
}
