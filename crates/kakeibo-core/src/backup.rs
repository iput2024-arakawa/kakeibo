//! SQLite データベースのバックアップ(`VACUUM INTO`)・ローテーション・復元準備・起動時復元。
//!
//! 決まり:
//! - バックアップは `VACUUM INTO '<パス>'` で作成する(WAL のままでも一貫した写しが取れる)。
//!   パスは SQL バインドできないため、アプリが自分で組み立てたパスだけを使い、
//!   シングルクォート(`'`)や NUL 文字を含むパスは拒否する。
//! - 保存先は `<app_data_dir>/backups/kakeibo-YYYYMMDD-HHMMSS.db`。
//! - 自動バックアップは起動時に最後のバックアップから 24 時間以上経っていれば実行し、
//!   新しい順に 14 個を残して古いものだけ消す(消すのは `backups/` 内のこの名前の形のファイルだけ)。
//! - 復元時は使用中の DB を直接書き換えず、先に現行 DB のバックアップを作ったうえで
//!   検証済みのファイルを `<app_data_dir>/kakeibo.db.restore` として配置する。
//!   次回起動時にプールを開く前に `-wal`・`-shm` を消して `kakeibo.db` を `rename` で置き換える。
//!   検証や置き換えに失敗した場合は予約ファイルを `kakeibo.db.restore.failed` へ退避し、
//!   今の `kakeibo.db` のまま起動を続ける。

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, FixedOffset, NaiveDateTime, TimeZone};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

use crate::db::{get_setting, set_setting, CURRENT_SCHEMA_VERSION};
use crate::error::{KakeiboError, Result};
use crate::time::jst_offset;

/// バックアップを保存するサブフォルダ名。
pub const BACKUPS_DIR_NAME: &str = "backups";
/// 本番の SQLite DB ファイル名。
pub const DB_FILE_NAME: &str = "kakeibo.db";
/// 次回起動時に置き換える復元予約ファイル名。
pub const RESTORE_STAGING_FILE_NAME: &str = "kakeibo.db.restore";
/// 検証または置き換えに失敗した復元予約ファイルの退避先ファイル名。
pub const RESTORE_FAILED_FILE_NAME: &str = "kakeibo.db.restore.failed";
/// `backups/` に保持する最大ファイル数。
pub const MAX_BACKUP_COUNT: usize = 14;
/// 自動バックアップを実行する経過時間(時間)。
pub const AUTO_BACKUP_INTERVAL_HOURS: i64 = 24;

/// `app_settings` に保存する追加保存先の有効/無効キー(既定オフ)。
pub const SETTING_BACKUP_EXTRA_ENABLED: &str = "backup_extra_enabled";
/// `app_settings` に保存する追加保存先フォルダパスキー。
pub const SETTING_BACKUP_EXTRA_DIR: &str = "backup_extra_dir";

/// SQLite 3 ファイルの先頭 16 バイトのマジックヘッダー。
const SQLITE_HEADER_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// バックアップ一覧の 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupEntry {
    pub file_name: String,
    pub created_at: DateTime<FixedOffset>,
    pub size_bytes: u64,
}

/// 追加の保存先の設定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSettings {
    pub extra_enabled: bool,
    pub extra_dir: Option<String>,
}

/// バックアップ作成結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateBackupResult {
    pub entry: BackupEntry,
    pub pruned_count: usize,
    pub copied_to_extra: bool,
    pub extra_copy_error: Option<String>,
}

/// 復元対象 DB の検査結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedBackupInfo {
    pub schema_version: i64,
    pub size_bytes: u64,
}

/// 復元予約の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepareRestoreResult {
    pub safety_backup: BackupEntry,
    pub source_schema_version: i64,
    pub staged_path: PathBuf,
}

/// 起動時の復元予約ファイル(`kakeibo.db.restore`)の適用結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreOutcome {
    /// 復元予約ファイルが存在しなかった(通常起動)。
    None,
    /// 復元予約ファイルで `kakeibo.db` を置き換えた。
    Restored,
    /// 検証または置き換えに失敗したため復元せず、今の DB のまま起動した。
    Failed { reason: String },
}

/// データフォルダから `backups/` のパスを返す。
pub fn backups_dir_for(data_dir: &Path) -> PathBuf {
    data_dir.join(BACKUPS_DIR_NAME)
}

/// データフォルダから `kakeibo.db` のパスを返す。
pub fn db_path_for(data_dir: &Path) -> PathBuf {
    data_dir.join(DB_FILE_NAME)
}

/// データフォルダから `kakeibo.db.restore` のパスを返す。
pub fn restore_staging_path_for(data_dir: &Path) -> PathBuf {
    data_dir.join(RESTORE_STAGING_FILE_NAME)
}

/// データフォルダから `kakeibo.db.restore.failed` のパスを返す。
pub fn restore_failed_path_for(data_dir: &Path) -> PathBuf {
    data_dir.join(RESTORE_FAILED_FILE_NAME)
}

/// 次回起動時の復元予約ファイル(`kakeibo.db.restore`)が存在するか返す。
pub fn has_pending_restore(data_dir: &Path) -> bool {
    restore_staging_path_for(data_dir).is_file()
}

