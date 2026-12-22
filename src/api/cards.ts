import { invoke } from "@tauri-apps/api/core";

/** カード会社・サービスの発行元。 */
export type CardIssuer =
  | "RAKUTEN"
  | "AMAZON_MASTERCARD"
  | "JCB"
  | "PAIDY"
  | "ORICO"
  | "OTHER";

/** カードの種類。 */
export type CardKind = "CREDIT" | "BNPL" | "LOAN";

/** カード会社ごとの初期値プリセット。 */
export interface CardPreset {
  issuer: CardIssuer;
  defaultName: string;
  kind: CardKind;
  closingDay: number;
  paymentDay: number;
  paymentMonthOffset: number;
  defaultBankWithdrawalKeyword: string | null;
}

/** 登録済みカード。 */
export interface Card {
  id: number;
  name: string;
  issuer: CardIssuer;
  kind: CardKind;
  closingDay: number;
  paymentDay: number;
  paymentMonthOffset: number;
  last4: string | null;
  emailTrackingSince: string | null;
  bankWithdrawalKeyword: string | null;
  isActive: boolean;
  plannedCancel: boolean;
  memo: string | null;
  createdAt: string;
  updatedAt: string;
}

/** カード追加の入力。 */
export interface CreateCardInput {
  name: string;
  issuer: CardIssuer;
  kind: CardKind;
  closingDay: number;
  paymentDay: number;
  paymentMonthOffset: number;
  last4: string | null;
  emailTrackingSince: string | null;
  bankWithdrawalKeyword: string | null;
  plannedCancel: boolean;
  memo: string | null;
}

/** カード更新の入力。 */
export interface UpdateCardInput extends CreateCardInput {
  id: number;
}

/** 請求期間と支払日。 */
export interface BillingCycle {
  closingYear: number;
  closingMonth: number;
  paymentYear: number;
  paymentMonth: number;
  periodStart: string;
  periodEnd: string;
  scheduledPaymentOn: string;
  actualPaymentOn: string;
  isShifted: boolean;
}

/** カードごと・支払月ごとの請求集計。 */
export interface CardMonthlyBilling {
  cardId: number;
  cardName: string;
  cycle: BillingCycle;
  billedAmount: number;
  needsReviewAmount: number;
  itemCount: number;
  needsReviewCount: number;
}

/** カードごとの残りの支払い集計。 */
export interface CardRemainingPayment {
  cardId: number;
  remainingBilledAmount: number;
  remainingNeedsReviewAmount: number;
  remainingLoanAmount: number;
  totalRemainingAmount: number;
  lastPaymentOn: string | null;
}

/** カード一覧向けのサマリー。 */
export interface CardSummary {
  card: Card;
  nextBilling: CardMonthlyBilling;
  remaining: CardRemainingPayment;
}

/** 今後の支払い予定の種別。 */
export type UpcomingPaymentKind = "CARD_BILLING" | "LOAN" | "INSTALLMENT";

/** 今後の支払い予定 1 件。 */
export interface UpcomingPayment {
  kind: UpcomingPaymentKind;
  sourceId: number;
  name: string;
  cardId: number | null;
  cardName: string | null;
  scheduledPaymentOn: string;
  actualPaymentOn: string;
  isShifted: boolean;
  amount: number;
  needsReviewAmount: number;
  installmentNumber: number | null;
  paymentCount: number | null;
}

/** カード会社ごとの初期値プリセット一覧を取得する。 */
export async function listCardPresets(): Promise<CardPreset[]> {
  return invoke<CardPreset[]>("list_card_presets");
}

/** カード一覧を取得する。 */
export async function listCards(includeInactive = false): Promise<Card[]> {
  return invoke<Card[]>("list_cards", { includeInactive });
}

/** カード一覧を次回請求・残りの支払い情報つきで取得する。 */
export async function listCardSummaries(
  includeInactive = false,
  asOf?: string | null,
): Promise<CardSummary[]> {
  return invoke<CardSummary[]>("list_card_summaries", {
    includeInactive,
    asOf: asOf ?? null,
  });
}

/** 新しいカードを登録する。 */
export async function createCard(input: CreateCardInput): Promise<Card> {
  return invoke<Card>("create_card", { input });
}

/** カード設定を更新する。 */
export async function updateCard(input: UpdateCardInput): Promise<Card> {
  return invoke<Card>("update_card", { input });
}

/** カードの有効/無効を切り替える。 */
export async function setCardActive(
  id: number,
  isActive: boolean,
): Promise<Card> {
  return invoke<Card>("set_card_active", { id, isActive });
}

/** 指定カード・指定支払月の請求額を取得する。 */
export async function getCardMonthlyBilling(
  cardId: number,
  year: number,
  month: number,
): Promise<CardMonthlyBilling> {
  return invoke<CardMonthlyBilling>("get_card_monthly_billing", {
    cardId,
    year,
    month,
  });
}

/** 指定カードの残りの支払いと最後の支払日を取得する。 */
export async function getCardRemainingPayment(
  cardId: number,
  asOf?: string | null,
): Promise<CardRemainingPayment> {
  return invoke<CardRemainingPayment>("get_card_remaining_payment", {
    cardId,
    asOf: asOf ?? null,
  });
}

/** 基準日から指定日数以内(既定90日)の支払い予定を日付順で取得する。 */
export async function listUpcomingPayments(
  days?: number | null,
  asOf?: string | null,
): Promise<UpcomingPayment[]> {
  return invoke<UpcomingPayment[]>("list_upcoming_payments", {
    days: days ?? null,
    asOf: asOf ?? null,
  });
}
