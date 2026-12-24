//! フォルダ監視タスク(`notify` クレート使用)。
//!
//! 設定画面で監視をオンにしてフォルダを選んだときだけ起動し、オフにしたら即座に停止する。
//! ファイルの中身(金額・店名など)はログに出力しない。

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kakeibo_core::card::CardIssuer;
use kakeibo_core::watch::{
    is_watch_target_csv_file, process_watched_csv_bytes, WatchProcessOutcome, WatchSettings,
    MAX_WATCHED_CSV_BYTES,
};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use sqlx::SqlitePool;
use tauri::{AppHandle, Emitter};
use tokio::sync::{mpsc, oneshot, Mutex};

/// 新しい CSV を取り込み待ちに登録したときにフロントエンドへ送るイベント名。
pub const CSV_DETECTED_EVENT: &str = "csv-detected";

/// ファイルサイズが変わらなくなってから読み込むまでの待機時間(2秒)。
const STABLE_DURATION: Duration = Duration::from_secs(2);
/// 安定化チェックのポーリング間隔。
const CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// フロントエンドへ通知するイベントペイロード。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvDetectedPayload {
    /// `"CARD"` または `"BANK"`。
    pub kind: String,
    pub import_id: i64,
    pub file_name: String,
    pub issuer: Option<CardIssuer>,
}

struct PendingFileState {
    size: u64,
    stable_since: Instant,
}

struct RunningWatcher {
    stop_tx: oneshot::Sender<()>,
    handle: tauri::async_runtime::JoinHandle<()>,
}

/// フォルダ監視タスクのライフサイクルを管理する。
pub struct FolderWatcherManager {
    running: Mutex<Option<RunningWatcher>>,
}

impl FolderWatcherManager {
    pub fn new() -> Self {
        Self {
            running: Mutex::new(None),
        }
    }

    /// 現在監視タスクが稼働中かどうかを返す。
    pub async fn is_running(&self) -> bool {
        let guard = self.running.lock().await;
        guard.is_some()
    }

    /// 稼働中の監視タスクがあれば停止する(アプリ再起動前など)。
    pub async fn stop(&self) {
        let mut guard = self.running.lock().await;
        if let Some(prev) = guard.take() {
            let _ = prev.stop_tx.send(());
            let _ = prev.handle.await;
        }
    }

    /// 設定内容に合わせて監視タスクを起動・再起動・停止する。
    pub async fn apply_settings(
        &self,
        app: AppHandle,
        pool: SqlitePool,
        settings: &WatchSettings,
    ) -> Result<(), String> {
        let mut guard = self.running.lock().await;

        // 既存の監視タスクがあれば停止する
        if let Some(prev) = guard.take() {
            let _ = prev.stop_tx.send(());
            let _ = prev.handle.await;
        }

        if !settings.enabled {
            return Ok(());
        }

        let folder_str = settings
            .folder_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "監視するフォルダを選んでください。".to_string())?;
        let folder = PathBuf::from(folder_str);
        if !folder.is_dir() {
            return Err("選択されたフォルダが見つかりません。".to_string());
        }

        let (event_tx, event_rx) = mpsc::unbounded_channel::<Vec<PathBuf>>();
        let mut watcher: RecommendedWatcher =
            notify::recommended_watcher(move |res: notify::Result<Event>| {
                if let Ok(event) = res {
                    if !event.paths.is_empty() {
                        let _ = event_tx.send(event.paths);
                    }
                }
            })
            .map_err(|_| "フォルダ監視の初期化に失敗しました。".to_string())?;

        watcher
            .watch(&folder, RecursiveMode::NonRecursive)
            .map_err(|_| "選択されたフォルダの監視を開始できませんでした。".to_string())?;

        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let handle = tauri::async_runtime::spawn(run_watch_loop(
            app, pool, folder, watcher, event_rx, stop_rx,
        ));

        *guard = Some(RunningWatcher { stop_tx, handle });
        Ok(())
    }
}