/// 日本時間の日時からバックアップファイル名 `kakeibo-YYYYMMDD-HHMMSS.db` を組み立てる。
pub fn format_backup_filename(dt: DateTime<FixedOffset>) -> String {
    let jst = dt.with_timezone(&jst_offset());
    format!("kakeibo-{}.db", jst.format("%Y%m%d-%H%M%S"))
}

/// バックアップファイル名が厳密に `kakeibo-YYYYMMDD-HHMMSS.db` の形式なら
/// 日本時間(+09:00)の `DateTime<FixedOffset>` を返す。
pub fn parse_backup_filename(file_name: &str) -> Option<DateTime<FixedOffset>> {
    // 厳密な長さチェック: "kakeibo-"(8) + "YYYYMMDD"(8) + "-"(1) + "HHMMSS"(6) + ".db"(3) = 26
    if file_name.len() != 26 {
        return None;
    }
    let body = file_name.strip_prefix("kakeibo-")?.strip_suffix(".db")?;
    if body.len() != 15 {
        return None;
    }
    let bytes = body.as_bytes();
    if bytes[8] != b'-' {
        return None;
    }
    let date_part = &body[0..8];
    let time_part = &body[9..15];
    if !date_part.bytes().all(|b| b.is_ascii_digit())
        || !time_part.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }

    let naive = NaiveDateTime::parse_from_str(body, "%Y%m%d-%H%M%S").ok()?;
    jst_offset().from_local_datetime(&naive).single()
}

/// `VACUUM INTO` に渡すパスの安全性を検証する。
///
/// パスは SQLite の仕様上バインドできないため、UTF-8 文字列であり、
/// シングルクォート(`'`)および NUL 文字を含まないことを必須とする。
pub fn validate_vacuum_target_path(path: &Path) -> Result<&str> {
    let text = path.to_str().ok_or_else(|| {
        KakeiboError::Validation(
            "バックアップの保存先パスに読み取れない文字が含まれています。".to_string(),
        )
    })?;
    if text.is_empty() || text.contains('\'') || text.contains('\0') {
        return Err(KakeiboError::Validation(
            "バックアップの保存先パスに使用できない文字(シングルクォート等)が含まれています。"
                .to_string(),
        ));
    }
    Ok(text)
}

/// 追加の保存先の設定を `app_settings` から読み込む(既定はオフ)。
pub async fn get_backup_settings(pool: &SqlitePool) -> Result<BackupSettings> {
    let enabled_raw = get_setting(pool, SETTING_BACKUP_EXTRA_ENABLED).await?;
    let dir_raw = get_setting(pool, SETTING_BACKUP_EXTRA_DIR).await?;

    let extra_enabled = matches!(enabled_raw.as_deref(), Some("true" | "1"));
    let extra_dir = dir_raw
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(BackupSettings {
        extra_enabled,
        extra_dir,
    })
}

/// 追加の保存先の設定を `app_settings` に保存する。
pub async fn save_backup_settings(
    pool: &SqlitePool,
    backups_dir: &Path,
    extra_enabled: bool,
    extra_dir: Option<String>,
) -> Result<BackupSettings> {
    let normalized_dir = extra_dir
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if extra_enabled {
        let Some(ref dir_str) = normalized_dir else {
            return Err(KakeiboError::Validation(
                "追加の保存先をオンにするには、保存先フォルダを選んでください。".to_string(),
            ));
        };
        let target = Path::new(dir_str);
        if !target.exists() || !target.is_dir() {
            return Err(KakeiboError::Validation(
                "選ばれた追加の保存先フォルダが見つかりません。".to_string(),
            ));
        }
        if let (Ok(canon_target), Ok(canon_backups)) =
            (fs::canonicalize(target), fs::canonicalize(backups_dir))
        {
            if canon_target == canon_backups {
                return Err(KakeiboError::Validation(
                    "追加の保存先には、アプリ標準のバックアップフォルダとは別のフォルダを選んでください。"
                        .to_string(),
                ));
            }
        }
    }

    set_setting(
        pool,
        SETTING_BACKUP_EXTRA_ENABLED,
        if extra_enabled { "true" } else { "false" },
    )
    .await?;
    set_setting(
        pool,
        SETTING_BACKUP_EXTRA_DIR,
        normalized_dir.as_deref().unwrap_or(""),
    )
    .await?;

    Ok(BackupSettings {
        extra_enabled,
        extra_dir: normalized_dir,
    })
}

/// `backups/` 内のバックアップファイル一覧を新しい順で返す。
///
/// 名前の形(`kakeibo-YYYYMMDD-HHMMSS.db`)に一致する通常ファイルだけを対象とする。
pub fn list_backups(backups_dir: &Path) -> Result<Vec<BackupEntry>> {
    if !backups_dir.exists() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    for entry_res in fs::read_dir(backups_dir)? {
        let entry = entry_res?;
        let file_type = entry.file_type()?;
        if !file_type.is_file() {
            continue;
        }
        let Some(file_name) = entry.file_name().to_str().map(ToString::to_string) else {
            continue;
        };
        let Some(created_at) = parse_backup_filename(&file_name) else {
            continue;
        };
        let metadata = entry.metadata()?;
        entries.push(BackupEntry {
            file_name,
            created_at,
            size_bytes: metadata.len(),
        });
    }

    entries.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.file_name.cmp(&a.file_name))
    });
    Ok(entries)
}

