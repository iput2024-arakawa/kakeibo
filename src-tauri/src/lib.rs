//! Tauri バックエンドのエントリポイントとコマンド登録。
//!
//! コマンドは薄く保ち、業務ロジックと DB 操作は `kakeibo-core` に委譲する。

mod commands;
mod gmail;
mod notifications;
mod watcher;

use std::sync::Arc;

use sqlx::SqlitePool;
use tauri::Manager;

use crate::gmail::{spawn_periodic_email_sync, GmailManager};
use crate::notifications::spawn_periodic_alert_evaluation;
use crate::watcher::FolderWatcherManager;

/// アプリ全体で共有する状態。
pub struct AppState {
    pub pool: SqlitePool,
    pub watcher: FolderWatcherManager,
    pub gmail: Arc<GmailManager>,
}

/// Tauri アプリケーションを初期化して起動する。
pub fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join("kakeibo.db");
            let pool = tauri::async_runtime::block_on(kakeibo_core::db::open_database(&db_path))
                .map_err(|err| -> Box<dyn std::error::Error> { Box::new(err) })?;

            let watcher = FolderWatcherManager::new();
            // 設定でフォルダ監視がオンになっていれば起動する(既定はオフ)
            if let Ok(settings) =
                tauri::async_runtime::block_on(kakeibo_core::watch::get_watch_settings(&pool))
            {
                if settings.enabled {
                    let _ = tauri::async_runtime::block_on(watcher.apply_settings(
                        app.handle().clone(),
                        pool.clone(),
                        &settings,
                    ));
                }
            }

            let gmail = Arc::new(
                GmailManager::new().map_err(|msg| -> Box<dyn std::error::Error> { msg.into() })?,
            );
            spawn_periodic_email_sync(app.handle().clone(), pool.clone(), Arc::clone(&gmail));
            spawn_periodic_alert_evaluation(app.handle().clone(), pool.clone());

            app.manage(AppState {
                pool,
                watcher,
                gmail,
            });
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
            commands::list_needs_review_expenses,
            commands::count_needs_review_expenses,
            commands::confirm_review_expense,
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
            commands::list_pending_bank_csv_imports,
            commands::commit_pending_bank_csv_import,
            commands::cancel_pending_bank_csv_import,
            commands::list_pending_deposits,
            commands::count_pending_deposits,
            commands::resolve_deposit_as_income,
            commands::resolve_deposit_as_ignored,
            commands::stage_card_csv,
            commands::list_pending_card_csv_imports,
            commands::estimate_card_csv_already_recorded,
            commands::commit_card_csv_import,
            commands::cancel_card_csv_import,
            commands::get_watch_settings,
            commands::update_watch_settings,
            commands::save_gmail_credentials,
            commands::connect_gmail,
            commands::get_gmail_status,
            commands::update_gmail_sync_start_on,
            commands::sync_gmail_now,
            commands::get_gmail_sync_state,
            commands::list_failed_email_messages,
            commands::disconnect_gmail,
            commands::get_monthly_balance_summary,
            commands::get_monthly_trend,
            commands::get_category_breakdown,
            commands::get_payment_method_breakdown,
            commands::get_small_expense_summary,
            commands::get_small_expense_settings,
            commands::update_small_expense_settings,
            commands::list_budgets,
            commands::create_budget,
            commands::update_budget,
            commands::delete_budget,
            commands::get_monthly_budget_progress,
            commands::get_balance_forecast,
            commands::list_withdrawal_checks,
            commands::list_latest_card_withdrawal_checks,
            commands::list_alerts,
            commands::count_unread_alerts,
            commands::mark_alert_read,
            commands::mark_all_alerts_read,
            commands::resolve_alert,
            commands::evaluate_alerts_now,
            commands::get_notification_settings,
            commands::update_notification_settings,
            commands::list_category_rules,
            commands::create_category_rule,
            commands::update_category_rule,
            commands::delete_category_rule,
            commands::suggest_category_for_shop,
            commands::change_expense_category,
            commands::get_recurring_summary,
            commands::upsert_recurring_mark,
        ])
        .run(tauri::generate_context!())
}
