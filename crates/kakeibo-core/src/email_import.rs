//! 利用通知メールの取り込み・二重取り込み防止・CSV 先着対応・同期状態管理。
//!
//! セキュリティ上の決まりとして、メール本文は DB に保存せず、
//! `failure_reason` や `last_error` にも本文・金額・店名を含めない。

use chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::card::{list_cards, Card, CardIssuer};
use crate::category_rule::match_category_for_shop_in_tx;
use crate::db::{get_setting, set_setting};
use crate::email_parse::{
    all_email_parsers, body_contains_card_last4, CardEmailParser, ExtractedEmail,
};
use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, TransactionSource, TransactionStatus};
use crate::matching::{
    find_matching_csv_for_email, ExistingCsvForEmail, MATCH_DATE_TOLERANCE_DAYS,
};
use crate::shop_name::normalize_shop_name;
use crate::time::{
    format_date, format_datetime, jst_offset, now_jst, parse_date_db, parse_datetime_db,
};

/// `app_settings` に保存する Google OAuth クライアント ID のキー。
pub const SETTING_GMAIL_CLIENT_ID: &str = "gmail_client_id";

/// 取り込み開始日の既定値(今日の 30 日前)。
pub const DEFAULT_EMAIL_SYNC_LOOKBACK_DAYS: i64 = 30;

/// 複数カードから特定できなかった場合に `email_messages.failure_reason` へ残す文言。
pub const CARD_AMBIGUOUS_REASON: &str = "カードを特定できませんでした";

/// 該当会社の有効なカードが 0 枚のときに `email_messages.failure_reason` へ残す文言。
pub const NO_CARD_REASON: &str = "対象のカードが登録されていません";

/// `email_messages.status` の値。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EmailMessageStatus {
    Imported,
    Ignored,
    Failed,
    NoCard,
}

impl EmailMessageStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Imported => "IMPORTED",
            Self::Ignored => "IGNORED",
            Self::Failed => "FAILED",
            Self::NoCard => "NO_CARD",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "IMPORTED" => Ok(Self::Imported),
            "IGNORED" => Ok(Self::Ignored),
            "FAILED" => Ok(Self::Failed),
            "NO_CARD" => Ok(Self::NoCard),
            _ => Err(KakeiboError::DataIntegrity(
                "メール処理状態の値が不正です。".to_string(),
            )),
        }
    }
}

/// 1 通のメール取り込み結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailIngestResult {
    pub status: EmailMessageStatus,
    /// すでに処理済み(`IMPORTED` / `IGNORED`)のためスキップした場合は true。
    pub already_processed: bool,
    pub issuer: Option<CardIssuer>,
    /// 新しく作成した暫定(`PROVISIONAL`)明細の件数。
    pub created_count: usize,
    /// 先に取り込み済みの CSV 明細と対応づけた件数。
    pub matched_existing_csv_count: usize,
    /// 再送メール対策で重複スキップした件数。
    pub skipped_duplicate_count: usize,
}

/// 1 回の同期実行の集計結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EmailSyncSummary {
    pub checked_count: usize,
    pub imported_count: usize,
    pub ignored_count: usize,
    pub failed_count: usize,
    pub no_card_count: usize,
    pub transaction_count: usize,
}

/// DB の `email_sync_state` (1 行) と既定値解決後の同期状態。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailSyncState {
    pub last_synced_at: Option<DateTime<FixedOffset>>,
    pub sync_start_on: NaiveDate,
    pub last_error: Option<String>,
    pub last_imported_count: usize,
    pub last_ignored_count: usize,
    pub last_failed_count: usize,
    pub last_no_card_count: usize,
    pub last_transaction_count: usize,
}

/// 設定画面に表示する「解析できなかったメール」の 1 行(本文は持たない)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedEmailMessage {
    pub id: i64,
    pub gmail_message_id: String,
    pub issuer: Option<CardIssuer>,
    pub from_address: String,
    pub subject: String,
    pub received_at: DateTime<FixedOffset>,
    pub failure_reason: Option<String>,
    pub created_at: DateTime<FixedOffset>,
}

#[derive(Debug, FromRow)]
struct EmailSyncStateRow {
    last_synced_at: Option<String>,
    sync_start_on: Option<String>,
    last_error: Option<String>,
    last_imported_count: i64,
    last_ignored_count: i64,
    last_failed_count: i64,
    last_no_card_count: i64,
    last_transaction_count: i64,
}

#[derive(Debug, FromRow)]
struct FailedEmailRow {
    id: i64,
    gmail_message_id: String,
    issuer: Option<String>,
    from_address: String,
    subject: String,
    received_at: String,
    failure_reason: Option<String>,
    created_at: String,
}

#[derive(Debug, FromRow)]
struct CandidateCsvTxRow {
    id: i64,
    used_on: String,
    amount: i64,
    shop_name_normalized: String,
    status: String,
    review_reason: Option<String>,
}

/// `app_settings` から保存済みの Google OAuth クライアント ID を取得する。
pub async fn get_gmail_client_id(pool: &SqlitePool) -> Result<Option<String>> {
    let raw = get_setting(pool, SETTING_GMAIL_CLIENT_ID).await?;
    Ok(raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()))
}

