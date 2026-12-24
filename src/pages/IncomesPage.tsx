import { open } from "@tauri-apps/plugin-dialog";
import { Fragment, useCallback, useEffect, useState, type FormEvent } from "react";
import {
  cancelPendingBankCsvImport,
  commitPendingBankCsvImport,
  createManualIncome,
  createRecurringIncome,
  discardIncome,
  ensurePlannedIncomes,
  importBankCsv,
  listCategories,
  listMonthlyIncomes,
  listPendingBankCsvImports,
  listPendingDeposits,
  listRecurringIncomes,
  previewBankCsv,
  resolveDepositAsIgnored,
  resolveDepositAsIncome,
  setRecurringIncomeActive,
  updateIncome,
  updateRecurringIncome,
  type BankCsvPreview,
  type BankImportResult,
  type BusinessDayShiftRule,
  type Category,
  type Income,
  type MonthlyIncomes,
  type PendingBankCsvImport,
  type PendingDeposit,
  type RecurringIncome,
} from "../api";
import { ColorDot } from "../components/ColorDot";
import {
  currentYearMonth,
  formatCsvFoundBy,
  formatDayOfMonth,
  formatErrorMessage,
  formatIncomeStatus,
  formatShiftRule,
  formatYearMonth,
  formatYen,
  shiftYearMonth,
  todayDateString,
  type YearMonth,
} from "../utils/format";

interface IncomesPageProps {
  csvDetectedSeq: number;
  onPendingCountChange: (count: number) => void;
}

type IncomeFormMode =
  | { kind: "closed" }
  | { kind: "create" }
  | { kind: "edit"; income: Income };

interface IncomeFormValues {
  receivedOn: string;
  amount: string;
  sourceName: string;
  categoryId: string;
  memo: string;
}

type RecurringFormMode =
  | { kind: "closed" }
  | { kind: "create" }
  | { kind: "edit"; recurring: RecurringIncome };

interface RecurringFormValues {
  name: string;
  amount: string;
  dayOfMonth: string;
  categoryId: string;
  matchKeyword: string;
  shiftRule: BusinessDayShiftRule;
}

interface PendingDraft {
  categoryId: string;
  saveRule: boolean;
}

type CsvFlowState =
  | { stage: "idle" }
  | { stage: "previewing" }
  | { stage: "preview"; filePath: string; preview: BankCsvPreview }
  | { stage: "importing"; filePath: string; preview: BankCsvPreview }
  | { stage: "done"; fileName: string; result: BankImportResult };

const MIN_AMOUNT = 1;
const MAX_AMOUNT = 100_000_000;

function parseAmountInput(raw: string): number | null {
  const cleaned = raw.trim().replaceAll(",", "");
  if (!/^\d+$/.test(cleaned)) {
    return null;
  }
  const parsed = Number(cleaned);
  if (!Number.isSafeInteger(parsed)) {
    return null;
  }
  return parsed;
}

function parseYearMonthFromDate(dateStr: string): YearMonth | null {
  const match = /^(\d{4})-(\d{2})-\d{2}$/.exec(dateStr);
  if (!match) {
    return null;
  }
  return {
    year: Number(match[1]),
    month: Number(match[2]),
  };
}

