import { invoke } from "@tauri-apps/api/core";
import type { PaymentMethod } from "./expenses";

/** 1か月分の収支内訳。 */
export interface MonthlyBalancePeriod {
  year: number;
  month: number;
  confirmedIncome: number;
  plannedIncome: number;
  totalIncome: number;
  confirmedExpense: number;
  provisionalExpense: number;
  loanRepayment: number;
  totalExpense: number;
  needsReviewExpense: number;
  needsReviewCount: number;
  balance: number;
}

/** 指定月と前月の収支サマリー。 */
export interface MonthlyBalanceSummary {
  current: MonthlyBalancePeriod;
  previous: MonthlyBalancePeriod;
  incomeDiff: number;
  incomeChangeRate: number | null;
  expenseDiff: number;
  expenseChangeRate: number | null;
  balanceDiff: number;
  balanceChangeRate: number | null;
}

/** 月ごとの推移の1か月分。 */
export interface MonthlyTrendPoint {
  year: number;
  month: number;
  yearMonth: string;
  confirmedIncome: number;
  plannedIncome: number;
  totalIncome: number;
  confirmedExpense: number;
  provisionalExpense: number;
  loanRepayment: number;
  totalExpense: number;
  needsReviewExpense: number;
  balance: number;
}

/** カテゴリ別支出項目(前月比つき)。 */
export interface CategoryBreakdownItem {
  categoryId: number | null;
  categoryName: string;
  categoryColor: string;
  amount: number;
  confirmedAmount: number;
  provisionalAmount: number;
  loanAmount: number;
  share: number;
  previousAmount: number;
  diff: number;
  changeRate: number | null;
}

/** 指定月のカテゴリ別支出集計。 */
export interface CategoryBreakdown {
  year: number;
  month: number;
  totalAmount: number;
  previousTotalAmount: number;
  items: CategoryBreakdownItem[];
}

/** 支払方法別支出項目。 */
export interface PaymentMethodBreakdownItem {
  key: string;
  label: string;
  paymentMethod: PaymentMethod | null;
  cardId: number | null;
  amount: number;
  confirmedAmount: number;
  provisionalAmount: number;
  loanAmount: number;
  count: number;
  share: number;
}

/** 指定月の支払方法別支出集計。 */
export interface PaymentMethodBreakdown {
  year: number;
  month: number;
  totalAmount: number;
  items: PaymentMethodBreakdownItem[];
}

/** 少額の支払いの設定。 */
export interface SmallExpenseSettings {
  threshold: number;
  categoryIds: number[];
}

/** 少額の支払いの対象カテゴリ情報。 */
export interface SmallExpenseTargetCategory {
  id: number;
  name: string;
  color: string;
}

/** 少額の支払いのカテゴリ別内訳。 */
export interface SmallExpenseCategoryItem {
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  count: number;
  totalAmount: number;
}

/** 指定月の少額の支払い集計。 */
export interface SmallExpenseSummary {
  year: number;
  month: number;
  threshold: number;
  targetCategories: SmallExpenseTargetCategory[];
  totalCount: number;
  totalAmount: number;
  byCategory: SmallExpenseCategoryItem[];
}

/** 指定月と前月の収支サマリーを取得する。 */
export async function getMonthlyBalanceSummary(
  year: number,
  month: number,
): Promise<MonthlyBalanceSummary> {
  return invoke<MonthlyBalanceSummary>("get_monthly_balance_summary", {
    year,
    month,
  });
}

/** 指定月までの 6 か月または 12 か月の月次推移を取得する。 */
export async function getMonthlyTrend(
  year: number,
  month: number,
  months: 6 | 12,
): Promise<MonthlyTrendPoint[]> {
  return invoke<MonthlyTrendPoint[]>("get_monthly_trend", {
    year,
    month,
    months,
  });
}

/** 指定月のカテゴリ別支出(前月比つき)を取得する。 */
export async function getCategoryBreakdown(
  year: number,
  month: number,
): Promise<CategoryBreakdown> {
  return invoke<CategoryBreakdown>("get_category_breakdown", { year, month });
}

/** 指定月の支払方法別支出を取得する。 */
export async function getPaymentMethodBreakdown(
  year: number,
  month: number,
): Promise<PaymentMethodBreakdown> {
  return invoke<PaymentMethodBreakdown>("get_payment_method_breakdown", {
    year,
    month,
  });
}

/** 指定月の少額の支払いを取得する。 */
export async function getSmallExpenseSummary(
  year: number,
  month: number,
): Promise<SmallExpenseSummary> {
  return invoke<SmallExpenseSummary>("get_small_expense_summary", {
    year,
    month,
  });
}

/** 少額の支払いの設定を取得する。 */
export async function getSmallExpenseSettings(): Promise<SmallExpenseSettings> {
  return invoke<SmallExpenseSettings>("get_small_expense_settings");
}

/** 少額の支払いの設定を保存する。 */
export async function updateSmallExpenseSettings(
  threshold: number,
  categoryIds: number[],
): Promise<SmallExpenseSettings> {
  return invoke<SmallExpenseSettings>("update_small_expense_settings", {
    threshold,
    categoryIds,
  });
}

/** 年間のカテゴリ別支出項目。 */
export interface AnnualCategoryItem {
  categoryId: number | null;
  categoryName: string;
  categoryColor: string;
  amount: number;
  confirmedAmount: number;
  provisionalAmount: number;
  loanAmount: number;
  share: number;
}

/** 年間の医療費集計。 */
export interface AnnualMedicalSummary {
  categoryId: number | null;
  totalAmount: number;
  confirmedAmount: number;
  provisionalAmount: number;
  itemCount: number;
  needsReviewAmount: number;
  needsReviewCount: number;
}

/** 固定費の年間見込み。 */
export interface AnnualRecurringEstimate {
  asOf: string;
  monthlyTotal: number;
  annualTotal: number;
  cancelPlannedAnnualTotal: number;
  activeCount: number;
  cancelPlannedCount: number;
}

/** 年間まとめ全体。 */
export interface AnnualSummary {
  year: number;
  months: MonthlyTrendPoint[];
  totalConfirmedIncome: number;
  totalPlannedIncome: number;
  totalIncome: number;
  totalConfirmedExpense: number;
  totalProvisionalExpense: number;
  totalLoanRepayment: number;
  totalExpense: number;
  totalNeedsReviewExpense: number;
  totalNeedsReviewCount: number;
  totalBalance: number;
  categories: AnnualCategoryItem[];
  medical: AnnualMedicalSummary;
  recurringEstimate: AnnualRecurringEstimate;
}

/** 指定した年の年間まとめを取得する。 */
export async function getAnnualSummary(
  year: number,
  asOf?: string,
): Promise<AnnualSummary> {
  return invoke<AnnualSummary>("get_annual_summary", {
    year,
    asOf: asOf ?? null,
  });
}
