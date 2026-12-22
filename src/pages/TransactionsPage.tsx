import { Fragment, useCallback, useEffect, useState, type FormEvent } from "react";
import {
  createManualExpense,
  discardExpense,
  getMonthlyExpenseTotal,
  listCards,
  listCategories,
  listMonthlyExpenses,
  updateManualExpense,
  type Card,
  type Category,
  type Expense,
  type MonthlyExpenses,
  type PaymentMethod,
} from "../api";
import { ColorDot } from "../components/ColorDot";
import {
  currentYearMonth,
  formatErrorMessage,
  formatPaymentMethod,
  formatYearMonth,
  formatYen,
  shiftYearMonth,
  todayDateString,
  type YearMonth,
} from "../utils/format";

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

export function TransactionsPage() {
  const [yearMonth, setYearMonth] = useState<YearMonth>(currentYearMonth);
  const [selectedCategoryId, setSelectedCategoryId] = useState<string>("");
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

  const [confirmDiscardId, setConfirmDiscardId] = useState<number | null>(null);
  const [discardError, setDiscardError] = useState<string | null>(null);
  const [isDiscarding, setIsDiscarding] = useState<boolean>(false);

  const activeExpenseCategories = categories.filter((c) => c.isActive);
  const activeCards = cards.filter((c) => c.isActive);
  const filterCategoryId =
    selectedCategoryId === "" ? null : Number(selectedCategoryId);

  const loadData = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const [allExpenseCategories, allCards, monthly, overallTotal] =
        await Promise.all([
          listCategories({ kind: "EXPENSE", includeInactive: true }),
          listCards(true),
          listMonthlyExpenses(yearMonth.year, yearMonth.month, filterCategoryId),
          filterCategoryId === null
            ? Promise.resolve<number | null>(null)
            : getMonthlyExpenseTotal(yearMonth.year, yearMonth.month),
        ]);

      setCategories(allExpenseCategories);
      setCards(allCards);
      setMonthlyData(monthly);
      setMonthOverallTotal(overallTotal ?? monthly.totalAmount);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "明細の読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [yearMonth.year, yearMonth.month, filterCategoryId]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const openCreateForm = () => {
    setConfirmDiscardId(null);
    setDiscardError(null);
    setFormError(null);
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
    setFormError(null);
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
              className="button button-primary"
              onClick={openCreateForm}
              disabled={activeExpenseCategories.length === 0}
            >
              支出を追加
            </button>
          </div>
        </div>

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
                  onChange={(e) =>
                    setFormValues((prev) => ({
                      ...prev,
                      categoryId: e.target.value,
                    }))
                  }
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
                  const canEdit = item.source === "MANUAL";
                  return (
                    <Fragment key={item.id}>
                      <tr>
                        <td className="col-date">{item.usedOn}</td>
                        <td>
                          <div className="shop-cell">
                            <span className="shop-name">{item.shopName}</span>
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
                            {canEdit && (
                              <button
                                type="button"
                                className="button button-small button-secondary"
                                onClick={() => openEditForm(item)}
                              >
                                編集
                              </button>
                            )}
                            <button
                              type="button"
                              className="button button-small button-danger-outline"
                              onClick={() => {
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
                      {isConfirming && (
                        <tr className="confirm-row">
                          <td colSpan={6}>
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