export function IncomesPage({
  csvDetectedSeq,
  onPendingCountChange,
}: IncomesPageProps) {
  const [yearMonth, setYearMonth] = useState<YearMonth>(currentYearMonth);
  const [categories, setCategories] = useState<Category[]>([]);
  const [monthlyData, setMonthlyData] = useState<MonthlyIncomes | null>(null);
  const [pendingDeposits, setPendingDeposits] = useState<PendingDeposit[]>([]);
  const [pendingBankCsvs, setPendingBankCsvs] = useState<
    PendingBankCsvImport[]
  >([]);
  const [busyPendingCsvId, setBusyPendingCsvId] = useState<number | null>(null);
  const [recurringIncomes, setRecurringIncomes] = useState<RecurringIncome[]>(
    [],
  );
  const [showInactiveRecurring, setShowInactiveRecurring] =
    useState<boolean>(false);

  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  // 手入力・編集フォーム
  const [incomeFormMode, setIncomeFormMode] = useState<IncomeFormMode>({
    kind: "closed",
  });
  const [incomeFormValues, setIncomeFormValues] = useState<IncomeFormValues>({
    receivedOn: todayDateString(),
    amount: "",
    sourceName: "",
    categoryId: "",
    memo: "",
  });
  const [incomeFormError, setIncomeFormError] = useState<string | null>(null);
  const [isSubmittingIncome, setIsSubmittingIncome] = useState<boolean>(false);

  // 取り消し確認
  const [confirmDiscardId, setConfirmDiscardId] = useState<number | null>(null);
  const [discardError, setDiscardError] = useState<string | null>(null);
  const [isDiscarding, setIsDiscarding] = useState<boolean>(false);

  // CSV 取り込みフロー
  const [csvFlow, setCsvFlow] = useState<CsvFlowState>({ stage: "idle" });
  const [csvError, setCsvError] = useState<string | null>(null);

  // 未確認入金の処理
  const [pendingDrafts, setPendingDrafts] = useState<
    Record<number, PendingDraft>
  >({});
  const [resolvingDepositId, setResolvingDepositId] = useState<number | null>(
    null,
  );
  const [pendingError, setPendingError] = useState<string | null>(null);

  // 定期収入フォーム
  const [recurringFormMode, setRecurringFormMode] =
    useState<RecurringFormMode>({ kind: "closed" });
  const [recurringFormValues, setRecurringFormValues] =
    useState<RecurringFormValues>({
      name: "",
      amount: "",
      dayOfMonth: "25",
      categoryId: "",
      matchKeyword: "",
      shiftRule: "BEFORE",
    });
  const [recurringFormError, setRecurringFormError] = useState<string | null>(
    null,
  );
  const [isSubmittingRecurring, setIsSubmittingRecurring] =
    useState<boolean>(false);
  const [togglingRecurringId, setTogglingRecurringId] = useState<number | null>(
    null,
  );
  const [recurringActionError, setRecurringActionError] = useState<
    string | null
  >(null);

  const activeIncomeCategories = categories.filter((c) => c.isActive);
  const defaultCategoryId = activeIncomeCategories[0]
    ? String(activeIncomeCategories[0].id)
    : "";

  const loadData = useCallback(
    async (ensurePlanned = false) => {
      setIsLoading(true);
      setLoadError(null);
      try {
        if (ensurePlanned) {
          await ensurePlannedIncomes();
        }
        const [
          allIncomeCategories,
          monthly,
          pending,
          recurring,
          stagedBankCsvs,
        ] = await Promise.all([
          listCategories({ kind: "INCOME", includeInactive: true }),
          listMonthlyIncomes(yearMonth.year, yearMonth.month),
          listPendingDeposits(),
          listRecurringIncomes(showInactiveRecurring),
          listPendingBankCsvImports(),
        ]);

        setCategories(allIncomeCategories);
        setMonthlyData(monthly);
        setPendingDeposits(pending);
        setRecurringIncomes(recurring);
        setPendingBankCsvs(stagedBankCsvs);
        onPendingCountChange(pending.length);
      } catch (error: unknown) {
        setLoadError(
          formatErrorMessage(error, "収入データの読み込みに失敗しました。"),
        );
      } finally {
        setIsLoading(false);
      }
    },
    [yearMonth.year, yearMonth.month, showInactiveRecurring, onPendingCountChange],
  );

  // 画面を開いたときに今月・来月の予定を自動生成し、データを読み込む
  useEffect(() => {
    void loadData(true);
  }, [loadData, csvDetectedSeq]);

  // 未確認入金の各行ドラフト初期化
  useEffect(() => {
    if (pendingDeposits.length === 0) {
      return;
    }
    setPendingDrafts((prev) => {
      const next: Record<number, PendingDraft> = {};
      for (const dep of pendingDeposits) {
        next[dep.id] = prev[dep.id] ?? {
          categoryId: defaultCategoryId,
          saveRule: false,
        };
      }
      return next;
    });
  }, [pendingDeposits, defaultCategoryId]);

  const updatePendingDraft = (
    depositId: number,
    patch: Partial<PendingDraft>,
  ) => {
    setPendingDrafts((prev) => ({
      ...prev,
      [depositId]: {
        categoryId: prev[depositId]?.categoryId ?? defaultCategoryId,
        saveRule: prev[depositId]?.saveRule ?? false,
        ...patch,
      },
    }));
  };

  // 手入力フォーム操作
  const openCreateIncomeForm = () => {
    setConfirmDiscardId(null);
    setDiscardError(null);
    setIncomeFormError(null);
    setIncomeFormValues({
      receivedOn: todayDateString(),
      amount: "",
      sourceName: "",
      categoryId: defaultCategoryId,
      memo: "",
    });
    setIncomeFormMode({ kind: "create" });
  };

  const openEditIncomeForm = (income: Income) => {
    setConfirmDiscardId(null);
    setDiscardError(null);
    setIncomeFormError(null);
    setIncomeFormValues({
      receivedOn: income.receivedOn,
      amount: String(income.amount),
      sourceName: income.sourceName,
      categoryId: String(income.categoryId),
      memo: income.memo ?? "",
    });
    setIncomeFormMode({ kind: "edit", income });
  };

  const closeIncomeForm = () => {
    setIncomeFormMode({ kind: "closed" });
    setIncomeFormError(null);
  };

  const handleSubmitIncomeForm = async (event: FormEvent) => {
    event.preventDefault();
    setIncomeFormError(null);

    if (!incomeFormValues.receivedOn.trim()) {
      setIncomeFormError("日付を入力してください。");
      return;
    }
    const parsedAmount = parseAmountInput(incomeFormValues.amount);
    if (
      parsedAmount === null ||
      parsedAmount < MIN_AMOUNT ||
      parsedAmount > MAX_AMOUNT
    ) {
      setIncomeFormError(
        "金額は 1 円〜100,000,000 円の整数で入力してください。",
      );
      return;
    }
    const trimmedName = incomeFormValues.sourceName.trim();
    if (trimmedName.length === 0) {
      setIncomeFormError("入金元を入力してください。");
      return;
    }
    const parsedCategoryId = Number(incomeFormValues.categoryId);
    if (!Number.isSafeInteger(parsedCategoryId) || parsedCategoryId <= 0) {
      setIncomeFormError("収入カテゴリを選択してください。");
      return;
    }
    const memoValue =
      incomeFormValues.memo.trim().length > 0
        ? incomeFormValues.memo.trim()
        : null;

    setIsSubmittingIncome(true);
    try {
      if (incomeFormMode.kind === "create") {
        await createManualIncome({
          receivedOn: incomeFormValues.receivedOn,
          amount: parsedAmount,
          sourceName: trimmedName,
          categoryId: parsedCategoryId,
          memo: memoValue,
        });
      } else if (incomeFormMode.kind === "edit") {
        await updateIncome({
          id: incomeFormMode.income.id,
          receivedOn: incomeFormValues.receivedOn,
          amount: parsedAmount,
          sourceName: trimmedName,
          categoryId: parsedCategoryId,
          memo: memoValue,
        });
      }

      const targetYm = parseYearMonthFromDate(incomeFormValues.receivedOn);
      closeIncomeForm();
      if (
        targetYm &&
        (targetYm.year !== yearMonth.year || targetYm.month !== yearMonth.month)
      ) {
        setYearMonth(targetYm);
      } else {
        await loadData(false);
      }
    } catch (error: unknown) {
      setIncomeFormError(
        formatErrorMessage(error, "収入の保存に失敗しました。"),
      );
    } finally {
      setIsSubmittingIncome(false);
    }
  };

  const handleConfirmDiscardIncome = async (id: number) => {
    setDiscardError(null);
    setIsDiscarding(true);
    try {
      await discardIncome(id);
      setConfirmDiscardId(null);
      await loadData(false);
    } catch (error: unknown) {
      setDiscardError(
        formatErrorMessage(error, "収入の取り消しに失敗しました。"),
      );
    } finally {
      setIsDiscarding(false);
    }
  };

  // ゆうちょ CSV 取り込み操作
  const handleSelectCsvFile = async () => {
    setCsvError(null);
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        title: "ゆうちょ銀行の入出金明細CSVを選択",
        filters: [{ name: "CSVファイル", extensions: ["csv", "CSV"] }],
      });
      if (!selected || typeof selected !== "string") {
        return;
      }

      setCsvFlow({ stage: "previewing" });
      const preview = await previewBankCsv(selected);
      setCsvFlow({ stage: "preview", filePath: selected, preview });
    } catch (error: unknown) {
      setCsvFlow({ stage: "idle" });
      setCsvError(
        formatErrorMessage(error, "CSV ファイルの読み込みに失敗しました。"),
      );
    }
  };

  const handleConfirmImportCsv = async () => {
    if (csvFlow.stage !== "preview") {
      return;
    }
    setCsvError(null);
    const { filePath, preview } = csvFlow;
    setCsvFlow({ stage: "importing", filePath, preview });
    try {
      const result = await importBankCsv(filePath);
      setCsvFlow({ stage: "done", fileName: preview.fileName, result });
      await loadData(false);
    } catch (error: unknown) {
      setCsvFlow({ stage: "preview", filePath, preview });
      setCsvError(formatErrorMessage(error, "CSV の取り込みに失敗しました。"));
    }
  };

  // フォルダ監視などで取り込み待ちになっている銀行 CSV の本取り込み・取り消し
  const handleCommitPendingBankCsv = async (item: PendingBankCsvImport) => {
    setCsvError(null);
    setBusyPendingCsvId(item.id);
    try {
      const result = await commitPendingBankCsvImport(item.id);
      setCsvFlow({ stage: "done", fileName: item.preview.fileName, result });
      await loadData(false);
    } catch (error: unknown) {
      setCsvError(
        formatErrorMessage(error, "取り込み待ちの銀行CSVの取り込みに失敗しました。"),
      );
    } finally {
      setBusyPendingCsvId(null);
    }
  };

  const handleCancelPendingBankCsv = async (pendingId: number) => {
    setCsvError(null);
    setBusyPendingCsvId(pendingId);
    try {
      await cancelPendingBankCsvImport(pendingId);
      await loadData(false);
    } catch (error: unknown) {
      setCsvError(
        formatErrorMessage(error, "取り込み待ちの銀行CSVの取り消しに失敗しました。"),
      );
    } finally {
      setBusyPendingCsvId(null);
    }
  };

  // 未確認入金の処理
  const handleResolveAsIncome = async (deposit: PendingDeposit) => {
    const draft = pendingDrafts[deposit.id] ?? {
      categoryId: defaultCategoryId,
      saveRule: false,
    };
    const parsedCategoryId = Number(draft.categoryId);
    if (!Number.isSafeInteger(parsedCategoryId) || parsedCategoryId <= 0) {
      setPendingError("収入にするカテゴリを選択してください。");
      return;
    }
    setPendingError(null);
    setResolvingDepositId(deposit.id);
    try {
      await resolveDepositAsIncome({
        bankTransactionId: deposit.id,
        categoryId: parsedCategoryId,
        sourceName: null,
        memo: null,
        saveRule: draft.saveRule,
      });
      await loadData(false);
    } catch (error: unknown) {
      setPendingError(
        formatErrorMessage(error, "入金の確定処理に失敗しました。"),
      );
    } finally {
      setResolvingDepositId(null);
    }
  };

  const handleResolveAsIgnored = async (deposit: PendingDeposit) => {
    const draft = pendingDrafts[deposit.id] ?? {
      categoryId: defaultCategoryId,
      saveRule: false,
    };
    setPendingError(null);
    setResolvingDepositId(deposit.id);
    try {
      await resolveDepositAsIgnored({
        bankTransactionId: deposit.id,
        saveRule: draft.saveRule,
      });
      await loadData(false);
    } catch (error: unknown) {
      setPendingError(
        formatErrorMessage(error, "入金の除外処理に失敗しました。"),
      );
    } finally {
      setResolvingDepositId(null);
    }
  };

  // 定期収入フォーム操作
  const openCreateRecurringForm = () => {
    setRecurringFormError(null);
    setRecurringActionError(null);
    setRecurringFormValues({
      name: "",
      amount: "",
      dayOfMonth: "25",
      categoryId: defaultCategoryId,
      matchKeyword: "",
      shiftRule: "BEFORE",
    });
    setRecurringFormMode({ kind: "create" });
  };

  const openEditRecurringForm = (recurring: RecurringIncome) => {
    setRecurringFormError(null);
    setRecurringActionError(null);
    setRecurringFormValues({
      name: recurring.name,
      amount: String(recurring.amount),
      dayOfMonth: String(recurring.dayOfMonth),
      categoryId: String(recurring.categoryId),
      matchKeyword: recurring.matchKeyword ?? "",
      shiftRule: recurring.shiftRule,
    });
    setRecurringFormMode({ kind: "edit", recurring });
  };

  const closeRecurringForm = () => {
    setRecurringFormMode({ kind: "closed" });
    setRecurringFormError(null);
  };

  const handleSubmitRecurringForm = async (event: FormEvent) => {
    event.preventDefault();
    setRecurringFormError(null);

    const trimmedName = recurringFormValues.name.trim();
    if (trimmedName.length === 0) {
      setRecurringFormError("名前を入力してください。");
      return;
    }
    const parsedAmount = parseAmountInput(recurringFormValues.amount);
    if (
      parsedAmount === null ||
      parsedAmount < MIN_AMOUNT ||
      parsedAmount > MAX_AMOUNT
    ) {
      setRecurringFormError(
        "予定額は 1 円〜100,000,000 円の整数で入力してください。",
      );
      return;
    }
    const parsedDay = Number(recurringFormValues.dayOfMonth);
    if (!Number.isSafeInteger(parsedDay) || parsedDay < 1 || parsedDay > 31) {
      setRecurringFormError(
        "毎月の日は 1〜31(31 は月末)の整数で入力してください。",
      );
      return;
    }
    const parsedCategoryId = Number(recurringFormValues.categoryId);
    if (!Number.isSafeInteger(parsedCategoryId) || parsedCategoryId <= 0) {
      setRecurringFormError("収入カテゴリを選択してください。");
      return;
    }
    const keywordValue =
      recurringFormValues.matchKeyword.trim().length > 0
        ? recurringFormValues.matchKeyword.trim()
        : null;

    setIsSubmittingRecurring(true);
    try {
      if (recurringFormMode.kind === "create") {
        await createRecurringIncome({
          name: trimmedName,
          amount: parsedAmount,
          dayOfMonth: parsedDay,
          categoryId: parsedCategoryId,
          matchKeyword: keywordValue,
          shiftRule: recurringFormValues.shiftRule,
        });
      } else if (recurringFormMode.kind === "edit") {
        await updateRecurringIncome({
          id: recurringFormMode.recurring.id,
          name: trimmedName,
          amount: parsedAmount,
          dayOfMonth: parsedDay,
          categoryId: parsedCategoryId,
          matchKeyword: keywordValue,
          shiftRule: recurringFormValues.shiftRule,
        });
      }
      closeRecurringForm();
      await loadData(true);
    } catch (error: unknown) {
      setRecurringFormError(
        formatErrorMessage(error, "定期収入の保存に失敗しました。"),
      );
    } finally {
      setIsSubmittingRecurring(false);
    }
  };

  const handleToggleRecurringActive = async (recurring: RecurringIncome) => {
    setRecurringActionError(null);
    setTogglingRecurringId(recurring.id);
    try {
      await setRecurringIncomeActive(recurring.id, !recurring.isActive);
      await loadData(true);
    } catch (error: unknown) {
      setRecurringActionError(
        formatErrorMessage(error, "定期収入の有効/無効の切り替えに失敗しました。"),
      );
    } finally {
      setTogglingRecurringId(null);
    }
  };

  const items = monthlyData?.items ?? [];
  const confirmedTotal = monthlyData?.confirmedTotal ?? 0;
  const plannedTotal = monthlyData?.plannedTotal ?? 0;
  const combinedTotal = confirmedTotal + plannedTotal;

  const isCurrentMonth = (() => {
    const now = currentYearMonth();
    return yearMonth.year === now.year && yearMonth.month === now.month;
  })();

  const dayOptions = Array.from({ length: 31 }, (_, i) => i + 1);

  return (
    <div className="page-stack">
      <p className="info-banner">
        ゆうちょダイレクトの『入出金明細照会』→『データダウンロード(CSV形式)』で保存したファイルを選んでください
      </p>

      {/* 月次ツールバー・合計・操作ボタン */}
      <section className="panel toolbar-panel" aria-label="収入の操作と合計">
        <div className="toolbar-row">
          <div className="month-switcher">
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={() => setYearMonth((ym) => shiftYearMonth(ym, -1))}
            >
              ← 前月
            </button>
            <span className="month-label">{formatYearMonth(yearMonth)}</span>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={() => setYearMonth((ym) => shiftYearMonth(ym, 1))}
            >
              翌月 →
            </button>
            {!isCurrentMonth && (
              <button
                type="button"
                className="button button-ghost button-small"
                onClick={() => setYearMonth(currentYearMonth())}
              >
                今月
              </button>
            )}
          </div>

          <div className="toolbar-actions">
            <button
              type="button"
              className="button button-secondary"
              disabled={csvFlow.stage === "previewing" || csvFlow.stage === "importing"}
              onClick={() => void handleSelectCsvFile()}
            >
              {csvFlow.stage === "previewing"
                ? "読み込み中..."
                : "ゆうちょのCSVを取り込む"}
            </button>
            <button
              type="button"
              className="button button-primary"
              onClick={openCreateIncomeForm}
            >
              ＋ 収入を追加
            </button>
          </div>
        </div>

        <div className="monthly-summary-strip">
          <div className="summary-metric">
            <span className="summary-metric-label">確定の合計</span>
            <span className="summary-metric-value">
              {formatYen(confirmedTotal)}
            </span>
          </div>
          <div className="summary-metric">
            <span className="summary-metric-label">予定の合計</span>
            <span className="summary-metric-subvalue">
              {formatYen(plannedTotal)}
            </span>
          </div>
          <div className="summary-metric">
            <span className="summary-metric-label">合計見込み(確定＋予定)</span>
            <span className="summary-metric-subvalue">
              {formatYen(combinedTotal)}
            </span>
          </div>
        </div>

        {csvError && (
          <p className="error-text form-error" role="alert">
            {csvError}
          </p>
        )}

        {/* CSV プレビュー確認 */}
        {(csvFlow.stage === "preview" || csvFlow.stage === "importing") && (
          <div className="csv-result-box" aria-label="CSV取り込みプレビュー">
            <div className="panel-header-row">
              <h2 className="sub-title">
                取り込み内容の確認: {csvFlow.preview.fileName}
              </h2>
              <button
                type="button"
                className="button button-ghost button-small"
                disabled={csvFlow.stage === "importing"}
                onClick={() => setCsvFlow({ stage: "idle" })}
              >
                キャンセル
              </button>
            </div>

            <div className="card-metrics-grid">
              <div className="card-metric">
                <span className="card-metric-label">期間</span>
                <span className="card-metric-sub">
                  {csvFlow.preview.periodStart && csvFlow.preview.periodEnd
                    ? `${csvFlow.preview.periodStart} 〜 ${csvFlow.preview.periodEnd}`
                    : "明細行なし"}
                </span>
              </div>
              <div className="card-metric">
                <span className="card-metric-label">入金</span>
                <span className="card-metric-value">
                  {formatYen(csvFlow.preview.depositTotal)}
                </span>
                <span className="card-metric-sub">
                  {csvFlow.preview.depositCount} 件
                </span>
              </div>
              <div className="card-metric">
                <span className="card-metric-label">出金</span>
                <span className="card-metric-value">
                  {formatYen(csvFlow.preview.withdrawalTotal)}
                </span>
                <span className="card-metric-sub">
                  {csvFlow.preview.withdrawalCount} 件
                </span>
              </div>
              <div className="card-metric">
                <span className="card-metric-label">行数(新規 / 取り込み済み)</span>
                <span className="card-metric-value">
                  新規 {csvFlow.preview.newRowCount} 件
                </span>
                <span className="card-metric-sub">
                  全 {csvFlow.preview.totalRowCount} 行中 取り込み済み{" "}
                  {csvFlow.preview.duplicateRowCount} 行
                </span>
              </div>
              {csvFlow.preview.hasBalanceColumn &&
                csvFlow.preview.latestBalance !== null && (
                  <div className="card-metric">
                    <span className="card-metric-label">最新の残高</span>
                    <span className="card-metric-value">
                      {formatYen(csvFlow.preview.latestBalance)}
                    </span>
                    {csvFlow.preview.latestBalanceOn && (
                      <span className="card-metric-sub">
                        {csvFlow.preview.latestBalanceOn} 時点
                      </span>
                    )}
                  </div>
                )}
            </div>

            <div className="form-actions">
              <button
                type="button"
                className="button button-primary"
                disabled={csvFlow.stage === "importing"}
                onClick={() => void handleConfirmImportCsv()}
              >
                {csvFlow.stage === "importing" ? "取り込み中..." : "取り込む"}
              </button>
              <button
                type="button"
                className="button button-secondary"
                disabled={csvFlow.stage === "importing"}
                onClick={() => setCsvFlow({ stage: "idle" })}
              >
                やめる
              </button>
            </div>
          </div>
        )}

        {/* CSV 取り込み結果 */}
        {csvFlow.stage === "done" && (
          <div
            className="csv-result-box csv-result-done"
            aria-label="CSV取り込み結果"
          >
            <div className="panel-header-row">
              <h2 className="sub-title">
                取り込みが完了しました: {csvFlow.fileName}
              </h2>
              <button
                type="button"
                className="button button-ghost button-small"
                onClick={() => setCsvFlow({ stage: "idle" })}
              >
                閉じる
              </button>
            </div>
            <p className="muted-text">
              確定にした収入: <strong>{csvFlow.result.confirmedIncomeCount} 件</strong>
              (予定と一致 {csvFlow.result.matchedPlannedCount} 件・ルール適用{" "}
              {csvFlow.result.ruleIncomeCount} 件) ／ 未確認の入金:{" "}
              <strong>{csvFlow.result.pendingDepositCount} 件</strong>
              {csvFlow.result.ruleIgnoredCount > 0
                ? ` ／ ルール除外 ${csvFlow.result.ruleIgnoredCount} 件`
                : ""}
              {csvFlow.result.skippedRowCount > 0
                ? ` ／ 取り込み済みスキップ ${csvFlow.result.skippedRowCount} 行`
                : ""}
            </p>
          </div>
        )}
      </section>

      {/* フォルダ監視などで検出したゆうちょ CSV の取り込み待ち */}
      {pendingBankCsvs.length > 0 && (
        <section
          className="panel pending-panel"
          aria-label="取り込み待ちのゆうちょ銀行CSV"
        >
          <div className="panel-header-row">
            <div>
              <h2 className="panel-title">
                取り込み待ちの銀行CSV ({pendingBankCsvs.length}件)
              </h2>
              <p className="muted-text section-subnote">
                フォルダ監視で見つかったゆうちょ銀行の入出金明細CSVです。内容を確認してから取り込んでください。
              </p>
            </div>
          </div>

          <ul className="pending-deposit-list">
            {pendingBankCsvs.map((item) => {
              const isBusy = busyPendingCsvId === item.id;
              return (
                <li key={item.id} className="csv-result-box">
                  <div className="panel-header-row">
                    <div className="card-summary-title-group">
                      <strong className="card-summary-name">
                        {item.preview.fileName}
                      </strong>
                      <span className="badge badge-neutral">
                        {formatCsvFoundBy(item.foundBy)}
                      </span>
                    </div>
                  </div>

                  <div className="card-metrics-grid">
                    <div className="card-metric">
                      <span className="card-metric-label">期間</span>
                      <span className="card-metric-sub">
                        {item.preview.periodStart && item.preview.periodEnd
                          ? `${item.preview.periodStart} 〜 ${item.preview.periodEnd}`
                          : "明細行なし"}
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">入金</span>
                      <span className="card-metric-value">
                        {formatYen(item.preview.depositTotal)}
                      </span>
                      <span className="card-metric-sub">
                        {item.preview.depositCount} 件
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">出金</span>
                      <span className="card-metric-value">
                        {formatYen(item.preview.withdrawalTotal)}
                      </span>
                      <span className="card-metric-sub">
                        {item.preview.withdrawalCount} 件
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">
                        行数(新規 / 取り込み済み)
                      </span>
                      <span className="card-metric-value">
                        新規 {item.preview.newRowCount} 件
                      </span>
                      <span className="card-metric-sub">
                        全 {item.preview.totalRowCount} 行中 取り込み済み{" "}
                        {item.preview.duplicateRowCount} 行
                      </span>
                    </div>
                    {item.preview.hasBalanceColumn &&
                      item.preview.latestBalance !== null && (
                        <div className="card-metric">
                          <span className="card-metric-label">最新の残高</span>
                          <span className="card-metric-value">
                            {formatYen(item.preview.latestBalance)}
                          </span>
                          {item.preview.latestBalanceOn && (
                            <span className="card-metric-sub">
                              {item.preview.latestBalanceOn} 時点
                            </span>
                          )}
                        </div>
                      )}
                  </div>

                  <div className="form-actions">
                    <button
                      type="button"
                      className="button button-primary"
                      disabled={isBusy}
                      onClick={() => void handleCommitPendingBankCsv(item)}
                    >
                      {isBusy ? "取り込み中..." : "取り込む"}
                    </button>
                    <button
                      type="button"
                      className="button button-secondary"
                      disabled={isBusy}
                      onClick={() => void handleCancelPendingBankCsv(item.id)}
                    >
                      取り消す
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {/* 未確認の入金 */}
      {pendingDeposits.length > 0 && (
        <section className="panel pending-panel" aria-label="未確認の入金">
          <div className="panel-header-row">
            <div>
              <h2 className="panel-title">
                未確認の入金 ({pendingDeposits.length}件)
              </h2>
              <p className="muted-text section-subnote">
                収入として記録するか、口座移動など収入以外の入金として除外するか選んでください。
              </p>
            </div>
          </div>

          {pendingError && (
            <p className="error-text form-error" role="alert">
              {pendingError}
            </p>
          )}

          <ul className="pending-deposit-list">
            {pendingDeposits.map((deposit) => {
              const draft = pendingDrafts[deposit.id] ?? {
                categoryId: defaultCategoryId,
                saveRule: false,
              };
              const isBusy = resolvingDepositId === deposit.id;
              return (
                <li key={deposit.id} className="pending-deposit-item">
                  <div className="pending-deposit-summary">
                    <div className="pending-deposit-main">
                      <span className="col-date">{deposit.transactedOn}</span>
                      <span className="pending-deposit-desc">
                        {deposit.description || "(内容なし)"}
                      </span>
                    </div>
                    <span className="pending-deposit-amount">
                      {formatYen(deposit.amount)}
                    </span>
                  </div>

                  <div className="pending-deposit-controls">
                    <div className="pending-deposit-action-row">
                      <label className="sr-only" htmlFor={`pending-cat-${deposit.id}`}>
                        収入カテゴリ
                      </label>
                      <select
                        id={`pending-cat-${deposit.id}`}
                        className="select-input pending-category-select"
                        value={draft.categoryId}
                        disabled={isBusy}
                        onChange={(e) =>
                          updatePendingDraft(deposit.id, {
                            categoryId: e.target.value,
                          })
                        }
                      >
                        {activeIncomeCategories.map((cat) => (
                          <option key={cat.id} value={String(cat.id)}>
                            {cat.name}
                          </option>
                        ))}
                      </select>

                      <button
                        type="button"
                        className="button button-primary button-small"
                        disabled={isBusy || activeIncomeCategories.length === 0}
                        onClick={() => void handleResolveAsIncome(deposit)}
                      >
                        収入にする
                      </button>

                      <button
                        type="button"
                        className="button button-secondary button-small"
                        disabled={isBusy}
                        onClick={() => void handleResolveAsIgnored(deposit)}
                      >
                        収入ではない
                      </button>
                    </div>

                    <label className="checkbox-inline">
                      <input
                        type="checkbox"
                        checked={draft.saveRule}
                        disabled={isBusy}
                        onChange={(e) =>
                          updatePendingDraft(deposit.id, {
                            saveRule: e.target.checked,
                          })
                        }
                      />
                      <span>次から同じ内容の入金に自動で当てはめる</span>
                    </label>
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {/* 収入の手入力・編集フォーム */}
      {incomeFormMode.kind !== "closed" && (
        <section
          className="panel"
          aria-label={
            incomeFormMode.kind === "create" ? "収入を追加" : "収入を編集"
          }
        >
          <h2 className="panel-title">
            {incomeFormMode.kind === "create"
              ? "収入を追加(手入力)"
              : "収入を編集"}
          </h2>

          <form onSubmit={(e) => void handleSubmitIncomeForm(e)}>
            <div className="form-grid">
              <div className="form-field">
                <label className="field-label" htmlFor="income-date">
                  日付 <span className="required-mark">*</span>
                </label>
                <input
                  id="income-date"
                  type="date"
                  className="text-input"
                  value={incomeFormValues.receivedOn}
                  onChange={(e) =>
                    setIncomeFormValues((v) => ({
                      ...v,
                      receivedOn: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="income-amount">
                  金額(円) <span className="required-mark">*</span>
                </label>
                <input
                  id="income-amount"
                  type="text"
                  inputMode="numeric"
                  className="text-input numeric-input"
                  placeholder="例: 250000"
                  value={incomeFormValues.amount}
                  onChange={(e) =>
                    setIncomeFormValues((v) => ({
                      ...v,
                      amount: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="income-source-name">
                  入金元 <span className="required-mark">*</span>
                </label>
                <input
                  id="income-source-name"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: 株式会社サンプル"
                  value={incomeFormValues.sourceName}
                  onChange={(e) =>
                    setIncomeFormValues((v) => ({
                      ...v,
                      sourceName: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="income-category">
                  カテゴリ <span className="required-mark">*</span>
                </label>
                <select
                  id="income-category"
                  className="select-input"
                  value={incomeFormValues.categoryId}
                  onChange={(e) =>
                    setIncomeFormValues((v) => ({
                      ...v,
                      categoryId: e.target.value,
                    }))
                  }
                  required
                >
                  <option value="">選択してください</option>
                  {activeIncomeCategories.map((cat) => (
                    <option key={cat.id} value={String(cat.id)}>
                      {cat.name}
                    </option>
                  ))}
                </select>
              </div>

              <div className="form-field form-field-full">
                <label className="field-label" htmlFor="income-memo">
                  メモ(任意)
                </label>
                <textarea
                  id="income-memo"
                  className="textarea-input"
                  maxLength={500}
                  rows={2}
                  value={incomeFormValues.memo}
                  onChange={(e) =>
                    setIncomeFormValues((v) => ({
                      ...v,
                      memo: e.target.value,
                    }))
                  }
                />
              </div>
            </div>

            {incomeFormError && (
              <p className="error-text form-error" role="alert">
                {incomeFormError}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={isSubmittingIncome}
              >
                {isSubmittingIncome
                  ? "保存中..."
                  : incomeFormMode.kind === "create"
                    ? "追加する"
                    : "変更を保存"}
              </button>
              <button
                type="button"
                className="button button-secondary"
                disabled={isSubmittingIncome}
                onClick={closeIncomeForm}
              >
                キャンセル
              </button>
            </div>
          </form>
        </section>
      )}

      {/* 月の収入一覧 */}
      <section className="panel" aria-label="月の収入一覧">
        <div className="panel-header-row">
          <h2 className="panel-title">
            {formatYearMonth(yearMonth)} の収入一覧 ({items.length}件)
          </h2>
        </div>

        {loadError && (
          <p className="error-text form-error" role="alert">
            {loadError}
          </p>
        )}
        {discardError && (
          <p className="error-text form-error" role="alert">
            {discardError}
          </p>
        )}

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : items.length === 0 ? (
          <p className="muted-text">この月の収入はまだありません。</p>
        ) : (
          <div className="table-scroll">
            <table className="data-table">
              <thead>
                <tr>
                  <th>日付</th>
                  <th>入金元</th>
                  <th>カテゴリ</th>
                  <th>状態</th>
                  <th className="col-numeric">金額</th>
                  <th className="col-actions">操作</th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => {
                  const isPlanned = item.status === "PLANNED";
                  const isConfirming = confirmDiscardId === item.id;
                  return (
                    <Fragment key={item.id}>
                      <tr className={isPlanned ? "income-row-planned" : undefined}>
                        <td className="col-date">{item.receivedOn}</td>
                        <td>
                          <div className="shop-cell">
                            <span className="shop-name">{item.sourceName}</span>
                            {item.memo && (
                              <span className="shop-memo">{item.memo}</span>
                            )}
                          </div>
                        </td>
                        <td>
                          <span className="category-chip">
                            <ColorDot color={item.categoryColor} />
                            <span>{item.categoryName}</span>
                          </span>
                        </td>
                        <td>
                          <span
                            className={
                              isPlanned
                                ? "badge badge-muted"
                                : "badge badge-accent"
                            }
                          >
                            {formatIncomeStatus(item.status)}
                          </span>
                        </td>
                        <td className="col-numeric amount-cell">
                          {formatYen(item.amount)}
                        </td>
                        <td className="col-actions">
                          <div className="row-actions">
                            <button
                              type="button"
                              className="button button-secondary button-small"
                              onClick={() => openEditIncomeForm(item)}
                            >
                              編集
                            </button>
                            <button
                              type="button"
                              className="button button-danger-outline button-small"
                              onClick={() => {
                                setDiscardError(null);
                                setConfirmDiscardId(
                                  isConfirming ? null : item.id,
                                );
                              }}
                            >
                              取り消し
                            </button>
                          </div>
                        </td>
                      </tr>

                      {isConfirming && (
                        <tr className="confirm-row">
                          <td colSpan={6}>
                            <div className="inline-confirm">
                              <span className="inline-confirm-text">
                                「{item.sourceName}」({formatYen(item.amount)})
                                を取り消しますか？
                                {isPlanned
                                  ? " 取り消した予定は同じ月に作り直されません。"
                                  : ""}
                              </span>
                              <div className="inline-confirm-actions">
                                <button
                                  type="button"
                                  className="button button-danger button-small"
                                  disabled={isDiscarding}
                                  onClick={() =>
                                    void handleConfirmDiscardIncome(item.id)
                                  }
                                >
                                  {isDiscarding ? "処理中..." : "取り消す"}
                                </button>
                                <button
                                  type="button"
                                  className="button button-secondary button-small"
                                  disabled={isDiscarding}
                                  onClick={() => setConfirmDiscardId(null)}
                                >
                                  やめる
                                </button>
                              </div>
                            </div>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>

      {/* 定期収入の設定 */}
      <section className="panel" aria-label="定期収入の設定">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">定期収入の設定</h2>
            <p className="muted-text section-subnote">
              給料など毎月の収入を登録しておくと、今月・来月の予定が自動で入り、CSV取り込み時に確定へ切り替わります。
            </p>
          </div>
          <div className="toolbar-actions">
            <label className="checkbox-inline">
              <input
                type="checkbox"
                checked={showInactiveRecurring}
                onChange={(e) => setShowInactiveRecurring(e.target.checked)}
              />
              <span>無効も表示</span>
            </label>
            <button
              type="button"
              className="button button-secondary"
              onClick={openCreateRecurringForm}
            >
              ＋ 定期収入を追加
            </button>
          </div>
        </div>

        {recurringActionError && (
          <p className="error-text form-error" role="alert">
            {recurringActionError}
          </p>
        )}

        {recurringFormMode.kind !== "closed" && (
          <form
            className="embedded-form"
            onSubmit={(e) => void handleSubmitRecurringForm(e)}
          >
            <h3 className="sub-title">
              {recurringFormMode.kind === "create"
                ? "定期収入を追加"
                : "定期収入を編集"}
            </h3>

            <div className="form-grid">
              <div className="form-field">
                <label className="field-label" htmlFor="rec-name">
                  名前 <span className="required-mark">*</span>
                </label>
                <input
                  id="rec-name"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: 給料"
                  value={recurringFormValues.name}
                  onChange={(e) =>
                    setRecurringFormValues((v) => ({
                      ...v,
                      name: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="rec-amount">
                  予定額(円) <span className="required-mark">*</span>
                </label>
                <input
                  id="rec-amount"
                  type="text"
                  inputMode="numeric"
                  className="text-input numeric-input"
                  placeholder="例: 240000"
                  value={recurringFormValues.amount}
                  onChange={(e) =>
                    setRecurringFormValues((v) => ({
                      ...v,
                      amount: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="rec-day">
                  毎月の日 <span className="required-mark">*</span>
                </label>
                <select
                  id="rec-day"
                  className="select-input"
                  value={recurringFormValues.dayOfMonth}
                  onChange={(e) =>
                    setRecurringFormValues((v) => ({
                      ...v,
                      dayOfMonth: e.target.value,
                    }))
                  }
                >
                  {dayOptions.map((d) => (
                    <option key={d} value={String(d)}>
                      {formatDayOfMonth(d)}
                    </option>
                  ))}
                </select>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="rec-category">
                  カテゴリ <span className="required-mark">*</span>
                </label>
                <select
                  id="rec-category"
                  className="select-input"
                  value={recurringFormValues.categoryId}
                  onChange={(e) =>
                    setRecurringFormValues((v) => ({
                      ...v,
                      categoryId: e.target.value,
                    }))
                  }
                  required
                >
                  <option value="">選択してください</option>
                  {activeIncomeCategories.map((cat) => (
                    <option key={cat.id} value={String(cat.id)}>
                      {cat.name}
                    </option>
                  ))}
                </select>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="rec-keyword">
                  入金の内容に含まれる文字(任意)
                </label>
                <input
                  id="rec-keyword"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: 会社名のカナ"
                  value={recurringFormValues.matchKeyword}
                  onChange={(e) =>
                    setRecurringFormValues((v) => ({
                      ...v,
                      matchKeyword: e.target.value,
                    }))
                  }
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="rec-shift">
                  休業日のときの扱い <span className="required-mark">*</span>
                </label>
                <select
                  id="rec-shift"
                  className="select-input"
                  value={recurringFormValues.shiftRule}
                  onChange={(e) =>
                    setRecurringFormValues((v) => ({
                      ...v,
                      shiftRule: e.target.value as BusinessDayShiftRule,
                    }))
                  }
                >
                  <option value="BEFORE">前の営業日(給料など)</option>
                  <option value="AFTER">次の営業日</option>
                </select>
              </div>
            </div>

            {recurringFormError && (
              <p className="error-text form-error" role="alert">
                {recurringFormError}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={isSubmittingRecurring}
              >
                {isSubmittingRecurring
                  ? "保存中..."
                  : recurringFormMode.kind === "create"
                    ? "登録する"
                    : "変更を保存"}
              </button>
              <button
                type="button"
                className="button button-secondary"
                disabled={isSubmittingRecurring}
                onClick={closeRecurringForm}
              >
                キャンセル
              </button>
            </div>
          </form>
        )}

        {recurringIncomes.length === 0 ? (
          <p className="muted-text">定期収入はまだ登録されていません。</p>
        ) : (
          <ul className="card-list">
            {recurringIncomes.map((rec) => (
              <li
                key={rec.id}
                className={
                  rec.isActive
                    ? "card-summary-item"
                    : "card-summary-item is-inactive"
                }
              >
                <div className="card-summary-header">
                  <div className="card-summary-title-group">
                    <span className="card-summary-name">{rec.name}</span>
                    <span className="category-chip">
                      <ColorDot color={rec.categoryColor} />
                      <span>{rec.categoryName}</span>
                    </span>
                    {!rec.isActive && (
                      <span className="badge badge-muted">無効</span>
                    )}
                  </div>

                  <div className="row-actions">
                    <button
                      type="button"
                      className="button button-secondary button-small"
                      onClick={() => openEditRecurringForm(rec)}
                    >
                      編集
                    </button>
                    <button
                      type="button"
                      className="button button-ghost button-small"
                      disabled={togglingRecurringId === rec.id}
                      onClick={() => void handleToggleRecurringActive(rec)}
                    >
                      {rec.isActive ? "無効にする" : "有効にする"}
                    </button>
                  </div>
                </div>

                <div className="card-metrics-grid">
                  <div className="card-metric">
                    <span className="card-metric-label">予定額</span>
                    <span className="card-metric-value">
                      {formatYen(rec.amount)}
                    </span>
                  </div>
                  <div className="card-metric">
                    <span className="card-metric-label">毎月の日・休業日</span>
                    <span className="card-metric-sub">
                      毎月 {formatDayOfMonth(rec.dayOfMonth)} (休業日は
                      {formatShiftRule(rec.shiftRule)})
                    </span>
                  </div>
                  <div className="card-metric">
                    <span className="card-metric-label">照合キーワード</span>
                    <span className="card-metric-sub">
                      {rec.matchKeyword ?? "未設定(自動突き合わせなし)"}
                    </span>
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
