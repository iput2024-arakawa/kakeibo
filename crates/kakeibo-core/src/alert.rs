//! 通知(アラート)の評価・保存・一覧・既読・解決・通知設定管理。
//!
//! すべての通知は `dedupe_key` の一意性により同じ出来事で二重作成しない。
//! OS 通知の文言生成ではプライバシー設定(`include_details`、既定オフ)に従い、
//! オフのときは金額・店名・カード名などを含めない汎用文言を返す。

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::billing::calculate_loan_progress;
use crate::budget::{get_monthly_budget_progress, BudgetUsageStatus};
use crate::card::list_cards;
use crate::db::{get_setting, set_setting};
use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, ReviewReason, TransactionStatus};
use crate::forecast::{get_balance_forecast, BalanceReliability};
use crate::loan::list_loan_records;
use crate::payment::{card_remaining_payment, list_upcoming_payments, UpcomingPaymentKind};
use crate::recurring::{detect_recurring_overview, RecurringMarkStatus};
use crate::time::{format_date, format_datetime, now_jst, parse_datetime_db};
use crate::withdrawal_check::{check_withdrawals, WithdrawalCheckStatus};

/// 引き落とし直前通知の対象日数(今日から 3 日後まで)。
pub const UPCOMING_PAYMENT_ALERT_DAYS: i64 = 3;

/// `app_settings` キー: OS の通知を出すか(既定 `"true"`)。
pub const SETTING_OS_NOTIFICATIONS_ENABLED: &str = "notifications_os_enabled";
/// `app_settings` キー: OS 通知に金額や店名を出すか(既定 `"false"`)。
pub const SETTING_NOTIFICATIONS_INCLUDE_DETAILS: &str = "notifications_include_details";

/// 通知の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertKind {
    CsvOnly,
    EmailOnly,
    Budget80,
    Budget100,
    BalanceShortage,
    BalanceStale,
    PaymentUpcoming,
    WithdrawalMismatch,
    WithdrawalMissing,
    PaymentsFinished,
    LoanCompleted,
    RecurringNew,
}

impl AlertKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CsvOnly => "CSV_ONLY",
            Self::EmailOnly => "EMAIL_ONLY",
            Self::Budget80 => "BUDGET_80",
            Self::Budget100 => "BUDGET_100",
            Self::BalanceShortage => "BALANCE_SHORTAGE",
            Self::BalanceStale => "BALANCE_STALE",
            Self::PaymentUpcoming => "PAYMENT_UPCOMING",
            Self::WithdrawalMismatch => "WITHDRAWAL_MISMATCH",
            Self::WithdrawalMissing => "WITHDRAWAL_MISSING",
            Self::PaymentsFinished => "PAYMENTS_FINISHED",
            Self::LoanCompleted => "LOAN_COMPLETED",
            Self::RecurringNew => "RECURRING_NEW",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "CSV_ONLY" => Ok(Self::CsvOnly),
            "EMAIL_ONLY" => Ok(Self::EmailOnly),
            "BUDGET_80" => Ok(Self::Budget80),
            "BUDGET_100" => Ok(Self::Budget100),
            "BALANCE_SHORTAGE" => Ok(Self::BalanceShortage),
            "BALANCE_STALE" => Ok(Self::BalanceStale),
            "PAYMENT_UPCOMING" => Ok(Self::PaymentUpcoming),
            "WITHDRAWAL_MISMATCH" => Ok(Self::WithdrawalMismatch),
            "WITHDRAWAL_MISSING" => Ok(Self::WithdrawalMissing),
            "PAYMENTS_FINISHED" => Ok(Self::PaymentsFinished),
            "LOAN_COMPLETED" => Ok(Self::LoanCompleted),
            "RECURRING_NEW" => Ok(Self::RecurringNew),
            _ => Err(KakeiboError::DataIntegrity(
                "通知の種別が不正です。".to_string(),
            )),
        }
    }
}

/// 通知の重要度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

impl AlertSeverity {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warning => "WARNING",
            Self::Critical => "CRITICAL",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "INFO" => Ok(Self::Info),
            "WARNING" => Ok(Self::Warning),
            "CRITICAL" => Ok(Self::Critical),
            _ => Err(KakeiboError::DataIntegrity(
                "通知の重要度が不正です。".to_string(),
            )),
        }
    }
}

/// 通知一覧の絞り込み条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertFilter {
    All,
    Unread,
    Read,
    Resolved,
}

impl AlertFilter {
    pub fn parse_input(raw: &str) -> Result<Self> {
        match raw.trim() {
            "ALL" => Ok(Self::All),
            "UNREAD" => Ok(Self::Unread),
            "READ" => Ok(Self::Read),
            "RESOLVED" => Ok(Self::Resolved),
            _ => Err(KakeiboError::Validation(
                "通知の絞り込み条件が正しくありません。".to_string(),
            )),
        }
    }
}

/// 通知 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub id: i64,
    pub kind: AlertKind,
    pub severity: AlertSeverity,
    pub title: String,
    pub message: String,
    pub dedupe_key: String,
    pub related_transaction_id: Option<i64>,
    pub related_card_id: Option<i64>,
    pub related_loan_id: Option<i64>,
    pub created_at: DateTime<FixedOffset>,
    pub read_at: Option<DateTime<FixedOffset>>,
    pub resolved_at: Option<DateTime<FixedOffset>>,
    pub notified_at: Option<DateTime<FixedOffset>>,
}

impl Alert {
    /// OS 通知を送る対象かどうかを返す(WARNING / CRITICAL / PAYMENT_UPCOMING のみ)。
    pub const fn should_send_os_notification(&self) -> bool {
        matches!(
            self.severity,
            AlertSeverity::Warning | AlertSeverity::Critical
        ) || matches!(self.kind, AlertKind::PaymentUpcoming)
    }
}

/// 通知設定(`app_settings`)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotificationSettings {
    /// OS の通知を出すか(既定オン)。
    pub os_notifications_enabled: bool,
    /// OS 通知に金額や店名を出すか(既定オフ)。
    pub include_details: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            os_notifications_enabled: true,
            include_details: false,
        }
    }
}

