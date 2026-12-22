//! 通知の評価・OS 通知の送信(Rust 側のみ)・定期評価タスク。
//!
//! セキュリティ・プライバシーの決まり:
//! - OS 通知は Rust 側から `tauri-plugin-notification` で送信し、フロントエンドには権限を与えない。
//! - 送るのは新しく作成された WARNING / CRITICAL / PAYMENT_UPCOMING のみ。
//! - 送信前に `notified_at` を原子的に記録して二度送らない。
//! - OS 側で通知許可が拒否されてもエラーにせず、アプリ内通知だけで動作を継続する。
//! - 通知の中身(金額・店名等)はログに出さない。

use std::time::Duration;

use kakeibo_core::alert::{
    count_unread_alerts, evaluate_alerts, format_os_notification, get_notification_settings,
    mark_alert_notified, EvaluateAlertsResult,
};
use kakeibo_core::time::now_jst;
use serde::Serialize;
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

/// 定期評価の間隔(1 時間)。
pub const ALERT_EVAL_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// 通知が更新されたときにフロントエンドへ送るイベント名。
pub const ALERTS_UPDATED_EVENT: &str = "alerts-updated";

/// フロントエンドへ通知する通知件数更新イベントのペイロード。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertsUpdatedPayload {
    pub unread_count: i64,
    pub created_count: usize,
    pub resolved_count: usize,
}

/// すべての通知条件を評価し、対象の新規通知について OS 通知を送り、画面へ更新イベントを送る。
pub async fn evaluate_and_notify(
    app: &AppHandle,
    pool: &SqlitePool,
) -> Result<EvaluateAlertsResult, String> {
    let today = now_jst().date_naive();
    let result = evaluate_alerts(pool, today)
        .await
        .map_err(|err| err.user_message())?;

    if !result.created_alerts.is_empty() {
        if let Ok(settings) = get_notification_settings(pool).await {
            if settings.os_notifications_enabled {
                for alert in &result.created_alerts {
                    if !alert.should_send_os_notification() || alert.notified_at.is_some() {
                        continue;
                    }
                    // 原子的に notified_at を記録できた場合のみ 1 回だけ送る
                    if matches!(mark_alert_notified(pool, alert.id).await, Ok(true)) {
                        let (title, body) = format_os_notification(alert, settings.include_details);
                        // macOS で通知が未許可/拒否でもエラーにせずアプリ内通知のみで継続する
                        let _ = app.notification().builder().title(title).body(body).show();
                    }
                }
            }
        }
    }

    let _ = app.emit(
        ALERTS_UPDATED_EVENT,
        AlertsUpdatedPayload {
            unread_count: result.unread_count,
            created_count: result.created_alerts.len(),
            resolved_count: result.resolved_count,
        },
    );

    Ok(result)
}

/// 通知評価と OS 通知をベストエフォートで実行する(取り込み処理などの付随処理用)。
pub async fn evaluate_and_notify_best_effort(app: &AppHandle, pool: &SqlitePool) {
    let _ = evaluate_and_notify(app, pool).await;
}

/// 既読・解決の操作後に未読件数の更新イベントを画面へ送る。
pub async fn emit_alerts_updated(app: &AppHandle, pool: &SqlitePool) {
    if let Ok(unread_count) = count_unread_alerts(pool).await {
        let _ = app.emit(
            ALERTS_UPDATED_EVENT,
            AlertsUpdatedPayload {
                unread_count,
                created_count: 0,
                resolved_count: 0,
            },
        );
    }
}

/// 起動直後に 1 回評価し、その後 1 時間ごとに通知評価を実行するバックグラウンドタスクを起動する。
pub fn spawn_periodic_alert_evaluation(app: AppHandle, pool: SqlitePool) {
    tauri::async_runtime::spawn(async move {
        evaluate_and_notify_best_effort(&app, &pool).await;

        let start = tokio::time::Instant::now() + ALERT_EVAL_INTERVAL;
        let mut interval = tokio::time::interval_at(start, ALERT_EVAL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            evaluate_and_notify_best_effort(&app, &pool).await;
        }
    });
}