/// `backups/` 内のバックアップのうち、新しい順に `keep_count` 個を残して古いものを削除する。
///
/// 削除するのは `backups/` の中の `kakeibo-YYYYMMDD-HHMMSS.db` 形式の通常ファイルだけ。
pub fn prune_old_backups(backups_dir: &Path, keep_count: usize) -> Result<usize> {
    let entries = list_backups(backups_dir)?;
    if entries.len() <= keep_count {
        return Ok(0);
    }

    let mut deleted = 0usize;
    for old in entries.into_iter().skip(keep_count) {
        let target = backups_dir.join(&old.file_name);
        if target.is_file() {
            fs::remove_file(&target)?;
            deleted += 1;
        }
    }
    Ok(deleted)
}

/// 同秒に既存ファイルがある場合、最大 60 秒先までずらして未使用のファイル名を決める。
fn allocate_backup_target(
    backups_dir: &Path,
    base_dt: DateTime<FixedOffset>,
) -> Result<(DateTime<FixedOffset>, String, PathBuf)> {
    let base_jst = base_dt.with_timezone(&jst_offset());
    for offset_secs in 0..60i64 {
        let candidate_dt = base_jst + Duration::seconds(offset_secs);
        let file_name = format_backup_filename(candidate_dt);
        let path = backups_dir.join(&file_name);
        if !path.exists() {
            return Ok((candidate_dt, file_name, path));
        }
    }
    Err(KakeiboError::Conflict(
        "同じ時刻のバックアップがすでに多数存在します。少し時間をおいてやり直してください。"
            .to_string(),
    ))
}

/// `VACUUM INTO` で現在の DB の一貫したバックアップを作成する。
///
/// - 保存先は `backups_dir/kakeibo-YYYYMMDD-HHMMSS.db`
/// - 作成後に `backups_dir` を 14 個までにローテーションする
/// - `extra_dir` が指定されていれば、作成したバックアップの写しをそこにもコピーする
///   (追加コピーの失敗はメインのバックアップ成功を妨げず、`extra_copy_error` に理由を返す)
pub async fn create_backup(
    pool: &SqlitePool,
    backups_dir: &Path,
    now: DateTime<FixedOffset>,
    extra_dir: Option<&Path>,
) -> Result<CreateBackupResult> {
    fs::create_dir_all(backups_dir)?;

    let (created_at, file_name, target_path) = allocate_backup_target(backups_dir, now)?;
    let target_str = validate_vacuum_target_path(&target_path)?;

    // VACUUM INTO はバインド変数を受け付けないため、アプリ組み立て済み・検証済みパスのみを使う
    let sql = format!("VACUUM INTO '{target_str}'");
    sqlx::query(&sql).execute(pool).await?;

    let size_bytes = fs::metadata(&target_path)?.len();

    let (copied_to_extra, extra_copy_error) = match extra_dir {
        Some(dir) if !dir.as_os_str().is_empty() => {
            if !dir.is_dir() {
                (
                    false,
                    Some("追加の保存先フォルダが見つかりませんでした。".to_string()),
                )
            } else {
                let extra_target = dir.join(&file_name);
                match fs::copy(&target_path, &extra_target) {
                    Ok(_) => (true, None),
                    Err(_) => (
                        false,
                        Some(
                            "追加の保存先フォルダへのコピーに失敗しました(本体のバックアップは保存されています)。"
                                .to_string(),
                        ),
                    ),
                }
            }
        }
        _ => (false, None),
    };

    let pruned_count = prune_old_backups(backups_dir, MAX_BACKUP_COUNT)?;

    Ok(CreateBackupResult {
        entry: BackupEntry {
            file_name,
            created_at,
            size_bytes,
        },
        pruned_count,
        copied_to_extra,
        extra_copy_error,
    })
}

/// 起動時の自動バックアップを実行する。
///
/// 最後のバックアップから 24 時間以上経っている(またはバックアップが 1 件もない)ときだけ作成する。
pub async fn auto_backup_if_needed(
    pool: &SqlitePool,
    backups_dir: &Path,
    now: DateTime<FixedOffset>,
) -> Result<Option<CreateBackupResult>> {
    let existing = list_backups(backups_dir)?;
    let should_create = match existing.first() {
        None => true,
        Some(latest) => {
            now.signed_duration_since(latest.created_at)
                >= Duration::hours(AUTO_BACKUP_INTERVAL_HOURS)
        }
    };

    if !should_create {
        return Ok(None);
    }

    let settings = get_backup_settings(pool).await?;
    let extra_path = if settings.extra_enabled {
        settings.extra_dir.as_deref().map(Path::new)
    } else {
        None
    };

    let created = create_backup(pool, backups_dir, now, extra_path).await?;
    Ok(Some(created))
}