/// `app_settings` に Google OAuth クライアント ID を保存する。
pub async fn set_gmail_client_id(pool: &SqlitePool, client_id: &str) -> Result<String> {
    let trimmed = client_id.trim();
    if trimmed.is_empty() {
        return Err(KakeiboError::Validation(
            "クライアントIDを入力してください。".to_string(),
        ));
    }
    set_setting(pool, SETTING_GMAIL_CLIENT_ID, trimmed).await?;
    Ok(trimmed.to_string())
}

/// 既定の取り込み開始日(今日の 30 日前)を返す。
pub fn default_sync_start_on(today: NaiveDate) -> NaiveDate {
    today - Duration::days(DEFAULT_EMAIL_SYNC_LOOKBACK_DAYS)
}

/// Gmail 検索クエリの `after:` に入れる日付を決定する。
///
/// 前回の取り込み日時がなければ `sync_start_on`、あれば「前回の取り込み日の前日」と
/// `sync_start_on` のうち新しい方を使う。
pub fn compute_gmail_after_date(state: &EmailSyncState) -> NaiveDate {
    match state.last_synced_at {
        Some(last_synced) => {
            let prev_day =
                last_synced.with_timezone(&jst_offset()).date_naive() - Duration::days(1);
            state.sync_start_on.max(prev_day)
        }
        None => state.sync_start_on,
    }
}

/// 現在の Gmail 同期状態を取得する(`sync_start_on` が未設定なら今日の 30 日前を返す)。
pub async fn get_email_sync_state(pool: &SqlitePool) -> Result<EmailSyncState> {
    let row: Option<EmailSyncStateRow> = sqlx::query_as(
        "SELECT last_synced_at, sync_start_on, last_error, \
                last_imported_count, last_ignored_count, last_failed_count, \
                last_no_card_count, last_transaction_count \
         FROM email_sync_state WHERE id = 1",
    )
    .fetch_optional(pool)
    .await?;

    let default_start = default_sync_start_on(now_jst().date_naive());
    let Some(row) = row else {
        return Ok(EmailSyncState {
            last_synced_at: None,
            sync_start_on: default_start,
            last_error: None,
            last_imported_count: 0,
            last_ignored_count: 0,
            last_failed_count: 0,
            last_no_card_count: 0,
            last_transaction_count: 0,
        });
    };

    let last_synced_at = match row.last_synced_at {
        Some(raw) => Some(parse_datetime_db(&raw)?),
        None => None,
    };
    let sync_start_on = match row.sync_start_on {
        Some(raw) => parse_date_db(&raw)?,
        None => default_start,
    };

    Ok(EmailSyncState {
        last_synced_at,
        sync_start_on,
        last_error: row.last_error,
        last_imported_count: usize::try_from(row.last_imported_count).unwrap_or(0),
        last_ignored_count: usize::try_from(row.last_ignored_count).unwrap_or(0),
        last_failed_count: usize::try_from(row.last_failed_count).unwrap_or(0),
        last_no_card_count: usize::try_from(row.last_no_card_count).unwrap_or(0),
        last_transaction_count: usize::try_from(row.last_transaction_count).unwrap_or(0),
    })
}

/// 取り込み開始日(`sync_start_on`)を更新する。
pub async fn set_email_sync_start_on(
    pool: &SqlitePool,
    sync_start_on: NaiveDate,
) -> Result<EmailSyncState> {
    let today = now_jst().date_naive();
    if sync_start_on > today {
        return Err(KakeiboError::Validation(
            "取り込み開始日に未来の日付は設定できません。".to_string(),
        ));
    }

    sqlx::query(
        "INSERT INTO email_sync_state (id, sync_start_on) VALUES (1, ?) \
         ON CONFLICT(id) DO UPDATE SET sync_start_on = excluded.sync_start_on",
    )
    .bind(format_date(sync_start_on))
    .execute(pool)
    .await?;

    get_email_sync_state(pool).await
}

/// 同期成功時の結果と最終同期日時を記録する。
pub async fn record_email_sync_success(
    pool: &SqlitePool,
    summary: &EmailSyncSummary,
) -> Result<EmailSyncState> {
    let now = format_datetime(now_jst());
    let imported = i64::try_from(summary.imported_count).unwrap_or(i64::MAX);
    let ignored = i64::try_from(summary.ignored_count).unwrap_or(i64::MAX);
    let failed = i64::try_from(summary.failed_count).unwrap_or(i64::MAX);
    let no_card = i64::try_from(summary.no_card_count).unwrap_or(i64::MAX);
    let tx_count = i64::try_from(summary.transaction_count).unwrap_or(i64::MAX);

    sqlx::query(
        "INSERT INTO email_sync_state (\
            id, last_synced_at, last_error, \
            last_imported_count, last_ignored_count, last_failed_count, \
            last_no_card_count, last_transaction_count\
         ) VALUES (1, ?, NULL, ?, ?, ?, ?, ?) \
         ON CONFLICT(id) DO UPDATE SET \
            last_synced_at = excluded.last_synced_at, \
            last_error = NULL, \
            last_imported_count = excluded.last_imported_count, \
            last_ignored_count = excluded.last_ignored_count, \
            last_failed_count = excluded.last_failed_count, \
            last_no_card_count = excluded.last_no_card_count, \
            last_transaction_count = excluded.last_transaction_count",
    )
    .bind(&now)
    .bind(imported)
    .bind(ignored)
    .bind(failed)
    .bind(no_card)
    .bind(tx_count)
    .execute(pool)
    .await?;

    get_email_sync_state(pool).await
}

