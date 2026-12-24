import { invoke } from "@tauri-apps/api/core";

/** アプリの基本情報(Tauri コマンド `app_info` の戻り値)。 */
export interface AppInfo {
  appVersion: string;
  schemaVersion: number;
}

/** アプリのバージョンとデータベースのスキーマバージョンを取得する。 */
export async function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}
