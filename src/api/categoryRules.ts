import { invoke } from "@tauri-apps/api/core";
import type { Expense } from "./expenses";

/** ルールの一致方法。 */
export type RuleMatchType = "EXACT" | "CONTAINS";

/** ルールの作成元。 */
export type RuleSource = "PRESET" | "LEARNED" | "MANUAL";

/** 店名→カテゴリの自動分類ルール。 */
export interface ShopCategoryRule {
  id: number;
  patternNormalized: string;
  matchType: RuleMatchType;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  source: RuleSource;
  hitCount: number;
  createdAt: string;
  updatedAt: string;
}

/** ルール追加の入力。 */
export interface CreateCategoryRuleInput {
  pattern: string;
  matchType: RuleMatchType;
  categoryId: number;
}

/** ルール更新の入力。 */
export interface UpdateCategoryRuleInput {
  id: number;
  pattern: string;
  matchType: RuleMatchType;
  categoryId: number;
}

/** 明細のカテゴリ変更(学習・過去明細の一括変更つき)の入力。 */
export interface ChangeExpenseCategoryInput {
  id: number;
  categoryId: number;
  learnRule: boolean;
  applyToPastOther: boolean;
}

/** 明細のカテゴリ変更の結果。 */
export interface ChangeExpenseCategoryResult {
  expense: Expense;
  learnedRule: ShopCategoryRule | null;
  bulkUpdatedCount: number;
}

/** 店名→カテゴリのルール一覧を取得する。 */
export async function listCategoryRules(): Promise<ShopCategoryRule[]> {
  return invoke<ShopCategoryRule[]>("list_category_rules");
}

/** 店名→カテゴリのルールを追加する(手動)。 */
export async function createCategoryRule(
  input: CreateCategoryRuleInput,
): Promise<ShopCategoryRule> {
  return invoke<ShopCategoryRule>("create_category_rule", { input });
}

/** 店名→カテゴリのルールを更新する。 */
export async function updateCategoryRule(
  input: UpdateCategoryRuleInput,
): Promise<ShopCategoryRule> {
  return invoke<ShopCategoryRule>("update_category_rule", { input });
}

/** 店名→カテゴリのルールを削除する。 */
export async function deleteCategoryRule(id: number): Promise<void> {
  return invoke<void>("delete_category_rule", { id });
}

/** 手入力フォーム向けに、店名からカテゴリの候補を返す。 */
export async function suggestCategoryForShop(
  shopName: string,
): Promise<ShopCategoryRule | null> {
  return invoke<ShopCategoryRule | null>("suggest_category_for_shop", {
    shopName,
  });
}

/** 明細のカテゴリを変更し、必要に応じて学習・過去「その他」の一括変更を行う。 */
export async function changeExpenseCategory(
  input: ChangeExpenseCategoryInput,
): Promise<ChangeExpenseCategoryResult> {
  return invoke<ChangeExpenseCategoryResult>("change_expense_category", {
    input,
  });
}
