import { invoke } from "@tauri-apps/api/core";

/** カテゴリの種類。 */
export type CategoryKind = "EXPENSE" | "INCOME";

/** カテゴリ情報。 */
export interface Category {
  id: number;
  name: string;
  kind: CategoryKind;
  color: string;
  sortOrder: number;
  isActive: boolean;
  createdAt: string;
  updatedAt: string;
}

/** カテゴリ追加の入力。 */
export interface CreateCategoryInput {
  name: string;
  kind: CategoryKind;
  color: string;
}

/** カテゴリ更新の入力。 */
export interface UpdateCategoryInput {
  id: number;
  name: string;
  color: string;
}

/** カテゴリ一覧を取得する。 */
export async function listCategories(options?: {
  kind?: CategoryKind;
  includeInactive?: boolean;
}): Promise<Category[]> {
  return invoke<Category[]>("list_categories", {
    kind: options?.kind ?? null,
    includeInactive: options?.includeInactive ?? false,
  });
}

/** カテゴリを追加する。 */
export async function createCategory(
  input: CreateCategoryInput,
): Promise<Category> {
  return invoke<Category>("create_category", { input });
}

/** カテゴリの名前と色を変更する。 */
export async function updateCategory(
  input: UpdateCategoryInput,
): Promise<Category> {
  return invoke<Category>("update_category", { input });
}

/** 指定種類のカテゴリの並び順を更新する。 */
export async function reorderCategories(
  kind: CategoryKind,
  orderedIds: number[],
): Promise<Category[]> {
  return invoke<Category[]>("reorder_categories", { kind, orderedIds });
}

/** カテゴリの有効/無効を切り替える。 */
export async function setCategoryActive(
  id: number,
  isActive: boolean,
): Promise<Category> {
  return invoke<Category>("set_category_active", { id, isActive });
}