/// 同期失敗時のエラーメッセージ(本文・明細情報を含まない短い理由)を記録する。
pub async fn record_email_sync_error(
    pool: &SqlitePool,
    error_message: &str,
) -> Result<EmailSyncState> {
    let short_msg: String = error_message.trim().chars().take(200).collect();
    sqlx::query(
        "INSERT INTO email_sync_state (id, last_error) VALUES (1, ?) \
         ON CONFLICT(id) DO UPDATE SET last_error = excluded.last_error",
    )
    .bind(&short_msg)
    .execute(pool)
    .await?;

    get_email_sync_state(pool).await
}

/// 指定した Gmail メッセージ ID がすでに処理済み(`IMPORTED` / `IGNORED`)か確認する。
///
/// `FAILED` や `NO_CARD` はカード登録後やパーサー改善後に再試行できるよう未完了とみなす。
pub async fn is_email_already_processed(pool: &SqlitePool, gmail_message_id: &str) -> Result<bool> {
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM email_messages WHERE gmail_message_id = ?")
            .bind(gmail_message_id)
            .fetch_optional(pool)
            .await?;

    Ok(matches!(status.as_deref(), Some("IMPORTED" | "IGNORED")))
}

/// 解析できなかったメール(`status = 'FAILED'`)の一覧を新しい順で返す。
pub async fn list_failed_email_messages(pool: &SqlitePool) -> Result<Vec<FailedEmailMessage>> {
    let rows: Vec<FailedEmailRow> = sqlx::query_as(
        "SELECT id, gmail_message_id, issuer, from_address, subject, \
                received_at, failure_reason, created_at \
         FROM email_messages \
         WHERE status = 'FAILED' \
         ORDER BY received_at DESC, id DESC",
    )
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let issuer = match row.issuer {
            Some(raw) => Some(CardIssuer::parse_input(&raw).map_err(|_| {
                KakeiboError::DataIntegrity("メールのカード会社値が不正です。".to_string())
            })?),
            None => None,
        };
        out.push(FailedEmailMessage {
            id: row.id,
            gmail_message_id: row.gmail_message_id,
            issuer,
            from_address: row.from_address,
            subject: row.subject,
            received_at: parse_datetime_db(&row.received_at)?,
            failure_reason: row.failure_reason,
            created_at: parse_datetime_db(&row.created_at)?,
        });
    }
    Ok(out)
}

/// メールから新規作成する明細の既定カテゴリ(支出の「その他」)の ID を取得する。
async fn resolve_default_other_category_id(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<i64> {
    let other_id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM categories WHERE kind = 'EXPENSE' AND name = 'その他' ORDER BY id ASC LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = other_id {
        return Ok(id);
    }

    let fallback_id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM categories WHERE kind = 'EXPENSE' AND is_active = 1 ORDER BY sort_order DESC, id DESC LIMIT 1",
    )
    .fetch_optional(&mut **tx)
    .await?;
    fallback_id.ok_or_else(|| {
        KakeiboError::DataIntegrity("支出の既定カテゴリが見つかりませんでした。".to_string())
    })
}

/// 同じ会社の有効なカード一覧から対象カードを決定する。
///
/// - 0 枚: `None` (`NO_CARD`)
/// - 1 枚: そのカード(`warning = None`)
/// - 複数枚: 本文に下 4 桁が一致するカードが 1 枚だけあればそれを選ぶ。
///   決まらなければ最初の 1 枚を選び、`warning = Some(CARD_AMBIGUOUS_REASON)` を返す。
fn select_card_for_email<'a>(
    active_issuer_cards: &'a [Card],
    body: &str,
) -> Option<(&'a Card, Option<&'static str>)> {
    match active_issuer_cards.len() {
        0 => None,
        1 => Some((&active_issuer_cards[0], None)),
        _ => {
            let matched: Vec<&Card> = active_issuer_cards
                .iter()
                .filter(|card| {
                    card.last4
                        .as_deref()
                        .is_some_and(|l4| body_contains_card_last4(body, l4))
                })
                .collect();
            if matched.len() == 1 {
                Some((matched[0], None))
            } else {
                Some((&active_issuer_cards[0], Some(CARD_AMBIGUOUS_REASON)))
            }
        }
    }
}