/// `evaluate_alerts` の実行結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluateAlertsResult {
    /// 今回の評価で新しく作成された通知一覧。
    pub created_alerts: Vec<Alert>,
    /// 今回の評価で自動的に解決済みにした通知件数。
    pub resolved_count: usize,
    /// 評価後の未読・未解決通知件数。
    pub unread_count: i64,
}

#[derive(Debug, FromRow)]
struct AlertRow {
    id: i64,
    kind: String,
    severity: String,
    title: String,
    message: String,
    dedupe_key: String,
    related_transaction_id: Option<i64>,
    related_card_id: Option<i64>,
    related_loan_id: Option<i64>,
    created_at: String,
    read_at: Option<String>,
    resolved_at: Option<String>,
    notified_at: Option<String>,
}

impl TryFrom<AlertRow> for Alert {
    type Error = KakeiboError;

    fn try_from(row: AlertRow) -> Result<Self> {
        let read_at = match row.read_at {
            Some(raw) => Some(parse_datetime_db(&raw)?),
            None => None,
        };
        let resolved_at = match row.resolved_at {
            Some(raw) => Some(parse_datetime_db(&raw)?),
            None => None,
        };
        let notified_at = match row.notified_at {
            Some(raw) => Some(parse_datetime_db(&raw)?),
            None => None,
        };

        Ok(Self {
            id: row.id,
            kind: AlertKind::parse_db(&row.kind)?,
            severity: AlertSeverity::parse_db(&row.severity)?,
            title: row.title,
            message: row.message,
            dedupe_key: row.dedupe_key,
            related_transaction_id: row.related_transaction_id,
            related_card_id: row.related_card_id,
            related_loan_id: row.related_loan_id,
            created_at: parse_datetime_db(&row.created_at)?,
            read_at,
            resolved_at,
            notified_at,
        })
    }
}

const SELECT_ALERT_COLUMNS: &str = "SELECT \
    id, kind, severity, title, message, dedupe_key, \
    related_transaction_id, related_card_id, related_loan_id, \
    created_at, read_at, resolved_at, notified_at \
FROM alerts";

/// 金額を `¥12,345` 形式に整形する。
pub fn format_yen_jp(amount: i64) -> String {
    let abs = amount.unsigned_abs();
    let digits = abs.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let formatted: String = grouped.chars().rev().collect();
    if amount < 0 {
        format!("-¥{formatted}")
    } else {
        format!("¥{formatted}")
    }
}

/// OS 通知用の `(title, body)` を生成する。
///
/// `include_details` が `false`(既定)のときは、金額・店名・カード名などの個人情報を伏せた文にする。
pub fn format_os_notification(alert: &Alert, include_details: bool) -> (String, String) {
    if include_details {
        return (format!("家計簿: {}", alert.title), alert.message.clone());
    }

    let body = match alert.kind {
        AlertKind::CsvOnly => "要確認の利用があります",
        AlertKind::EmailOnly => "メールにしかない利用があります",
        AlertKind::Budget80 => "予算の80%を超えた項目があります",
        AlertKind::Budget100 => "予算を超えた項目があります",
        AlertKind::BalanceShortage => "引き落とし前に残高が不足する見込みです",
        AlertKind::BalanceStale => "口座残高の更新をおすすめします",
        AlertKind::PaymentUpcoming => "3日以内に引き落とし予定があります",
        AlertKind::WithdrawalMismatch => "引き落とし金額に差がある項目があります",
        AlertKind::WithdrawalMissing => "引き落としが見つからない項目があります",
        AlertKind::PaymentsFinished => "支払いが完了した解約予定カードがあります",
        AlertKind::LoanCompleted => "完済したローン・分割払いがあります",
        AlertKind::RecurringNew => "新しい定期的な支払いが見つかりました",
    };

    ("家計簿".to_string(), body.to_string())
}

fn parse_bool_setting(raw: Option<String>, default_value: bool) -> bool {
    match raw.as_deref().map(str::trim) {
        Some("true" | "1") => true,
        Some("false" | "0") => false,
        _ => default_value,
    }
}

/// 通知設定を `app_settings` から取得する。
pub async fn get_notification_settings(pool: &SqlitePool) -> Result<NotificationSettings> {
    let os_raw = get_setting(pool, SETTING_OS_NOTIFICATIONS_ENABLED).await?;
    let details_raw = get_setting(pool, SETTING_NOTIFICATIONS_INCLUDE_DETAILS).await?;
    let defaults = NotificationSettings::default();
    Ok(NotificationSettings {
        os_notifications_enabled: parse_bool_setting(os_raw, defaults.os_notifications_enabled),
        include_details: parse_bool_setting(details_raw, defaults.include_details),
    })
}

/// 通知設定を `app_settings` に保存する。
pub async fn update_notification_settings(
    pool: &SqlitePool,
    settings: NotificationSettings,
) -> Result<NotificationSettings> {
    set_setting(
        pool,
        SETTING_OS_NOTIFICATIONS_ENABLED,
        if settings.os_notifications_enabled {
            "true"
        } else {
            "false"
        },
    )
    .await?;
    set_setting(
        pool,
        SETTING_NOTIFICATIONS_INCLUDE_DETAILS,
        if settings.include_details {
            "true"
        } else {
            "false"
        },
    )
    .await?;
    get_notification_settings(pool).await
}

/// ID で通知を 1 件取得する。
pub async fn get_alert(pool: &SqlitePool, id: i64) -> Result<Alert> {
    let query = format!("{SELECT_ALERT_COLUMNS} WHERE id = ?");
    let row: Option<AlertRow> = sqlx::query_as(&query).bind(id).fetch_optional(pool).await?;
    let row =
        row.ok_or_else(|| KakeiboError::NotFound("指定された通知が見つかりません。".to_string()))?;
    Alert::try_from(row)
}

