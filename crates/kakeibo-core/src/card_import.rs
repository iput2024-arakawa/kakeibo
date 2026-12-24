//! カード明細 CSV の取り込み待ち(ステージング)・プレビュー・本取り込み・取り消し。

use chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::bank_import::sha256_hex;
use crate::card::{get_card, list_cards, CardIssuer};
use crate::card_csv::{parse_card_csv, CardCsvRow};
use crate::category_rule::match_category_for_shop_in_tx;
use crate::error::{KakeiboError, Result};
use crate::expense::{PaymentMethod, TransactionSource, TransactionStatus};
use crate::matching::{
    match_already_recorded_indices, reconcile_card_csv, CsvRowCandidate, ExistingMatchTarget,
    MatchTargetKind, RecordedCsvCandidate, MATCH_DATE_TOLERANCE_DAYS,
};
use crate::shop_name::normalize_shop_name;
use crate::time::{format_date, format_datetime, now_jst, parse_date_db, parse_datetime_db};

/// 取り込み可能なカード明細 CSV ファイルサイズの上限(10MB)。
pub const MAX_CARD_CSV_BYTES: usize = 10 * 1024 * 1024;

/// カード CSV の検出元(手動選択 / フォルダ監視)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CardCsvFoundBy {
    Manual,
    Watcher,
}

impl CardCsvFoundBy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "MANUAL",
            Self::Watcher => "WATCHER",
        }
    }

    fn parse_db(raw: &str) -> Result<Self> {
        match raw {
            "MANUAL" => Ok(Self::Manual),
            "WATCHER" => Ok(Self::Watcher),
            _ => Err(KakeiboError::DataIntegrity(
                "カードCSVの検出元の値が不正です。".to_string(),
            )),
        }
    }
}

/// 取り込み待ち(`PENDING`)のカード CSV とプレビュー情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingCardCsvImport {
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
    /// 選択中カードにおける「すでに取り込み済みと思われる件数」(カード未選択時は 0)。
    pub already_recorded_count: usize,
    pub period_start: Option<NaiveDate>,
    pub period_end: Option<NaiveDate>,
    pub created_at: DateTime<FixedOffset>,
}

/// カード CSV 本取り込みの結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardCsvCommitResult {
    pub import_id: i64,
    pub card_id: i64,
    /// 暫定・メール要確認の明細を `CONFIRMED` に更新した件数。
    pub confirmed_count: usize,
    /// 手入力のカード払い明細と対応し、新規作成しなかった件数。
    pub matched_manual_count: usize,
    /// 以前の CSV で取り込み済みのためスキップした件数。
    pub already_recorded_count: usize,
    /// CSV から新しく作成して `CONFIRMED` にした件数。
    pub created_confirmed_count: usize,
    /// CSV から新しく作成して要確認(`CSV_ONLY`)にした件数。
    pub created_needs_review_csv_only_count: usize,
    /// CSV 期間内なのに対応しなかった暫定行を要確認(`EMAIL_ONLY`)にした件数。
    pub marked_needs_review_email_only_count: usize,
}

#[derive(Debug, FromRow)]
struct CardCsvImportHeaderRow {
    id: i64,
    card_id: Option<i64>,
    card_name: Option<String>,
    file_name: String,
    issuer: String,
    row_count: i64,
    skipped_row_count: i64,
    non_positive_row_count: i64,
    period_start: Option<String>,
    period_end: Option<String>,
    status: String,
    found_by: String,
    created_at: String,
}

#[derive(Debug, FromRow)]
struct StoredImportRow {
    used_on: String,
    amount: i64,
    shop_name: String,
    raw_line_no: i64,
}

#[derive(Debug, FromRow)]
struct RecordedTxRow {
    id: i64,
    used_on: String,
    amount: i64,
    shop_name_normalized: String,
}

#[derive(Debug, FromRow)]
struct MatchTargetTxRow {
    id: i64,
    source: String,
    status: String,
    used_on: String,
    amount: i64,
    shop_name_normalized: String,
}

