import { invoke } from "@tauri-apps/api/core";

/** 収入の状態。 */
export type IncomeStatus = "PLANNED" | "CONFIRMED" | "DISCARDED";

/** 収入の取り込み元。 */
export type IncomeSource = "MANUAL" | "RECURRING" | "BANK_CSV";

/** 銀行休業日のときの支払日調整ルール。 */
export type BusinessDayShiftRule = "BEFORE" | "AFTER";

/** 収入明細。 */
export interface Income {
  id: number;
  receivedOn: string;
  amount: number;
  sourceName: string;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  status: IncomeStatus;
  source: IncomeSource;
  recurringIncomeId: number | null;
  bankTransactionId: number | null;
  memo: string | null;
  createdAt: string;
  updatedAt: string;
  discardedAt: string | null;
}

/** 月次の収入一覧と集計。 */
export interface MonthlyIncomes {
  year: number;
  month: number;
  confirmedTotal: number;
  plannedTotal: number;
  items: Income[];
}

/** 月次の収入集計(ホーム画面用)。 */
export interface MonthlyIncomeSummary {
  year: number;
  month: number;
  confirmedTotal: number;
  plannedTotal: number;
}

/** 手入力収入の追加入力。 */
export interface CreateManualIncomeInput {
  receivedOn: string;
  amount: number;
  sourceName: string;
  categoryId: number;
  memo: string | null;
}

/** 収入の更新入力。 */
export interface UpdateIncomeInput {
  id: number;
  receivedOn: string;
  amount: number;
  sourceName: string;
  categoryId: number;
  memo: string | null;
}

/** 定期収入の設定。 */
export interface RecurringIncome {
  id: number;
  name: string;
  amount: number;
  dayOfMonth: number;
  categoryId: number;
  categoryName: string;
  categoryColor: string;
  matchKeyword: string | null;
  shiftRule: BusinessDayShiftRule;
  isActive: boolean;
  createdAt: string;
  updatedAt: string;
}

/** 定期収入の追加入力。 */
export interface CreateRecurringIncomeInput {
  name: string;
  amount: number;
  dayOfMonth: number;
  categoryId: number;
  matchKeyword: string | null;
  shiftRule: BusinessDayShiftRule;
}

/** 定期収入の更新入力。 */
export interface UpdateRecurringIncomeInput {
  id: number;
  name: string;
  amount: number;
  dayOfMonth: number;
  categoryId: number;
  matchKeyword: string | null;
  shiftRule: BusinessDayShiftRule;
}

/** 銀行口座情報。 */
export interface BankAccount {
  id: number;
  name: string;
  lastBalance: number | null;
  lastBalanceOn: string | null;
  createdAt: string;
  updatedAt: string;
}

/** 銀行 CSV の仮読み込み結果。 */
export interface BankCsvPreview {
  fileName: string;
  totalRowCount: number;
  newRowCount: number;
  duplicateRowCount: number;
  periodStart: string | null;
  periodEnd: string | null;
  depositCount: number;
  depositTotal: number;
  withdrawalCount: number;
  withdrawalTotal: number;
  hasBalanceColumn: boolean;
  latestBalance: number | null;
  latestBalanceOn: string | null;
}

/** 銀行 CSV の検出元。 */
export type BankCsvFoundBy = "MANUAL" | "WATCHER";

/** フォルダ監視などで検出した銀行 CSV の取り込み待ち。 */
export interface PendingBankCsvImport {
  id: number;
  bankAccountId: number;
  foundBy: BankCsvFoundBy;
  createdAt: string;
  preview: BankCsvPreview;
}

/** 銀行 CSV の本取り込み結果。 */
export interface BankImportResult {
  importId: number;
  insertedRowCount: number;
  skippedRowCount: number;
  matchedPlannedCount: number;
  ruleIncomeCount: number;
  ruleIgnoredCount: number;
  confirmedIncomeCount: number;
  pendingDepositCount: number;
  updatedBalance: number | null;
  updatedBalanceOn: string | null;
}

/** 未確認の入金明細。 */
export interface PendingDeposit {
  id: number;
  bankAccountId: number;
  bankAccountName: string;
  transactedOn: string;
  amount: number;
  description: string;
  descriptionNormalized: string;
  balance: number | null;
}

/** 未確認入金を「収入にする」入力。 */
export interface ResolveDepositAsIncomeInput {
  bankTransactionId: number;
  categoryId: number;
  sourceName: string | null;
  memo: string | null;
  saveRule: boolean;
}

/** 未確認入金を「収入ではない」にする入力。 */
export interface ResolveDepositAsIgnoredInput {
  bankTransactionId: number;
  saveRule: boolean;
}

/** 今月と来月の定期収入の予定を生成する。 */
export async function ensurePlannedIncomes(asOf?: string): Promise<number> {
  return invoke<number>("ensure_planned_incomes", {
    asOf: asOf ?? null,
  });
}