/// 絞り込み条件に従って通知一覧を取得する。
///
/// 未解決を先に、その中では重要度の高い順(CRITICAL → WARNING → INFO)、同じ重要度は新しい順に並べる。
pub async fn list_alerts(pool: &SqlitePool, filter: AlertFilter) -> Result<Vec<Alert>> {
    let where_clause = match filter {
        AlertFilter::All => "",
        AlertFilter::Unread => "WHERE resolved_at IS NULL AND read_at IS NULL",
        AlertFilter::Read => "WHERE resolved_at IS NULL AND read_at IS NOT NULL",
        AlertFilter::Resolved => "WHERE resolved_at IS NOT NULL",
    };

    let query = format!(
        "{SELECT_ALERT_COLUMNS} \
         {where_clause} \
         ORDER BY CASE WHEN resolved_at IS NULL THEN 0 ELSE 1 END ASC, \
                  CASE severity WHEN 'CRITICAL' THEN 0 WHEN 'WARNING' THEN 1 ELSE 2 END ASC, \
                  created_at DESC, id DESC"
    );

    let rows: Vec<AlertRow> = sqlx::query_as(&query).fetch_all(pool).await?;
    rows.into_iter().map(Alert::try_from).collect()
}

/// 未読(未解決かつ `read_at IS NULL`)の通知件数を返す。
pub async fn count_unread_alerts(pool: &SqlitePool) -> Result<i64> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM alerts WHERE resolved_at IS NULL AND read_at IS NULL",
    )
    .fetch_one(pool)
    .await?;
    Ok(count)
}

/// 指定した通知を既読にする。
pub async fn mark_alert_read(pool: &SqlitePool, id: i64) -> Result<Alert> {
    let _existing = get_alert(pool, id).await?;
    let now = format_datetime(now_jst());
    sqlx::query("UPDATE alerts SET read_at = COALESCE(read_at, ?) WHERE id = ?")
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
    get_alert(pool, id).await
}

/// 未読・未解決の通知をすべて既読にし、更新件数を返す。
pub async fn mark_all_alerts_read(pool: &SqlitePool) -> Result<usize> {
    let now = format_datetime(now_jst());
    let res =
        sqlx::query("UPDATE alerts SET read_at = ? WHERE resolved_at IS NULL AND read_at IS NULL")
            .bind(&now)
            .execute(pool)
            .await?;
    Ok(usize::try_from(res.rows_affected()).unwrap_or(0))
}

/// 指定した通知を解決済みにする(未読だった場合は既読日時も同時に記録する)。
pub async fn resolve_alert(pool: &SqlitePool, id: i64) -> Result<Alert> {
    let _existing = get_alert(pool, id).await?;
    let now = format_datetime(now_jst());
    sqlx::query(
        "UPDATE alerts \
         SET resolved_at = COALESCE(resolved_at, ?), \
             read_at = COALESCE(read_at, ?) \
         WHERE id = ?",
    )
    .bind(&now)
    .bind(&now)
    .bind(id)
    .execute(pool)
    .await?;
    get_alert(pool, id).await
}

