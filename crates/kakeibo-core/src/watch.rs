//! CSV フォルダ監視の設定管理・対象ファイル判定・自動振り分け(DB + 純粋ロジック)。
//!
//! OS のファイル監視(`notify`)自体は `src-tauri` に置き、
//! 設定の読み書き・重複判定(`watched_files`)・カード/銀行 CSV の自動振り分けはここに集約する。

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::bank_csv::parse_bank_csv;
use crate::bank_import::{
    get_default_bank_account, sha256_hex, stage_bank_csv, BankCsvFoundBy, MAX_BANK_CSV_BYTES,
};
use crate::card::CardIssuer;
use crate::card_csv::{parse_card_csv, parse_card_csv_by_header_only};
use crate::card_import::{stage_card_csv, CardCsvFoundBy, MAX_CARD_CSV_BYTES};
use crate::db::{get_setting, set_setting};
use crate::error::{KakeiboError, Result};
use crate::time::{format_datetime, now_jst};

/// `app_settings` に保存する監視オン/オフのキー。
pub const SETTING_WATCH_ENABLED: &str = "csv_watch_enabled";
/// `app_settings` に保存する監視フォルダパスのキー。
pub const SETTING_WATCH_FOLDER: &str = "csv_watch_folder";

/// 監視で処理するファイルサイズの上限(10MB)。
pub const MAX_WATCHED_CSV_BYTES: usize = if MAX_CARD_CSV_BYTES < MAX_BANK_CSV_BYTES {
    MAX_CARD_CSV_BYTES
} else {
    MAX_BANK_CSV_BYTES
};

/// フォルダ監視の設定。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchSettings {
    pub enabled: bool,
    pub folder_path: Option<String>,
}

/// `watched_files` テーブルに記録する処理結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchedFileResult {
    CardStaged,
    BankStaged,
    Unsupported,
    Duplicate,
    Error,
}

impl WatchedFileResult {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CardStaged => "CARD_STAGED",
            Self::BankStaged => "BANK_STAGED",
            Self::Unsupported => "UNSUPPORTED",
            Self::Duplicate => "DUPLICATE",
            Self::Error => "ERROR",
        }
    }
}

/// 監視フォルダで検出した 1 ファイルの処理結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchProcessOutcome {
    /// 空ファイルやサイズ上限超過など、処理対象外として無視した。
    Ignored,
    /// すでに処理済み(`watched_files` に記録済み、または重複取り込み)だった。
    AlreadyWatched,
    /// カード明細 CSV として取り込み待ちに登録した。
    StagedCard {
        import_id: i64,
        issuer: CardIssuer,
        file_name: String,
    },
    /// 銀行明細 CSV として取り込み待ちに登録した。
    StagedBank { import_id: i64, file_name: String },
    /// 対応するカード会社・ゆうちょ銀行のどちらでもないため対象外として記録した。
    Unsupported,
}

/// フォルダ監視の設定を `app_settings` から取得する(既定はオフ)。
pub async fn get_watch_settings(pool: &SqlitePool) -> Result<WatchSettings> {
    let enabled_raw = get_setting(pool, SETTING_WATCH_ENABLED).await?;
    let folder_raw = get_setting(pool, SETTING_WATCH_FOLDER).await?;

    let enabled = matches!(enabled_raw.as_deref(), Some("true" | "1"));
    let folder_path = folder_raw
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(WatchSettings {
        enabled,
        folder_path,
    })
}

/// フォルダ監視の設定を `app_settings` に保存する。
///
/// オンにするときは監視フォルダの指定を必須とする。
pub async fn save_watch_settings(
    pool: &SqlitePool,
    enabled: bool,
    folder_path: Option<String>,
) -> Result<WatchSettings> {
    let normalized_folder = folder_path
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if enabled && normalized_folder.is_none() {
        return Err(KakeiboError::Validation(
            "監視をオンにするには、監視するフォルダを選んでください。".to_string(),
        ));
    }

    set_setting(
        pool,
        SETTING_WATCH_ENABLED,
        if enabled { "true" } else { "false" },
    )
    .await?;
    set_setting(
        pool,
        SETTING_WATCH_FOLDER,
        normalized_folder.as_deref().unwrap_or(""),
    )
    .await?;

    Ok(WatchSettings {
        enabled,
        folder_path: normalized_folder,
    })
}

/// ファイル名が監視対象の CSV かどうかを判定する。
///
/// - 隠しファイル(`.DS_Store`, `.hidden.csv` など先頭が `.`)は無視
/// - ダウンロード途中の仮拡張子(`.crdownload`, `.download`, `.part` など)は `.csv` で終わらないため無視
/// - 拡張子が `.csv` (大文字・小文字を区別しない) のものだけ対象とする
pub fn is_watch_target_csv_file(file_name: &str) -> bool {
    let trimmed = file_name.trim();
    if trimmed.is_empty() || trimmed.starts_with('.') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with(".crdownload") || lower.ends_with(".download") || lower.ends_with(".part") {
        return false;
    }
    lower.ends_with(".csv")
}