/// 選ばれたファイルが復元可能な家計簿 DB であるかを検証する。
///
/// 検証項目:
/// 1. 通常ファイルとして存在し、SQLite 3 のファイルヘッダーを持つこと
/// 2. 読み取り専用の SQLite として開け、`PRAGMA quick_check` が `ok` であること
/// 3. `_sqlx_migrations` テーブルと `app_settings` テーブルが存在すること
/// 4. 成功済みマイグレーションの最大バージョンが `1..=CURRENT_SCHEMA_VERSION` であること
pub async fn validate_backup_db(path: &Path) -> Result<ValidatedBackupInfo> {
    if !path.exists() || !path.is_file() {
        return Err(KakeiboError::NotFound(
            "選ばれたバックアップファイルが見つかりません。".to_string(),
        ));
    }

    let metadata = fs::metadata(path)?;
    let size_bytes = metadata.len();
    if size_bytes < SQLITE_HEADER_MAGIC.len() as u64 {
        return Err(KakeiboError::Validation(
            "このファイルは SQLite のデータベースではありません。".to_string(),
        ));
    }

    let mut header = [0u8; 16];
    {
        let mut file = File::open(path)?;
        file.read_exact(&mut header)?;
    }
    if &header != SQLITE_HEADER_MAGIC {
        return Err(KakeiboError::Validation(
            "このファイルは SQLite のデータベースではありません。".to_string(),
        ));
    }

    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(false)
        .read_only(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|_| {
            KakeiboError::Validation(
                "ファイルをデータベースとして開けませんでした。壊れているか、別の形式のファイルです。"
                    .to_string(),
            )
        })?;

    let result = inspect_opened_backup_db(&pool, size_bytes).await;
    pool.close().await;
    result
}

async fn inspect_opened_backup_db(
    pool: &SqlitePool,
    size_bytes: u64,
) -> Result<ValidatedBackupInfo> {
    let quick_check: String = sqlx::query_scalar("PRAGMA quick_check")
        .fetch_one(pool)
        .await
        .map_err(|_| {
            KakeiboError::Validation(
                "データベースの検査に失敗しました。ファイルが壊れている可能性があります。"
                    .to_string(),
            )
        })?;
    if !quick_check.eq_ignore_ascii_case("ok") {
        return Err(KakeiboError::Validation(
            "データベースファイルが壊れているため復元できません。".to_string(),
        ));
    }

    let has_migrations: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| {
        KakeiboError::Validation("データベースの構造を確認できませんでした。".to_string())
    })?;
    if has_migrations == 0 {
        return Err(KakeiboError::Validation(
            "このファイルは家計簿アプリのデータベースではありません。".to_string(),
        ));
    }

    let has_app_settings: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'app_settings'",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| {
        KakeiboError::Validation("データベースの構造を確認できませんでした。".to_string())
    })?;
    if has_app_settings == 0 {
        return Err(KakeiboError::Validation(
            "このファイルは家計簿アプリのデータベースではありません。".to_string(),
        ));
    }

    let file_version: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
    )
    .fetch_one(pool)
    .await
    .map_err(|_| {
        KakeiboError::Validation(
            "このファイルは家計簿アプリのデータベースではありません。".to_string(),
        )
    })?;

    if file_version <= 0 {
        return Err(KakeiboError::Validation(
            "このファイルは家計簿アプリのデータベースではありません。".to_string(),
        ));
    }

    if file_version > CURRENT_SCHEMA_VERSION {
        return Err(KakeiboError::Validation(format!(
            "このファイルは新しいバージョンの家計簿で作られているため復元できません(ファイル: 版{file_version} / このアプリ: 版{CURRENT_SCHEMA_VERSION})。"
        )));
    }

    Ok(ValidatedBackupInfo {
        schema_version: file_version,
        size_bytes,
    })
}

/// 復元を準備する。
///
/// 1. 選んだファイルが家計簿の DB であることを検証する
/// 2. 復元前に現在の DB のバックアップを作成する
/// 3. 選んだファイルを `<data_dir>/kakeibo.db.restore` として配置する(使用中 DB は変更しない)
pub async fn prepare_restore(
    pool: &SqlitePool,
    data_dir: &Path,
    source_path: &Path,
    now: DateTime<FixedOffset>,
) -> Result<PrepareRestoreResult> {
    let info = validate_backup_db(source_path).await?;

    let backups_dir = backups_dir_for(data_dir);
    let settings = get_backup_settings(pool).await?;
    let extra_path = if settings.extra_enabled {
        settings.extra_dir.as_deref().map(Path::new)
    } else {
        None
    };

    // 復元前に必ず現行 DB の安全バックアップを取る
    let safety = create_backup(pool, &backups_dir, now, extra_path).await?;

    fs::create_dir_all(data_dir)?;
    let staged_path = restore_staging_path_for(data_dir);
    let temp_path = data_dir.join("kakeibo.db.restore.tmp");

    // 途中中断による破損を防ぐため、一時ファイルへコピーしてからリネームする
    fs::copy(source_path, &temp_path)?;
    if staged_path.exists() {
        let _ = fs::remove_file(&staged_path);
    }
    fs::rename(&temp_path, &staged_path)?;

    Ok(PrepareRestoreResult {
        safety_backup: safety.entry,
        source_schema_version: info.schema_version,
        staged_path,
    })
}

