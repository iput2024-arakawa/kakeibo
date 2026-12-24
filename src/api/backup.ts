import { invoke } from "@tauri-apps/api/core";

/** バックアップ一覧の 1 件。 */
export interface BackupEntry {
  fileName: string;
  createdAt: string;
  sizeBytes: number;
}

/** バックアップの追加保存先設定。 */
export interface BackupSettings {
  extraEnabled: boolean;
  extraDir: string | null;
}

/** バックアップ画面向けの現在状態。 */
export interface BackupOverview {
  backups: BackupEntry[];
  settings: BackupSettings;
  backupsDir: string;
  hasPendingRestore: boolean;
}

/** 手動バックアップ作成結果。 */
export interface CreateBackupResult {
  entry: BackupEntry;
  prunedCount: number;
  copiedToExtra: boolean;
  extraCopyError: string | null;
}

/** 復元予約の結果。 */
export interface PrepareRestoreResult {
  safetyBackup: BackupEntry;
  sourceSchemaVersion: number;
  message: string;
}

/** 起動時復元の状態。 */
export type StartupRestoreStatus = "RESTORED" | "FAILED";

/** 起動時復元の結果(一度だけ取得)。 */
export interface StartupRestoreOutcome {
  status: StartupRestoreStatus;
  reason: string | null;
}

/** バックアップ一覧・追加保存先設定・復元予約状態を取得する。 */
export async function getBackupOverview(): Promise<BackupOverview> {
  return invoke<BackupOverview>("get_backup_overview");
}

/** 今すぐバックアップを作成する。 */
export async function createBackupNow(): Promise<CreateBackupResult> {
  return invoke<CreateBackupResult>("create_backup_now");
}

/** 追加の保存先設定を保存する。 */
export async function updateBackupSettings(
  extraEnabled: boolean,
  extraDir: string | null,
): Promise<BackupSettings> {
  return invoke<BackupSettings>("update_backup_settings", {
    extraEnabled,
    extraDir,
  });
}

/** バックアップ一覧から選んだファイルで復元を予約する。 */
export async function prepareRestoreFromBackup(
  fileName: string,
): Promise<PrepareRestoreResult> {
  return invoke<PrepareRestoreResult>("prepare_restore_from_backup", {
    fileName,
  });
}

/** ダイアログで選んだファイルから復元を予約する。 */
export async function prepareRestoreFromFile(
  path: string,
): Promise<PrepareRestoreResult> {
  return invoke<PrepareRestoreResult>("prepare_restore_from_file", { path });
}

/** 復元予約ファイルを適用するためアプリを再起動する(Rust 側から実行)。 */
export async function relaunchForRestore(): Promise<void> {
  return invoke<void>("relaunch_for_restore");
}

/** 起動時の復元処理の結果を一度だけ取得する。 */
export async function takeStartupRestoreOutcome(): Promise<StartupRestoreOutcome | null> {
  return invoke<StartupRestoreOutcome | null>("take_startup_restore_outcome");
}
