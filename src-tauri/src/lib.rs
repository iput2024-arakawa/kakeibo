//! Tauri バックエンドのエントリポイントとコマンド定義。
//!
//! コマンドは薄く保ち、業務ロジックと DB 操作は `kakeibo-core` に委譲する。

use serde::Serialize;
use sqlx::SqlitePool;
use tauri::Manager;

/// アプリ全体で共有する状態。
struct AppState {
    pool: SqlitePool,
}

/// 画面に返すアプリの基本情報。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    app_version: String,
    schema_version: i64,
}

/// アプリのバージョンとデータベースのスキーマバージョンを返す。
#[tauri::command]
async fn app_info(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<AppInfo, String> {
    let schema_version = kakeibo_core::db::schema_version(&state.pool)
        .await
        .map_err(|err| err.user_message())?;

    Ok(AppInfo {
        app_version: app.package_info().version.to_string(),
        schema_version,
    })
}

/// Tauri アプリケーションを初期化して起動する。
pub fn run() -> Result<(), tauri::Error> {
    tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let db_path = data_dir.join("kakeibo.db");
            let pool = tauri::async_runtime::block_on(kakeibo_core::db::open_database(&db_path))
                .map_err(|err| -> Box<dyn std::error::Error> { Box::new(err) })?;
            app.manage(AppState { pool });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![app_info])
        .run(tauri::generate_context!())
}