/// `backups/` 内の一覧から選んだファイル名で復元を準備する(パストラバーサル防止つき)。
pub async fn prepare_restore_from_backup_name(
    pool: &SqlitePool,
    data_dir: &Path,
    file_name: &str,
    now: DateTime<FixedOffset>,
) -> Result<PrepareRestoreResult> {
    if parse_backup_filename(file_name).is_none() {
        return Err(KakeiboError::Validation(
            "バックアップファイル名の形式が正しくありません。".to_string(),
        ));
    }
    let source_path = backups_dir_for(data_dir).join(file_name);
    prepare_restore(pool, data_dir, &source_path, now).await
}

/// ファイルが存在すれば削除する(`NotFound` は成功扱い)。
fn remove_file_if_exists(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

/// 復元に失敗した予約ファイルを `kakeibo.db.restore.failed` へ退避する(既存があれば上書き)。
fn move_staged_to_failed(staged_path: &Path, failed_path: &Path) {
    if fs::rename(staged_path, failed_path).is_ok() {
        return;
    }
    if failed_path.is_dir() {
        let _ = fs::remove_dir_all(failed_path);
    } else if fs::symlink_metadata(failed_path).is_ok() {
        let _ = fs::remove_file(failed_path);
    }
    let _ = fs::rename(staged_path, failed_path);
}

/// 起動時に `kakeibo.db.restore` があれば、DB プールを開く前に `kakeibo.db` と置き換える。
///
/// - 予約ファイルがなければ `RestoreOutcome::None` を返す。
/// - 検証または置き換えに失敗した場合は起動を止めず、予約ファイルを
///   `kakeibo.db.restore.failed` へ退避(既にあれば上書き)し、
///   今の `kakeibo.db` を消さずに `RestoreOutcome::Failed { reason }` を返す。
/// - 成功時は `-wal` と `-shm` を削除したうえで、`kakeibo.db` を先に消さず
///   同じフォルダ内の `fs::rename` で置き換えて `RestoreOutcome::Restored` を返す。
pub async fn apply_pending_restore(data_dir: &Path) -> RestoreOutcome {
    let staged_path = restore_staging_path_for(data_dir);
    if fs::symlink_metadata(&staged_path).is_err() {
        return RestoreOutcome::None;
    }

    let failed_path = restore_failed_path_for(data_dir);

    // 置き換え直前にも破損・不正ファイルでないことを検証する
    if let Err(err) = validate_backup_db(&staged_path).await {
        move_staged_to_failed(&staged_path, &failed_path);
        return RestoreOutcome::Failed {
            reason: err.user_message(),
        };
    }

    let db_path = db_path_for(data_dir);
    let wal_path = data_dir.join(format!("{DB_FILE_NAME}-wal"));
    let shm_path = data_dir.join(format!("{DB_FILE_NAME}-shm"));

    if let Err(err) =
        remove_file_if_exists(&wal_path).and_then(|()| remove_file_if_exists(&shm_path))
    {
        move_staged_to_failed(&staged_path, &failed_path);
        return RestoreOutcome::Failed {
            reason: KakeiboError::Io(err).user_message(),
        };
    }

    // 今の kakeibo.db を先に消さず、同じフォルダ内の rename で置き換える
    if let Err(err) = fs::rename(&staged_path, &db_path) {
        move_staged_to_failed(&staged_path, &failed_path);
        return RestoreOutcome::Failed {
            reason: KakeiboError::Io(err).user_message(),
        };
    }

    RestoreOutcome::Restored
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::category::{list_categories, CategoryKind};
    use crate::db::{open_database, open_in_memory};
    use crate::expense::{
        create_manual_expense, list_monthly_expenses, CreateManualExpenseInput, PaymentMethod,
    };
    use chrono::NaiveDate;

    fn jst(y: i32, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> DateTime<FixedOffset> {
        jst_offset()
            .with_ymd_and_hms(y, m, d, hh, mm, ss)
            .single()
            .expect("有効なJST日時")
    }

    #[test]
    fn parses_and_formats_backup_filenames_strictly() {
        let dt = jst(2026, 12, 23, 7, 15, 30);
        let name = format_backup_filename(dt);
        assert_eq!(name, "kakeibo-20261223-071530.db");
        assert_eq!(parse_backup_filename(&name), Some(dt));

        // 形式違いはすべて None
        assert_eq!(
            parse_backup_filename("kakeibo-20261223-071530.db.bak"),
            None
        );
        assert_eq!(parse_backup_filename("backup-20261223-071530.db"), None);
        assert_eq!(parse_backup_filename("kakeibo-20261399-071530.db"), None);
        assert_eq!(parse_backup_filename("../kakeibo-20261223-071530.db"), None);
        assert_eq!(parse_backup_filename("notes.txt"), None);
    }

    #[test]
    fn rejects_single_quote_in_vacuum_path() {
        let bad = PathBuf::from("/tmp/o'reilly/kakeibo-20261223-070000.db");
        let err = validate_vacuum_target_path(&bad).expect_err("シングルクォートは拒否");
        assert!(matches!(err, KakeiboError::Validation(_)));

        let good = PathBuf::from("/tmp/backups/kakeibo-20261223-070000.db");
        assert!(validate_vacuum_target_path(&good).is_ok());
    }

    #[tokio::test]
    async fn vacuum_into_creates_consistent_readable_backup_under_wal() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let db_path = db_path_for(dir.path());
        let backups_dir = backups_dir_for(dir.path());
        let extra_dir = dir.path().join("extra");
        fs::create_dir_all(&extra_dir).expect("追加フォルダ");

        let pool = open_database(&db_path).await.expect("DBを開く");
        let cats = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ一覧");
        let food = cats.iter().find(|c| c.name == "食費").expect("食費");

        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 10).expect("日付"),
                amount: 1_580,
                shop_name: "テストスーパー".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: Some("WAL中の書き込み".to_string()),
            },
        )
        .await
        .expect("支出追加");

        let now = jst(2026, 12, 23, 8, 0, 0);
        let result = create_backup(&pool, &backups_dir, now, Some(&extra_dir))
            .await
            .expect("バックアップ作成成功");
        assert_eq!(result.entry.file_name, "kakeibo-20261223-080000.db");
        assert!(result.entry.size_bytes > 0);
        assert!(result.copied_to_extra);
        assert_eq!(result.extra_copy_error, None);

        // バックアップファイルを独立して開き、中身が元と同じであることを確認
        let backup_path = backups_dir.join(&result.entry.file_name);
        let validated = validate_backup_db(&backup_path)
            .await
            .expect("バックアップ検証成功");
        assert_eq!(validated.schema_version, CURRENT_SCHEMA_VERSION);

        let backup_pool = open_database(&backup_path)
            .await
            .expect("バックアップを開く");
        let expenses = list_monthly_expenses(&backup_pool, 2026, 12, None)
            .await
            .expect("支出取得");
        assert_eq!(expenses.items.len(), 1);
        assert_eq!(expenses.items[0].shop_name, "テストスーパー");
        assert_eq!(expenses.items[0].amount, 1_580);
        assert_eq!(expenses.items[0].memo.as_deref(), Some("WAL中の書き込み"));

        // 追加保存先にも同じファイルがコピーされている
        let extra_file = extra_dir.join(&result.entry.file_name);
        assert!(extra_file.is_file());
        assert_eq!(
            fs::metadata(&extra_file).expect("extra meta").len(),
            result.entry.size_bytes
        );

        backup_pool.close().await;
        pool.close().await;
    }

    #[tokio::test]
    async fn prunes_oldest_over_14_and_preserves_unmatched_files() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let backups_dir = backups_dir_for(dir.path());
        fs::create_dir_all(&backups_dir).expect("backups 作成");

        // 16 個の正しい名前のファイルを作成
        for day in 1..=16u32 {
            let name = format!("kakeibo-202612{day:02}-100000.db");
            fs::write(backups_dir.join(name), b"dummy").expect("ダミー書き込み");
        }
        // 名前の形に合わないファイルやサブディレクトリを混在させる
        fs::write(backups_dir.join("notes.txt"), b"keep me").expect("メモ");
        fs::write(backups_dir.join("kakeibo-manual.db"), b"keep me").expect("手動名");
        fs::write(
            backups_dir.join("kakeibo-20261201-100000.db.bak"),
            b"keep me",
        )
        .expect("bak");
        fs::create_dir_all(backups_dir.join("subdir")).expect("サブフォルダ");

        let deleted = prune_old_backups(&backups_dir, MAX_BACKUP_COUNT).expect("ローテーション");
        assert_eq!(deleted, 2);

        let remaining = list_backups(&backups_dir).expect("一覧取得");
        assert_eq!(remaining.len(), 14);
        assert_eq!(
            remaining.first().expect("最新").file_name,
            "kakeibo-20261216-100000.db"
        );
        assert_eq!(
            remaining.last().expect("最古残り").file_name,
            "kakeibo-20261203-100000.db"
        );
        // 1日・2日は消えている
        assert!(!backups_dir.join("kakeibo-20261201-100000.db").exists());
        assert!(!backups_dir.join("kakeibo-20261202-100000.db").exists());

        // 名前形式に合わないものは一切消えない
        assert!(backups_dir.join("notes.txt").is_file());
        assert!(backups_dir.join("kakeibo-manual.db").is_file());
        assert!(backups_dir.join("kakeibo-20261201-100000.db.bak").is_file());
        assert!(backups_dir.join("subdir").is_dir());
    }

    #[tokio::test]
    async fn auto_backup_runs_only_after_24_hours() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let db_path = db_path_for(dir.path());
        let backups_dir = backups_dir_for(dir.path());
        let pool = open_database(&db_path).await.expect("DBを開く");

        let t0 = jst(2026, 12, 20, 9, 0, 0);
        let first = auto_backup_if_needed(&pool, &backups_dir, t0)
            .await
            .expect("初回自動バックアップ");
        assert!(first.is_some());

        // 23時間59分後は作らない
        let t1 = t0 + Duration::hours(23) + Duration::minutes(59);
        let skipped = auto_backup_if_needed(&pool, &backups_dir, t1)
            .await
            .expect("24時間未満はスキップ");
        assert!(skipped.is_none());

        // ちょうど24時間後は作る
        let t2 = t0 + Duration::hours(24);
        let second = auto_backup_if_needed(&pool, &backups_dir, t2)
            .await
            .expect("24時間後は実行");
        assert!(second.is_some());
        assert_eq!(list_backups(&backups_dir).expect("一覧").len(), 2);

        pool.close().await;
    }

    #[tokio::test]
    async fn rejects_non_kakeibo_files_and_too_new_schema_version() {
        let dir = tempfile::tempdir().expect("一時フォルダ");

        // 1) テキストファイル(SQLite ではない)
        let text_path = dir.path().join("plain.db");
        fs::write(&text_path, "これはテキストファイルです").expect("テキスト作成");
        let err_text = validate_backup_db(&text_path)
            .await
            .expect_err("テキストファイルは拒否");
        assert!(matches!(err_text, KakeiboError::Validation(_)));

        // 2) 空の SQLite DB (_sqlx_migrations なし)
        let other_db = dir.path().join("other.db");
        {
            let opts = SqliteConnectOptions::new()
                .filename(&other_db)
                .create_if_missing(true);
            let p = SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(opts)
                .await
                .expect("別DB作成");
            sqlx::query("CREATE TABLE notes (id INTEGER PRIMARY KEY)")
                .execute(&p)
                .await
                .expect("テーブル作成");
            p.close().await;
        }
        let err_other = validate_backup_db(&other_db)
            .await
            .expect_err("家計簿でないDBは拒否");
        assert!(matches!(err_other, KakeiboError::Validation(_)));

        // 3) スキーマ版が新しすぎる家計簿 DB
        let future_db = dir.path().join("future.db");
        {
            let p = open_database(&future_db).await.expect("家計簿DB作成");
            let future_ver = CURRENT_SCHEMA_VERSION + 1;
            sqlx::query(
                "INSERT INTO _sqlx_migrations (version, description, installed_on, success, checksum, execution_time) \
                 VALUES (?, 'future', '2027-01-01 00:00:00', 1, X'00', 1)",
            )
            .bind(future_ver)
            .execute(&p)
            .await
            .expect("未来バージョン追加");
            p.close().await;
        }
        let err_future = validate_backup_db(&future_db)
            .await
            .expect_err("新しすぎる版は拒否");
        assert!(matches!(err_future, KakeiboError::Validation(_)));
        assert!(err_future.user_message().contains("新しいバージョン"));
    }

    #[tokio::test]
    async fn prepare_and_apply_pending_restore_replaces_db_safely() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let db_path = db_path_for(dir.path());
        let backups_dir = backups_dir_for(dir.path());

        let pool = open_database(&db_path).await.expect("DBを開く");
        let cats = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ一覧");
        let food = cats.iter().find(|c| c.name == "食費").expect("食費");

        // 状態 A: 「古い店」1件だけの状態でバックアップを取る
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 1).expect("日付"),
                amount: 500,
                shop_name: "復元元の店".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("支出A");
        let backup_a = create_backup(&pool, &backups_dir, jst(2026, 12, 20, 10, 0, 0), None)
            .await
            .expect("バックアップA");

        // 状態 B: さらに「後から足した店」を追加
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 15).expect("日付"),
                amount: 9_999,
                shop_name: "消えるはずの店".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("支出B");

        // 復元を予約(現行 DB の安全バックアップが作成され、kakeibo.db.restore が置かれる)
        let prepared = prepare_restore_from_backup_name(
            &pool,
            dir.path(),
            &backup_a.entry.file_name,
            jst(2026, 12, 23, 12, 0, 0),
        )
        .await
        .expect("復元準備成功");
        assert!(has_pending_restore(dir.path()));
        assert_eq!(
            prepared.safety_backup.file_name,
            "kakeibo-20261223-120000.db"
        );
        assert_eq!(list_backups(&backups_dir).expect("一覧").len(), 2);

        // 再起動を模擬: 既存プールを閉じ、-wal/-shm が残っている状況でも確実に消えることを確かめる
        pool.close().await;

        let wal_path = dir.path().join(format!("{DB_FILE_NAME}-wal"));
        let shm_path = dir.path().join(format!("{DB_FILE_NAME}-shm"));
        fs::write(&wal_path, b"stale-wal").expect("ダミーWAL作成");
        fs::write(&shm_path, b"stale-shm").expect("ダミーSHM作成");
        assert!(wal_path.exists());
        assert!(shm_path.exists());

        let outcome = apply_pending_restore(dir.path()).await;
        assert_eq!(outcome, RestoreOutcome::Restored);
        assert!(!has_pending_restore(dir.path()));
        assert!(!wal_path.exists(), "置き換え後に -wal が残らないこと");
        assert!(!shm_path.exists(), "置き換え後に -shm が残らないこと");

        let restored_pool = open_database(&db_path).await.expect("復元後DBを開く");
        let expenses = list_monthly_expenses(&restored_pool, 2026, 12, None)
            .await
            .expect("支出一覧");
        assert_eq!(expenses.items.len(), 1);
        assert_eq!(expenses.items[0].shop_name, "復元元の店");
        assert_eq!(expenses.items[0].amount, 500);
        restored_pool.close().await;
    }

    #[tokio::test]
    async fn apply_pending_restore_returns_none_when_no_staging_file() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        assert_eq!(
            apply_pending_restore(dir.path()).await,
            RestoreOutcome::None
        );
    }

    #[tokio::test]
    async fn invalid_pending_restore_moves_to_failed_overwriting_existing_and_preserves_db() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let db_path = db_path_for(dir.path());
        let staged_path = restore_staging_path_for(dir.path());
        let failed_path = restore_failed_path_for(dir.path());

        // 現行 DB にデータを書き込んでおく
        let pool = open_database(&db_path).await.expect("DBを開く");
        let cats = list_categories(&pool, Some(CategoryKind::Expense), false)
            .await
            .expect("カテゴリ一覧");
        let food = cats.iter().find(|c| c.name == "食費").expect("食費");
        create_manual_expense(
            &pool,
            CreateManualExpenseInput {
                used_on: NaiveDate::from_ymd_opt(2026, 12, 20).expect("日付"),
                amount: 1_234,
                shop_name: "今のデータの店".to_string(),
                category_id: food.id,
                payment_method: PaymentMethod::Cash,
                card_id: None,
                memo: None,
            },
        )
        .await
        .expect("支出作成");
        pool.close().await;

        // 既存の .failed と不正な予約ファイルを配置する
        fs::write(&failed_path, b"old failed content").expect("古い.failed作成");
        fs::write(&staged_path, b"not a valid sqlite file").expect("不正な予約ファイル作成");

        let outcome = apply_pending_restore(dir.path()).await;
        match outcome {
            RestoreOutcome::Failed { reason } => {
                assert!(!reason.is_empty(), "失敗理由が返ること");
            }
            other => panic!("Failed を期待したが {other:?} だった"),
        }

        // 予約ファイルは .failed に移り、既存の .failed を上書きしていること
        assert!(!staged_path.exists());
        assert!(failed_path.is_file());
        assert_eq!(
            fs::read(&failed_path).expect(".failed 読み込み"),
            b"not a valid sqlite file"
        );

        // 現行 DB はそのまま残っており普通に開けること
        let reopened = open_database(&db_path).await.expect("今のDBが開けること");
        let expenses = list_monthly_expenses(&reopened, 2026, 12, None)
            .await
            .expect("支出一覧");
        assert_eq!(expenses.items.len(), 1);
        assert_eq!(expenses.items[0].shop_name, "今のデータの店");
        assert_eq!(expenses.items[0].amount, 1_234);
        reopened.close().await;
    }

    #[tokio::test]
    async fn rename_failure_keeps_existing_db_path_and_moves_staging_to_failed() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let db_path = db_path_for(dir.path());
        let staged_path = restore_staging_path_for(dir.path());
        let failed_path = restore_failed_path_for(dir.path());

        // 有効な家計簿 DB を予約ファイルとして作る
        {
            let p = open_database(&staged_path).await.expect("有効なDB作成");
            p.close().await;
        }
        // kakeibo.db の位置にディレクトリを置いて rename(file -> dir) を失敗させる
        fs::create_dir_all(&db_path).expect("ディレクトリ作成");

        let outcome = apply_pending_restore(dir.path()).await;
        assert!(matches!(outcome, RestoreOutcome::Failed { .. }));
        // kakeibo.db を先に消していないため、既存のパスがそのまま残っていること
        assert!(db_path.is_dir());
        assert!(!staged_path.exists());
        assert!(failed_path.is_file());
    }

    #[tokio::test]
    async fn backup_settings_defaults_off_and_validates_extra_dir() {
        let dir = tempfile::tempdir().expect("一時フォルダ");
        let backups_dir = backups_dir_for(dir.path());
        fs::create_dir_all(&backups_dir).expect("backups");
        let extra_dir = dir.path().join("extra");
        fs::create_dir_all(&extra_dir).expect("extra");

        let pool = open_in_memory().await.expect("メモリDB");
        let initial = get_backup_settings(&pool).await.expect("初期設定");
        assert!(!initial.extra_enabled);
        assert_eq!(initial.extra_dir, None);

        // フォルダ未指定でオンは拒否
        assert!(save_backup_settings(&pool, &backups_dir, true, None)
            .await
            .is_err());
        // backups/ 自身は拒否
        assert!(save_backup_settings(
            &pool,
            &backups_dir,
            true,
            Some(backups_dir.to_string_lossy().to_string()),
        )
        .await
        .is_err());

        // 別フォルダなら保存できる
        let saved = save_backup_settings(
            &pool,
            &backups_dir,
            true,
            Some(extra_dir.to_string_lossy().to_string()),
        )
        .await
        .expect("保存成功");
        assert!(saved.extra_enabled);
        assert_eq!(saved.extra_dir.as_deref(), extra_dir.to_str());
    }
}