/// `watched_files` に処理済みハッシュを記録する(既存なら無視)。
async fn record_watched_file(
    pool: &SqlitePool,
    file_hash: &str,
    file_name: &str,
    result: WatchedFileResult,
) -> Result<()> {
    let now = format_datetime(now_jst());
    sqlx::query(
        "INSERT OR IGNORE INTO watched_files (file_hash, file_name, result, created_at) \
         VALUES (?, ?, ?, ?)",
    )
    .bind(file_hash)
    .bind(file_name)
    .bind(result.as_str())
    .bind(&now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 監視フォルダで読み込んだ CSV バイト列を判定し、カードまたは銀行の取り込み待ちへ登録する。
///
/// 判定順:
/// 1. `watched_files` のハッシュで二重処理を防止
/// 2. ヘッダー一致によるカード CSV 判定(楽天 / Vpass ヘッダーあり / JCB)
/// 3. ゆうちょ銀行 CSV 判定(`bank_csv::parse_bank_csv`)
/// 4. ヘッダーなしのカード CSV 判定(Vpass ヘッダーなし)
/// 5. どれにも該当しなければ `watched_files` に `UNSUPPORTED` として記録
pub async fn process_watched_csv_bytes(
    pool: &SqlitePool,
    file_name: &str,
    bytes: &[u8],
) -> Result<WatchProcessOutcome> {
    if bytes.is_empty() || bytes.len() > MAX_WATCHED_CSV_BYTES {
        return Ok(WatchProcessOutcome::Ignored);
    }

    let clean_name = file_name.trim();
    if !is_watch_target_csv_file(clean_name) {
        return Ok(WatchProcessOutcome::Ignored);
    }

    let file_hash = sha256_hex(bytes);

    let already_seen: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM watched_files WHERE file_hash = ?")
            .bind(&file_hash)
            .fetch_one(pool)
            .await?;
    if already_seen > 0 {
        return Ok(WatchProcessOutcome::AlreadyWatched);
    }

    // 1. ヘッダー付きカード CSV 判定
    if let Ok(Some(parsed_card)) = parse_card_csv_by_header_only(bytes) {
        return match stage_card_csv(pool, clean_name, bytes, CardCsvFoundBy::Watcher).await {
            Ok(staged) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::CardStaged)
                    .await?;
                Ok(WatchProcessOutcome::StagedCard {
                    import_id: staged.id,
                    issuer: parsed_card.issuer,
                    file_name: staged.file_name,
                })
            }
            Err(KakeiboError::Conflict(_)) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Duplicate)
                    .await?;
                Ok(WatchProcessOutcome::AlreadyWatched)
            }
            Err(err) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Error).await?;
                Err(err)
            }
        };
    }

    // 2. ゆうちょ銀行 CSV 判定
    if parse_bank_csv(bytes).is_ok() {
        let account = get_default_bank_account(pool).await?;
        return match stage_bank_csv(pool, account.id, clean_name, bytes, BankCsvFoundBy::Watcher)
            .await
        {
            Ok(staged) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::BankStaged)
                    .await?;
                Ok(WatchProcessOutcome::StagedBank {
                    import_id: staged.id,
                    file_name: staged.preview.file_name,
                })
            }
            Err(KakeiboError::Conflict(_)) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Duplicate)
                    .await?;
                Ok(WatchProcessOutcome::AlreadyWatched)
            }
            Err(err) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Error).await?;
                Err(err)
            }
        };
    }

    // 3. ヘッダーなしカード CSV 判定(Vpass など)
    if let Ok(parsed_card) = parse_card_csv(bytes) {
        return match stage_card_csv(pool, clean_name, bytes, CardCsvFoundBy::Watcher).await {
            Ok(staged) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::CardStaged)
                    .await?;
                Ok(WatchProcessOutcome::StagedCard {
                    import_id: staged.id,
                    issuer: parsed_card.issuer,
                    file_name: staged.file_name,
                })
            }
            Err(KakeiboError::Conflict(_)) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Duplicate)
                    .await?;
                Ok(WatchProcessOutcome::AlreadyWatched)
            }
            Err(err) => {
                record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Error).await?;
                Err(err)
            }
        };
    }

    // 4. 対象外として記録
    record_watched_file(pool, &file_hash, clean_name, WatchedFileResult::Unsupported).await?;
    Ok(WatchProcessOutcome::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank_import::list_pending_bank_csv_imports;
    use crate::card_import::list_pending_card_csv_imports;
    use crate::db::open_in_memory;

    #[test]
    fn filters_watch_target_csv_filenames() {
        assert!(is_watch_target_csv_file("rakuten_202612.csv"));
        assert!(is_watch_target_csv_file("MEISAI.CSV"));
        assert!(!is_watch_target_csv_file(".hidden.csv"));
        assert!(!is_watch_target_csv_file(".DS_Store"));
        assert!(!is_watch_target_csv_file("rakuten.csv.crdownload"));
        assert!(!is_watch_target_csv_file("rakuten.csv.download"));
        assert!(!is_watch_target_csv_file("rakuten.csv.part"));
        assert!(!is_watch_target_csv_file("memo.txt"));
        assert!(!is_watch_target_csv_file(""));
    }

    #[tokio::test]
    async fn saves_and_loads_watch_settings_default_off() {
        let pool = open_in_memory().await.expect("メモリDB");
        let initial = get_watch_settings(&pool).await.expect("初期設定取得");
        assert!(!initial.enabled);
        assert_eq!(initial.folder_path, None);

        // フォルダ未指定でオンはエラー
        let err = save_watch_settings(&pool, true, None)
            .await
            .expect_err("フォルダなしオンはエラー");
        assert!(matches!(err, KakeiboError::Validation(_)));

        let saved = save_watch_settings(&pool, true, Some("/tmp/sample_downloads".to_string()))
            .await
            .expect("保存成功");
        assert!(saved.enabled);
        assert_eq!(saved.folder_path.as_deref(), Some("/tmp/sample_downloads"));

        let loaded = get_watch_settings(&pool).await.expect("再取得");
        assert_eq!(loaded, saved);

        let disabled = save_watch_settings(&pool, false, Some("/tmp/sample_downloads".to_string()))
            .await
            .expect("オフ保存");
        assert!(!disabled.enabled);
    }

    #[tokio::test]
    async fn routes_card_bank_unsupported_and_deduplicates_by_hash() {
        let pool = open_in_memory().await.expect("メモリDB");

        // 1) カード CSV (楽天想定)
        let card_csv = "\
利用日,利用店名・商品名,利用金額\n\
2026/12/05,テストスーパー,2500\n";
        let res_card = process_watched_csv_bytes(&pool, "rakuten.csv", card_csv.as_bytes())
            .await
            .expect("カード処理");
        assert!(matches!(
            res_card,
            WatchProcessOutcome::StagedCard {
                issuer: CardIssuer::Rakuten,
                ..
            }
        ));
        assert_eq!(
            list_pending_card_csv_imports(&pool)
                .await
                .expect("一覧")
                .len(),
            1
        );

        // 同じハッシュは起動時スキャンで再処理しない
        let res_card_dup =
            process_watched_csv_bytes(&pool, "rakuten_copy.csv", card_csv.as_bytes())
                .await
                .expect("重複スキップ");
        assert_eq!(res_card_dup, WatchProcessOutcome::AlreadyWatched);

        // 2) ゆうちょ銀行 CSV (想定)
        let bank_csv = "\
取引日,受入金額,払出金額,詳細1,現在高\n\
2026/12/25,250000,,キュウヨ,400000\n";
        let res_bank = process_watched_csv_bytes(&pool, "yucho.csv", bank_csv.as_bytes())
            .await
            .expect("銀行処理");
        assert!(matches!(res_bank, WatchProcessOutcome::StagedBank { .. }));
        assert_eq!(
            list_pending_bank_csv_imports(&pool)
                .await
                .expect("一覧")
                .len(),
            1
        );

        // 3) Vpass ヘッダーなし CSV (想定)
        let vpass_csv = "\
AmazonMastercard,1234-56**-****-****,テスト太郎様\n\
2026/12/10,AMAZON.CO.JP,1980\n";
        let res_vpass = process_watched_csv_bytes(&pool, "vpass.csv", vpass_csv.as_bytes())
            .await
            .expect("Vpass処理");
        assert!(matches!(
            res_vpass,
            WatchProcessOutcome::StagedCard {
                issuer: CardIssuer::AmazonMastercard,
                ..
            }
        ));

        // 4) 対象外 CSV -> UNSUPPORTED 記録
        let other_csv = "品名,数量\nテスト,1\n";
        let res_other = process_watched_csv_bytes(&pool, "other.csv", other_csv.as_bytes())
            .await
            .expect("対象外処理");
        assert_eq!(res_other, WatchProcessOutcome::Unsupported);

        let unsupported_count: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM watched_files WHERE result = 'UNSUPPORTED'")
                .fetch_one(&pool)
                .await
                .expect("対象外件数");
        assert_eq!(unsupported_count, 1);

        // 同じ対象外ファイルは再処理されない
        let res_other_again = process_watched_csv_bytes(&pool, "other.csv", other_csv.as_bytes())
            .await
            .expect("対象外重複");
        assert_eq!(res_other_again, WatchProcessOutcome::AlreadyWatched);
    }
}
