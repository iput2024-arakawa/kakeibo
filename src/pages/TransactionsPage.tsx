import { open } from "@tauri-apps/plugin-dialog";
import { Fragment, useCallback, useEffect, useState, type FormEvent } from "react";
import {
  cancelCardCsvImport,
  changeExpenseCategory,
  commitCardCsvImport,
  countNeedsReviewExpenses,
  createManualExpense,
  discardExpense,
  estimateCardCsvAlreadyRecorded,
  getMonthlyExpenseTotal,
  listCards,
  listCategories,
  listMonthlyExpenses,
  listPendingCardCsvImports,
  stageCardCsv,
  suggestCategoryForShop,
  updateManualExpense,
  type Card,
  type CardCsvCommitResult,
  type Category,
  type Expense,
  type MonthlyExpenses,
  type PaymentMethod,
  type PendingCardCsvImport,
  type TransactionStatus,
} from "../api";
import { ColorDot } from "../components/ColorDot";
import {
  currentYearMonth,
  formatCardIssuer,
  formatCsvFoundBy,
  formatErrorMessage,
  formatPaymentMethod,
  formatTransactionStatus,
  formatYearMonth,
  formatYen,
  shiftYearMonth,
  todayDateString,
  type YearMonth,
} from "../utils/format";

interface TransactionsPageProps {
  csvDetectedSeq: number;
  emailSyncedSeq: number;
  initialFilter?: {
    yearMonth: YearMonth;
    categoryId: number;
    seq: number;
  } | null;
  onNeedsReviewCountChange: (count: number) => void;
  onNavigateReview: () => void;
}

type FormMode =
  | { kind: "closed" }
  | { kind: "create" }
  | { kind: "edit"; expense: Expense };

interface ExpenseFormValues {
  usedOn: string;
  amount: string;
  shopName: string;
  categoryId: string;
  paymentMethod: PaymentMethod;
  cardId: string;
  memo: string;
}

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

function statusBadgeClass(status: TransactionStatus): string {
  switch (status) {
    case "PROVISIONAL":
      return "badge badge-muted";
    case "CONFIRMED":
      return "badge badge-accent";
    case "NEEDS_REVIEW":
      return "badge badge-warning";
    case "DISCARDED":
      return "badge badge-muted";
  }
}

