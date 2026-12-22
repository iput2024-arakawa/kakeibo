import { invoke } from "@tauri-apps/api/core";

/** 支払方法。 */
export type PaymentMethod = "CASH" | "CARD";

/** 明細の取り込み元。 */
export type TransactionSource = "MANUAL" | "EMAIL" | "CSV";

/** 明細の状態。 */
export type TransactionStatus =
  | "PROVISIONAL"
  | "CONFIRMED"
  | "NEEDS_REVIEW"
  | "DISCARDED";

/** 明細が要確認になった理由。 */
export type ReviewReason = "CSV_ONLY" | "EMAIL_ONLY";

/** 支出明細。 */
export interface Expense {
  id: number;
  usedOn: string;
  amount: number;
  shopName: string;
  shopNameNormalized: string;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  paymentMethod: PaymentMethod;
  cardId: number | null;
  cardName: string | null;
  source: TransactionSource;
  status: TransactionStatus;
  reviewReason: ReviewReason | null;
  cardCsvImportId: number | null;
  emailMessageId: number | null;
  memo: string | null;
  createdAt: string;
  updatedAt: string;
  discardedAt: string | null;
}

/** 月次の支出一覧と合計。 */
export interface MonthlyExpenses {
  year: number;
  month: number;
  totalAmount: number;
  items: Expense[];
}

/** 手入力支出の追加入力。 */
export interface CreateManualExpenseInput {
  usedOn: string;
  amount: number;
  shopName: string;
  categoryId: number;
  paymentMethod: PaymentMethod;
  cardId: number | null;
  memo: string | null;
}

/** 手入力支出の更新入力。 */
export interface UpdateManualExpenseInput {
  id: number;
  usedOn: string;
  amount: number;
  shopName: string;
  categoryId: number;
  paymentMethod: PaymentMethod;
  cardId: number | null;
  memo: string | null;
}

/** 指定した月の支出一覧と合計を取得する。 */
export async function listMonthlyExpenses(
  year: number,
  month: number,
  categoryId?: number | null,
): Promise<MonthlyExpenses> {
  return invoke<MonthlyExpenses>("list_monthly_expenses", {
    year,
    month,
    categoryId: categoryId ?? null,
  });
}

/** 指定した月の支出合計を取得する。 */
export async function getMonthlyExpenseTotal(
  year: number,
  month: number,
): Promise<number> {
  return invoke<number>("monthly_expense_total", { year, month });
}

/** 手入力の支出を追加する。 */
export async function createManualExpense(
  input: CreateManualExpenseInput,
): Promise<Expense> {
  return invoke<Expense>("create_manual_expense", { input });
}

/** 手入力の支出を更新する。 */
export async function updateManualExpense(
  input: UpdateManualExpenseInput,
): Promise<Expense> {
  return invoke<Expense>("update_manual_expense", { input });
}

/** 支出明細を取り消す(論理削除)。 */
export async function discardExpense(id: number): Promise<void> {
  return invoke<void>("discard_expense", { id });
}

/** 要確認の支出明細一覧を取得する。 */
export async function listNeedsReviewExpenses(): Promise<Expense[]> {
  return invoke<Expense[]>("list_needs_review_expenses");
}

/** 要確認の支出明細件数を取得する。 */
export async function countNeedsReviewExpenses(): Promise<number> {
  return invoke<number>("count_needs_review_expenses");
}

/** 要確認の支出明細を確定にする。 */
export async function confirmReviewExpense(id: number): Promise<Expense> {
  return invoke<Expense>("confirm_review_expense", { id });
}