fn validate_file_input(file_name: &str, bytes: &[u8]) -> Result<String> {
    if bytes.len() > MAX_CARD_CSV_BYTES {
        return Err(KakeiboError::Validation(
            "ファイルサイズが上限(10MB)を超えています。".to_string(),
        ));
    }
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return Err(KakeiboError::Validation(
            "ファイル名が指定されていません。".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn extract_period(rows: &[CardCsvRow]) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let mut start: Option<NaiveDate> = None;
    let mut end: Option<NaiveDate> = None;
    for row in rows {
        start = Some(match start {
            Some(s) => s.min(row.used_on),
            None => row.used_on,
        });
        end = Some(match end {
            Some(e) => e.max(row.used_on),
            None => row.used_on,
        });
    }
    (start, end)
}

fn to_candidates(rows: &[CardCsvRow]) -> Vec<CsvRowCandidate> {
    rows.iter()
        .enumerate()
        .map(|(row_index, row)| CsvRowCandidate {
            row_index,
            used_on: row.used_on,
            amount: row.amount,
            shop_name: row.shop_name.clone(),
            shop_name_normalized: normalize_shop_name(&row.shop_name),
        })
        .collect()
}

fn parse_issuer_db(raw: &str) -> Result<CardIssuer> {
    CardIssuer::parse_input(raw)
        .map_err(|_| KakeiboError::DataIntegrity("カード会社の値が不正です。".to_string()))
}

async fn load_import_rows_from_pool(pool: &SqlitePool, import_id: i64) -> Result<Vec<CardCsvRow>> {
    let records: Vec<StoredImportRow> = sqlx::query_as(
        "SELECT used_on, amount, shop_name, raw_line_no \
         FROM card_csv_import_rows \
         WHERE import_id = ? \
         ORDER BY id ASC",
    )
    .bind(import_id)
    .fetch_all(pool)
    .await?;

    let mut rows = Vec::with_capacity(records.len());
    for rec in records {
        let raw_line_no = usize::try_from(rec.raw_line_no)
            .map_err(|_| KakeiboError::DataIntegrity("CSV 行番号の値が不正です。".to_string()))?;
        rows.push(CardCsvRow {
            used_on: parse_date_db(&rec.used_on)?,
            amount: rec.amount,
            shop_name: rec.shop_name,
            raw_line_no,
        });
    }
    Ok(rows)
}

async fn load_recorded_csv_candidates_pool(
    pool: &SqlitePool,
    card_id: i64,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<RecordedCsvCandidate>> {
    let rows: Vec<RecordedTxRow> = sqlx::query_as(
        "SELECT id, used_on, amount, shop_name_normalized \
         FROM transactions \
         WHERE card_id = ? \
           AND (source = ? OR card_csv_import_id IS NOT NULL) \
           AND used_on >= ? AND used_on <= ? \
         ORDER BY id ASC",
    )
    .bind(card_id)
    .bind(TransactionSource::Csv.as_str())
    .bind(format_date(from))
    .bind(format_date(to))
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(RecordedCsvCandidate {
            transaction_id: row.id,
            used_on: parse_date_db(&row.used_on)?,
            amount: row.amount,
            shop_name_normalized: row.shop_name_normalized,
        });
    }
    Ok(out)
}

/// 指定カードで、取り込み待ち CSV の行のうち既取り込みと思われる件数を計算する。
async fn compute_already_recorded_count(
    pool: &SqlitePool,
    card_id: i64,
    rows: &[CardCsvRow],
) -> Result<usize> {
    let (Some(start), Some(end)) = extract_period(rows) else {
        return Ok(0);
    };
    let from = start - Duration::days(MATCH_DATE_TOLERANCE_DAYS);
    let to = end + Duration::days(MATCH_DATE_TOLERANCE_DAYS);
    let recorded = load_recorded_csv_candidates_pool(pool, card_id, from, to).await?;
    let candidates = to_candidates(rows);
    Ok(match_already_recorded_indices(&candidates, &recorded).len())
}

/// 指定した取り込み待ち CSV について、カードを選んだ際の既取り込み推定件数を返す。
pub async fn estimate_already_recorded_for_card(
    pool: &SqlitePool,
    import_id: i64,
    card_id: i64,
) -> Result<usize> {
    let _card = get_card(pool, card_id).await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM card_csv_imports WHERE id = ?")
            .bind(import_id)
            .fetch_optional(pool)
            .await?;
    let status = status.ok_or_else(|| {
        KakeiboError::NotFound("指定された取り込み待ちが見つかりません。".to_string())
    })?;
    if status != "PENDING" {
        return Err(KakeiboError::Conflict(
            "このファイルはすでに処理済みです。".to_string(),
        ));
    }

    let rows = load_import_rows_from_pool(pool, import_id).await?;
    compute_already_recorded_count(pool, card_id, &rows).await
}

/// カード明細 CSV を読み込み、取り込み待ち(`PENDING`)として保存してプレビューを返す。
///
/// - 同じファイル(SHA-256 一致)が取り込み待ち・取り込み済みの場合は `Conflict` エラーを返す。
/// - 判定したカード会社の有効なカードが 1 枚なら自動選択し、0 枚・複数枚なら `card_id = None` とする。
pub async fn stage_card_csv(
    pool: &SqlitePool,
    file_name: &str,
    bytes: &[u8],
    found_by: CardCsvFoundBy,
) -> Result<PendingCardCsvImport> {
    let clean_name = validate_file_input(file_name, bytes)?;
    let file_hash = sha256_hex(bytes);

    let parsed = parse_card_csv(bytes)?;
    let (period_start, period_end) = extract_period(&parsed.rows);
    let total_amount: i64 = parsed.rows.iter().map(|r| r.amount).sum();

    // その会社の有効なカードが 1 枚だけなら自動選択する
    let active_cards = list_cards(pool, false).await?;
    let matching_cards: Vec<_> = active_cards
        .into_iter()
        .filter(|c| c.issuer == parsed.issuer)
        .collect();
    let (auto_card_id, auto_card_name) = if matching_cards.len() == 1 {
        (
            Some(matching_cards[0].id),
            Some(matching_cards[0].name.clone()),
        )
    } else {
        (None, None)
    };

    let row_count_i64 = i64::try_from(parsed.rows.len())
        .map_err(|_| KakeiboError::Validation("CSV の行数が上限を超えています。".to_string()))?;
    let skipped_i64 = i64::try_from(parsed.skipped_row_count).unwrap_or(i64::MAX);
    let non_positive_i64 = i64::try_from(parsed.non_positive_row_count).unwrap_or(i64::MAX);
    let now = format_datetime(now_jst());

    let mut tx = pool.begin().await?;

    let existing: Option<(i64, String)> =
        sqlx::query_as("SELECT id, status FROM card_csv_imports WHERE file_hash = ?")
            .bind(&file_hash)
            .fetch_optional(&mut *tx)
            .await?;

    let import_id = match existing {
        Some((id, status)) => {
            if status == "CANCELLED" && found_by == CardCsvFoundBy::Manual {
                sqlx::query("DELETE FROM card_csv_import_rows WHERE import_id = ?")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                sqlx::query(
                    "UPDATE card_csv_imports \
                     SET card_id = ?, file_name = ?, issuer = ?, row_count = ?, \
                         skipped_row_count = ?, non_positive_row_count = ?, \
                         period_start = ?, period_end = ?, status = 'PENDING', \
                         found_by = ?, created_at = ?, imported_at = NULL \
                     WHERE id = ?",
                )
                .bind(auto_card_id)
                .bind(&clean_name)
                .bind(parsed.issuer.as_str())
                .bind(row_count_i64)
                .bind(skipped_i64)
                .bind(non_positive_i64)
                .bind(period_start.map(format_date))
                .bind(period_end.map(format_date))
                .bind(found_by.as_str())
                .bind(&now)
                .bind(id)
                .execute(&mut *tx)
                .await?;
                id
            } else {
                return Err(KakeiboError::Conflict(
                    "このファイルはすでに取り込み待ち、または取り込み済みです。".to_string(),
                ));
            }
        }
        None => {
            let res = sqlx::query(
                "INSERT INTO card_csv_imports (\
                    card_id, file_name, file_hash, issuer, row_count, \
                    skipped_row_count, non_positive_row_count, \
                    period_start, period_end, status, found_by, created_at, imported_at\
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'PENDING', ?, ?, NULL)",
            )
            .bind(auto_card_id)
            .bind(&clean_name)
            .bind(&file_hash)
            .bind(parsed.issuer.as_str())
            .bind(row_count_i64)
            .bind(skipped_i64)
            .bind(non_positive_i64)
            .bind(period_start.map(format_date))
            .bind(period_end.map(format_date))
            .bind(found_by.as_str())
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            res.last_insert_rowid()
        }
    };

    for row in &parsed.rows {
        let line_no = i64::try_from(row.raw_line_no).unwrap_or(1);
        sqlx::query(
            "INSERT INTO card_csv_import_rows (\
                import_id, used_on, amount, shop_name, raw_line_no\
             ) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(import_id)
        .bind(format_date(row.used_on))
        .bind(row.amount)
        .bind(&row.shop_name)
        .bind(line_no)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    let already_recorded_count = match auto_card_id {
        Some(cid) => compute_already_recorded_count(pool, cid, &parsed.rows).await?,
        None => 0,
    };

    Ok(PendingCardCsvImport {
        id: import_id,
        card_id: auto_card_id,
        card_name: auto_card_name,
        issuer: parsed.issuer,
        file_name: clean_name,
        found_by,
        row_count: parsed.rows.len(),
        total_amount,
        skipped_row_count: parsed.skipped_row_count,
        non_positive_row_count: parsed.non_positive_row_count,
        already_recorded_count,
        period_start,
        period_end,
        created_at: parse_datetime_db(&now)?,
    })
}

/// 取り込み待ち(`PENDING`)のカード明細 CSV 一覧を返す。
pub async fn list_pending_card_csv_imports(pool: &SqlitePool) -> Result<Vec<PendingCardCsvImport>> {
    let headers: Vec<CardCsvImportHeaderRow> = sqlx::query_as(
        "SELECT i.id, i.card_id, c.name AS card_name, i.file_name, i.issuer, \
                i.row_count, i.skipped_row_count, i.non_positive_row_count, \
                i.period_start, i.period_end, i.status, i.found_by, i.created_at \
         FROM card_csv_imports i \
         LEFT JOIN cards c ON c.id = i.card_id \
         WHERE i.status = 'PENDING' \
         ORDER BY i.created_at DESC, i.id DESC",
    )
    .fetch_all(pool)
    .await?;

    let mut out = Vec::with_capacity(headers.len());
    for header in headers {
        let rows = load_import_rows_from_pool(pool, header.id).await?;
        let total_amount: i64 = rows.iter().map(|r| r.amount).sum();
        let issuer = parse_issuer_db(&header.issuer)?;

        // 取り込み待ち後にカードが1枚だけ追加されたケースにも対応するため、未選択なら再判定する
        let (card_id, card_name) = match header.card_id {
            Some(cid) => (Some(cid), header.card_name),
            None => {
                let active_cards = list_cards(pool, false).await?;
                let matched: Vec<_> = active_cards
                    .into_iter()
                    .filter(|c| c.issuer == issuer)
                    .collect();
                if matched.len() == 1 {
                    (Some(matched[0].id), Some(matched[0].name.clone()))
                } else {
                    (None, None)
                }
            }
        };

        let already_recorded_count = match card_id {
            Some(cid) => compute_already_recorded_count(pool, cid, &rows).await?,
            None => 0,
        };

        let period_start = match header.period_start {
            Some(raw) => Some(parse_date_db(&raw)?),
            None => None,
        };
        let period_end = match header.period_end {
            Some(raw) => Some(parse_date_db(&raw)?),
            None => None,
        };

        out.push(PendingCardCsvImport {
            id: header.id,
            card_id,
            card_name,
            issuer,
            file_name: header.file_name,
            found_by: CardCsvFoundBy::parse_db(&header.found_by)?,
            row_count: usize::try_from(header.row_count).unwrap_or(rows.len()),
            total_amount,
            skipped_row_count: usize::try_from(header.skipped_row_count).unwrap_or(0),
            non_positive_row_count: usize::try_from(header.non_positive_row_count).unwrap_or(0),
            already_recorded_count,
            period_start,
            period_end,
            created_at: parse_datetime_db(&header.created_at)?,
        });
    }

    Ok(out)
}

/// CSV から新規作成する明細の既定カテゴリ(支出の「その他」)の ID を取得する。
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

/// 取り込み待ちのカード明細 CSV を指定カードに対して突き合わせ、1 つの DB トランザクションで反映する。
pub async fn commit_card_csv_import(
    pool: &SqlitePool,
    import_id: i64,
    card_id: i64,
) -> Result<CardCsvCommitResult> {
    let card = get_card(pool, card_id).await?;
    let now = format_datetime(now_jst());

    let mut tx = pool.begin().await?;

    let header: Option<CardCsvImportHeaderRow> = sqlx::query_as(
        "SELECT i.id, i.card_id, c.name AS card_name, i.file_name, i.issuer, \
                i.row_count, i.skipped_row_count, i.non_positive_row_count, \
                i.period_start, i.period_end, i.status, i.found_by, i.created_at \
         FROM card_csv_imports i \
         LEFT JOIN cards c ON c.id = i.card_id \
         WHERE i.id = ?",
    )
    .bind(import_id)
    .fetch_optional(&mut *tx)
    .await?;

    let header = header.ok_or_else(|| {
        KakeiboError::NotFound("指定された取り込み待ちが見つかりません。".to_string())
    })?;
    if header.status != "PENDING" {
        return Err(KakeiboError::Conflict(
            "このカード明細CSVはすでに処理済みです。".to_string(),
        ));
    }

    let stored_rows: Vec<StoredImportRow> = sqlx::query_as(
        "SELECT used_on, amount, shop_name, raw_line_no \
         FROM card_csv_import_rows \
         WHERE import_id = ? \
         ORDER BY id ASC",
    )
    .bind(import_id)
    .fetch_all(&mut *tx)
    .await?;

    let mut csv_rows = Vec::with_capacity(stored_rows.len());
    for rec in stored_rows {
        let raw_line_no = usize::try_from(rec.raw_line_no)
            .map_err(|_| KakeiboError::DataIntegrity("CSV 行番号の値が不正です。".to_string()))?;
        csv_rows.push(CardCsvRow {
            used_on: parse_date_db(&rec.used_on)?,
            amount: rec.amount,
            shop_name: rec.shop_name,
            raw_line_no,
        });
    }

    let mut confirmed_count = 0usize;
    let mut matched_manual_count = 0usize;
    let mut already_recorded_count = 0usize;
    let mut created_confirmed_count = 0usize;
    let mut created_needs_review_csv_only_count = 0usize;
    let mut marked_needs_review_email_only_count = 0usize;

    if let (Some(period_start), Some(period_end)) = extract_period(&csv_rows) {
        let query_from = format_date(period_start - Duration::days(MATCH_DATE_TOLERANCE_DAYS));
        let query_to = format_date(period_end + Duration::days(MATCH_DATE_TOLERANCE_DAYS));

        // 1. 既取り込み CSV 行(過去の CSV で取り込んだ行、取り消し済み含む)
        let recorded_rows: Vec<RecordedTxRow> = sqlx::query_as(
            "SELECT id, used_on, amount, shop_name_normalized \
             FROM transactions \
             WHERE card_id = ? \
               AND (source = ? OR card_csv_import_id IS NOT NULL) \
               AND used_on >= ? AND used_on <= ? \
             ORDER BY id ASC",
        )
        .bind(card.id)
        .bind(TransactionSource::Csv.as_str())
        .bind(&query_from)
        .bind(&query_to)
        .fetch_all(&mut *tx)
        .await?;

        let mut recorded_candidates = Vec::with_capacity(recorded_rows.len());
        for row in recorded_rows {
            recorded_candidates.push(RecordedCsvCandidate {
                transaction_id: row.id,
                used_on: parse_date_db(&row.used_on)?,
                amount: row.amount,
                shop_name_normalized: row.shop_name_normalized,
            });
        }

        // 2. 突き合わせ相手(メール暫定・メール要確認・手入力カード払い)
        let target_rows: Vec<MatchTargetTxRow> = sqlx::query_as(
            "SELECT id, source, status, used_on, amount, shop_name_normalized \
             FROM transactions \
             WHERE card_id = ? \
               AND status != ? \
               AND card_csv_import_id IS NULL \
               AND used_on >= ? AND used_on <= ? \
               AND (\
                   (source = ? AND status IN (?, ?)) \
                   OR (source = ? AND payment_method = ? AND status = ?)\
               ) \
             ORDER BY id ASC",
        )
        .bind(card.id)
        .bind(TransactionStatus::Discarded.as_str())
        .bind(&query_from)
        .bind(&query_to)
        .bind(TransactionSource::Email.as_str())
        .bind(TransactionStatus::Provisional.as_str())
        .bind(TransactionStatus::NeedsReview.as_str())
        .bind(TransactionSource::Manual.as_str())
        .bind(PaymentMethod::Card.as_str())
        .bind(TransactionStatus::Confirmed.as_str())
        .fetch_all(&mut *tx)
        .await?;

        let mut match_targets = Vec::with_capacity(target_rows.len());
        for row in target_rows {
            let kind = match (row.source.as_str(), row.status.as_str()) {
                ("EMAIL", "PROVISIONAL") => MatchTargetKind::ProvisionalEmail,
                ("EMAIL", "NEEDS_REVIEW") => MatchTargetKind::NeedsReviewEmail,
                ("MANUAL", "CONFIRMED") => MatchTargetKind::ManualCard,
                _ => continue,
            };
            match_targets.push(ExistingMatchTarget {
                transaction_id: row.id,
                kind,
                used_on: parse_date_db(&row.used_on)?,
                amount: row.amount,
                shop_name_normalized: row.shop_name_normalized,
            });
        }

        // 3. 純粋関数で突き合わせを実行
        let candidates = to_candidates(&csv_rows);
        let outcome = reconcile_card_csv(
            &candidates,
            &recorded_candidates,
            &match_targets,
            card.email_tracking_since,
        );

        already_recorded_count = outcome.already_recorded_csv_indices.len();
        matched_manual_count = outcome.matched_manual_transactions.len();

        // 4. 対応した暫定・メール要確認の行を CONFIRMED に更新(店名・金額はCSVを正とし、カテゴリは維持)
        for m in &outcome.confirmed_email_matches {
            let csv_cand = &candidates[m.csv_row_index];
            sqlx::query(
                "UPDATE transactions \
                 SET status = ?, review_reason = NULL, \
                     shop_name = ?, shop_name_normalized = ?, amount = ?, \
                     card_csv_import_id = ?, updated_at = ? \
                 WHERE id = ?",
            )
            .bind(TransactionStatus::Confirmed.as_str())
            .bind(&csv_cand.shop_name)
            .bind(&csv_cand.shop_name_normalized)
            .bind(csv_cand.amount)
            .bind(import_id)
            .bind(&now)
            .bind(m.transaction_id)
            .execute(&mut *tx)
            .await?;
            confirmed_count += 1;
        }

        // 5. CSV にしかない行を新規作成(ルールでカテゴリを決め、当てはまらなければ「その他」)
        if !outcome.new_csv_transactions.is_empty() {
            let default_category_id = resolve_default_other_category_id(&mut tx).await?;
            for item in &outcome.new_csv_transactions {
                let csv_cand = &candidates[item.csv_row_index];
                let category_id =
                    match match_category_for_shop_in_tx(&mut tx, &csv_cand.shop_name_normalized)
                        .await?
                    {
                        Some(rule) => rule.category_id,
                        None => default_category_id,
                    };
                let reason_str = item.review_reason.map(|r| r.as_str());
                sqlx::query(
                    "INSERT INTO transactions (\
                        used_on, amount, shop_name, shop_name_normalized, category_id, \
                        payment_method, card_id, source, status, review_reason, \
                        card_csv_import_id, memo, created_at, updated_at, discarded_at\
                     ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?, ?, NULL)",
                )
                .bind(format_date(csv_cand.used_on))
                .bind(csv_cand.amount)
                .bind(&csv_cand.shop_name)
                .bind(&csv_cand.shop_name_normalized)
                .bind(category_id)
                .bind(PaymentMethod::Card.as_str())
                .bind(card.id)
                .bind(TransactionSource::Csv.as_str())
                .bind(item.status.as_str())
                .bind(reason_str)
                .bind(import_id)
                .bind(&now)
                .bind(&now)
                .execute(&mut *tx)
                .await?;

                match item.status {
                    TransactionStatus::Confirmed => created_confirmed_count += 1,
                    TransactionStatus::NeedsReview => created_needs_review_csv_only_count += 1,
                    _ => {}
                }
            }
        }

        // 6. CSV 期間内なのに対応しなかった暫定の行を NEEDS_REVIEW (EMAIL_ONLY) にする
        for tx_id in &outcome.unmatched_provisional_ids {
            sqlx::query(
                "UPDATE transactions \
                 SET status = ?, review_reason = ?, updated_at = ? \
                 WHERE id = ?",
            )
            .bind(TransactionStatus::NeedsReview.as_str())
            .bind("EMAIL_ONLY")
            .bind(&now)
            .bind(tx_id)
            .execute(&mut *tx)
            .await?;
            marked_needs_review_email_only_count += 1;
        }
    }

    // 7. 一時行を削除し、取り込みレコードを IMPORTED にする
    sqlx::query("DELETE FROM card_csv_import_rows WHERE import_id = ?")
        .bind(import_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "UPDATE card_csv_imports \
         SET card_id = ?, status = 'IMPORTED', imported_at = ? \
         WHERE id = ?",
    )
    .bind(card.id)
    .bind(&now)
    .bind(import_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(CardCsvCommitResult {
        import_id,
        card_id: card.id,
        confirmed_count,
        matched_manual_count,
        already_recorded_count,
        created_confirmed_count,
        created_needs_review_csv_only_count,
        marked_needs_review_email_only_count,
    })
}

/// 取り込み待ちのカード明細 CSV を取り消し、一時行を削除する。
pub async fn cancel_card_csv_import(pool: &SqlitePool, import_id: i64) -> Result<()> {
    let mut tx = pool.begin().await?;

    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM card_csv_imports WHERE id = ?")
            .bind(import_id)
            .fetch_optional(&mut *tx)
            .await?;
    let status = status.ok_or_else(|| {
        KakeiboError::NotFound("指定された取り込み待ちが見つかりません。".to_string())
    })?;
    if status != "PENDING" {
        return Err(KakeiboError::Conflict(
            "このカード明細CSVはすでに処理済みです。".to_string(),
        ));
    }

    sqlx::query("DELETE FROM card_csv_import_rows WHERE import_id = ?")
        .bind(import_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("UPDATE card_csv_imports SET status = 'CANCELLED' WHERE id = ?")
        .bind(import_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{create_card, CardKind, CreateCardInput};
    use crate::category::{list_categories, CategoryKind};
    use crate::db::open_in_memory;
    use crate::expense::{
        create_manual_expense, list_monthly_expenses, list_needs_review_expenses,
        CreateManualExpenseInput, ReviewReason,
    };

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("有効な日付")
    }

    async fn insert_email_provisional(
        pool: &SqlitePool,
        card_id: i64,
        category_id: i64,
        used_on: NaiveDate,
        amount: i64,
        shop_name: &str,
    ) -> i64 {
        let now = format_datetime(now_jst());
        let res = sqlx::query(
            "INSERT INTO transactions (\
                used_on, amount, shop_name, shop_name_normalized, category_id, \
                payment_method, card_id, source, status, review_reason, memo, \
                created_at, updated_at, discarded_at\
             ) VALUES (?, ?, ?, ?, ?, 'CARD', ?, 'EMAIL', 'PROVISIONAL', NULL, NULL, ?, ?, NULL)",
        )
        .bind(format_date(used_on))
        .bind(amount)
        .bind(shop_name)
        .bind(normalize_shop_name(shop_name))
        .bind(category_id)
        .bind(card_id)
        .bind(&now)
        .bind(&now)
        .execute(pool)
        .await
        .expect("暫定明細挿入");
        res.last_insert_rowid()
    }

    #[tokio::test]
    async fn full_stage_reconcile_commit_and_overlap_flow() {
        let pool = open_in_memory().await.expect("メモリDB");
        let cats = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ一覧");
        let food_id = cats[0].id;
        let dining_id = cats[1].id;

        // 楽天カード 1 枚(2026-12-05 からメール追跡開始)
        let rakuten = create_card(
            &pool,
            CreateCardInput {
                name: "楽天カード".to_string(),
                issuer: CardIssuer::Rakuten,
                kind: CardKind::Credit,
                closing_day: 31,
                payment_day: 27,
                payment_month_offset: 1,
                last4: Some("1234".to_string()),
                email_tracking_since: Some(ymd(2026, 12, 5)),
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("楽天カード作成");

        // 既存データ:
        // 1) メール暫定(12/06 1,500円、カテゴリ=食費) -> CSVと一致して CONFIRMED、カテゴリ維持、店名はCSVの値を正に
        let email_matched_id = insert_email_provisional(
            &pool,
            rakuten.id,
            food_id,
            ymd(2026, 12, 6),
            1_500,
            "スーパーサンプル",
        )
        .await;

        // 2) メール暫定(12/07 900円) -> CSV期間内だがCSVにない -> EMAIL_ONLY
        let email_only_id = insert_email_provisional(
            &pool,
            rakuten.id,
            dining_id,
            ymd(2026, 12, 7),
            900,
            "カフェ反映遅れ",
        )
        .await;

        // 3) 手入力カード払い(12/08 3,200円) -> CSVと一致しそのまま、新規作成しない
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: ymd(2026, 12, 8),
                amount: 3_200,
                shop_name: "居酒屋テスト".to_string(),
                category_id: dining_id,
                payment_method: PaymentMethod::Card,
                card_id: Some(rakuten.id),
                memo: None,
            },
        )
        .await
        .expect("手入力カード払い");

        // ※想定形式の架空楽天 CSV:
        // - 12/03 2,000円: email_tracking_since(12/05) より前 -> 新規 CONFIRMED (カテゴリ=その他)
        // - 12/06 1,500円: メール暫定と一致 -> CONFIRMED (カテゴリ=食費を維持、店名をCSV値へ更新)
        // - 12/08 3,200円: 手入力と一致 -> 新規作成なし
        // - 12/10 8,800円: メールなし & tracking_since 以降 -> 新規 NEEDS_REVIEW (CSV_ONLY)
        let csv1 = "\
利用日,利用店名・商品名,利用者,支払方法,利用金額,支払手数料,支払総額\n\
2026/12/03,追跡前ショップ,本人,1回払い,2000,0,2000\n\
2026/12/06,スーパーサンプル 駅前店,本人,1回払い,1500,0,1500\n\
2026/12/08,居酒屋テスト渋谷,本人,1回払い,3200,0,3200\n\
2026/12/10,謎のショップ,本人,1回払い,8800,0,8800\n";

        let staged1 = stage_card_csv(
            &pool,
            "rakuten_1.csv",
            csv1.as_bytes(),
            CardCsvFoundBy::Manual,
        )
        .await
        .expect("ステージ成功");
        // 有効カードが 1 枚なので自動選択される
        assert_eq!(staged1.card_id, Some(rakuten.id));
        assert_eq!(staged1.row_count, 4);
        assert_eq!(staged1.total_amount, 15_500);
        assert_eq!(staged1.already_recorded_count, 0);

        // 同じファイルはエラー
        let dup_err = stage_card_csv(
            &pool,
            "rakuten_1_dup.csv",
            csv1.as_bytes(),
            CardCsvFoundBy::Manual,
        )
        .await
        .expect_err("同一ファイルはエラー");
        assert!(matches!(dup_err, KakeiboError::Conflict(_)));

        let commit1 = commit_card_csv_import(&pool, staged1.id, rakuten.id)
            .await
            .expect("取り込み成功");
        assert_eq!(commit1.confirmed_count, 1);
        assert_eq!(commit1.matched_manual_count, 1);
        assert_eq!(commit1.already_recorded_count, 0);
        assert_eq!(commit1.created_confirmed_count, 1);
        assert_eq!(commit1.created_needs_review_csv_only_count, 1);
        assert_eq!(commit1.marked_needs_review_email_only_count, 1);

        // 一時行が削除されていること
        let temp_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM card_csv_import_rows")
            .fetch_one(&pool)
            .await
            .expect("一時行カウント");
        assert_eq!(temp_rows, 0);

        // マッチした暫定行: CONFIRMED・カテゴリ維持・店名はCSV値・card_csv_import_id記録
        let monthly = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("12月明細");
        let matched = monthly
            .items
            .iter()
            .find(|e| e.id == email_matched_id)
            .expect("一致明細");
        assert_eq!(matched.status, TransactionStatus::Confirmed);
        assert_eq!(matched.category_id, food_id);
        assert_eq!(matched.shop_name, "スーパーサンプル 駅前店");
        assert_eq!(matched.card_csv_import_id, Some(staged1.id));

        // 新規 CONFIRMED 行のカテゴリが「その他」であること
        let pre_track = monthly
            .items
            .iter()
            .find(|e| e.shop_name == "追跡前ショップ")
            .expect("追跡前明細");
        assert_eq!(pre_track.status, TransactionStatus::Confirmed);
        assert_eq!(pre_track.category_name, "その他");

        // 要確認一覧: CSV_ONLY が先頭、EMAIL_ONLY が2番目
        let reviews = list_needs_review_expenses(&pool).await.expect("要確認一覧");
        assert_eq!(reviews.len(), 2);
        assert_eq!(reviews[0].review_reason, Some(ReviewReason::CsvOnly));
        assert_eq!(reviews[0].shop_name, "謎のショップ");
        assert_eq!(reviews[1].id, email_only_id);
        assert_eq!(reviews[1].review_reason, Some(ReviewReason::EmailOnly));

        // 2回目: 期間が重なる CSV に、反映が遅れていた 12/07 900円 が載って届いた
        let csv2 = "\
利用日,利用店名・商品名,利用者,支払方法,利用金額,支払手数料,支払総額\n\
2026/12/06,スーパーサンプル 駅前店,本人,1回払い,1500,0,1500\n\
2026/12/07,カフェ反映遅れ 本店,本人,1回払い,900,0,900\n\
2026/12/10,謎のショップ,本人,1回払い,8800,0,8800\n";

        let staged2 = stage_card_csv(
            &pool,
            "rakuten_2.csv",
            csv2.as_bytes(),
            CardCsvFoundBy::Manual,
        )
        .await
        .expect("2回目ステージ");
        // 12/06 と 12/10 の 2 件が既取り込みと推定される
        assert_eq!(staged2.already_recorded_count, 2);

        let commit2 = commit_card_csv_import(&pool, staged2.id, rakuten.id)
            .await
            .expect("2回目取り込み");
        assert_eq!(commit2.already_recorded_count, 2);
        assert_eq!(commit2.confirmed_count, 1); // EMAIL_ONLY だった 12/07 が CONFIRMED に戻る
        assert_eq!(commit2.created_confirmed_count, 0);
        assert_eq!(commit2.created_needs_review_csv_only_count, 0);

        let reviews_after = list_needs_review_expenses(&pool)
            .await
            .expect("2回目後の要確認");
        assert_eq!(reviews_after.len(), 1);
        assert_eq!(reviews_after[0].review_reason, Some(ReviewReason::CsvOnly));
    }

    #[tokio::test]
    async fn requires_manual_card_selection_when_multiple_cards_and_supports_cancel() {
        let pool = open_in_memory().await.expect("メモリDB");

        // 楽天カードを 2 枚登録
        for name in ["楽天メイン", "楽天サブ"] {
            create_card(
                &pool,
                CreateCardInput {
                    name: name.to_string(),
                    issuer: CardIssuer::Rakuten,
                    kind: CardKind::Credit,
                    closing_day: 31,
                    payment_day: 27,
                    payment_month_offset: 1,
                    last4: None,
                    email_tracking_since: None,
                    bank_withdrawal_keyword: None,
                    planned_cancel: false,
                    memo: None,
                },
            )
            .await
            .expect("カード作成");
        }

        let csv = "\
利用日,利用店名・商品名,利用金額\n\
2026/12/01,テスト店,1000\n";

        let staged = stage_card_csv(&pool, "multi.csv", csv.as_bytes(), CardCsvFoundBy::Manual)
            .await
            .expect("ステージ成功");
        // 複数枚あるため自動選択しない
        assert_eq!(staged.card_id, None);

        let list = list_pending_card_csv_imports(&pool)
            .await
            .expect("取り込み待ち一覧");
        assert_eq!(list.len(), 1);

        cancel_card_csv_import(&pool, staged.id)
            .await
            .expect("取り消し成功");
        assert!(list_pending_card_csv_imports(&pool)
            .await
            .expect("一覧")
            .is_empty());

        let temp_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM card_csv_import_rows")
            .fetch_one(&pool)
            .await
            .expect("一時行");
        assert_eq!(temp_rows, 0);
    }

    #[tokio::test]
    async fn applies_category_rules_and_increments_hit_count_on_new_csv_transactions() {
        let pool = open_in_memory().await.expect("メモリDB");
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
                bank_withdrawal_keyword: None,
                planned_cancel: false,
                memo: None,
            },
        )
        .await
        .expect("カード作成");

        let csv = "\
利用日,利用店名・商品名,利用金額\n\
2026/12/01,Netflix,1490\n\
2026/12/02,スターバックス 渋谷店,580\n\
2026/12/03,ルールにない謎の店,1000\n";

        let staged = stage_card_csv(&pool, "rules.csv", csv.as_bytes(), CardCsvFoundBy::Manual)
            .await
            .expect("ステージ");
        commit_card_csv_import(&pool, staged.id, rakuten.id)
            .await
            .expect("取り込み");

        let monthly = list_monthly_expenses(&pool, 2026, 12, None)
            .await
            .expect("12月明細");
        let find_cat = |shop: &str| {
            monthly
                .items
                .iter()
                .find(|e| e.shop_name == shop)
                .expect("明細存在")
                .category_name
                .clone()
        };
        assert_eq!(find_cat("Netflix"), "サブスク");
        assert_eq!(find_cat("スターバックス 渋谷店"), "外食");
        assert_eq!(find_cat("ルールにない謎の店"), "その他");

        let netflix_hits: i64 = sqlx::query_scalar(
            "SELECT hit_count FROM shop_category_rules WHERE pattern_normalized = 'netflix' AND match_type = 'CONTAINS'",
        )
        .fetch_one(&pool)
        .await
        .expect("hit_count取得");
        assert_eq!(netflix_hits, 1);
    }
}