export function TransactionsPage({
  csvDetectedSeq,
  emailSyncedSeq,
  initialFilter,
  onNeedsReviewCountChange,
  onNavigateReview,
}: TransactionsPageProps) {
  const [yearMonth, setYearMonth] = useState<YearMonth>(
    () => initialFilter?.yearMonth ?? currentYearMonth(),
  );
  const [selectedCategoryId, setSelectedCategoryId] = useState<string>(() =>
    initialFilter ? String(initialFilter.categoryId) : "",
  );

  useEffect(() => {
    if (initialFilter) {
      setYearMonth(initialFilter.yearMonth);
      setSelectedCategoryId(String(initialFilter.categoryId));
    }
  }, [initialFilter]);
  const [categories, setCategories] = useState<Category[]>([]);
  const [cards, setCards] = useState<Card[]>([]);
  const [monthlyData, setMonthlyData] = useState<MonthlyExpenses | null>(null);
  const [monthOverallTotal, setMonthOverallTotal] = useState<number>(0);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [formMode, setFormMode] = useState<FormMode>({ kind: "closed" });
  const [formValues, setFormValues] = useState<ExpenseFormValues>({
    usedOn: todayDateString(),
    amount: "",
    shopName: "",
    categoryId: "",
    paymentMethod: "CASH",
    cardId: "",
    memo: "",
  });
  const [formError, setFormError] = useState<string | null>(null);
  const [isSubmitting, setIsSubmitting] = useState<boolean>(false);
  const [categoryManuallyChosen, setCategoryManuallyChosen] =
    useState<boolean>(false);
  const [suggestedCategoryName, setSuggestedCategoryName] = useState<
    string | null
  >(null);

  const [confirmDiscardId, setConfirmDiscardId] = useState<number | null>(null);
  const [discardError, setDiscardError] = useState<string | null>(null);
  const [isDiscarding, setIsDiscarding] = useState<boolean>(false);

  // 行ごとのカテゴリ変更(メール・CSV由来も含む + 学習・過去一括変更)
  const [categoryEditId, setCategoryEditId] = useState<number | null>(null);
  const [categoryEditValue, setCategoryEditValue] = useState<string>("");
  const [categoryEditLearn, setCategoryEditLearn] = useState<boolean>(true);
  const [categoryEditBulkOther, setCategoryEditBulkOther] =
    useState<boolean>(false);
  const [isSavingCategory, setIsSavingCategory] = useState<boolean>(false);
  const [categoryEditError, setCategoryEditError] = useState<string | null>(
    null,
  );
  const [categoryEditNotice, setCategoryEditNotice] = useState<string | null>(
    null,
  );

  // カード CSV 取り込み待ち
  const [pendingImports, setPendingImports] = useState<PendingCardCsvImport[]>(
    [],
  );
  const [selectedImportCards, setSelectedImportCards] = useState<
    Record<number, string>
  >({});
  const [estimatedRecorded, setEstimatedRecorded] = useState<
    Record<number, number>
  >({});
  const [isStagingCsv, setIsStagingCsv] = useState<boolean>(false);
  const [busyImportId, setBusyImportId] = useState<number | null>(null);
  const [csvError, setCsvError] = useState<string | null>(null);
  const [lastCommitResult, setLastCommitResult] = useState<{
    fileName: string;
    result: CardCsvCommitResult;
  } | null>(null);

  const activeExpenseCategories = categories.filter((c) => c.isActive);
  const activeCards = cards.filter((c) => c.isActive);
  const filterCategoryId =
    selectedCategoryId === "" ? null : Number(selectedCategoryId);

  const syncPendingSelections = useCallback(
    (items: PendingCardCsvImport[]) => {
      setSelectedImportCards((prev) => {
        const next: Record<number, string> = {};
        for (const item of items) {
          if (prev[item.id] !== undefined) {
            next[item.id] = prev[item.id];
          } else {
            next[item.id] = item.cardId !== null ? String(item.cardId) : "";
          }
        }
        return next;
      });
      setEstimatedRecorded((prev) => {
        const next: Record<number, number> = {};
        for (const item of items) {
          next[item.id] = prev[item.id] ?? item.alreadyRecordedCount;
        }
        return next;
      });
    },
    [],
  );

  const loadData = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const [
        allExpenseCategories,
        allCards,
        monthly,
        overallTotal,
        pendingList,
        reviewCount,
      ] = await Promise.all([
        listCategories({ kind: "EXPENSE", includeInactive: true }),
        listCards(true),
        listMonthlyExpenses(yearMonth.year, yearMonth.month, filterCategoryId),
        filterCategoryId === null
          ? Promise.resolve<number | null>(null)
          : getMonthlyExpenseTotal(yearMonth.year, yearMonth.month),
        listPendingCardCsvImports(),
        countNeedsReviewExpenses(),
      ]);

      setCategories(allExpenseCategories);
      setCards(allCards);
      setMonthlyData(monthly);
      setMonthOverallTotal(overallTotal ?? monthly.totalAmount);
      setPendingImports(pendingList);
      syncPendingSelections(pendingList);
      onNeedsReviewCountChange(reviewCount);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "明細の読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [
    yearMonth.year,
    yearMonth.month,
    filterCategoryId,
    syncPendingSelections,
    onNeedsReviewCountChange,
  ]);

  useEffect(() => {
    void loadData();
  }, [loadData, csvDetectedSeq, emailSyncedSeq]);

  // 手入力フォームで店名を入れたらカテゴリの候補を自動で選ぶ(利用者が手動選択したら上書きしない)
  useEffect(() => {
    if (formMode.kind !== "create" || categoryManuallyChosen) {
      return;
    }
    const trimmed = formValues.shopName.trim();
    if (trimmed.length === 0) {
      setSuggestedCategoryName(null);
      return;
    }

    let cancelled = false;
    const timer = window.setTimeout(() => {
      suggestCategoryForShop(trimmed)
        .then((rule) => {
          if (cancelled) {
            return;
          }
          if (
            rule &&
            categories.some((c) => c.id === rule.categoryId && c.isActive)
          ) {
            setFormValues((prev) => ({
              ...prev,
              categoryId: String(rule.categoryId),
            }));
            setSuggestedCategoryName(rule.categoryName);
          } else {
            setSuggestedCategoryName(null);
          }
        })
        .catch(() => {
          // 候補検索失敗時は現在の選択を維持する
        });
    }, 180);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    formMode.kind,
    formValues.shopName,
    categoryManuallyChosen,
    categories,
  ]);

  const handleSelectCardCsvFile = async () => {
    setCsvError(null);
    setLastCommitResult(null);
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        title: "カード明細CSVを選択",
        filters: [{ name: "CSVファイル", extensions: ["csv", "CSV"] }],
      });
      if (!selected || typeof selected !== "string") {
        return;
      }

      setIsStagingCsv(true);
      const staged = await stageCardCsv(selected);
      const updatedList = await listPendingCardCsvImports();
      setPendingImports(updatedList);
      setSelectedImportCards((prev) => ({
        ...prev,
        [staged.id]: staged.cardId !== null ? String(staged.cardId) : "",
      }));
      setEstimatedRecorded((prev) => ({
        ...prev,
        [staged.id]: staged.alreadyRecordedCount,
      }));
    } catch (error: unknown) {
      setCsvError(
        formatErrorMessage(error, "カード明細CSVの読み込みに失敗しました。"),
      );
    } finally {
      setIsStagingCsv(false);
    }
  };

  const handleImportCardSelectionChange = async (
    importId: number,
    cardIdStr: string,
  ) => {
    setSelectedImportCards((prev) => ({ ...prev, [importId]: cardIdStr }));
    if (cardIdStr === "") {
      setEstimatedRecorded((prev) => ({ ...prev, [importId]: 0 }));
      return;
    }
    const cardId = Number(cardIdStr);
    if (!Number.isSafeInteger(cardId) || cardId <= 0) {
      return;
    }
    try {
      const count = await estimateCardCsvAlreadyRecorded(importId, cardId);
      setEstimatedRecorded((prev) => ({ ...prev, [importId]: count }));
    } catch {
      // 推定件数の再計算失敗時は既存表示を維持する
    }
  };

  const handleCommitCardCsv = async (item: PendingCardCsvImport) => {
    const selectedStr = selectedImportCards[item.id] ?? "";
    const cardId = Number(selectedStr);
    if (!Number.isSafeInteger(cardId) || cardId <= 0) {
      setCsvError("取り込むカードを選択してください。");
      return;
    }

    setCsvError(null);
    setBusyImportId(item.id);
    try {
      const result = await commitCardCsvImport(item.id, cardId);
      setLastCommitResult({ fileName: item.fileName, result });
      await loadData();
    } catch (error: unknown) {
      setCsvError(
        formatErrorMessage(error, "カード明細CSVの取り込みに失敗しました。"),
      );
    } finally {
      setBusyImportId(null);
    }
  };

  const handleCancelCardCsv = async (importId: number) => {
    setCsvError(null);
    setBusyImportId(importId);
    try {
      await cancelCardCsvImport(importId);
      await loadData();
    } catch (error: unknown) {
      setCsvError(
        formatErrorMessage(error, "取り込み待ちの取り消しに失敗しました。"),
      );
    } finally {
      setBusyImportId(null);
    }
  };

  const openCreateForm = () => {
    setConfirmDiscardId(null);
    setDiscardError(null);
    setCategoryEditId(null);
    setCategoryEditError(null);
    setFormError(null);
    setCategoryManuallyChosen(false);
    setSuggestedCategoryName(null);
    const defaultCategory = activeExpenseCategories[0];
    setFormValues({
      usedOn: todayDateString(),
      amount: "",
      shopName: "",
      categoryId: defaultCategory ? String(defaultCategory.id) : "",
      paymentMethod: "CASH",
      cardId: "",
      memo: "",
    });
    setFormMode({ kind: "create" });
  };

  const openEditForm = (expense: Expense) => {
    setConfirmDiscardId(null);
    setDiscardError(null);
    setCategoryEditId(null);
    setCategoryEditError(null);
    setFormError(null);
    setCategoryManuallyChosen(true);
    setSuggestedCategoryName(null);
    setFormValues({
      usedOn: expense.usedOn,
      amount: String(expense.amount),
      shopName: expense.shopName,
      categoryId: String(expense.categoryId),
      paymentMethod: expense.paymentMethod,
      cardId: expense.cardId !== null ? String(expense.cardId) : "",
      memo: expense.memo ?? "",
    });
    setFormMode({ kind: "edit", expense });
  };

  const openCategoryEditor = (expense: Expense) => {
    setConfirmDiscardId(null);
    setDiscardError(null);
    setCategoryEditError(null);
    setCategoryEditNotice(null);
    if (categoryEditId === expense.id) {
      setCategoryEditId(null);
      return;
    }
    setCategoryEditId(expense.id);
    setCategoryEditValue(String(expense.categoryId));
    setCategoryEditLearn(true);
    setCategoryEditBulkOther(false);
  };

  const handleSaveCategoryChange = async (expense: Expense) => {
    setCategoryEditError(null);
    setCategoryEditNotice(null);
    const nextCategoryId = Number(categoryEditValue);
    if (!Number.isSafeInteger(nextCategoryId) || nextCategoryId <= 0) {
      setCategoryEditError("カテゴリを選択してください。");
      return;
    }

    setIsSavingCategory(true);
    try {
      const result = await changeExpenseCategory({
        id: expense.id,
        categoryId: nextCategoryId,
        learnRule: categoryEditLearn,
        applyToPastOther: categoryEditBulkOther,
      });
      setCategoryEditId(null);
      await loadData();

      const details: string[] = [];
      if (result.learnedRule) {
        details.push("次から同じ店を自動分類するよう学習しました");
      }
      if (result.bulkUpdatedCount > 0) {
        details.push(
          `過去の同じ店の「その他」${result.bulkUpdatedCount}件も変更しました`,
        );
      }
      setCategoryEditNotice(
        details.length > 0
          ? `「${expense.shopName}」のカテゴリを「${result.expense.categoryName}」に変更しました(${details.join("・")})。`
          : `「${expense.shopName}」のカテゴリを「${result.expense.categoryName}」に変更しました。`,
      );
    } catch (error: unknown) {
      setCategoryEditError(
        formatErrorMessage(error, "カテゴリの変更に失敗しました。"),
      );
    } finally {
      setIsSavingCategory(false);
    }
  };

  const closeForm = () => {
    setFormMode({ kind: "closed" });
    setFormError(null);
  };

  const handleSubmitForm = async (event: FormEvent) => {
    event.preventDefault();
    setFormError(null);

    if (!formValues.usedOn.trim()) {
      setFormError("日付を入力してください。");
      return;
    }

    const parsedAmount = parseAmountInput(formValues.amount);
    if (
      parsedAmount === null ||
      parsedAmount < MIN_AMOUNT ||
      parsedAmount > MAX_AMOUNT
    ) {
      setFormError(
        "金額は 1 円〜100,000,000 円の整数で入力してください。",
      );
      return;
    }

    const trimmedShop = formValues.shopName.trim();
    if (trimmedShop.length === 0) {
      setFormError("店名を入力してください。");
      return;
    }

    const parsedCategoryId = Number(formValues.categoryId);
    if (!Number.isSafeInteger(parsedCategoryId) || parsedCategoryId <= 0) {
      setFormError("カテゴリを選択してください。");
      return;
    }

    let parsedCardId: number | null = null;
    if (formValues.paymentMethod === "CARD") {
      const candidate = Number(formValues.cardId);
      if (!Number.isSafeInteger(candidate) || candidate <= 0) {
        setFormError("カード払いではカードを選択してください。");
        return;
      }
      parsedCardId = candidate;
    }

    const memoValue =
      formValues.memo.trim().length > 0 ? formValues.memo.trim() : null;

    setIsSubmitting(true);
    try {
      if (formMode.kind === "create") {
        await createManualExpense({
          usedOn: formValues.usedOn,
          amount: parsedAmount,
          shopName: trimmedShop,
          categoryId: parsedCategoryId,
          paymentMethod: formValues.paymentMethod,
          cardId: parsedCardId,
          memo: memoValue,
        });
      } else if (formMode.kind === "edit") {
        await updateManualExpense({
          id: formMode.expense.id,
          usedOn: formValues.usedOn,
          amount: parsedAmount,
          shopName: trimmedShop,
          categoryId: parsedCategoryId,
          paymentMethod: formValues.paymentMethod,
          cardId: parsedCardId,
          memo: memoValue,
        });
      }

      const targetYm = parseYearMonthFromDate(formValues.usedOn);
      closeForm();
      if (
        targetYm &&
        (targetYm.year !== yearMonth.year || targetYm.month !== yearMonth.month)
      ) {
        setYearMonth(targetYm);
      } else {
        await loadData();
      }
    } catch (error: unknown) {
      setFormError(formatErrorMessage(error, "支出の保存に失敗しました。"));
    } finally {
      setIsSubmitting(false);
    }
  };

  const handleConfirmDiscard = async (id: number) => {
    setDiscardError(null);
    setIsDiscarding(true);
    try {
      await discardExpense(id);
      setConfirmDiscardId(null);
      if (formMode.kind === "edit" && formMode.expense.id === id) {
        closeForm();
      }
      await loadData();
    } catch (error: unknown) {
      setDiscardError(
        formatErrorMessage(error, "明細の取り消しに失敗しました。"),
      );
    } finally {
      setIsDiscarding(false);
    }
  };

  // 編集時、元のカテゴリが無効化されていた場合も現在の選択値として一覧に表示する
  const formCategoryOptions: Category[] = (() => {
    if (formMode.kind !== "edit") {
      return activeExpenseCategories;
    }
    const currentId = formMode.expense.categoryId;
    if (activeExpenseCategories.some((c) => c.id === currentId)) {
      return activeExpenseCategories;
    }
    const inactiveCurrent = categories.find((c) => c.id === currentId);
    return inactiveCurrent
      ? [inactiveCurrent, ...activeExpenseCategories]
      : activeExpenseCategories;
  })();

  // 編集時、元のカードが無効化されていた場合も現在の選択値として一覧に表示する
  const formCardOptions: Card[] = (() => {
    if (formMode.kind !== "edit" || formMode.expense.cardId === null) {
      return activeCards;
    }
    const currentId = formMode.expense.cardId;
    if (activeCards.some((c) => c.id === currentId)) {
      return activeCards;
    }
    const inactiveCurrent = cards.find((c) => c.id === currentId);
    return inactiveCurrent ? [inactiveCurrent, ...activeCards] : activeCards;
  })();

  const selectedCategoryName =
    filterCategoryId === null
      ? null
      : (categories.find((c) => c.id === filterCategoryId)?.name ?? null);

  return (
    <div className="page-stack">
      <section className="panel toolbar-panel" aria-label="月とカテゴリの操作">
        <div className="toolbar-row">
          <div className="month-switcher" role="group" aria-label="表示月の切り替え">
            <button
              type="button"
              className="button button-secondary"
              onClick={() => {
                setConfirmDiscardId(null);
                setYearMonth((prev) => shiftYearMonth(prev, -1));
              }}
            >
              前月
            </button>
            <span className="month-label">{formatYearMonth(yearMonth)}</span>
            <button
              type="button"
              className="button button-secondary"
              onClick={() => {
                setConfirmDiscardId(null);
                setYearMonth((prev) => shiftYearMonth(prev, 1));
              }}
            >
              次月
            </button>
          </div>

          <div className="toolbar-actions">
            <label className="filter-field" htmlFor="category-filter">
              <span className="sr-only">カテゴリで絞り込み</span>
              <select
                id="category-filter"
                className="select-input"
                value={selectedCategoryId}
                onChange={(e) => {
                  setConfirmDiscardId(null);
                  setSelectedCategoryId(e.target.value);
                }}
              >
                <option value="">すべてのカテゴリ</option>
                {categories.map((cat) => (
                  <option key={cat.id} value={String(cat.id)}>
                    {cat.isActive ? cat.name : `${cat.name} (無効)`}
                  </option>
                ))}
              </select>
            </label>

            <button
              type="button"
              className="button button-secondary"
              disabled={isStagingCsv}
              onClick={() => void handleSelectCardCsvFile()}
            >
              {isStagingCsv ? "読み込み中..." : "カードのCSVを取り込む"}
            </button>

            <button
              type="button"
              className="button button-primary"
              onClick={openCreateForm}
              disabled={activeExpenseCategories.length === 0}
            >
              支出を追加
            </button>
          </div>
        </div>

        {csvError && (
          <p className="error-text form-error" role="alert">
            {csvError}
          </p>
        )}

        {lastCommitResult && (
          <div
            className="csv-result-box csv-result-done"
            role="status"
            aria-label="カード明細CSV取り込み結果"
          >
            <div className="panel-header-row">
              <h2 className="sub-title">
                取り込みが完了しました: {lastCommitResult.fileName}
              </h2>
              <button
                type="button"
                className="button button-ghost button-small"
                onClick={() => setLastCommitResult(null)}
              >
                閉じる
              </button>
            </div>
            <p className="muted-text">
              確定にした明細:{" "}
              <strong>{lastCommitResult.result.confirmedCount} 件</strong> ／
              新しく作った明細:{" "}
              <strong>
                {lastCommitResult.result.createdConfirmedCount +
                  lastCommitResult.result.createdNeedsReviewCsvOnlyCount}{" "}
                件
              </strong>
              (確定 {lastCommitResult.result.createdConfirmedCount} 件・要確認{" "}
              {lastCommitResult.result.createdNeedsReviewCsvOnlyCount} 件) ／
              要確認(メールのみ):{" "}
              <strong>
                {lastCommitResult.result.markedNeedsReviewEmailOnlyCount} 件
              </strong>
              {(lastCommitResult.result.alreadyRecordedCount > 0 ||
                lastCommitResult.result.matchedManualCount > 0) && (
                <>
                  {" "}
                  ／ 重複・手入力対応スキップ:{" "}
                  <strong>
                    {lastCommitResult.result.alreadyRecordedCount +
                      lastCommitResult.result.matchedManualCount}{" "}
                    件
                  </strong>
                </>
              )}
            </p>
            {(lastCommitResult.result.createdNeedsReviewCsvOnlyCount > 0 ||
              lastCommitResult.result.markedNeedsReviewEmailOnlyCount > 0) && (
              <div className="form-actions">
                <button
                  type="button"
                  className="button button-small button-secondary"
                  onClick={onNavigateReview}
                >
                  要確認画面で確認する
                </button>
              </div>
            )}
          </div>
        )}

        <div className="monthly-summary-strip">
          <div className="summary-metric">
            <span className="summary-metric-label">
              {selectedCategoryName
                ? `${formatYearMonth(yearMonth)}・${selectedCategoryName}の合計`
                : `${formatYearMonth(yearMonth)}の合計`}
            </span>
            <span className="summary-metric-value">
              {formatYen(monthlyData?.totalAmount ?? 0)}
            </span>
          </div>
          {selectedCategoryName && (
            <div className="summary-metric summary-metric-sub">
              <span className="summary-metric-label">月全体の合計</span>
              <span className="summary-metric-subvalue">
                {formatYen(monthOverallTotal)}
              </span>
            </div>
          )}
          <div className="summary-metric summary-metric-sub">
            <span className="summary-metric-label">件数</span>
            <span className="summary-metric-subvalue">
              {monthlyData?.items.length ?? 0}件
            </span>
          </div>
        </div>
      </section>

      {pendingImports.length > 0 && (
        <section
          className="panel pending-panel"
          aria-label="カード明細CSVの取り込み待ち"
        >
          <div className="panel-header-row">
            <div>
              <h2 className="panel-title">
                取り込み待ちのカード明細CSV ({pendingImports.length}件)
              </h2>
              <p className="muted-text section-subnote">
                内容と対象カードを確認してから「取り込む」を押してください。
              </p>
            </div>
          </div>

          <ul className="pending-deposit-list">
            {pendingImports.map((item) => {
              const selectedCardId = selectedImportCards[item.id] ?? "";
              const isBusy = busyImportId === item.id;
              const recordedEstimate =
                estimatedRecorded[item.id] ?? item.alreadyRecordedCount;

              // 該当会社の有効カードを先頭に並べる
              const matchingIssuerCards = activeCards.filter(
                (c) => c.issuer === item.issuer,
              );
              const otherActiveCards = activeCards.filter(
                (c) => c.issuer !== item.issuer,
              );
              const inactiveCards = cards.filter((c) => !c.isActive);

              return (
                <li key={item.id} className="csv-result-box">
                  <div className="panel-header-row">
                    <div className="card-summary-title-group">
                      <strong className="card-summary-name">
                        {item.fileName}
                      </strong>
                      <span className="badge badge-accent">
                        {formatCardIssuer(item.issuer)}
                      </span>
                      <span className="badge badge-neutral">
                        {formatCsvFoundBy(item.foundBy)}
                      </span>
                    </div>
                  </div>

                  <div className="card-metrics-grid">
                    <div className="card-metric">
                      <span className="card-metric-label">期間</span>
                      <span className="card-metric-sub">
                        {item.periodStart && item.periodEnd
                          ? `${item.periodStart} 〜 ${item.periodEnd}`
                          : "対象行なし"}
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">件数・合計</span>
                      <span className="card-metric-value">
                        {formatYen(item.totalAmount)}
                      </span>
                      <span className="card-metric-sub">
                        {item.rowCount} 件
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">
                        読み飛ばし・対象外
                      </span>
                      <span className="card-metric-sub">
                        読み飛ばし {item.skippedRowCount} 行 ／ 0円以下(返金など){" "}
                        {item.nonPositiveRowCount} 件
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">
                        すでに取り込み済みと思われる件数
                      </span>
                      <span className="card-metric-value">
                        {selectedCardId ? `${recordedEstimate} 件` : "カード選択後に計算"}
                      </span>
                    </div>
                  </div>

                  <div className="pending-card-import-controls">
                    <div className="form-field pending-card-select-field">
                      <label
                        className="field-label"
                        htmlFor={`pending-card-select-${item.id}`}
                      >
                        取り込むカード <span className="required-mark">*</span>
                      </label>
                      <select
                        id={`pending-card-select-${item.id}`}
                        className="select-input"
                        value={selectedCardId}
                        disabled={isBusy}
                        onChange={(e) =>
                          void handleImportCardSelectionChange(
                            item.id,
                            e.target.value,
                          )
                        }
                      >
                        <option value="">
                          {cards.length === 0
                            ? "先にカード画面でカードを登録してください"
                            : "カードを選択してください"}
                        </option>
                        {matchingIssuerCards.length > 0 && (
                          <optgroup
                            label={`${formatCardIssuer(item.issuer)}の有効カード`}
                          >
                            {matchingIssuerCards.map((c) => (
                              <option key={c.id} value={String(c.id)}>
                                {c.name}
                                {c.last4 ? ` (****${c.last4})` : ""}
                              </option>
                            ))}
                          </optgroup>
                        )}
                        {otherActiveCards.length > 0 && (
                          <optgroup label="その他の有効カード">
                            {otherActiveCards.map((c) => (
                              <option key={c.id} value={String(c.id)}>
                                {c.name} ({formatCardIssuer(c.issuer)})
                              </option>
                            ))}
                          </optgroup>
                        )}
                        {inactiveCards.length > 0 && (
                          <optgroup label="無効なカード">
                            {inactiveCards.map((c) => (
                              <option key={c.id} value={String(c.id)}>
                                {c.name} (無効)
                              </option>
                            ))}
                          </optgroup>
                        )}
                      </select>
                    </div>

                    <div className="row-actions">
                      <button
                        type="button"
                        className="button button-primary"
                        disabled={isBusy || selectedCardId === ""}
                        onClick={() => void handleCommitCardCsv(item)}
                      >
                        {isBusy ? "取り込み中..." : "取り込む"}
                      </button>
                      <button
                        type="button"
                        className="button button-secondary"
                        disabled={isBusy}
                        onClick={() => void handleCancelCardCsv(item.id)}
                      >
                        取り消す
                      </button>
                    </div>
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {formMode.kind !== "closed" && (
        <section
          className="panel"
          aria-label={formMode.kind === "create" ? "支出を追加" : "支出を編集"}
        >
          <div className="panel-header-row">
            <h2 className="panel-title">
              {formMode.kind === "create" ? "支出を追加" : "支出を編集"}
            </h2>
            <button
              type="button"
              className="button button-ghost"
              onClick={closeForm}
            >
              閉じる
            </button>
          </div>

          <form className="expense-form" onSubmit={handleSubmitForm} noValidate>
            <div className="form-grid">
              <div className="form-field">
                <label className="field-label" htmlFor="expense-date">
                  日付 <span className="required-mark">*</span>
                </label>
                <input
                  id="expense-date"
                  type="date"
                  className="text-input"
                  value={formValues.usedOn}
                  onChange={(e) =>
                    setFormValues((prev) => ({
                      ...prev,
                      usedOn: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="expense-amount">
                  金額(円) <span className="required-mark">*</span>
                </label>
                <input
                  id="expense-amount"
                  type="text"
                  inputMode="numeric"
                  className="text-input numeric-input"
                  placeholder="例: 1200"
                  value={formValues.amount}
                  onChange={(e) =>
                    setFormValues((prev) => ({
                      ...prev,
                      amount: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field form-field-wide">
                <label className="field-label" htmlFor="expense-shop">
                  店名 <span className="required-mark">*</span>
                </label>
                <input
                  id="expense-shop"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: スーパーマーケット"
                  value={formValues.shopName}
                  onChange={(e) =>
                    setFormValues((prev) => ({
                      ...prev,
                      shopName: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="expense-category">
                  カテゴリ <span className="required-mark">*</span>
                </label>
                <select
                  id="expense-category"
                  className="select-input"
                  value={formValues.categoryId}
                  onChange={(e) => {
                    setCategoryManuallyChosen(true);
                    setSuggestedCategoryName(null);
                    setFormValues((prev) => ({
                      ...prev,
                      categoryId: e.target.value,
                    }));
                  }}
                  required
                >
                  {formCategoryOptions.length === 0 && (
                    <option value="">有効なカテゴリがありません</option>
                  )}
                  {formCategoryOptions.map((cat) => (
                    <option key={cat.id} value={String(cat.id)}>
                      {cat.isActive ? cat.name : `${cat.name} (無効・変更が必要)`}
                    </option>
                  ))}
                </select>
                {formMode.kind === "create" && suggestedCategoryName && (
                  <span className="field-hint">
                    ルールから候補を自動選択: {suggestedCategoryName}
                  </span>
                )}
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="expense-payment-method">
                  支払方法 <span className="required-mark">*</span>
                </label>
                <select
                  id="expense-payment-method"
                  className="select-input"
                  value={formValues.paymentMethod}
                  onChange={(e) => {
                    const nextMethod = e.target.value as PaymentMethod;
                    setFormValues((prev) => ({
                      ...prev,
                      paymentMethod: nextMethod,
                      cardId:
                        nextMethod === "CARD"
                          ? prev.cardId ||
                            (activeCards[0] ? String(activeCards[0].id) : "")
                          : "",
                    }));
                  }}
                >
                  <option value="CASH">現金</option>
                  <option value="CARD">カード</option>
                </select>
              </div>

              {formValues.paymentMethod === "CARD" && (
                <div className="form-field">
                  <label className="field-label" htmlFor="expense-card">
                    カード <span className="required-mark">*</span>
                  </label>
                  <select
                    id="expense-card"
                    className="select-input"
                    value={formValues.cardId}
                    onChange={(e) =>
                      setFormValues((prev) => ({
                        ...prev,
                        cardId: e.target.value,
                      }))
                    }
                    required
                  >
                    {formCardOptions.length === 0 && (
                      <option value="">
                        有効なカードがありません(カード画面で登録してください)
                      </option>
                    )}
                    {formCardOptions.map((card) => (
                      <option key={card.id} value={String(card.id)}>
                        {card.isActive
                          ? card.name
                          : `${card.name} (無効・変更が必要)`}
                      </option>
                    ))}
                  </select>
                </div>
              )}

              <div className="form-field form-field-full">
                <label className="field-label" htmlFor="expense-memo">
                  メモ(任意)
                </label>
                <textarea
                  id="expense-memo"
                  className="textarea-input"
                  rows={2}
                  maxLength={500}
                  placeholder="必要に応じてメモを入力"
                  value={formValues.memo}
                  onChange={(e) =>
                    setFormValues((prev) => ({
                      ...prev,
                      memo: e.target.value,
                    }))
                  }
                />
              </div>
            </div>

            {formError && (
              <p className="error-text form-error" role="alert">
                {formError}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={isSubmitting}
              >
                {isSubmitting
                  ? "保存中..."
                  : formMode.kind === "create"
                    ? "追加する"
                    : "変更を保存"}
              </button>
              <button
                type="button"
                className="button button-secondary"
                onClick={closeForm}
                disabled={isSubmitting}
              >
                キャンセル
              </button>
            </div>
          </form>
        </section>
      )}

      <section className="panel" aria-label="明細一覧">
        <h2 className="panel-title">明細一覧</h2>

        {loadError && (
          <p className="error-text" role="alert">
            {loadError}
          </p>
        )}

        {discardError && (
          <p className="error-text form-error" role="alert">
            {discardError}
          </p>
        )}

        {categoryEditError && (
          <p className="error-text form-error" role="alert">
            {categoryEditError}
          </p>
        )}

        {categoryEditNotice && (
          <p className="info-banner watch-notice" role="status">
            {categoryEditNotice}
          </p>
        )}

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : !monthlyData || monthlyData.items.length === 0 ? (
          <p className="muted-text">
            {selectedCategoryName
              ? `${formatYearMonth(yearMonth)}の「${selectedCategoryName}」の明細はありません。`
              : `${formatYearMonth(yearMonth)}の明細はまだありません。`}
          </p>
        ) : (
          <div className="table-scroll">
            <table className="data-table">
              <thead>
                <tr>
                  <th>日付</th>
                  <th>状態</th>
                  <th>店名</th>
                  <th>カテゴリ</th>
                  <th className="col-numeric">金額</th>
                  <th>支払方法</th>
                  <th className="col-actions">操作</th>
                </tr>
              </thead>
              <tbody>
                {monthlyData.items.map((item) => {
                  const isConfirming = confirmDiscardId === item.id;
                  const isEditingCategory = categoryEditId === item.id;
                  const canEdit = item.source === "MANUAL";
                  const isProvisional = item.status === "PROVISIONAL";
                  const inlineCategoryOptions = activeExpenseCategories.some(
                    (c) => c.id === item.categoryId,
                  )
                    ? activeExpenseCategories
                    : [
                        ...categories.filter((c) => c.id === item.categoryId),
                        ...activeExpenseCategories,
                      ];
                  return (
                    <Fragment key={item.id}>
                      <tr
                        className={
                          isProvisional ? "expense-row-provisional" : undefined
                        }
                      >
                        <td className="col-date">{item.usedOn}</td>
                        <td>
                          <div className="status-cell">
                            <span
                              className={
                                item.status === "NEEDS_REVIEW" &&
                                item.reviewReason === "CSV_ONLY"
                                  ? "badge badge-danger"
                                  : statusBadgeClass(item.status)
                              }
                            >
                              {formatTransactionStatus(item.status)}
                            </span>
                            {(item.source === "EMAIL" ||
                              item.emailMessageId !== null) && (
                              <span
                                className="email-source-badge"
                                title={
                                  item.source === "EMAIL"
                                    ? "メール由来の明細"
                                    : "利用通知メール照合済み"
                                }
                                aria-label={
                                  item.source === "EMAIL"
                                    ? "メール由来"
                                    : "メール照合済み"
                                }
                              >
                                ✉
                              </span>
                            )}
                          </div>
                        </td>
                        <td>
                          <div className="shop-cell">
                            <span className="shop-name">{item.shopName}</span>
                            {item.memo && (
                              <span className="shop-memo">{item.memo}</span>
                            )}
                          </div>
                        </td>
                        <td>
                          <button
                            type="button"
                            className="category-chip category-chip-button"
                            title="クリックしてカテゴリを変更"
                            aria-expanded={isEditingCategory}
                            onClick={() => openCategoryEditor(item)}
                          >
                            <ColorDot color={item.categoryColor} />
                            <span>{item.categoryName}</span>
                            <span
                              className="category-chip-caret"
                              aria-hidden="true"
                            >
                              ▾
                            </span>
                          </button>
                        </td>
                        <td className="col-numeric amount-cell">
                          {formatYen(item.amount)}
                        </td>
                        <td className="col-method">
                          {formatPaymentMethod(
                            item.paymentMethod,
                            item.cardName,
                          )}
                        </td>
                        <td className="col-actions">
                          <div className="row-actions">
                            {canEdit ? (
                              <button
                                type="button"
                                className="button button-small button-secondary"
                                onClick={() => openEditForm(item)}
                              >
                                編集
                              </button>
                            ) : (
                              <button
                                type="button"
                                className="button button-small button-secondary"
                                onClick={() => openCategoryEditor(item)}
                              >
                                カテゴリ
                              </button>
                            )}
                            <button
                              type="button"
                              className="button button-small button-danger-outline"
                              onClick={() => {
                                setCategoryEditId(null);
                                setDiscardError(null);
                                setConfirmDiscardId(
                                  isConfirming ? null : item.id,
                                );
                              }}
                            >
                              削除
                            </button>
                          </div>
                        </td>
                      </tr>
                      {isEditingCategory && (
                        <tr className="confirm-row">
                          <td colSpan={7}>
                            <div
                              className="inline-category-editor"
                              role="region"
                              aria-label={`${item.shopName}のカテゴリ変更`}
                            >
                              <div className="inline-category-editor-row">
                                <label
                                  className="field-label"
                                  htmlFor={`inline-cat-select-${item.id}`}
                                >
                                  「{item.shopName}」のカテゴリ:
                                </label>
                                <select
                                  id={`inline-cat-select-${item.id}`}
                                  className="select-input inline-category-select"
                                  value={categoryEditValue}
                                  disabled={isSavingCategory}
                                  onChange={(e) =>
                                    setCategoryEditValue(e.target.value)
                                  }
                                >
                                  {inlineCategoryOptions.map((cat) => (
                                    <option
                                      key={cat.id}
                                      value={String(cat.id)}
                                    >
                                      {cat.isActive
                                        ? cat.name
                                        : `${cat.name} (無効・変更が必要)`}
                                    </option>
                                  ))}
                                </select>
                                <div className="inline-confirm-actions">
                                  <button
                                    type="button"
                                    className="button button-small button-primary"
                                    disabled={isSavingCategory}
                                    onClick={() =>
                                      void handleSaveCategoryChange(item)
                                    }
                                  >
                                    {isSavingCategory ? "保存中..." : "保存"}
                                  </button>
                                  <button
                                    type="button"
                                    className="button button-small button-secondary"
                                    disabled={isSavingCategory}
                                    onClick={() => setCategoryEditId(null)}
                                  >
                                    キャンセル
                                  </button>
                                </div>
                              </div>

                              <div className="inline-category-checkboxes">
                                <label className="checkbox-label">
                                  <input
                                    type="checkbox"
                                    checked={categoryEditLearn}
                                    disabled={isSavingCategory}
                                    onChange={(e) =>
                                      setCategoryEditLearn(e.target.checked)
                                    }
                                  />
                                  <span>
                                    次から同じ店をこのカテゴリにする
                                  </span>
                                </label>
                                <label className="checkbox-label">
                                  <input
                                    type="checkbox"
                                    checked={categoryEditBulkOther}
                                    disabled={isSavingCategory}
                                    onChange={(e) =>
                                      setCategoryEditBulkOther(e.target.checked)
                                    }
                                  />
                                  <span>
                                    過去の同じ店の「その他」もまとめて変える
                                  </span>
                                </label>
                              </div>
                            </div>
                          </td>
                        </tr>
                      )}
                      {isConfirming && (
                        <tr className="confirm-row">
                          <td colSpan={7}>
                            <div className="inline-confirm" role="alertdialog" aria-label="明細取り消しの確認">
                              <span className="inline-confirm-text">
                                「{item.shopName}」({formatYen(item.amount)})
                                を取り消しますか？
                              </span>
                              <div className="inline-confirm-actions">
                                <button
                                  type="button"
                                  className="button button-small button-danger"
                                  disabled={isDiscarding}
                                  onClick={() => handleConfirmDiscard(item.id)}
                                >
                                  {isDiscarding ? "取り消し中..." : "取り消す"}
                                </button>
                                <button
                                  type="button"
                                  className="button button-small button-secondary"
                                  disabled={isDiscarding}
                                  onClick={() => setConfirmDiscardId(null)}
                                >
                                  キャンセル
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
    </div>
  );
}