/// 監視ループ本体(別タスクで実行し、`stop_rx` 受信またはチャネル終了で停止する)。
async fn run_watch_loop(
    app: AppHandle,
    pool: SqlitePool,
    folder: PathBuf,
    _watcher: RecommendedWatcher,
    mut event_rx: mpsc::UnboundedReceiver<Vec<PathBuf>>,
    mut stop_rx: oneshot::Receiver<()>,
) {
    let mut pending: HashMap<PathBuf, PendingFileState> = HashMap::new();

    // 監視開始時にフォルダを一度スキャンする(watched_files のハッシュで二重処理しない)
    scan_directory(&folder, &mut pending);

    let mut ticker = tokio::time::interval(CHECK_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = &mut stop_rx => {
                break;
            }
            maybe_paths = event_rx.recv() => {
                let Some(paths) = maybe_paths else {
                    break;
                };
                for path in paths {
                    register_candidate(&folder, path, &mut pending);
                }
            }
            _ = ticker.tick() => {
                process_ready_files(&app, &pool, &mut pending).await;
            }
        }
    }
}

/// 監視対象フォルダ直下の `.csv` ファイルを候補へ登録する。
fn scan_directory(folder: &Path, pending: &mut HashMap<PathBuf, PendingFileState>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        register_candidate(folder, entry.path(), pending);
    }
}

/// パスが監視フォルダ直下の対象 `.csv` ファイルなら候補マップへ追加する。
fn register_candidate(
    folder: &Path,
    path: PathBuf,
    pending: &mut HashMap<PathBuf, PendingFileState>,
) {
    if path.parent() != Some(folder) {
        return;
    }
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    if !is_watch_target_csv_file(file_name) {
        return;
    }
    let Ok(meta) = std::fs::metadata(&path) else {
        return;
    };
    if !meta.is_file() || meta.len() > MAX_WATCHED_CSV_BYTES as u64 {
        return;
    }

    let now = Instant::now();
    pending
        .entry(path)
        .and_modify(|state| {
            if state.size != meta.len() {
                state.size = meta.len();
                state.stable_since = now;
            }
        })
        .or_insert(PendingFileState {
            size: meta.len(),
            stable_since: now,
        });
}

/// 2 秒以上ファイルサイズが変化していないファイルを読み取り、取り込み待ちへ登録する。
async fn process_ready_files(
    app: &AppHandle,
    pool: &SqlitePool,
    pending: &mut HashMap<PathBuf, PendingFileState>,
) {
    let now = Instant::now();
    let mut ready_paths = Vec::new();
    let mut remove_paths = Vec::new();

    for (path, state) in pending.iter_mut() {
        let Ok(meta) = std::fs::metadata(path) else {
            remove_paths.push(path.clone());
            continue;
        };
        if !meta.is_file() || meta.len() > MAX_WATCHED_CSV_BYTES as u64 {
            remove_paths.push(path.clone());
            continue;
        }
        let current_size = meta.len();
        if current_size != state.size {
            state.size = current_size;
            state.stable_since = now;
        } else if current_size > 0 && now.duration_since(state.stable_since) >= STABLE_DURATION {
            ready_paths.push(path.clone());
        }
    }

    for path in remove_paths {
        pending.remove(&path);
    }

    for path in ready_paths {
        pending.remove(&path);
        let Some(file_name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
        else {
            continue;
        };

        let Some(bytes) = read_file_with_limit(&path, MAX_WATCHED_CSV_BYTES) else {
            continue;
        };

        match process_watched_csv_bytes(pool, &file_name, &bytes).await {
            Ok(WatchProcessOutcome::StagedCard {
                import_id,
                issuer,
                file_name,
            }) => {
                let _ = app.emit(
                    CSV_DETECTED_EVENT,
                    CsvDetectedPayload {
                        kind: "CARD".to_string(),
                        import_id,
                        file_name,
                        issuer: Some(issuer),
                    },
                );
            }
            Ok(WatchProcessOutcome::StagedBank {
                import_id,
                file_name,
            }) => {
                let _ = app.emit(
                    CSV_DETECTED_EVENT,
                    CsvDetectedPayload {
                        kind: "BANK".to_string(),
                        import_id,
                        file_name,
                        issuer: None,
                    },
                );
            }
            Ok(
                WatchProcessOutcome::Ignored
                | WatchProcessOutcome::AlreadyWatched
                | WatchProcessOutcome::Unsupported,
            ) => {}
            Err(_) => {
                // ファイルの中身や個人情報をログに出さないため静かにスキップする
            }
        }
    }
}

/// 上限サイズ付きでファイルを読み込む(上限超過や読込失敗時は `None`)。
fn read_file_with_limit(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > max_bytes as u64 {
        return None;
    }

    let mut buf = Vec::new();
    let limit = (max_bytes as u64) + 1;
    file.take(limit).read_to_end(&mut buf).ok()?;
    if buf.is_empty() || buf.len() > max_bytes {
        return None;
    }
    Some(buf)
}
