import { invoke } from "@tauri-apps/api/core";
import type { PaymentMethod } from "./expenses";

/** 定期的な支払いの種類。 */
export type RecurringKind = "SUBSCRIPTION" | "FIXED";

/** 固定費マークの状態。 */
export type RecurringMarkStatus = "KEEP" | "CANCEL_PLANNED" | "IGNORE";

/** 検出された定期的な支払い 1 件。 */
export interface RecurringPayment {
  shopKey: string;
  shopName: string;
  kind: RecurringKind;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  paymentMethod: PaymentMethod;
  cardId: number | null;
  cardName: string | null;
  monthlyAverage: number;
  annualEstimate: number;
  latestDate: string;
  nextExpectedOn: string;
  occurrenceMonths: number;
  isNew: boolean;
  isPossiblyStopped: boolean;
  markStatus: RecurringMarkStatus;
  memo: string | null;
}

/** 固定費・サブスクの検出結果と集計サマリー。 */
export interface RecurringSummary {
  asOf: string;
  monthlyTotal: number;
  annualTotal: number;
  cancelPlannedMonthlyTotal: number;
  cancelPlannedAnnualTotal: number;
  activeCount: number;
  cancelPlannedCount: number;
  items: RecurringPayment[];
  possiblyStoppedItems: RecurringPayment[];
}

/** DB に保存された固定費マーク。 */
export interface RecurringMark {
  id: number;
  shopKey: string;
  status: RecurringMarkStatus;
  memo: string | null;
  createdAt: string;
  updatedAt: string;
}

/** 固定費マーク保存の入力。 */
export interface UpsertRecurringMarkInput {
  shopKey: string;
  status: RecurringMarkStatus;
  memo: string | null;
}

/** 固定費・サブスクの検出結果と集計サマリーを取得する。 */
export async function getRecurringSummary(
  asOf?: string | null,
): Promise<RecurringSummary> {
  return invoke<RecurringSummary>("get_recurring_summary", {
    asOf: asOf ?? null,
  });
}

/** 固定費に対するマーク(必要 / 解約予定 / 固定費ではない)とメモを保存する。 */
export async function upsertRecurringMark(
  input: UpsertRecurringMarkInput,
): Promise<RecurringMark> {
  return invoke<RecurringMark>("upsert_recurring_mark", { input });
}
