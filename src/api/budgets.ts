import { invoke } from "@tauri-apps/api/core";

/** 予算の達成状態。 */
export type BudgetUsageStatus = "NORMAL" | "WARNING" | "EXCEEDED";

/** 登録済みの予算設定。 */
export interface Budget {
  id: number;
  categoryId: number | null;
  categoryName: string;
  categoryColor: string | null;
  monthlyLimit: number;
  createdAt: string;
  updatedAt: string;
}

/** 予算追加の入力。 */
export interface CreateBudgetInput {
  categoryId: number | null;
  monthlyLimit: number;
}

/** 予算更新の入力。 */
export interface UpdateBudgetInput {
  id: number;
  monthlyLimit: number;
}

/** 指定月における 1 予算の進み具合。 */
export interface BudgetProgressItem {
  budgetId: number;
  categoryId: number | null;
  categoryName: string;
  categoryColor: string | null;
  monthlyLimit: number;
  spentAmount: number;
  remainingAmount: number;
  usageRate: number;
  status: BudgetUsageStatus;
}

/** 指定月の全予算の進み具合。 */
export interface MonthlyBudgetProgress {
  year: number;
  month: number;
  items: BudgetProgressItem[];
}

/** 登録済みの予算一覧を取得する。 */
export async function listBudgets(): Promise<Budget[]> {
  return invoke<Budget[]>("list_budgets");
}

/** 予算を追加する。 */
export async function createBudget(input: CreateBudgetInput): Promise<Budget> {
  return invoke<Budget>("create_budget", { input });
}

/** 予算の月間上限額を更新する。 */
export async function updateBudget(input: UpdateBudgetInput): Promise<Budget> {
  return invoke<Budget>("update_budget", { input });
}

/** 予算を削除する。 */
export async function deleteBudget(id: number): Promise<void> {
  return invoke<void>("delete_budget", { id });
}

/** 指定月の予算ごとの進み具合を取得する。 */
export async function getMonthlyBudgetProgress(
  year: number,
  month: number,
): Promise<MonthlyBudgetProgress> {
  return invoke<MonthlyBudgetProgress>("get_monthly_budget_progress", {
    year,
    month,
  });
}