/// OS 通知を送信済みとして `notified_at` を記録する。
///
/// まだ未通知だった場合に `true`、すでに送信済みだった場合に `false` を返す。
pub async fn mark_alert_notified(pool: &SqlitePool, id: i64) -> Result<bool> {
    let now = format_datetime(now_jst());
    let res = sqlx::query("UPDATE alerts SET notified_at = ? WHERE id = ? AND notified_at IS NULL")
        .bind(&now)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

struct NewAlertCandidate {
    kind: AlertKind,
    severity: AlertSeverity,
    title: String,
    message: String,
    dedupe_key: String,
    related_transaction_id: Option<i64>,
    related_card_id: Option<i64>,
    related_loan_id: Option<i64>,
}

async fn insert_alert_if_new(
    pool: &SqlitePool,
    candidate: NewAlertCandidate,
    now: &str,
) -> Result<Option<Alert>> {
    let res = sqlx::query(
        "INSERT OR IGNORE INTO alerts (\
            kind, severity, title, message, dedupe_key, \
            related_transaction_id, related_card_id, related_loan_id, \
            created_at, read_at, resolved_at, notified_at\
         ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, NULL)",
    )
    .bind(candidate.kind.as_str())
    .bind(candidate.severity.as_str())
    .bind(&candidate.title)
    .bind(&candidate.message)
    .bind(&candidate.dedupe_key)
    .bind(candidate.related_transaction_id)
    .bind(candidate.related_card_id)
    .bind(candidate.related_loan_id)
    .bind(now)
    .execute(pool)
    .await?;

    if res.rows_affected() == 1 {
        let alert = get_alert(pool, res.last_insert_rowid()).await?;
        Ok(Some(alert))
    } else {
        Ok(None)
    }
}

#[derive(Debug, FromRow)]
struct ReviewTxAlertRow {
    id: i64,
    used_on: String,
    amount: i64,
    shop_name: String,
    card_id: Option<i64>,
    review_reason: String,
}

async fn resolve_alerts_by_dedupe_key(
    pool: &SqlitePool,
    dedupe_key: &str,
    now: &str,
) -> Result<usize> {
    let res = sqlx::query(
        "UPDATE alerts \
         SET resolved_at = ?, read_at = COALESCE(read_at, ?) \
         WHERE dedupe_key = ? AND resolved_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(dedupe_key)
    .execute(pool)
    .await?;
    Ok(usize::try_from(res.rows_affected()).unwrap_or(0))
}

async fn resolve_alerts_by_kind(pool: &SqlitePool, kind: AlertKind, now: &str) -> Result<usize> {
    let res = sqlx::query(
        "UPDATE alerts \
         SET resolved_at = ?, read_at = COALESCE(read_at, ?) \
         WHERE kind = ? AND resolved_at IS NULL",
    )
    .bind(now)
    .bind(now)
    .bind(kind.as_str())
    .execute(pool)
    .await?;
    Ok(usize::try_from(res.rows_affected()).unwrap_or(0))
}

/// すべての通知条件をまとめて評価し、新規作成・自動解決を行う。
pub async fn evaluate_alerts(pool: &SqlitePool, today: NaiveDate) -> Result<EvaluateAlertsResult> {
    let now = format_datetime(now_jst());
    let mut created_alerts: Vec<Alert> = Vec::new();
    let mut resolved_count: usize = 0;

    // ------------------------------------------------------------
    // 1. 要確認明細 (CSV_ONLY / EMAIL_ONLY) の生成と自動解決
    // ------------------------------------------------------------
    let review_rows: Vec<ReviewTxAlertRow> = sqlx::query_as(
        "SELECT id, used_on, amount, shop_name, card_id, review_reason \
         FROM transactions \
         WHERE status = ? AND review_reason IN (?, ?) \
         ORDER BY used_on DESC, id DESC",
    )
    .bind(TransactionStatus::NeedsReview.as_str())
    .bind(ReviewReason::CsvOnly.as_str())
    .bind(ReviewReason::EmailOnly.as_str())
    .fetch_all(pool)
    .await?;

    for row in review_rows {
        let yen = format_yen_jp(row.amount);
        if row.review_reason == ReviewReason::CsvOnly.as_str() {
            if let Some(alert) = insert_alert_if_new(
                pool,
                NewAlertCandidate {
                    kind: AlertKind::CsvOnly,
                    severity: AlertSeverity::Critical,
                    title: "メール未着のカード利用があります".to_string(),
                    message: format!(
                        "{} {} ({}): メールが届いていない利用があります。身に覚えがなければカード会社に連絡してください",
                        row.used_on, row.shop_name, yen
                    ),
                    dedupe_key: format!("csv_only:tx:{}", row.id),
                    related_transaction_id: Some(row.id),
                    related_card_id: row.card_id,
                    related_loan_id: None,
                },
                &now,
            )
            .await?
            {
                created_alerts.push(alert);
            }
        } else if row.review_reason == ReviewReason::EmailOnly.as_str() {
            if let Some(alert) = insert_alert_if_new(
                pool,
                NewAlertCandidate {
                    kind: AlertKind::EmailOnly,
                    severity: AlertSeverity::Info,
                    title: "明細CSVにない利用通知があります".to_string(),
                    message: format!(
                        "{} {} ({}): メールにしかない利用があります。次の明細CSVで反映されるか確認してください。",
                        row.used_on, row.shop_name, yen
                    ),
                    dedupe_key: format!("email_only:tx:{}", row.id),
                    related_transaction_id: Some(row.id),
                    related_card_id: row.card_id,
                    related_loan_id: None,
                },
                &now,
            )
            .await?
            {
                created_alerts.push(alert);
            }
        }
    }

    // 確定または取り消しになった要確認明細に紐づく CSV_ONLY / EMAIL_ONLY 通知を自動解決する
    let auto_resolved_review = sqlx::query(
        "UPDATE alerts \
         SET resolved_at = ?, read_at = COALESCE(read_at, ?) \
         WHERE resolved_at IS NULL \
           AND kind IN (?, ?) \
           AND related_transaction_id IS NOT NULL \
           AND NOT EXISTS ( \
               SELECT 1 FROM transactions t \
               WHERE t.id = alerts.related_transaction_id \
                 AND t.status = ? \
                 AND t.review_reason = alerts.kind \
           )",
    )
    .bind(&now)
    .bind(&now)
    .bind(AlertKind::CsvOnly.as_str())
    .bind(AlertKind::EmailOnly.as_str())
    .bind(TransactionStatus::NeedsReview.as_str())
    .execute(pool)
    .await?;
    resolved_count += usize::try_from(auto_resolved_review.rows_affected()).unwrap_or(0);

    // ------------------------------------------------------------
    // 2. 今月の予算 (BUDGET_80 / BUDGET_100)
    // ------------------------------------------------------------
    let budget_progress = get_monthly_budget_progress(pool, today.year(), today.month()).await?;
    let ym_key = format!("{:04}-{:02}", today.year(), today.month());
    for item in budget_progress.items {
        let scope = match item.category_id {
            Some(cid) => format!("cat:{cid}"),
            None => "all".to_string(),
        };
        let spent_yen = format_yen_jp(item.spent_amount);
        let limit_yen = format_yen_jp(item.monthly_limit);
        let rate_str = format!("{:.0}%", item.usage_rate);

        match item.status {
            BudgetUsageStatus::Exceeded => {
                if let Some(alert) = insert_alert_if_new(
                    pool,
                    NewAlertCandidate {
                        kind: AlertKind::Budget100,
                        severity: AlertSeverity::Warning,
                        title: format!("{}の予算を超えました", item.category_name),
                        message: format!(
                            "{}年{}月の{}は {} / 予算 {} ({}) です。",
                            today.year(),
                            today.month(),
                            item.category_name,
                            spent_yen,
                            limit_yen,
                            rate_str
                        ),
                        dedupe_key: format!("budget_100:{scope}:{ym_key}"),
                        related_transaction_id: None,
                        related_card_id: None,
                        related_loan_id: None,
                    },
                    &now,
                )
                .await?
                {
                    created_alerts.push(alert);
                }
            }
            BudgetUsageStatus::Warning => {
                if let Some(alert) = insert_alert_if_new(
                    pool,
                    NewAlertCandidate {
                        kind: AlertKind::Budget80,
                        severity: AlertSeverity::Warning,
                        title: format!("{}の予算が80%を超えました", item.category_name),
                        message: format!(
                            "{}年{}月の{}は {} / 予算 {} ({}) です。残り {}。",
                            today.year(),
                            today.month(),
                            item.category_name,
                            spent_yen,
                            limit_yen,
                            rate_str,
                            format_yen_jp(item.remaining_amount)
                        ),
                        dedupe_key: format!("budget_80:{scope}:{ym_key}"),
                        related_transaction_id: None,
                        related_card_id: None,
                        related_loan_id: None,
                    },
                    &now,
                )
                .await?
                {
                    created_alerts.push(alert);
                }
            }
            BudgetUsageStatus::Normal => {}
        }
    }

    // ------------------------------------------------------------
    // 3. 残高の見通し (BALANCE_SHORTAGE / BALANCE_STALE)
    // ------------------------------------------------------------
    let forecast = get_balance_forecast(pool, today, None).await?;
    if let Some(shortage) = &forecast.first_shortage {
        let kind_key = match shortage.payment_kind {
            UpcomingPaymentKind::CardBilling => "card",
            UpcomingPaymentKind::Loan => "loan",
            UpcomingPaymentKind::Installment => "installment",
        };
        let related_loan_id = match shortage.payment_kind {
            UpcomingPaymentKind::Loan | UpcomingPaymentKind::Installment => {
                Some(shortage.source_id)
            }
            UpcomingPaymentKind::CardBilling => None,
        };
        if let Some(alert) = insert_alert_if_new(
            pool,
            NewAlertCandidate {
                kind: AlertKind::BalanceShortage,
                severity: AlertSeverity::Critical,
                title: "引き落とし前に残高が不足する見込みです".to_string(),
                message: format!(
                    "{} の {} ({}) で残高が {} 不足する見込みです。",
                    format_date(shortage.date),
                    shortage.payment_name,
                    format_yen_jp(shortage.payment_amount),
                    format_yen_jp(shortage.shortage_amount)
                ),
                dedupe_key: format!(
                    "balance_shortage:{}:{kind_key}:{}",
                    format_date(shortage.date),
                    shortage.source_id
                ),
                related_transaction_id: None,
                related_card_id: shortage.card_id,
                related_loan_id,
            },
            &now,
        )
        .await?
        {
            created_alerts.push(alert);
        }
    } else if forecast.current_balance.is_some() {
        resolved_count += resolve_alerts_by_kind(pool, AlertKind::BalanceShortage, &now).await?;
    }

    // BALANCE_STALE: カードを 1 枚以上登録しているときだけ
    let card_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM cards")
        .fetch_one(pool)
        .await?;
    if card_count > 0 && forecast.reliability != BalanceReliability::Fresh {
        let dedupe_key = match forecast.balance_on {
            Some(on) => format!("balance_stale:since:{}", format_date(on)),
            None => "balance_stale:missing".to_string(),
        };
        if let Some(alert) = insert_alert_if_new(
            pool,
            NewAlertCandidate {
                kind: AlertKind::BalanceStale,
                severity: AlertSeverity::Info,
                title: "口座残高の更新をおすすめします".to_string(),
                message: "ゆうちょのCSVを取り込むと残高の見通しが正確になります".to_string(),
                dedupe_key,
                related_transaction_id: None,
                related_card_id: None,
                related_loan_id: None,
            },
            &now,
        )
        .await?
        {
            created_alerts.push(alert);
        }
    } else if forecast.reliability == BalanceReliability::Fresh {
        resolved_count += resolve_alerts_by_kind(pool, AlertKind::BalanceStale, &now).await?;
    }

    // ------------------------------------------------------------
    // 4. 3 日以内の引き落とし (PAYMENT_UPCOMING)
    // ------------------------------------------------------------
    let upcoming_3d =
        list_upcoming_payments(pool, today, Some(UPCOMING_PAYMENT_ALERT_DAYS)).await?;
    for item in upcoming_3d {
        if item.amount <= 0 {
            continue;
        }
        let (dedupe_key, related_loan_id) = match item.kind {
            UpcomingPaymentKind::CardBilling => (
                format!(
                    "payment_upcoming:card:{}:{}",
                    item.source_id,
                    format_date(item.actual_payment_on)
                ),
                None,
            ),
            UpcomingPaymentKind::Loan | UpcomingPaymentKind::Installment => (
                format!(
                    "payment_upcoming:loan:{}:{}:{}",
                    item.source_id,
                    item.installment_number.unwrap_or(0),
                    format_date(item.actual_payment_on)
                ),
                Some(item.source_id),
            ),
        };
        if let Some(alert) = insert_alert_if_new(
            pool,
            NewAlertCandidate {
                kind: AlertKind::PaymentUpcoming,
                severity: AlertSeverity::Info,
                title: format!("まもなく引き落としがあります({})", item.name),
                message: format!(
                    "{} に {} の引き落とし({})があります。",
                    format_date(item.actual_payment_on),
                    item.name,
                    format_yen_jp(item.amount)
                ),
                dedupe_key,
                related_transaction_id: None,
                related_card_id: item.card_id,
                related_loan_id,
            },
            &now,
        )
        .await?
        {
            created_alerts.push(alert);
        }
    }

    // ------------------------------------------------------------
    // 5. 引き落としの確認 (WITHDRAWAL_MISMATCH / WITHDRAWAL_MISSING)
    // ------------------------------------------------------------
    let withdrawal_checks = check_withdrawals(pool, today).await?;
    for check in withdrawal_checks {
        let date_str = format_date(check.actual_payment_on);
        let mismatch_key = format!("withdrawal_mismatch:card:{}:{date_str}", check.card_id);
        let missing_key = format!("withdrawal_missing:card:{}:{date_str}", check.card_id);

        match check.status {
            WithdrawalCheckStatus::Matched => {
                resolved_count += resolve_alerts_by_dedupe_key(pool, &mismatch_key, &now).await?;
                resolved_count += resolve_alerts_by_dedupe_key(pool, &missing_key, &now).await?;
            }
            WithdrawalCheckStatus::AmountMismatch => {
                resolved_count += resolve_alerts_by_dedupe_key(pool, &missing_key, &now).await?;
                let actual = check.actual_amount.unwrap_or(0);
                if let Some(alert) = insert_alert_if_new(
                    pool,
                    NewAlertCandidate {
                        kind: AlertKind::WithdrawalMismatch,
                        severity: AlertSeverity::Warning,
                        title: format!("{}の引き落とし金額が一致しません", check.card_name),
                        message: format!(
                            "{date_str} の引き落とし: 計算 {} / 実際 {} (明細の取り込み漏れや要確認の利用がないか確認してください)。",
                            format_yen_jp(check.expected_amount),
                            format_yen_jp(actual)
                        ),
                        dedupe_key: mismatch_key,
                        related_transaction_id: None,
                        related_card_id: Some(check.card_id),
                        related_loan_id: None,
                    },
                    &now,
                )
                .await?
                {
                    created_alerts.push(alert);
                }
            }
            WithdrawalCheckStatus::Missing => {
                if let Some(alert) = insert_alert_if_new(
                    pool,
                    NewAlertCandidate {
                        kind: AlertKind::WithdrawalMissing,
                        severity: AlertSeverity::Warning,
                        title: format!("{}の引き落としが見つかりません", check.card_name),
                        message: format!(
                            "{date_str} の {} (計算 {}) の引き落としが見つかりません。",
                            check.card_name,
                            format_yen_jp(check.expected_amount)
                        ),
                        dedupe_key: missing_key,
                        related_transaction_id: None,
                        related_card_id: Some(check.card_id),
                        related_loan_id: None,
                    },
                    &now,
                )
                .await?
                {
                    created_alerts.push(alert);
                }
            }
        }
    }

    // ------------------------------------------------------------
    // 6. 解約予定カードの支払い完了 (PAYMENTS_FINISHED)
    // ------------------------------------------------------------
    let active_cards = list_cards(pool, false).await?;
    for card in active_cards {
        if !card.planned_cancel {
            continue;
        }
        // 新規登録直後の利用・ローンが 0 件のカードで早まって発火するのを防ぐ
        let tx_count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM transactions \
             WHERE card_id = ? AND payment_method = ? AND status != ?",
        )
        .bind(card.id)
        .bind(PaymentMethod::Card.as_str())
        .bind(TransactionStatus::Discarded.as_str())
        .fetch_one(pool)
        .await?;
        let loan_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM loans WHERE card_id = ? AND is_active = 1")
                .bind(card.id)
                .fetch_one(pool)
                .await?;
        if tx_count == 0 && loan_count == 0 {
            continue;
        }

        let remaining = card_remaining_payment(pool, card.id, today).await?;
        if remaining.total_remaining_amount == 0 && remaining.remaining_needs_review_amount == 0 {
            if let Some(alert) = insert_alert_if_new(
                pool,
                NewAlertCandidate {
                    kind: AlertKind::PaymentsFinished,
                    severity: AlertSeverity::Info,
                    title: format!("{}の支払いが完了しました", card.name),
                    message: format!(
                        "{}の支払いがすべて終わりました。解約の手続きができます",
                        card.name
                    ),
                    dedupe_key: format!("payments_finished:card:{}", card.id),
                    related_transaction_id: None,
                    related_card_id: Some(card.id),
                    related_loan_id: None,
                },
                &now,
            )
            .await?
            {
                created_alerts.push(alert);
            }
        }
    }

    // ------------------------------------------------------------
    // 7. ローン・分割払いの完済 (LOAN_COMPLETED)
    // ------------------------------------------------------------
    let active_loans = list_loan_records(pool, false).await?;
    for loan in active_loans {
        let progress = calculate_loan_progress(loan.schedule_rule(), today)?;
        if progress.remaining_count == 0 && progress.remaining_amount == 0 {
            if let Some(alert) = insert_alert_if_new(
                pool,
                NewAlertCandidate {
                    kind: AlertKind::LoanCompleted,
                    severity: AlertSeverity::Info,
                    title: format!("{}を完済しました", loan.name),
                    message: format!(
                        "{}({}回払い・合計 {})の支払いがすべて完了しました。",
                        loan.name,
                        loan.payment_count,
                        format_yen_jp(loan.total_amount)
                    ),
                    dedupe_key: format!("loan_completed:loan:{}", loan.id),
                    related_transaction_id: None,
                    related_card_id: loan.card_id,
                    related_loan_id: Some(loan.id),
                },
                &now,
            )
            .await?
            {
                created_alerts.push(alert);
            }
        }
    }

    // ------------------------------------------------------------
    // 8. 新しい定期的な支払い (RECURRING_NEW、店ごとに 1 回)
    // ------------------------------------------------------------
    let recurring_overview = detect_recurring_overview(pool, today).await?;
    for item in &recurring_overview.items {
        if item.mark_status == RecurringMarkStatus::Ignore {
            continue;
        }
        let yen = format_yen_jp(item.monthly_average);
        if let Some(alert) = insert_alert_if_new(
            pool,
            NewAlertCandidate {
                kind: AlertKind::RecurringNew,
                severity: AlertSeverity::Info,
                title: format!("新しい定期的な支払いを見つけました: {}", item.shop_name),
                message: format!(
                    "新しい定期的な支払いを見つけました: {} 月{}",
                    item.shop_name, yen
                ),
                dedupe_key: format!("recurring_new:shop:{}", item.shop_key),
                related_transaction_id: None,
                related_card_id: item.card_id,
                related_loan_id: None,
            },
            &now,
        )
        .await?
        {
            created_alerts.push(alert);
        }
    }

    let unread_count = count_unread_alerts(pool).await?;
    Ok(EvaluateAlertsResult {
        created_alerts,
        resolved_count,
        unread_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank_import::{get_default_bank_account, import_bank_csv};
    use crate::budget::{create_budget, CreateBudgetInput};
    use crate::card::{create_card, CardIssuer, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{
        confirm_review_expense, create_manual_expense, discard_expense, CreateManualExpenseInput,
    };
    use crate::loan::{create_loan, CreateLoanInput, LoanKind};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn first_expense_cat(pool: &SqlitePool) -> i64 {
        list_categories(pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ")[0]
            .id
    }

    async fn insert_review_tx(
        pool: &SqlitePool,
        used_on: NaiveDate,
        amount: i64,
        shop: &str,
        cat_id: i64,
        card_id: i64,
        reason: ReviewReason,
    ) -> i64 {
        let now = format_datetime(now_jst());
        let source = match reason {
            ReviewReason::CsvOnly => "CSV",
            ReviewReason::EmailOnly => "EMAIL",
        };
        let res = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, review_reason, memo, \
                created_at, updated_at, discarded_at\
             ) VALUES (?, ?, ?, ?, ?, 'CARD', ?, ?, 'NEEDS_REVIEW', ?, NULL, ?, ?, NULL)",
        )
        .bind(format_date(used_on))
        .bind(amount)
        .bind(shop)
        .bind(shop)
        .bind(cat_id)
        .bind(card_id)
        .bind(source)
        .bind(reason.as_str())
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("要確認明細挿入");
        res.last_insert_rowid()
    }

    #[tokio::test]
    async fn dedupes_alerts_and_auto_resolves_csv_only_on_confirm_and_discard() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cat_id = first_expense_cat(&pool).await;
        let card = create_card(
            &pool,
            CreateCardInput {
                name: "楽天カード".to_string(),
                issuer: CardIssuer::Rakuten,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: Some(ymd(2026, 12, 1)),
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カード");

        // 残高を新しく入れて BALANCE_STALE を抑制
        sqlx::query(
            "UPDATE bank_accounts SET last_balance = 500000, last_balance_on = '2026-12-22'",
        )
        .execute(&pool)
        .await
        .expect("残高更新");

        let tx_confirm = insert_review_tx(
            &pool,
            ymd(2026, 12, 10),
            9_800,
            "不明ショップA",
            cat_id,
            card.id,
            ReviewReason::CsvOnly,
        )
        .await;
        let tx_discard = insert_review_tx(
            &pool,
            ymd(2026, 12, 11),
            12_000,
            "不明ショップB",
            cat_id,
            card.id,
            ReviewReason::CsvOnly,
        )
        .await;
        let _tx_email = insert_review_tx(
            &pool,
            ymd(2026, 12, 12),
            1_500,
            "メール店",
            cat_id,
            card.id,
            ReviewReason::EmailOnly,
        )
        .await;

        let first = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("1回目評価");
        assert_eq!(first.created_alerts.len(), 3);
        assert_eq!(first.unread_count, 3);
        assert!(first.created_alerts.iter().any(|a| {
            a.kind == AlertKind::CsvOnly
                && a.severity == AlertSeverity::Critical
                && a.message.contains("メールが届いていない利用があります。身に覚えがなければカード会社に連絡してください")
        }));
        assert!(first
            .created_alerts
            .iter()
            .any(|a| a.kind == AlertKind::EmailOnly && a.severity == AlertSeverity::Info));

        // 2回目は dedupe_key により重複作成されない
        let second = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("2回目評価");
        assert!(second.created_alerts.is_empty());
        assert_eq!(second.unread_count, 3);

        // 1件目を確定、2件目を取り消し -> 自動解決される
        confirm_review_expense(&pool, tx_confirm)
            .await
            .expect("確定");
        discard_expense(&pool, tx_discard).await.expect("取り消し");

        let third = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("3回目評価");
        assert_eq!(third.resolved_count, 2);
        assert_eq!(third.unread_count, 1);

        let resolved = list_alerts(&pool, AlertFilter::Resolved)
            .await
            .expect("解決済み一覧");
        assert_eq!(resolved.len(), 2);
        assert!(resolved.iter().all(|a| a.kind == AlertKind::CsvOnly));
    }

    #[tokio::test]
    async fn evaluates_budget_balance_upcoming_withdrawal_and_loan_completed_alerts() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cat_id = first_expense_cat(&pool).await;
        let account = get_default_bank_account(&pool).await.expect("口座");

        // カード未登録時は BALANCE_STALE を作らない
        let no_card_eval = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("カードなし評価");
        assert!(no_card_eval.created_alerts.is_empty());

        // 楽天カード登録(残高未登録なので BALANCE_STALE が 1 件できる)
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
                bank_withdrawal_keyword: Some("ラクテンカ-ド".to_string()),
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("楽天");

        let stale_eval = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("残高なし評価");
        assert_eq!(stale_eval.created_alerts.len(), 1);
        assert_eq!(stale_eval.created_alerts[0].kind, AlertKind::BalanceStale);
        assert_eq!(
            stale_eval.created_alerts[0].message,
            "ゆうちょのCSVを取り込むと残高の見通しが正確になります"
        );

        // 予算: 全体 50,000円、食費 10,000円
        create_budget(
            &pool,
            CreateBudgetInput {
                category_id: None,
                monthly_limit: 50_000,
            },
        )
        .await
        .expect("全体予算");
        create_budget(
            &pool,
            CreateBudgetInput {
                category_id: Some(cat_id),
                monthly_limit: 10_000,
            },
        )
        .await
        .expect("食費予算");

        // 10月利用 15,000円 (11/27引き落とし確認対象)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 10, 10),
                amount: 15_000,
                shop_name: "10月店".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("10月利用");

        // 11月利用 40,000円 (12/28 引き落とし -> 12/25 時点では 3 日以内の PAYMENT_UPCOMING + 残高不足)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 15),
                amount: 40_000,
                shop_name: "11月店".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("11月利用");

        // 12月利用 41,000円 (全体 82% -> BUDGET_80、食費 410% -> BUDGET_100)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 10),
                amount: 41_000,
                shop_name: "12月スーパー".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("12月利用");

        // 完済済みローン(11/27 1回払い)
        create_loan(
            &pool,
            CreateLoanInput {
                name: "完済ローン".to_string(),
                card_id: None,
                kind: LoanKind::Installment,
                total_amount: 10_000,
                monthly_amount: 10_000,
                first_payment_on: ymd(2026, 11, 27),
                payment_count: 1,
                payment_day: 27,
                count_as_expense: None,
                memo: None,
            },
        )
        .await
        .expect("完済ローン");

        // 銀行CSV取り込み(11/27 楽天が金額違い 16,000円、残高 10,000円 @ 2026-12-20)
        let csv = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/11/27,,16000,自払 ﾗｸﾃﾝｶｰﾄﾞ,30000\n\
2026/12/20,,20000,現金引き出し,10000\n";
        import_bank_csv(&pool, account.id, "yucho.csv", csv.as_bytes())
            .await
            .expect("銀行CSV");

        // 2026-12-25 時点で評価(12/28 は 3 日後)
        let res = evaluate_alerts(&pool, ymd(2026, 12, 25))
            .await
            .expect("総合評価");
        let kinds: Vec<AlertKind> = res.created_alerts.iter().map(|a| a.kind).collect();
        assert!(kinds.contains(&AlertKind::Budget80));
        assert!(kinds.contains(&AlertKind::Budget100));
        assert!(kinds.contains(&AlertKind::BalanceShortage));
        assert!(kinds.contains(&AlertKind::PaymentUpcoming));
        assert!(kinds.contains(&AlertKind::WithdrawalMismatch));
        assert!(kinds.contains(&AlertKind::LoanCompleted));
        // BALANCE_STALE は残高が新しくなったので自動解決
        assert_eq!(res.resolved_count, 1);

        // 既読・解決の操作と OS 通知フラグ
        let shortage_alert = res
            .created_alerts
            .iter()
            .find(|a| a.kind == AlertKind::BalanceShortage)
            .expect("残高不足アラート");
        assert!(shortage_alert.should_send_os_notification());
        assert!(mark_alert_notified(&pool, shortage_alert.id)
            .await
            .expect("通知済み記録"));
        assert!(!mark_alert_notified(&pool, shortage_alert.id)
            .await
            .expect("2回目はfalse"));

        // プライバシー既定(include_details = false)で金額・カード名が出ないこと
        let (title_private, body_private) = format_os_notification(shortage_alert, false);
        assert_eq!(title_private, "家計簿");
        assert!(!body_private.contains("楽天"));
        assert!(!body_private.contains("40,000"));
        assert!(!body_private.contains("30,000"));

        let (title_detail, body_detail) = format_os_notification(shortage_alert, true);
        assert!(title_detail.contains("残高が不足"));
        assert!(body_detail.contains("楽天カード"));

        let read = mark_alert_read(&pool, shortage_alert.id)
            .await
            .expect("既読");
        assert!(read.read_at.is_some());
        let resolved = resolve_alert(&pool, shortage_alert.id).await.expect("解決");
        assert!(resolved.resolved_at.is_some());
    }

    #[tokio::test]
    async fn fires_payments_finished_once_for_planned_cancel_card_when_remaining_reaches_zero() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cat_id = first_expense_cat(&pool).await;

        sqlx::query(
            "UPDATE bank_accounts SET last_balance = 500000, last_balance_on = '2026-12-22'",
        )
        .execute(&pool)
        .await
        .expect("残高更新");

        let paidy = create_card(
            &pool,
            CreateCardInput {
                name: "ペイディ".to_string(),
                issuer: CardIssuer::Paidy,
                kind: CardKind::Bnpl,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: None,
                email_tracking_since: None,
                bank_withdrawal_keyword: None,
                planned_cancel: true,
                memo: None,
            },
        )
        .await
        .expect("ペイディ");

        // 新規登録直後(利用・ローンなし)はまだ発火しない
        let before_any = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("利用前評価");
        assert!(before_any
            .created_alerts
            .iter()
            .all(|a| a.kind != AlertKind::PaymentsFinished));

        // 11月利用 -> 支払日 2026-12-28(月)
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 11, 20),
                amount: 6_000,
                shop_name: "ネット買い物".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(paidy.id),
                memo: None,
            },
        )
        .await
        .expect("11月利用");

        // 支払日前(12/23)はまだ残り支払いがあるので発火しない
        let before_pay = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("支払日前評価");
        assert!(before_pay
            .created_alerts
            .iter()
            .all(|a| a.kind != AlertKind::PaymentsFinished));

        // 支払日当日(12/28: remaining は as_of より後なので 0 円) -> 発火する
        let on_pay = evaluate_alerts(&pool, ymd(2026, 12, 28))
            .await
            .expect("支払日評価");
        let finished: Vec<_> = on_pay
            .created_alerts
            .iter()
            .filter(|a| a.kind == AlertKind::PaymentsFinished)
            .collect();
        assert_eq!(finished.len(), 1);
        assert_eq!(
            finished[0].message,
            "ペイディの支払いがすべて終わりました。解約の手続きができます"
        );
        assert_eq!(finished[0].related_card_id, Some(paidy.id));

        // 翌日の再評価では重複作成されない
        let next_day = evaluate_alerts(&pool, ymd(2026, 12, 29))
            .await
            .expect("翌日評価");
        assert!(next_day
            .created_alerts
            .iter()
            .all(|a| a.kind != AlertKind::PaymentsFinished));
    }

    #[tokio::test]
    async fn notification_settings_default_and_update() {
        let pool = open_in_memory().await.expect("メモリDB");
        let defaults = get_notification_settings(&pool)
            .await
            .expect("既定設定取得");
        assert!(defaults.os_notifications_enabled);
        assert!(!defaults.include_details);

        let updated = update_notification_settings(
            &pool,
            NotificationSettings {
                os_notifications_enabled: false,
                include_details: true,
            },
        )
        .await
        .expect("設定更新");
        assert!(!updated.os_notifications_enabled);
        assert!(updated.include_details);
    }

    #[tokio::test]
    async fn fires_recurring_new_alert_once_per_shop() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cat_id = first_expense_cat(&pool).await;

        // 2か月連続のサブスクを作成
        for date in [ymd(2026, 11, 15), ymd(2026, 12, 15)] {
            create_manual_expense(
                &pool,
                CreateManualExpenseInput {
                    used_on: date,
                    amount: 1_490,
                    shop_name: "Netflix".to_string(),
                    category_id: cat_id,
                    payment_method: PaymentMethod::Cash,
                    card_id: None,
                    memo: None,
                },
            )
            .await
            .expect("サブスク支出");
        }

        let first = evaluate_alerts(&pool, ymd(2026, 12, 23))
            .await
            .expect("1回目評価");
        let recurring_alerts: Vec<_> = first
            .created_alerts
            .iter()
            .filter(|a| a.kind == AlertKind::RecurringNew)
            .collect();
        assert_eq!(recurring_alerts.len(), 1);
        assert_eq!(recurring_alerts[0].severity, AlertSeverity::Info);
        assert!(!recurring_alerts[0].should_send_os_notification());
        assert_eq!(
            recurring_alerts[0].message,
            "新しい定期的な支払いを見つけました: Netflix 月¥1,490"
        );

        // 翌月に 3 回目が来ても、同じ店では二度と作られない
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2027, 1, 15),
                amount: 1_490,
                shop_name: "Netflix".to_string(),
                category_id: cat_id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("3か月目");

        let second = evaluate_alerts(&pool, ymd(2027, 1, 20))
            .await
            .expect("2回目評価");
        assert!(second
            .created_alerts
            .iter()
            .all(|a| a.kind != AlertKind::RecurringNew));
    }
}
