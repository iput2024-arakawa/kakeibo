import { invoke } from "@tauri-apps/api/core";

/** ローン・分割払いの種別。 */
export type LoanKind = "LOAN" | "INSTALLMENT";

/** 登録済みローン・分割払い。 */
export interface Loan {
  id: number;
  name: string;
  cardId: number | null;
  cardName: string | null;
  kind: LoanKind;
  totalAmount: number;
  monthlyAmount: number;
  finalAmount: number;
  firstPaymentOn: string;
  paymentCount: number;
  paymentDay: number;
  countAsExpense: boolean;
  isActive: boolean;
  memo: string | null;
  createdAt: string;
  updatedAt: string;
}

/** ローン・分割払いと返済進捗。 */
export interface LoanWithProgress {
  loan: Loan;
  paidCount: number;
  remainingCount: number;
  paidAmount: number;
  remainingAmount: number;
  finalPaymentOn: string;
  nextScheduledPaymentOn: string | null;
  nextActualPaymentOn: string | null;
  nextPaymentIsShifted: boolean;
  nextPaymentAmount: number | null;
}

/** ローン・分割払いの追加用入力。 */
export interface CreateLoanInput {
  name: string;
  cardId: number | null;
  kind: LoanKind;
  totalAmount: number;
  monthlyAmount: number;
  firstPaymentOn: string;
  paymentCount: number;
  paymentDay: number;
  countAsExpense: boolean | null;
  memo: string | null;
}

/** ローン・分割払いの更新用入力。 */
export interface UpdateLoanInput extends CreateLoanInput {
  id: number;
}

/** ローン・分割払い一覧を返済進捗つきで取得する。 */
export async function listLoans(
  includeInactive = false,
  asOf?: string | null,
): Promise<LoanWithProgress[]> {
  return invoke<LoanWithProgress[]>("list_loans", {
    includeInactive,
    asOf: asOf ?? null,
  });
}

/** ローン・分割払いを登録する。 */
export async function createLoan(input: CreateLoanInput): Promise<Loan> {
  return invoke<Loan>("create_loan", { input });
}

/** ローン・分割払いを更新する。 */
export async function updateLoan(input: UpdateLoanInput): Promise<Loan> {
  return invoke<Loan>("update_loan", { input });
}

/** ローン・分割払いの有効/無効を切り替える。 */
export async function setLoanActive(
  id: number,
  isActive: boolean,
): Promise<Loan> {
  return invoke<Loan>("set_loan_active", { id, isActive });
}
