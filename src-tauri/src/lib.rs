//! Tauri バックエンドのエントリポイントとコマンド登録。
//!
//! コマンドは薄く保ち、業務ロジックと DB 操作は `kakeibo-core` に委譲する。

mod commands;

use sqlx::SqlitePool;
use tauri::Manager;

/// アプリ全体で共有する状態。
pub struct AppState {
    pub pool: SqlitePool,
}

/// Tauri アプリケーションを初期化して起動する。
pub fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join("kakeibo.db");
            let pool = tauri::async_runtime::block_on(kakeibo_core::db::open_database(&db_path))
                .map_err(|err| -> Box<dyn std::error::Error> { Box::new(err) })?;
            app.manage(AppState { pool });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::list_categories,
            commands::create_category,
            commands::update_category,
            commands::reorder_categories,
            commands::set_category_active,
            commands::list_monthly_expenses,
            commands::monthly_expense_total,
            commands::create_manual_expense,
            commands::update_manual_expense,
            commands::discard_expense,
            commands::list_card_presets,
            commands::list_cards,
            commands::list_card_summaries,
            commands::create_card,
            commands::update_card,
            commands::set_card_active,
            commands::get_card_monthly_billing,
            commands::get_card_remaining_payment,
            commands::list_upcoming_payments,
            commands::list_loans,
            commands::create_loan,
            commands::update_loan,
            commands::set_loan_active,
            commands::ensure_planned_incomes,
            commands::list_monthly_incomes,
            commands::monthly_income_summary,
            commands::create_manual_income,
            commands::update_income,
            commands::discard_income,
            commands::list_recurring_incomes,
            commands::create_recurring_income,
            commands::update_recurring_income,
            commands::set_recurring_income_active,
            commands::get_default_bank_account,
            commands::preview_bank_csv,
            commands::import_bank_csv,
            commands::list_pending_deposits,
            commands::count_pending_deposits,
            commands::resolve_deposit_as_income,
            commands::resolve_deposit_as_ignored,
        ])
        .run(tauri::generate_context!())
}