/// `email_messages` に 1 通分の処理結果を挿入または更新し、レコード ID を返す(本文は保存しない)。
#[allow(clippy::too_many_arguments)]
async fn upsert_email_message(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    existing_id: Option<i64>,
    email: &ExtractedEmail,
    issuer: Option<CardIssuer>,
    status: EmailMessageStatus,
    failure_reason: Option<&str>,
    transaction_count: usize,
    now: &str,
) -> Result<i64> {
    let issuer_str = issuer.map(CardIssuer::as_str);
    let received_at_str = format_datetime(email.received_at);
    let tx_count_i64 = i64::try_from(transaction_count).unwrap_or(i64::MAX);

    match existing_id {
        Some(id) => {
            sqlx::query(
                "UPDATE email_messages \
                 SET issuer = ?, from_address = ?, subject = ?, received_at = ?, \
                     status = ?, failure_reason = ?, transaction_count = ? \
                 WHERE id = ?",
            )
            .bind(issuer_str)
            .bind(&email.from_address)
            .bind(&email.subject)
            .bind(&received_at_str)
            .bind(status.as_str())
            .bind(failure_reason)
            .bind(tx_count_i64)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            Ok(id)
        }
        None => {
            let res = sqlx::query(
                "INSERT INTO email_messages (\
                    gmail_message_id, issuer, from_address, subject, received_at, \
                    status, failure_reason, transaction_count, created_at\
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&email.gmail_message_id)
            .bind(issuer_str)
            .bind(&email.from_address)
            .bind(&email.subject)
            .bind(&received_at_str)
            .bind(status.as_str())
            .bind(failure_reason)
            .bind(tx_count_i64)
            .bind(now)
            .execute(&mut **tx)
            .await?;
            Ok(res.last_insert_rowid())
        }
    }
}

/// 同じカード・同じ利用日時・同じ金額のメール明細が別メールからすでに登録済みか確認する(再送メール対策)。
async fn is_duplicate_email_usage(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    card_id: i64,
    current_email_message_id: i64,
    used_on: NaiveDate,
    used_at: Option<DateTime<FixedOffset>>,
    amount: i64,
    shop_name_normalized: &str,
) -> Result<bool> {
    let count: i64 = match used_at {
        Some(dt) => {
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM transactions \
                 WHERE card_id = ? AND used_at = ? AND amount = ? \
                   AND (source = ? OR email_message_id IS NOT NULL) \
                   AND (email_message_id IS NULL OR email_message_id != ?)",
            )
            .bind(card_id)
            .bind(format_datetime(dt))
            .bind(amount)
            .bind(TransactionSource::Email.as_str())
            .bind(current_email_message_id)
            .fetch_one(&mut **tx)
            .await?
        }
        None => {
            sqlx::query_scalar(
                "SELECT COUNT(*) FROM transactions \
                 WHERE card_id = ? AND used_on = ? AND used_at IS NULL \
                   AND amount = ? AND shop_name_normalized = ? \
                   AND (source = ? OR email_message_id IS NOT NULL) \
                   AND (email_message_id IS NULL OR email_message_id != ?)",
            )
            .bind(card_id)
            .bind(format_date(used_on))
            .bind(amount)
            .bind(shop_name_normalized)
            .bind(TransactionSource::Email.as_str())
            .bind(current_email_message_id)
            .fetch_one(&mut **tx)
            .await?
        }
    };
    Ok(count > 0)
}

/// 登録済みの全カード会社パーサーを使って 1 通のメールを取り込む。
pub async fn ingest_extracted_email(
    pool: &SqlitePool,
    email: &ExtractedEmail,
) -> Result<EmailIngestResult> {
    let parsers = all_email_parsers();
    ingest_extracted_email_with_parsers(pool, email, &parsers).await
}