/** 指定した月の収入一覧と確定・予定合計を取得する。 */
export async function listMonthlyIncomes(
  year: number,
  month: number,
): Promise<MonthlyIncomes> {
  return invoke<MonthlyIncomes>("list_monthly_incomes", { year, month });
}

/** 指定した月の収入集計(確定・予定合計)を取得する。 */
export async function getMonthlyIncomeSummary(
  year: number,
  month: number,
): Promise<MonthlyIncomeSummary> {
  return invoke<MonthlyIncomeSummary>("monthly_income_summary", {
    year,
    month,
  });
}

/** 手入力の収入を追加する。 */
export async function createManualIncome(
  input: CreateManualIncomeInput,
): Promise<Income> {
  return invoke<Income>("create_manual_income", { input });
}

/** 収入明細を更新する。 */
export async function updateIncome(input: UpdateIncomeInput): Promise<Income> {
  return invoke<Income>("update_income", { input });
}

/** 収入明細を取り消す(論理削除)。 */
export async function discardIncome(id: number): Promise<void> {
  return invoke<void>("discard_income", { id });
}

/** 定期収入の一覧を取得する。 */
export async function listRecurringIncomes(
  includeInactive = false,
): Promise<RecurringIncome[]> {
  return invoke<RecurringIncome[]>("list_recurring_incomes", {
    includeInactive,
  });
}

/** 定期収入を追加する。 */
export async function createRecurringIncome(
  input: CreateRecurringIncomeInput,
): Promise<RecurringIncome> {
  return invoke<RecurringIncome>("create_recurring_income", { input });
}

/** 定期収入を更新する。 */
export async function updateRecurringIncome(
  input: UpdateRecurringIncomeInput,
): Promise<RecurringIncome> {
  return invoke<RecurringIncome>("update_recurring_income", { input });
}

/** 定期収入の有効/無効を切り替える。 */
export async function setRecurringIncomeActive(
  id: number,
  isActive: boolean,
): Promise<RecurringIncome> {
  return invoke<RecurringIncome>("set_recurring_income_active", {
    id,
    isActive,
  });
}

/** 既定の銀行口座(ゆうちょ銀行)を取得する。 */
export async function getDefaultBankAccount(): Promise<BankAccount> {
  return invoke<BankAccount>("get_default_bank_account");
}

/** 銀行 CSV を仮読み込み(プレビュー)する。 */
export async function previewBankCsv(
  filePath: string,
  bankAccountId?: number | null,
): Promise<BankCsvPreview> {
  return invoke<BankCsvPreview>("preview_bank_csv", {
    filePath,
    bankAccountId: bankAccountId ?? null,
  });
}

/** 銀行 CSV を取り込む。 */
export async function importBankCsv(
  filePath: string,
  bankAccountId?: number | null,
): Promise<BankImportResult> {
  return invoke<BankImportResult>("import_bank_csv", {
    filePath,
    bankAccountId: bankAccountId ?? null,
  });
}

/** 未確認の入金一覧を取得する。 */
export async function listPendingDeposits(
  bankAccountId?: number | null,
): Promise<PendingDeposit[]> {
  return invoke<PendingDeposit[]>("list_pending_deposits", {
    bankAccountId: bankAccountId ?? null,
  });
}

/** 未確認の入金件数を取得する。 */
export async function countPendingDeposits(): Promise<number> {
  return invoke<number>("count_pending_deposits");
}

/** 未確認の入金を「収入にする」。 */
export async function resolveDepositAsIncome(
  input: ResolveDepositAsIncomeInput,
): Promise<Income> {
  return invoke<Income>("resolve_deposit_as_income", { input });
}

/** 未確認の入金を「収入ではない」にする。 */
export async function resolveDepositAsIgnored(
  input: ResolveDepositAsIgnoredInput,
): Promise<void> {
  return invoke<void>("resolve_deposit_as_ignored", { input });
}

/** 取り込み待ちの銀行 CSV 一覧を取得する。 */
export async function listPendingBankCsvImports(): Promise<
  PendingBankCsvImport[]
> {
  return invoke<PendingBankCsvImport[]>("list_pending_bank_csv_imports");
}

/** 取り込み待ちの銀行 CSV を本取り込みする。 */
export async function commitPendingBankCsvImport(
  pendingImportId: number,
): Promise<BankImportResult> {
  return invoke<BankImportResult>("commit_pending_bank_csv_import", {
    pendingImportId,
  });
}

/** 取り込み待ちの銀行 CSV を取り消す。 */
export async function cancelPendingBankCsvImport(
  pendingImportId: number,
): Promise<void> {
  return invoke<void>("cancel_pending_bank_csv_import", { pendingImportId });
}
