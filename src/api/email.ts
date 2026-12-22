import { invoke } from "@tauri-apps/api/core";
import type { CardIssuer } from "./cards";

/** Gmail 連携の接続状態。 */
export type GmailConnectionState =
  | "UNCONFIGURED"
  | "DISCONNECTED"
  | "CONNECTED";

/** Gmail 連携状態。 */
export interface GmailStatus {
  state: GmailConnectionState;
  clientId: string | null;
  hasClientSecret: boolean;
  isSyncing: boolean;
}

/** Gmail 同期状態・最後の取り込み結果。 */
export interface EmailSyncState {
  lastSyncedAt: string | null;
  syncStartOn: string;
  lastError: string | null;
  lastImportedCount: number;
  lastIgnoredCount: number;
  lastFailedCount: number;
  lastNoCardCount: number;
  lastTransactionCount: number;
}

/** 「今すぐ取り込む」の実行結果。 */
export interface EmailSyncRunResult {
  checkedCount: number;
  importedCount: number;
  ignoredCount: number;
  failedCount: number;
  noCardCount: number;
  transactionCount: number;
  syncState: EmailSyncState;
}

/** 解析できなかったメールの 1 件(本文は含めない)。 */
export interface FailedEmailMessage {
  id: number;
  gmailMessageId: string;
  issuer: CardIssuer | null;
  fromAddress: string;
  subject: string;
  receivedAt: string;
  failureReason: string | null;
  createdAt: string;
}

/** メール取り込み完了イベント(`email-synced`)のペイロード。 */
export interface EmailSyncedPayload {
  importedCount: number;
  ignoredCount: number;
  failedCount: number;
  noCardCount: number;
  transactionCount: number;
  lastSyncedAt: string | null;
}

/** Google OAuth クライアント ID とシークレットを保存する。 */
export async function saveGmailCredentials(
  clientId: string,
  clientSecret: string | null,
): Promise<GmailStatus> {
  return invoke<GmailStatus>("save_gmail_credentials", {
    clientId,
    clientSecret,
  });
}

/** ブラウザでの同意を通じて Google(Gmail 読み取り専用)に接続する。 */
export async function connectGmail(): Promise<GmailStatus> {
  return invoke<GmailStatus>("connect_gmail");
}

/** 現在の Gmail 接続状態を取得する。 */
export async function getGmailStatus(): Promise<GmailStatus> {
  return invoke<GmailStatus>("get_gmail_status");
}

/** 取り込み開始日を更新する(`YYYY-MM-DD`)。 */
export async function updateGmailSyncStartOn(
  syncStartOn: string,
): Promise<EmailSyncState> {
  return invoke<EmailSyncState>("update_gmail_sync_start_on", {
    syncStartOn,
  });
}

/** Gmail から利用通知メールを今すぐ取り込む。 */
export async function syncGmailNow(): Promise<EmailSyncRunResult> {
  return invoke<EmailSyncRunResult>("sync_gmail_now");
}

/** 最後の Gmail 取り込み結果と同期設定を取得する。 */
export async function getGmailSyncState(): Promise<EmailSyncState> {
  return invoke<EmailSyncState>("get_gmail_sync_state");
}

/** 解析できなかったメールの一覧を取得する。 */
export async function listFailedEmailMessages(): Promise<FailedEmailMessage[]> {
  return invoke<FailedEmailMessage[]>("list_failed_email_messages");
}

/** Gmail 連携を切断する(キーチェーンのトークン削除 + Google 失効依頼)。 */
export async function disconnectGmail(): Promise<GmailStatus> {
  return invoke<GmailStatus>("disconnect_gmail");
}