/// 指定したパーサー一覧を使って 1 通のメールを 1 トランザクションで取り込む。
pub async fn ingest_extracted_email_with_parsers(
    pool: &SqlitePool,
    email: &ExtractedEmail,
    parsers: &[Box<dyn CardEmailParser>],
) -> Result<EmailIngestResult> {
    if email.gmail_message_id.trim().is_empty() {
        return Err(KakeiboError::Validation(
            "Gmail のメッセージIDが空です。".to_string(),
        ));
    }

    // トランザクション開始前に有効カード一覧を取得しておく(単一接続のメモリDBでのデッドロック防止)
    let active_cards = list_cards(pool, false).await?;

    let now = format_datetime(now_jst());
    let mut tx = pool.begin().await?;

    // 1. gmail_message_id の重複チェック
    let existing_row: Option<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, status, issuer FROM email_messages WHERE gmail_message_id = ?")
            .bind(&email.gmail_message_id)
            .fetch_optional(&mut *tx)
            .await?;

    let existing_id = if let Some((id, status_raw, issuer_raw)) = existing_row {
        let status = EmailMessageStatus::parse_db(&status_raw)?;
        if matches!(
            status,
            EmailMessageStatus::Imported | EmailMessageStatus::Ignored
        ) {
            let issuer = match issuer_raw {
                Some(raw) => CardIssuer::parse_input(&raw).ok(),
                None => None,
            };
            return Ok(EmailIngestResult {
                status,
                already_processed: true,
                issuer,
                created_count: 0,
                matched_existing_csv_count: 0,
                skipped_duplicate_count: 0,
            });
        }
        Some(id)
    } else {
        None
    };

    // 2. 対応パーサーと無視対象(速報など)の判定
    let matched_parser = parsers
        .iter()
        .find(|p| p.supports(&email.from_address, &email.subject));

    let Some(parser) = matched_parser else {
        upsert_email_message(
            &mut tx,
            existing_id,
            email,
            None,
            EmailMessageStatus::Ignored,
            None,
            0,
            &now,
        )
        .await?;
        tx.commit().await?;
        return Ok(EmailIngestResult {
            status: EmailMessageStatus::Ignored,
            already_processed: false,
            issuer: None,
            created_count: 0,
            matched_existing_csv_count: 0,
            skipped_duplicate_count: 0,
        });
    };

    let issuer = parser.issuer();
    if parser.is_ignorable(&email.subject) {
        upsert_email_message(
            &mut tx,
            existing_id,
            email,
            Some(issuer),
            EmailMessageStatus::Ignored,
            None,
            0,
            &now,
        )
        .await?;
        tx.commit().await?;
        return Ok(EmailIngestResult {
            status: EmailMessageStatus::Ignored,
            already_processed: false,
            issuer: Some(issuer),
            created_count: 0,
            matched_existing_csv_count: 0,
            skipped_duplicate_count: 0,
        });
    }

    // 3. 本文の解析
    let usages = match parser.parse(&email.body) {
        Ok(items) if !items.is_empty() => items,
        Ok(_) => {
            upsert_email_message(
                &mut tx,
                existing_id,
                email,
                Some(issuer),
                EmailMessageStatus::Failed,
                Some("本文から利用明細を読み取れませんでした。"),
                0,
                &now,
            )
            .await?;
            tx.commit().await?;
            return Ok(EmailIngestResult {
                status: EmailMessageStatus::Failed,
                already_processed: false,
                issuer: Some(issuer),
                created_count: 0,
                matched_existing_csv_count: 0,
                skipped_duplicate_count: 0,
            });
        }
        Err(err) => {
            let reason = err.user_message();
            upsert_email_message(
                &mut tx,
                existing_id,
                email,
                Some(issuer),
                EmailMessageStatus::Failed,
                Some(&reason),
                0,
                &now,
            )
            .await?;
            tx.commit().await?;
            return Ok(EmailIngestResult {
                status: EmailMessageStatus::Failed,
                already_processed: false,
                issuer: Some(issuer),
                created_count: 0,
                matched_existing_csv_count: 0,
                skipped_duplicate_count: 0,
            });
        }
    };

    // 4. カードの特定(有効なカードから issuer と下4桁で選ぶ)
    let issuer_cards: Vec<Card> = active_cards
        .into_iter()
        .filter(|c| c.issuer == issuer)
        .collect();

    let Some((card, card_warning)) = select_card_for_email(&issuer_cards, &email.body) else {
        upsert_email_message(
            &mut tx,
            existing_id,
            email,
            Some(issuer),
            EmailMessageStatus::NoCard,
            Some(NO_CARD_REASON),
            0,
            &now,
        )
        .await?;
        tx.commit().await?;
        return Ok(EmailIngestResult {
            status: EmailMessageStatus::NoCard,
            already_processed: false,
            issuer: Some(issuer),
            created_count: 0,
            matched_existing_csv_count: 0,
            skipped_duplicate_count: 0,
        });
    };

    // 5. email_messages を保存し、各利用を明細へ反映する
    let email_message_id = upsert_email_message(
        &mut tx,
        existing_id,
        email,
        Some(issuer),
        EmailMessageStatus::Imported,
        card_warning,
        0,
        &now,
    )
    .await?;

    let default_category_id = resolve_default_other_category_id(&mut tx).await?;
    let mut created_count = 0usize;
    let mut matched_existing_csv_count = 0usize;
    let mut skipped_duplicate_count = 0usize;
    let mut earliest_used_on: Option<NaiveDate> = None;

    for usage in &usages {
        let shop_normalized = normalize_shop_name(&usage.shop_name);

        // (a) 再送メール対策: 同じカード・同じ利用日時・同じ金額のメール明細があれば作らない
        if is_duplicate_email_usage(
            &mut tx,
            card.id,
            email_message_id,
            usage.used_on,
            usage.used_at,
            usage.amount,
            &shop_normalized,
        )
        .await?
        {
            skipped_duplicate_count += 1;
            continue;
        }

        // (b) CSV が先に取り込み済みなら新しい暫定を作らず、確定済みの行に email_message_id を記録する
        let from_date = format_date(usage.used_on - Duration::days(MATCH_DATE_TOLERANCE_DAYS));
        let to_date = format_date(usage.used_on + Duration::days(MATCH_DATE_TOLERANCE_DAYS));
        let csv_rows: Vec<CandidateCsvTxRow> = sqlx::query_as(
            "SELECT id, used_on, amount, shop_name_normalized, status, review_reason \
             FROM transactions \
             WHERE card_id = ? \
               AND source = ? \
               AND email_message_id IS NULL \
               AND status IN (?, ?) \
               AND used_on >= ? AND used_on <= ? \
               AND amount = ? \
             ORDER BY id ASC",
        )
        .bind(card.id)
        .bind(TransactionSource::Csv.as_str())
        .bind(TransactionStatus::Confirmed.as_str())
        .bind(TransactionStatus::NeedsReview.as_str())
        .bind(&from_date)
        .bind(&to_date)
        .bind(usage.amount)
        .fetch_all(&mut *tx)
        .await?;

        let mut candidates = Vec::with_capacity(csv_rows.len());
        for row in &csv_rows {
            candidates.push(ExistingCsvForEmail {
                transaction_id: row.id,
                used_on: parse_date_db(&row.used_on)?,
                amount: row.amount,
                shop_name_normalized: row.shop_name_normalized.clone(),
            });
        }

        let used_at_str = usage.used_at.map(format_datetime);

        if let Some(matched_id) =
            find_matching_csv_for_email(usage.used_on, usage.amount, &shop_normalized, &candidates)
        {
            let matched_row = csv_rows.iter().find(|r| r.id == matched_id);
            let should_confirm_csv_only = matched_row.is_some_and(|r| {
                r.status == TransactionStatus::NeedsReview.as_str()
                    && r.review_reason.as_deref() == Some("CSV_ONLY")
            });

            if should_confirm_csv_only {
                sqlx::query(
                    "UPDATE transactions \
                     SET email_message_id = ?, used_at = COALESCE(used_at, ?), \
                         status = ?, review_reason = NULL, updated_at = ? \
                     WHERE id = ?",
                )
                .bind(email_message_id)
                .bind(&used_at_str)
                .bind(TransactionStatus::Confirmed.as_str())
                .bind(&now)
                .bind(matched_id)
                .execute(&mut *tx)
                .await?;
            } else {
                sqlx::query(
                    "UPDATE transactions \
                     SET email_message_id = ?, used_at = COALESCE(used_at, ?), updated_at = ? \
                     WHERE id = ?",
                )
                .bind(email_message_id)
                .bind(&used_at_str)
                .bind(&now)
                .bind(matched_id)
                .execute(&mut *tx)
                .await?;
            }
            matched_existing_csv_count += 1;
        } else {
            // (c) 新規の暫定(PROVISIONAL)明細を作成(ルールでカテゴリを決め、当てはまらなければ「その他」)
            let category_id = match match_category_for_shop_in_tx(&mut tx, &shop_normalized).await?
            {
                Some(rule) => rule.category_id,
                None => default_category_id,
            };
            sqlx::query(
                "INSERT INTO transactions (\
                    used_on, used_at, amount, shop_name, shop_name_normalized, category_id, \
                    payment_method, card_id, source, status, email_message_id, \
                    memo, created_at, updated_at, discarded_at\
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?, NULL)",
            )
            .bind(format_date(usage.used_on))
            .bind(&used_at_str)
            .bind(usage.amount)
            .bind(&usage.shop_name)
            .bind(&shop_normalized)
            .bind(category_id)
            .bind(PaymentMethod::Card.as_str())
            .bind(card.id)
            .bind(TransactionSource::Email.as_str())
            .bind(TransactionStatus::Provisional.as_str())
            .bind(email_message_id)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            created_count += 1;
        }

        earliest_used_on = Some(match earliest_used_on {
            Some(cur) => cur.min(usage.used_on),
            None => usage.used_on,
        });
    }

    let total_linked = created_count + matched_existing_csv_count;
    sqlx::query("UPDATE email_messages SET transaction_count = ? WHERE id = ?")
        .bind(i64::try_from(total_linked).unwrap_or(i64::MAX))
        .bind(email_message_id)
        .execute(&mut *tx)
        .await?;

    // 6. カードの email_tracking_since が NULL なら最初のメールの利用日を設定する
    if card.email_tracking_since.is_none() {
        if let Some(first_date) = earliest_used_on {
            sqlx::query(
                "UPDATE cards \
                 SET email_tracking_since = ?, updated_at = ? \
                 WHERE id = ? AND email_tracking_since IS NULL",
            )
            .bind(format_date(first_date))
            .bind(&now)
            .bind(card.id)
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await?;

    Ok(EmailIngestResult {
        status: EmailMessageStatus::Imported,
        already_processed: false,
        issuer: Some(issuer),
        created_count,
        matched_existing_csv_count,
        skipped_duplicate_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, get_card, CardKind, CreateCardInput};
    use crate::card_import::{commit_card_csv_import, stage_card_csv, CardCsvFoundBy};
    use crate::db::open_in_memory;
    use crate::expense::{list_monthly_expenses, list_needs_review_expenses};

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn add_card(
        pool: &SqlitePool,
        name: &str,
        issuer: CardIssuer,
        last4: Option<&str>,
        email_tracking_since: Option<NaiveDate>,
    ) -> Card {
        create_card(
            pool,
            CreateCardInput {
                name: name.to_string(),
                issuer,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: last4.map(ToString::to_string),
                email_tracking_since,
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カード登録")
    }

    fn sample_email(id: &str, from: &str, subject: &str, body: &str) -> ExtractedEmail {
        ExtractedEmail {
            gmail_message_id: id.to_string(),
            from_address: from.to_string(),
            subject: subject.to_string(),
            received_at: now_jst(),
            body: body.to_string(),
        }
    }

    #[tokio::test]
    async fn imports_provisional_email_sets_tracking_since_and_prevents_duplicates() {
        let pool = open_in_memory().await.expect("メモリDB");
        let card = add_card(&pool, "楽天カード", CardIssuer::Rakuten, Some("1234"), None).await;
        assert_eq!(card.email_tracking_since, None);

        // ※想定の形式(実物未確認・架空データ)
        let email1 = sample_email(
            "gmail-001",
            "info@mail.rakuten-card.co.jp",
            "カード利用のお知らせ",
            "■利用日：2026/12/10 14:20\n■利用先：テストスーパー\n■利用金額：2,500円\n",
        );

        let res1 = ingest_extracted_email(&pool, &email1)
            .await
            .expect("初回取り込み成功");
        assert_eq!(res1.status, EmailMessageStatus::Imported);
        assert!(!res1.already_processed);
        assert_eq!(res1.created_count, 1);
        assert_eq!(res1.matched_existing_csv_count, 0);
        assert_eq!(res1.skipped_duplicate_count, 0);

        // 明細が source=EMAIL, status=PROVISIONAL, payment_method=CARD で作成され、
        // 「テストスーパー」は初期ルール(スーパー→食費)で自動分類されること
        let monthly = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("月次明細取得");
        assert_eq!(monthly.items.len(), 1);
        let tx = &monthly.items[0];
        assert_eq!(tx.source, TransactionSource::Email);
        assert_eq!(tx.status, TransactionStatus::Provisional);
        assert_eq!(tx.payment_method, PaymentMethod::Card);
        assert_eq!(tx.card_id, Some(card.id));
        assert_eq!(tx.category_name, "食費");
        assert!(tx.email_message_id.is_some());

        // email_tracking_since が NULL だったので、最初の利用日が入っていること
        let reloaded_card = get_card(&pool, card.id).await.expect("カード再取得");
        assert_eq!(reloaded_card.email_tracking_since, Some(ymd(2026, 12, 10)));

        // 1) 同じ gmail_message_id の再取り込みは無視されること
        let res_same_id = ingest_extracted_email(&pool, &email1)
            .await
            .expect("同一ID再実行");
        assert!(res_same_id.already_processed);
        assert_eq!(res_same_id.created_count, 0);

        // 2) 別 gmail_message_id の再送メール(同じカード・同じ利用日時・同じ金額)も作られないこと
        let resent = sample_email(
            "gmail-002",
            "info@mail.rakuten-card.co.jp",
            "カード利用のお知らせ",
            "■利用日：2026/12/10 14:20\n■利用先：テストスーパー\n■利用金額：2,500円\n",
        );
        let res_resent = ingest_extracted_email(&pool, &resent)
            .await
            .expect("再送メール処理");
        assert_eq!(res_resent.status, EmailMessageStatus::Imported);
        assert_eq!(res_resent.created_count, 0);
        assert_eq!(res_resent.skipped_duplicate_count, 1);

        let monthly_after = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("月次明細再取得");
        assert_eq!(monthly_after.items.len(), 1);
    }

    #[tokio::test]
    async fn selects_card_by_last4_or_falls_back_to_first_with_reason_and_handles_no_card() {
        let pool = open_in_memory().await.expect("メモリDB");

        // 0枚 -> NO_CARD
        let no_card_email = sample_email(
            "gmail-nocard",
            "statement@contact.vpass.ne.jp",
            "ご利用のお知らせ",
            "ご利用日時：2026/12/12 11:00\nご利用先：サンプル店\nご利用金額：1,200円\n",
        );
        let res_nc = ingest_extracted_email(&pool, &no_card_email)
            .await
            .expect("NO_CARD処理");
        assert_eq!(res_nc.status, EmailMessageStatus::NoCard);
        assert_eq!(res_nc.created_count, 0);

        // 同じ会社(Vpass)のカードを2枚登録
        let card1 = add_card(
            &pool,
            "Amazon Mastercard 1",
            CardIssuer::AmazonMastercard,
            Some("1111"),
            None,
        )
        .await;
        let card2 = add_card(
            &pool,
            "Amazon Mastercard 2",
            CardIssuer::AmazonMastercard,
            Some("2222"),
            None,
        )
        .await;

        // 下4桁(2222)が本文にあれば card2 を選ぶ
        let with_last4 = sample_email(
            "gmail-last4",
            "statement@contact.vpass.ne.jp",
            "ご利用のお知らせ",
            "カード番号：****-****-****-2222\nご利用日時：2026/12/13 12:00\nご利用先：書店A\nご利用金額：1,500円\n",
        );
        let res_l4 = ingest_extracted_email(&pool, &with_last4)
            .await
            .expect("下4桁一致取り込み");
        assert_eq!(res_l4.status, EmailMessageStatus::Imported);
        assert_eq!(res_l4.created_count, 1);

        // 下4桁がない場合は最初の1枚(card1)を選び、failure_reason に記録する
        let ambiguous = sample_email(
            "gmail-ambiguous",
            "statement@contact.vpass.ne.jp",
            "ご利用のお知らせ",
            "ご利用日時：2026/12/14 15:00\nご利用先：カフェB\nご利用金額：600円\n",
        );
        let res_amb = ingest_extracted_email(&pool, &ambiguous)
            .await
            .expect("特定不可フォールバック");
        assert_eq!(res_amb.status, EmailMessageStatus::Imported);
        assert_eq!(res_amb.created_count, 1);

        let monthly = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("月次明細");
        let tx_a = monthly
            .items
            .iter()
            .find(|t| t.shop_name == "書店A")
            .expect("書店A");
        assert_eq!(tx_a.card_id, Some(card2.id));

        let tx_b = monthly
            .items
            .iter()
            .find(|t| t.shop_name == "カフェB")
            .expect("カフェB");
        assert_eq!(tx_b.card_id, Some(card1.id));

        let reason: Option<String> = sqlx::query_scalar(
            "SELECT failure_reason FROM email_messages WHERE gmail_message_id = ?",
        )
        .bind("gmail-ambiguous")
        .fetch_one(&pool)
        .await
        .expect("failure_reason取得");
        assert_eq!(reason.as_deref(), Some(CARD_AMBIGUOUS_REASON));
    }

    #[tokio::test]
    async fn absorbs_late_email_into_existing_confirmed_or_csv_only_transaction() {
        let pool = open_in_memory().await.expect("メモリDB");
        let card = add_card(&pool, "楽天カード", CardIssuer::Rakuten, None, None).await;

        // 1) CSV を先に取り込む(email_tracking_since = NULL なので CONFIRMED になる)
        let csv_body = "\
利用日,利用店名・商品名,利用金額\n\
2026/12/05,ｾﾌﾞﾝ-ｲﾚﾌﾞﾝ 渋谷店,850\n";
        let staged = stage_card_csv(
            &pool,
            "rakuten.csv",
            csv_body.as_bytes(),
            CardCsvFoundBy::Manual,
        )
        .await
        .expect("CSVステージング");
        commit_card_csv_import(&pool, staged.id, card.id)
            .await
            .expect("CSV確定取り込み");

        let before = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("CSV取り込み後");
        assert_eq!(before.items.len(), 1);
        assert_eq!(before.items[0].status, TransactionStatus::Confirmed);
        assert_eq!(before.items[0].email_message_id, None);

        // 2) 後から対応する利用通知メールが届く(店名は表記ゆれあり)
        let late_email = sample_email(
            "gmail-late-1",
            "info@mail.rakuten-card.co.jp",
            "カード利用のお知らせ",
            "利用日: 2026/12/05 08:30\n利用先: セブンイレブン\n利用金額: 850円\n",
        );
        let res = ingest_extracted_email(&pool, &late_email)
            .await
            .expect("遅着メール取り込み");
        assert_eq!(res.status, EmailMessageStatus::Imported);
        assert_eq!(res.created_count, 0);
        assert_eq!(res.matched_existing_csv_count, 1);

        // 新しい暫定行は作られず、確定済みの CSV 行に email_message_id が記録されていること
        let after = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("遅着メール後");
        assert_eq!(after.items.len(), 1);
        assert_eq!(after.items[0].id, before.items[0].id);
        assert_eq!(after.items[0].status, TransactionStatus::Confirmed);
        assert!(after.items[0].email_message_id.is_some());

        // 3) 既に email_tracking_since = 2026-12-05 が設定された状態で CSV が先に来て CSV_ONLY 要確認になった場合
        let csv2 = "\
利用日,利用店名・商品名,利用金額\n\
2026/12/08,テストカフェ本店,620\n";
        let staged2 = stage_card_csv(
            &pool,
            "rakuten2.csv",
            csv2.as_bytes(),
            CardCsvFoundBy::Manual,
        )
        .await
        .expect("CSV2ステージング");
        commit_card_csv_import(&pool, staged2.id, card.id)
            .await
            .expect("CSV2取り込み");
        assert_eq!(
            list_needs_review_expenses(&pool)
                .await
                .expect("要確認一覧")
                .len(),
            1
        );

        let late_email2 = sample_email(
            "gmail-late-2",
            "info@mail.rakuten-card.co.jp",
            "カード利用のお知らせ",
            "利用日: 2026/12/08 16:00\n利用先: テストカフェ\n利用金額: 620円\n",
        );
        let res2 = ingest_extracted_email(&pool, &late_email2)
            .await
            .expect("要確認CSVへの遅着メール");
        assert_eq!(res2.created_count, 0);
        assert_eq!(res2.matched_existing_csv_count, 1);
        assert!(list_needs_review_expenses(&pool)
            .await
            .expect("要確認解消")
            .is_empty());
    }

    #[tokio::test]
    async fn records_ignored_and_failed_emails_and_sync_state() {
        let pool = open_in_memory().await.expect("メモリDB");
        let _card = add_card(&pool, "楽天カード", CardIssuer::Rakuten, None, None).await;

        // 速報メールは IGNORED
        let ignorable = sample_email(
            "gmail-ign",
            "info@mail.rakuten-card.co.jp",
            "【速報版】カード利用のお知らせ",
            "利用日: 2026/12/15\n利用先: テスト店\n利用金額: 500円\n",
        );
        let res_ign = ingest_extracted_email(&pool, &ignorable)
            .await
            .expect("速報無視");
        assert_eq!(res_ign.status, EmailMessageStatus::Ignored);

        // 本文が読めないメールは FAILED として記録され、一覧取得できること
        let unparseable = sample_email(
            "gmail-fail",
            "info@mail.rakuten-card.co.jp",
            "カード利用のお知らせ",
            "このメールには想定の項目がありません。",
        );
        let res_fail = ingest_extracted_email(&pool, &unparseable)
            .await
            .expect("解析失敗記録");
        assert_eq!(res_fail.status, EmailMessageStatus::Failed);

        let failed_list = list_failed_email_messages(&pool)
            .await
            .expect("失敗一覧取得");
        assert_eq!(failed_list.len(), 1);
        assert_eq!(failed_list[0].gmail_message_id, "gmail-fail");
        assert_eq!(failed_list[0].subject, "カード利用のお知らせ");
        assert!(failed_list[0].failure_reason.is_some());

        // 同期状態の既定値(30日前)・更新・after日計算のテスト
        let initial_state = get_email_sync_state(&pool).await.expect("初期状態");
        assert_eq!(
            initial_state.sync_start_on,
            default_sync_start_on(now_jst().date_naive())
        );
        assert_eq!(
            compute_gmail_after_date(&initial_state),
            initial_state.sync_start_on
        );

        let start_date = ymd(2026, 11, 1);
        let updated = set_email_sync_start_on(&pool, start_date)
            .await
            .expect("開始日更新");
        assert_eq!(updated.sync_start_on, start_date);

        let synced = record_email_sync_success(
            &pool,
            &EmailSyncSummary {
                checked_count: 3,
                imported_count: 1,
                ignored_count: 1,
                failed_count: 1,
                no_card_count: 0,
                transaction_count: 2,
            },
        )
        .await
        .expect("同期結果保存");
        assert!(synced.last_synced_at.is_some());
        assert_eq!(synced.last_imported_count, 1);
        assert_eq!(synced.last_ignored_count, 1);
        assert_eq!(synced.last_failed_count, 1);
        assert_eq!(synced.last_transaction_count, 2);
        assert_eq!(synced.last_error, None);

        // last_synced_at があるときは前回の取り込み日の前日が使われること(start_date より新しいため)
        let expected_prev = now_jst().date_naive() - Duration::days(1);
        assert_eq!(compute_gmail_after_date(&synced), expected_prev);
    }
}
