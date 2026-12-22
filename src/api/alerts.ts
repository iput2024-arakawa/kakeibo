import { invoke } from "@tauri-apps/api/core";
import type { UpcomingPaymentKind } from "./cards";

/** 口座残高の鮮度(見通しの信頼度)。 */
export type BalanceReliability = "FRESH" | "STALE" | "MISSING";

/** 残高見通しイベントの種別。 */
export type ForecastEventKind =
  | "PLANNED_INCOME"
  | "CARD_BILLING"
  | "LOAN"
  | "INSTALLMENT";

/** 残高見通しの 1 イベント。 */
export interface ForecastEvent {
  date: string;
  scheduledDate: string | null;
  isShifted: boolean;
  kind: ForecastEventKind;
  sourceId: number;
  name: string;
  cardId: number | null;
  cardName: string | null;
  delta: number;
  projectedBalance: number | null;
  isShortage: boolean;
  installmentNumber: number | null;
  paymentCount: number | null;
}

/** 残高不足となる最初の支払い。 */
export interface BalanceShortage {
  date: string;
  paymentKind: UpcomingPaymentKind;
  sourceId: number;
  paymentName: string;
  cardId: number | null;
  paymentAmount: number;
  balanceAfter: number;
  shortageAmount: number;
}

/** 引き落とし前の残高の見通し(既定60日)。 */
export interface BalanceForecast {
  asOf: string;
  horizonDays: number;
  endDate: string;
  bankAccountId: number;
  bankAccountName: string;
  currentBalance: number | null;
  balanceOn: string | null;
  balanceAgeDays: number | null;
  reliability: BalanceReliability;
  events: ForecastEvent[];
  firstShortage: BalanceShortage | null;
  lowestBalance: number | null;
  endingBalance: number | null;
}

/** 引き落とし確認の結果。 */
export type WithdrawalCheckStatus = "MATCHED" | "AMOUNT_MISMATCH" | "MISSING";

/** 引き落とし確認の 1 項目。 */
export interface WithdrawalCheckItem {
  cardId: number;
  cardName: string;
  keyword: string;
  scheduledPaymentOn: string;
  actualPaymentOn: string;
  expectedAmount: number;
  needsReviewAmount: number;
  status: WithdrawalCheckStatus;
  actualAmount: number | null;
  actualTransactedOn: string | null;
  bankTransactionId: number | null;
  bankDescription: string | null;
}

/** 通知の種別。 */
export type AlertKind =
  | "CSV_ONLY"
  | "EMAIL_ONLY"
  | "BUDGET_80"
  | "BUDGET_100"
  | "BALANCE_SHORTAGE"
  | "BALANCE_STALE"
  | "PAYMENT_UPCOMING"
  | "WITHDRAWAL_MISMATCH"
  | "WITHDRAWAL_MISSING"
  | "PAYMENTS_FINISHED"
  | "LOAN_COMPLETED"
  | "RECURRING_NEW";

/** 通知の重要度。 */
export type AlertSeverity = "INFO" | "WARNING" | "CRITICAL";

/** 通知一覧の絞り込み条件。 */
export type AlertFilter = "ALL" | "UNREAD" | "READ" | "RESOLVED";

/** 通知 1 件。 */
export interface Alert {
  id: number;
  kind: AlertKind;
  severity: AlertSeverity;
  title: string;
  message: string;
  dedupeKey: string;
  relatedTransactionId: number | null;
  relatedCardId: number | null;
  relatedLoanId: number | null;
  createdAt: string;
  readAt: string | null;
  resolvedAt: string | null;
  notifiedAt: string | null;
}

/** 通知評価実行の結果。 */
export interface EvaluateAlertsResult {
  createdCount: number;
  resolvedCount: number;
  unreadCount: number;
}

/** 通知設定。 */
export interface NotificationSettings {
  osNotificationsEnabled: boolean;
  includeDetails: boolean;
}

/** バックエンドから届く `alerts-updated` イベントのペイロード。 */
export interface AlertsUpdatedPayload {
  unreadCount: number;
  createdCount: number;
  resolvedCount: number;
}

/** 残高の見通し(既定60日)を取得する。 */
export async function getBalanceForecast(
  days?: number | null,
  asOf?: string | null,
): Promise<BalanceForecast> {
  return invoke<BalanceForecast>("get_balance_forecast", {
    days: days ?? null,
    asOf: asOf ?? null,
  });
}

/** 引き落とし確認結果の一覧を取得する。 */
export async function listWithdrawalChecks(
  asOf?: string | null,
): Promise<WithdrawalCheckItem[]> {
  return invoke<WithdrawalCheckItem[]>("list_withdrawal_checks", {
    asOf: asOf ?? null,
  });
}

/** カードごとの直近の引き落とし確認結果を取得する。 */
export async function listLatestCardWithdrawalChecks(
  asOf?: string | null,
): Promise<WithdrawalCheckItem[]> {
  return invoke<WithdrawalCheckItem[]>("list_latest_card_withdrawal_checks", {
    asOf: asOf ?? null,
  });
}

/** 絞り込み条件に従って通知一覧を取得する。 */
export async function listAlerts(filter: AlertFilter = "ALL"): Promise<Alert[]> {
  return invoke<Alert[]>("list_alerts", { filter });
}

/** 未読・未解決の通知件数を取得する。 */
export async function countUnreadAlerts(): Promise<number> {
  return invoke<number>("count_unread_alerts");
}

/** 通知を既読にする。 */
export async function markAlertRead(id: number): Promise<Alert> {
  return invoke<Alert>("mark_alert_read", { id });
}

/** 未読・未解決の通知をすべて既読にする。 */
export async function markAllAlertsRead(): Promise<number> {
  return invoke<number>("mark_all_alerts_read");
}

/** 通知を解決済みにする。 */
export async function resolveAlert(id: number): Promise<Alert> {
  return invoke<Alert>("resolve_alert", { id });
}

/** 通知条件を今すぐ評価する。 */
export async function evaluateAlertsNow(): Promise<EvaluateAlertsResult> {
  return invoke<EvaluateAlertsResult>("evaluate_alerts_now");
}

/** 通知設定を取得する。 */
export async function getNotificationSettings(): Promise<NotificationSettings> {
  return invoke<NotificationSettings>("get_notification_settings");
}

/** 通知設定を保存する。 */
export async function updateNotificationSettings(
  osNotificationsEnabled: boolean,
  includeDetails: boolean,
): Promise<NotificationSettings> {
  return invoke<NotificationSettings>("update_notification_settings", {
    osNotificationsEnabled,
    includeDetails,
  });
}
