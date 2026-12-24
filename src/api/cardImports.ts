import { invoke } from "@tauri-apps/api/core";
import type { CardIssuer } from "./cards";

/** カード CSV の検出元。 */
export type CardCsvFoundBy = "MANUAL" | "WATCHER";

/** 取り込み待ちのカード明細 CSV とプレビュー情報。 */
export interface PendingCardCsvImport {
  id: number;
  cardId: number | null;
  cardName: string | null;
  issuer: CardIssuer;
  fileName: string;
  foundBy: CardCsvFoundBy;
  rowCount: number;
  totalAmount: number;
  skippedRowCount: number;
  nonPositiveRowCount: number;
  alreadyRecordedCount: number;
  periodStart: string | null;
  periodEnd: string | null;
  createdAt: string;
}

/** カード明細 CSV 本取り込み結果。 */
export interface CardCsvCommitResult {
  importId: number;
  cardId: number;
  confirmedCount: number;
  matchedManualCount: number;
  alreadyRecordedCount: number;
  createdConfirmedCount: number;
  createdNeedsReviewCsvOnlyCount: number;
  markedNeedsReviewEmailOnlyCount: number;
}

/** CSV フォルダ監視の設定と状態。 */
export interface WatchSettings {
  enabled: boolean;
  folderPath: string | null;
  defaultFolderCandidate: string | null;
  isRunning: boolean;
}

/** バックエンドのフォルダ監視から届く通知イベントペイロード。 */
export interface CsvDetectedPayload {
  kind: "CARD" | "BANK";
  importId: number;
  fileName: string;
  issuer: CardIssuer | null;
}

/** カード明細 CSV を取り込み待ちとして保存しプレビューを返す。 */
export async function stageCardCsv(
  filePath: string,
): Promise<PendingCardCsvImport> {
  return invoke<PendingCardCsvImport>("stage_card_csv", { filePath });
}

/** 取り込み待ちのカード明細 CSV 一覧を取得する。 */
export async function listPendingCardCsvImports(): Promise<
  PendingCardCsvImport[]
> {
  return invoke<PendingCardCsvImport[]>("list_pending_card_csv_imports");
}

/** 指定カードを選んだときの既取り込み推定件数を取得する。 */
export async function estimateCardCsvAlreadyRecorded(
  importId: number,
  cardId: number,
): Promise<number> {
  return invoke<number>("estimate_card_csv_already_recorded", {
    importId,
    cardId,
  });
}

/** 取り込み待ちのカード明細 CSV を本取り込みする。 */
export async function commitCardCsvImport(
  importId: number,
  cardId: number,
): Promise<CardCsvCommitResult> {
  return invoke<CardCsvCommitResult>("commit_card_csv_import", {
    importId,
    cardId,
  });
}

/** 取り込み待ちのカード明細 CSV を取り消す。 */
export async function cancelCardCsvImport(importId: number): Promise<void> {
  return invoke<void>("cancel_card_csv_import", { importId });
}

/** フォルダ監視設定を取得する。 */
export async function getWatchSettings(): Promise<WatchSettings> {
  return invoke<WatchSettings>("get_watch_settings");
}

/** フォルダ監視設定を更新する。 */
export async function updateWatchSettings(
  enabled: boolean,
  folderPath: string | null,
): Promise<WatchSettings> {
  return invoke<WatchSettings>("update_watch_settings", {
    enabled,
    folderPath,
  });
}
