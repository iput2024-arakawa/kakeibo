//! SQLite データベース接続、マイグレーション、設定読み書き。

use std::path::Path;
use std::str::FromStr;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::SqlitePool;

use crate::error::Result;

/// 現在のアプリが組み込んでいる最新のスキーマバージョン(マイグレーション番号)。
///
/// 新しいマイグレーションを追加したときはこの値も更新する(テストで一致を検証)。
pub const CURRENT_SCHEMA_VERSION: i64 = 8;

/// 指定されたファイルパスの SQLite データベースを開き、初期設定とマイグレーションを行う。
///
/// - 親ディレクトリが存在しない場合は作成する
/// - 外部キー制約を有効化する
/// - ジャーナルモードを WAL に設定する
/// - 組み込みマイグレーションを適用する
pub async fn open_database(path: &Path) -> Result<SqlitePool> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;

    run_migrations(&pool).await?;
    Ok(pool)
}

/// テスト用にインメモリ SQLite (`sqlite::memory:`) を開き、外部キー有効化とマイグレーションを行う。
///
/// インメモリ DB は接続ごとに独立するため、プール接続数は 1 に固定する。
pub async fn open_in_memory() -> Result<SqlitePool> {
    let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    run_migrations(&pool).await?;
    Ok(pool)
}

/// 組み込みマイグレーションを適用する。
async fn run_migrations(pool: &SqlitePool) -> Result<()> {
    sqlx::migrate!("./migrations").run(pool).await?;
    Ok(())
}

/// 適用済みの最新スキーマバージョン(マイグレーション番号)を返す。
pub async fn schema_version(pool: &SqlitePool) -> Result<i64> {
    let version: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations WHERE success = 1",
    )
    .fetch_one(pool)
    .await?;
    Ok(version)
}

/// `app_settings` テーブルから指定キーの値を取得する。
pub async fn get_setting(pool: &SqlitePool, key: &str) -> Result<Option<String>> {
    let value: Option<String> = sqlx::query_scalar("SELECT value FROM app_settings WHERE key = ?")
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(value)
}

/// `app_settings` テーブルにキーと値を保存(既存なら上書き)する。
pub async fn set_setting(pool: &SqlitePool, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO app_settings (key, value) VALUES (?, ?) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_migration_and_app_settings_roundtrip() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let version = schema_version(&pool)
            .await
            .expect("スキーマバージョンを取得できること");
        assert_eq!(version, CURRENT_SCHEMA_VERSION);

        let missing = get_setting(&pool, "theme")
            .await
            .expect("未登録キーの取得に成功すること");
        assert_eq!(missing, None);

        set_setting(&pool, "theme", "light")
            .await
            .expect("設定を保存できること");
        let saved = get_setting(&pool, "theme")
            .await
            .expect("保存した設定を取得できること");
        assert_eq!(saved.as_deref(), Some("light"));

        set_setting(&pool, "theme", "dark")
            .await
            .expect("既存キーを上書きできること");
        let updated = get_setting(&pool, "theme")
            .await
            .expect("更新後の設定を取得できること");
        assert_eq!(updated.as_deref(), Some("dark"));
    }

    #[tokio::test]
    async fn in_memory_enables_foreign_keys() {
        let pool = open_in_memory().await.expect("メモリDBを開けること");

        let fk_enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .expect("PRAGMA foreign_keys を読めること");
        assert_eq!(fk_enabled, 1);
    }

    #[tokio::test]
    async fn file_database_enables_wal_and_foreign_keys() {
        let dir = tempfile::tempdir().expect("一時ディレクトリを作成できること");
        let db_path = dir.path().join("nested").join("kakeibo.db");

        let pool = open_database(&db_path)
            .await
            .expect("ファイルDBを開けること");

        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .expect("PRAGMA journal_mode を読めること");
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        let fk_enabled: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .expect("PRAGMA foreign_keys を読めること");
        assert_eq!(fk_enabled, 1);

        let version = schema_version(&pool)
            .await
            .expect("スキーマバージョンを取得できること");
        assert_eq!(version, CURRENT_SCHEMA_VERSION);
    }
}
