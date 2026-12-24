import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  createCard,
  createLoan,
  listCardPresets,
  listCards,
  listCardSummaries,
  listLatestCardWithdrawalChecks,
  listLoans,
  setCardActive,
  setLoanActive,
  updateCard,
  updateLoan,
  type Card,
  type CardIssuer,
  type CardKind,
  type CardPreset,
  type CardSummary,
  type LoanKind,
  type LoanWithProgress,
  type WithdrawalCheckItem,
} from "../api";
import {
  formatBillingRuleLabel,
  formatCardIssuer,
  formatCardKind,
  formatDayOfMonth,
  formatErrorMessage,
  formatLoanKind,
  formatShiftNote,
  formatShortMonthDay,
  formatYen,
  todayDateString,
} from "../utils/format";

const DAY_OPTIONS: readonly number[] = [
  ...Array.from({ length: 30 }, (_, idx) => idx + 1),
  31,
];

const ISSUER_OPTIONS: readonly CardIssuer[] = [
  "RAKUTEN",
  "AMAZON_MASTERCARD",
  "JCB",
  "PAIDY",
  "ORICO",
  "OTHER",
];

type CardFormMode =
  | { kind: "closed" }
  | { kind: "create" }
  | { kind: "edit"; card: Card };

interface CardFormValues {
  issuer: CardIssuer;
  name: string;
  kind: CardKind;
  closingDay: string;
  paymentDay: string;
  paymentMonthOffset: string;
  last4: string;
  emailTrackingSince: string;
  bankWithdrawalKeyword: string;
  plannedCancel: boolean;
  memo: string;
}

type LoanFormMode =
  | { kind: "closed" }
  | { kind: "create" }
  | { kind: "edit"; loan: LoanWithProgress };

interface LoanFormValues {
  name: string;
  kind: LoanKind;
  cardId: string;
  totalAmount: string;
  monthlyAmount: string;
  paymentCount: string;
  firstPaymentOn: string;
  paymentDay: string;
  countAsExpense: boolean;
  memo: string;
}

function parsePositiveInt(raw: string): number | null {
  const cleaned = raw.trim().replaceAll(",", "");
  if (!/^\d+$/.test(cleaned)) {
    return null;
  }
  const value = Number(cleaned);
  if (!Number.isSafeInteger(value) || value <= 0) {
    return null;
  }
  return value;
}

function buildCardFormFromPreset(preset: CardPreset): CardFormValues {
  return {
    issuer: preset.issuer,
    name: preset.defaultName,
    kind: preset.kind,
    closingDay: String(preset.closingDay),
    paymentDay: String(preset.paymentDay),
    paymentMonthOffset: String(preset.paymentMonthOffset),
    last4: "",
    emailTrackingSince: "",
    bankWithdrawalKeyword: preset.defaultBankWithdrawalKeyword ?? "",
    plannedCancel: false,
    memo: "",
  };
}

export function CardsPage() {
  const [presets, setPresets] = useState<CardPreset[]>([]);
  const [allCards, setAllCards] = useState<Card[]>([]);
  const [cardSummaries, setCardSummaries] = useState<CardSummary[]>([]);
  const [latestWithdrawalChecks, setLatestWithdrawalChecks] = useState<
    WithdrawalCheckItem[]
  >([]);
  const [showInactiveCards, setShowInactiveCards] = useState<boolean>(false);

  const [loans, setLoans] = useState<LoanWithProgress[]>([]);
  const [showInactiveLoans, setShowInactiveLoans] = useState<boolean>(false);

  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);

  const [cardFormMode, setCardFormMode] = useState<CardFormMode>({
    kind: "closed",
  });
  const [cardForm, setCardForm] = useState<CardFormValues>({
    issuer: "RAKUTEN",
    name: "楽天カード",
    kind: "CREDIT",
    closingDay: "31",
    paymentDay: "27",
    paymentMonthOffset: "1",
    last4: "",
    emailTrackingSince: "",
    bankWithdrawalKeyword: "ラクテンカ-ド",
    plannedCancel: false,
    memo: "",
  });
  const [cardFormError, setCardFormError] = useState<string | null>(null);
  const [isSavingCard, setIsSavingCard] = useState<boolean>(false);

  const [loanFormMode, setLoanFormMode] = useState<LoanFormMode>({
    kind: "closed",
  });
  const [loanForm, setLoanForm] = useState<LoanFormValues>({
    name: "",
    kind: "LOAN",
    cardId: "",
    totalAmount: "",
    monthlyAmount: "",
    paymentCount: "12",
    firstPaymentOn: todayDateString(),
    paymentDay: "27",
    countAsExpense: true,
    memo: "",
  });
  const [loanFormError, setLoanFormError] = useState<string | null>(null);
  const [isSavingLoan, setIsSavingLoan] = useState<boolean>(false);

  const loadData = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const [presetList, cardsList, summariesList, loansList, withdrawalList] =
        await Promise.all([
          listCardPresets(),
          listCards(true),
          listCardSummaries(showInactiveCards),
          listLoans(showInactiveLoans),
          listLatestCardWithdrawalChecks(),
        ]);
      setPresets(presetList);
      setAllCards(cardsList);
      setCardSummaries(summariesList);
      setLoans(loansList);
      setLatestWithdrawalChecks(withdrawalList);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "カード・ローン情報の読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [showInactiveCards, showInactiveLoans]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const findPreset = (issuer: CardIssuer): CardPreset | undefined =>
    presets.find((p) => p.issuer === issuer);

  const openCreateCardForm = () => {
    setActionError(null);
    setCardFormError(null);
    const defaultPreset = findPreset("RAKUTEN");
    if (defaultPreset) {
      setCardForm(buildCardFormFromPreset(defaultPreset));
    } else {
      setCardForm({
        issuer: "RAKUTEN",
        name: "楽天カード",
        kind: "CREDIT",
        closingDay: "31",
        paymentDay: "27",
        paymentMonthOffset: "1",
        last4: "",
        emailTrackingSince: "",
        bankWithdrawalKeyword: "ラクテンカ-ド",
        plannedCancel: false,
        memo: "",
      });
    }
    setCardFormMode({ kind: "create" });
  };

  const openEditCardForm = (card: Card) => {
    setActionError(null);
    setCardFormError(null);
    setCardForm({
      issuer: card.issuer,
      name: card.name,
      kind: card.kind,
      closingDay: String(card.closingDay),
      paymentDay: String(card.paymentDay),
      paymentMonthOffset: String(card.paymentMonthOffset),
      last4: card.last4 ?? "",
      emailTrackingSince: card.emailTrackingSince ?? "",
      bankWithdrawalKeyword: card.bankWithdrawalKeyword ?? "",
      plannedCancel: card.plannedCancel,
      memo: card.memo ?? "",
    });
    setCardFormMode({ kind: "edit", card });
  };

  const handleIssuerChange = (nextIssuer: CardIssuer) => {
    const preset = findPreset(nextIssuer);
    if (!preset) {
      setCardForm((prev) => ({ ...prev, issuer: nextIssuer }));
      return;
    }

    if (cardFormMode.kind === "create") {
      const presetDefaultNames = new Set(presets.map((p) => p.defaultName));
      const presetDefaultKeywords = new Set(
        presets
          .map((p) => p.defaultBankWithdrawalKeyword ?? "")
          .filter((k) => k.length > 0),
      );
      setCardForm((prev) => {
        const shouldReplaceName =
          prev.name.trim().length === 0 || presetDefaultNames.has(prev.name);
        const shouldReplaceKeyword =
          prev.bankWithdrawalKeyword.trim().length === 0 ||
          presetDefaultKeywords.has(prev.bankWithdrawalKeyword);
        return {
          ...prev,
          issuer: nextIssuer,
          name: shouldReplaceName ? preset.defaultName : prev.name,
          kind: preset.kind,
          closingDay: String(preset.closingDay),
          paymentDay: String(preset.paymentDay),
          paymentMonthOffset: String(preset.paymentMonthOffset),
          bankWithdrawalKeyword: shouldReplaceKeyword
            ? (preset.defaultBankWithdrawalKeyword ?? "")
            : prev.bankWithdrawalKeyword,
        };
      });
    } else {
      setCardForm((prev) => ({ ...prev, issuer: nextIssuer }));
    }
  };

  const handleApplyPresetInEdit = () => {
    const preset = findPreset(cardForm.issuer);
    if (!preset) {
      return;
    }
    setCardForm((prev) => ({
      ...prev,
      kind: preset.kind,
      closingDay: String(preset.closingDay),
      paymentDay: String(preset.paymentDay),
      paymentMonthOffset: String(preset.paymentMonthOffset),
      bankWithdrawalKeyword: preset.defaultBankWithdrawalKeyword ?? "",
    }));
  };

  const handleSubmitCard = async (event: FormEvent) => {
    event.preventDefault();
    setCardFormError(null);

    const trimmedName = cardForm.name.trim();
    if (trimmedName.length === 0) {
      setCardFormError("カード名を入力してください。");
      return;
    }

    const trimmedLast4 = cardForm.last4.trim();
    if (trimmedLast4.length > 0 && !/^\d{4}$/.test(trimmedLast4)) {
      setCardFormError("カード下4桁は半角数字4桁で入力してください。");
      return;
    }

    const payload = {
      name: trimmedName,
      issuer: cardForm.issuer,
      kind: cardForm.kind,
      closingDay: Number(cardForm.closingDay),
      paymentDay: Number(cardForm.paymentDay),
      paymentMonthOffset: Number(cardForm.paymentMonthOffset),
      last4: trimmedLast4.length > 0 ? trimmedLast4 : null,
      emailTrackingSince:
        cardForm.emailTrackingSince.trim().length > 0
          ? cardForm.emailTrackingSince.trim()
          : null,
      bankWithdrawalKeyword:
        cardForm.bankWithdrawalKeyword.trim().length > 0
          ? cardForm.bankWithdrawalKeyword.trim()
          : null,
      plannedCancel: cardForm.plannedCancel,
      memo: cardForm.memo.trim().length > 0 ? cardForm.memo.trim() : null,
    };

    setIsSavingCard(true);
    try {
      if (cardFormMode.kind === "create") {
        await createCard(payload);
      } else if (cardFormMode.kind === "edit") {
        await updateCard({ id: cardFormMode.card.id, ...payload });
      }
      setCardFormMode({ kind: "closed" });
      await loadData();
    } catch (error: unknown) {
      setCardFormError(
        formatErrorMessage(error, "カードの保存に失敗しました。"),
      );
    } finally {
      setIsSavingCard(false);
    }
  };

  const handleToggleCardActive = async (card: Card) => {
    setActionError(null);
    try {
      await setCardActive(card.id, !card.isActive);
      await loadData();
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "カードの有効/無効の切り替えに失敗しました。"),
      );
    }
  };

  const openCreateLoanForm = () => {
    setActionError(null);
    setLoanFormError(null);
    setLoanForm({
      name: "",
      kind: "LOAN",
      cardId: "",
      totalAmount: "",
      monthlyAmount: "",
      paymentCount: "12",
      firstPaymentOn: todayDateString(),
      paymentDay: "27",
      countAsExpense: true,
      memo: "",
    });
    setLoanFormMode({ kind: "create" });
  };

  const openEditLoanForm = (item: LoanWithProgress) => {
    setActionError(null);
    setLoanFormError(null);
    setLoanForm({
      name: item.loan.name,
      kind: item.loan.kind,
      cardId: item.loan.cardId !== null ? String(item.loan.cardId) : "",
      totalAmount: String(item.loan.totalAmount),
      monthlyAmount: String(item.loan.monthlyAmount),
      paymentCount: String(item.loan.paymentCount),
      firstPaymentOn: item.loan.firstPaymentOn,
      paymentDay: String(item.loan.paymentDay),
      countAsExpense: item.loan.countAsExpense,
      memo: item.loan.memo ?? "",
    });
    setLoanFormMode({ kind: "edit", loan: item });
  };

  const handleLoanKindChange = (nextKind: LoanKind) => {
    setLoanForm((prev) => ({
      ...prev,
      kind: nextKind,
      countAsExpense: nextKind === "LOAN",
    }));
  };

  const handleSubmitLoan = async (event: FormEvent) => {
    event.preventDefault();
    setLoanFormError(null);

    const trimmedName = loanForm.name.trim();
    if (trimmedName.length === 0) {
      setLoanFormError("名称を入力してください。");
      return;
    }

    const totalAmount = parsePositiveInt(loanForm.totalAmount);
    if (totalAmount === null) {
      setLoanFormError("支払総額は 1 円以上の整数で入力してください。");
      return;
    }

    const monthlyAmount = parsePositiveInt(loanForm.monthlyAmount);
    if (monthlyAmount === null) {
      setLoanFormError("毎月の支払額は 1 円以上の整数で入力してください。");
      return;
    }

    const paymentCount = parsePositiveInt(loanForm.paymentCount);
    if (paymentCount === null || paymentCount > 600) {
      setLoanFormError("支払回数は 1〜600 回の整数で入力してください。");
      return;
    }

    const finalAmount = totalAmount - monthlyAmount * (paymentCount - 1);
    if (finalAmount <= 0) {
      setLoanFormError(
        "最終回の支払額が 0 円以下になります。支払総額・毎月の支払額・回数を見直してください。",
      );
      return;
    }
    if (finalAmount >= monthlyAmount * 2) {
      setLoanFormError(
        "最終回の支払額が毎月の支払額を大きく超えています。支払総額・毎月の支払額・回数を見直してください。",
      );
      return;
    }

    if (!loanForm.firstPaymentOn.trim()) {
      setLoanFormError("初回支払日を入力してください。");
      return;
    }

    const parsedCardId =
      loanForm.cardId === "" ? null : Number(loanForm.cardId);

    const payload = {
      name: trimmedName,
      cardId: parsedCardId,
      kind: loanForm.kind,
      totalAmount,
      monthlyAmount,
      firstPaymentOn: loanForm.firstPaymentOn,
      paymentCount,
      paymentDay: Number(loanForm.paymentDay),
      countAsExpense: loanForm.countAsExpense,
      memo: loanForm.memo.trim().length > 0 ? loanForm.memo.trim() : null,
    };

    setIsSavingLoan(true);
    try {
      if (loanFormMode.kind === "create") {
        await createLoan(payload);
      } else if (loanFormMode.kind === "edit") {
        await updateLoan({ id: loanFormMode.loan.loan.id, ...payload });
      }
      setLoanFormMode({ kind: "closed" });
      await loadData();
    } catch (error: unknown) {
      setLoanFormError(
        formatErrorMessage(error, "ローン・分割払いの保存に失敗しました。"),
      );
    } finally {
      setIsSavingLoan(false);
    }
  };

  const handleToggleLoanActive = async (item: LoanWithProgress) => {
    setActionError(null);
    try {
      await setLoanActive(item.loan.id, !item.loan.isActive);
      await loadData();
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(
          error,
          "ローン・分割払いの有効/無効の切り替えに失敗しました。",
        ),
      );
    }
  };

  const activeCards = allCards.filter((c) => c.isActive);
  const loanCardOptions: Card[] = (() => {
    if (loanFormMode.kind !== "edit" || loanFormMode.loan.loan.cardId === null) {
      return activeCards;
    }
    const currentId = loanFormMode.loan.loan.cardId;
    if (activeCards.some((c) => c.id === currentId)) {
      return activeCards;
    }
    const inactiveCurrent = allCards.find((c) => c.id === currentId);
    return inactiveCurrent ? [inactiveCurrent, ...activeCards] : activeCards;
  })();

  // ローン入力フォームの最終回プレビュー計算
  const finalAmountPreview = (() => {
    const total = parsePositiveInt(loanForm.totalAmount);
    const monthly = parsePositiveInt(loanForm.monthlyAmount);
    const count = parsePositiveInt(loanForm.paymentCount);
    if (total === null || monthly === null || count === null) {
      return null;
    }
    const finalAmount = total - monthly * (count - 1);
    const isInvalid = finalAmount <= 0 || finalAmount >= monthly * 2;
    return { finalAmount, isInvalid };
  })();

  return (
    <div className="page-stack">
      {loadError && (
        <p className="error-text form-error" role="alert">
          {loadError}
        </p>
      )}
      {actionError && (
        <p className="error-text form-error" role="alert">
          {actionError}
        </p>
      )}

      {/* カード一覧・フォーム */}
      <section className="panel" aria-label="カード一覧">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">カード一覧</h2>
            <p className="muted-text section-subnote">
              クレジット・あと払い・ローン会社の締め日と支払日、解約予定の残り支払いを管理します。
            </p>
          </div>
          <div className="toolbar-actions">
            <label className="checkbox-inline">
              <input
                type="checkbox"
                checked={showInactiveCards}
                onChange={(e) => setShowInactiveCards(e.target.checked)}
              />
              <span>無効も表示</span>
            </label>
            <button
              type="button"
              className="button button-primary"
              onClick={openCreateCardForm}
            >
              カードを追加
            </button>
          </div>
        </div>

        {cardFormMode.kind !== "closed" && (
          <form
            className="embedded-form"
            onSubmit={handleSubmitCard}
            noValidate
          >
            <div className="panel-header-row">
              <h3 className="sub-title">
                {cardFormMode.kind === "create"
                  ? "カードを追加"
                  : "カードを編集"}
              </h3>
              <button
                type="button"
                className="button button-ghost button-small"
                onClick={() => setCardFormMode({ kind: "closed" })}
              >
                閉じる
              </button>
            </div>

            <p className="info-banner">
              締め日・支払日はカード会社の会員ページで確かめてください。
            </p>

            <div className="form-grid">
              <div className="form-field">
                <label className="field-label" htmlFor="card-issuer">
                  カード会社 <span className="required-mark">*</span>
                </label>
                <div className="input-with-action">
                  <select
                    id="card-issuer"
                    className="select-input"
                    value={cardForm.issuer}
                    onChange={(e) =>
                      handleIssuerChange(e.target.value as CardIssuer)
                    }
                  >
                    {ISSUER_OPTIONS.map((issuer) => (
                      <option key={issuer} value={issuer}>
                        {formatCardIssuer(issuer)}
                      </option>
                    ))}
                  </select>
                  {cardFormMode.kind === "edit" && (
                    <button
                      type="button"
                      className="button button-secondary button-small"
                      onClick={handleApplyPresetInEdit}
                    >
                      初期値を適用
                    </button>
                  )}
                </div>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="card-name">
                  カード名 <span className="required-mark">*</span>
                </label>
                <input
                  id="card-name"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: 楽天カード"
                  value={cardForm.name}
                  onChange={(e) =>
                    setCardForm((prev) => ({ ...prev, name: e.target.value }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="card-kind">
                  種類 <span className="required-mark">*</span>
                </label>
                <select
                  id="card-kind"
                  className="select-input"
                  value={cardForm.kind}
                  onChange={(e) =>
                    setCardForm((prev) => ({
                      ...prev,
                      kind: e.target.value as CardKind,
                    }))
                  }
                >
                  <option value="CREDIT">クレジット</option>
                  <option value="BNPL">あと払い</option>
                  <option value="LOAN">ローン</option>
                </select>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="card-last4">
                  カード下4桁(任意)
                </label>
                <input
                  id="card-last4"
                  type="text"
                  inputMode="numeric"
                  maxLength={4}
                  className="text-input numeric-input"
                  placeholder="例: 1234"
                  value={cardForm.last4}
                  onChange={(e) =>
                    setCardForm((prev) => ({ ...prev, last4: e.target.value }))
                  }
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="card-closing-day">
                  締め日 <span className="required-mark">*</span>
                </label>
                <select
                  id="card-closing-day"
                  className="select-input"
                  value={cardForm.closingDay}
                  onChange={(e) =>
                    setCardForm((prev) => ({
                      ...prev,
                      closingDay: e.target.value,
                    }))
                  }
                >
                  {DAY_OPTIONS.map((day) => (
                    <option key={day} value={String(day)}>
                      {formatDayOfMonth(day)}
                    </option>
                  ))}
                </select>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="card-payment-offset">
                  支払月・支払日 <span className="required-mark">*</span>
                </label>
                <div className="split-inputs">
                  <select
                    id="card-payment-offset"
                    className="select-input"
                    aria-label="支払月"
                    value={cardForm.paymentMonthOffset}
                    onChange={(e) =>
                      setCardForm((prev) => ({
                        ...prev,
                        paymentMonthOffset: e.target.value,
                      }))
                    }
                  >
                    <option value="1">翌月</option>
                    <option value="2">翌々月</option>
                  </select>
                  <select
                    id="card-payment-day"
                    className="select-input"
                    aria-label="支払日"
                    value={cardForm.paymentDay}
                    onChange={(e) =>
                      setCardForm((prev) => ({
                        ...prev,
                        paymentDay: e.target.value,
                      }))
                    }
                  >
                    {DAY_OPTIONS.map((day) => (
                      <option key={day} value={String(day)}>
                        {formatDayOfMonth(day)}
                      </option>
                    ))}
                  </select>
                </div>
              </div>

              <div className="form-field form-field-full">
                <label
                  className="field-label"
                  htmlFor="card-email-tracking-since"
                >
                  利用通知メールを取り込み始めた日(任意)
                </label>
                <div className="input-with-action">
                  <input
                    id="card-email-tracking-since"
                    type="date"
                    className="text-input"
                    value={cardForm.emailTrackingSince}
                    onChange={(e) =>
                      setCardForm((prev) => ({
                        ...prev,
                        emailTrackingSince: e.target.value,
                      }))
                    }
                  />
                  {cardForm.emailTrackingSince && (
                    <button
                      type="button"
                      className="button button-secondary button-small"
                      onClick={() =>
                        setCardForm((prev) => ({
                          ...prev,
                          emailTrackingSince: "",
                        }))
                      }
                    >
                      クリア
                    </button>
                  )}
                </div>
                <span className="field-help">
                  この日以降の利用で、メールが届いていないCSV明細を「要確認」にします。空欄ならメールでは追っていないカードとして扱います。
                </span>
              </div>

              <div className="form-field form-field-full">
                <label
                  className="field-label"
                  htmlFor="card-bank-withdrawal-keyword"
                >
                  ゆうちょの出金の内容に含まれる文字(任意)
                </label>
                <input
                  id="card-bank-withdrawal-keyword"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: ラクテンカ-ド / ミツイスミトモカ-ド / ジエ-シ-ビ-"
                  value={cardForm.bankWithdrawalKeyword}
                  onChange={(e) =>
                    setCardForm((prev) => ({
                      ...prev,
                      bankWithdrawalKeyword: e.target.value,
                    }))
                  }
                />
                <span className="field-help">
                  ゆうちょ明細CSVの出金行と過去の請求額を照らし合わせるための文字です(半角カナ・長音・小書き文字の揺れは自動で吸収します)。
                </span>
              </div>

              <div className="form-field form-field-full">
                <label className="checkbox-inline">
                  <input
                    type="checkbox"
                    checked={cardForm.plannedCancel}
                    onChange={(e) =>
                      setCardForm((prev) => ({
                        ...prev,
                        plannedCancel: e.target.checked,
                      }))
                    }
                  />
                  <span>解約予定のカードとして印をつける</span>
                </label>
              </div>

              <div className="form-field form-field-full">
                <label className="field-label" htmlFor="card-memo">
                  メモ(任意)
                </label>
                <textarea
                  id="card-memo"
                  className="textarea-input"
                  rows={2}
                  maxLength={500}
                  placeholder="解約の目安や引き落とし口座などのメモ"
                  value={cardForm.memo}
                  onChange={(e) =>
                    setCardForm((prev) => ({ ...prev, memo: e.target.value }))
                  }
                />
              </div>
            </div>

            {cardFormError && (
              <p className="error-text form-error" role="alert">
                {cardFormError}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={isSavingCard}
              >
                {isSavingCard
                  ? "保存中..."
                  : cardFormMode.kind === "create"
                    ? "追加する"
                    : "変更を保存"}
              </button>
              <button
                type="button"
                className="button button-secondary"
                disabled={isSavingCard}
                onClick={() => setCardFormMode({ kind: "closed" })}
              >
                キャンセル
              </button>
            </div>
          </form>
        )}

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : cardSummaries.length === 0 ? (
          <p className="muted-text">
            登録されているカードはまだありません。「カードを追加」から登録してください。
          </p>
        ) : (
          <ul className="card-list">
            {cardSummaries.map(({ card, nextBilling, remaining }) => (
              <li
                key={card.id}
                className={
                  card.isActive
                    ? "card-summary-item"
                    : "card-summary-item is-inactive"
                }
              >
                <div className="card-summary-header">
                  <div className="card-summary-title-group">
                    <span className="card-summary-name">{card.name}</span>
                    {card.last4 && (
                      <span className="card-last4">****{card.last4}</span>
                    )}
                    <span className="badge badge-neutral">
                      {formatCardKind(card.kind)}
                    </span>
                    {card.plannedCancel && (
                      <span className="badge badge-warning">解約予定</span>
                    )}
                    {!card.isActive && (
                      <span className="badge badge-muted">無効</span>
                    )}
                  </div>
                  <div className="row-actions">
                    <button
                      type="button"
                      className="button button-small button-secondary"
                      onClick={() => openEditCardForm(card)}
                    >
                      編集
                    </button>
                    <button
                      type="button"
                      className="button button-small button-ghost"
                      onClick={() => handleToggleCardActive(card)}
                    >
                      {card.isActive ? "無効にする" : "有効にする"}
                    </button>
                  </div>
                </div>

                <p className="card-rule-line">
                  {formatCardIssuer(card.issuer)} ・{" "}
                  {formatBillingRuleLabel(
                    card.closingDay,
                    card.paymentDay,
                    card.paymentMonthOffset,
                  )}
                  {card.emailTrackingSince
                    ? ` ・ メール追跡開始: ${card.emailTrackingSince}`
                    : " ・ メール追跡なし"}
                  {card.bankWithdrawalKeyword
                    ? ` ・ 引き落とし文字: ${card.bankWithdrawalKeyword}`
                    : " ・ 引き落とし文字未設定"}
                </p>

                {(() => {
                  const check = latestWithdrawalChecks.find(
                    (c) => c.cardId === card.id,
                  );
                  if (!check) {
                    return null;
                  }
                  if (check.status === "MATCHED") {
                    return (
                      <div className="withdrawal-check-bar withdrawal-check-matched">
                        <span className="badge badge-accent">一致</span>
                        <span>
                          直近の引き落とし確認 ({check.actualPaymentOn}):{" "}
                          {formatYen(check.expectedAmount)} 問題なし
                          {check.actualTransactedOn &&
                          check.actualTransactedOn !== check.actualPaymentOn
                            ? ` (実際 ${check.actualTransactedOn})`
                            : ""}
                        </span>
                      </div>
                    );
                  }
                  if (check.status === "AMOUNT_MISMATCH") {
                    return (
                      <div className="withdrawal-check-bar withdrawal-check-warning">
                        <span className="badge badge-warning">金額違い</span>
                        <span>
                          直近の引き落とし確認 ({check.actualPaymentOn}): 計算{" "}
                          {formatYen(check.expectedAmount)} / 実際{" "}
                          {formatYen(check.actualAmount ?? 0)}
                        </span>
                      </div>
                    );
                  }
                  return (
                    <div className="withdrawal-check-bar withdrawal-check-warning">
                      <span className="badge badge-warning">見つからない</span>
                      <span>
                        直近の引き落とし確認 ({check.actualPaymentOn}):
                        引き落としが見つかりません (計算{" "}
                        {formatYen(check.expectedAmount)})
                      </span>
                    </div>
                  );
                })()}

                <div className="card-metrics-grid">
                  <div className="card-metric">
                    <span className="card-metric-label">次の支払日</span>
                    <span className="card-metric-value">
                      {nextBilling.cycle.actualPaymentOn}
                    </span>
                    {nextBilling.cycle.isShifted && (
                      <span className="shift-note">
                        {formatShiftNote(
                          nextBilling.cycle.scheduledPaymentOn,
                          nextBilling.cycle.actualPaymentOn,
                        )}
                      </span>
                    )}
                    <span className="card-metric-sub">
                      {formatShortMonthDay(nextBilling.cycle.periodStart)}〜
                      {formatShortMonthDay(nextBilling.cycle.periodEnd)} 利用分
                    </span>
                  </div>

                  <div className="card-metric">
                    <span className="card-metric-label">次の支払額</span>
                    <span className="card-metric-value">
                      {formatYen(nextBilling.billedAmount)}
                    </span>
                    {nextBilling.needsReviewAmount > 0 && (
                      <span className="warning-note">
                        要確認 {formatYen(nextBilling.needsReviewAmount)}
                      </span>
                    )}
                  </div>

                  <div className="card-metric">
                    <span className="card-metric-label">残りの支払い</span>
                    <span className="card-metric-value">
                      {formatYen(remaining.totalRemainingAmount)}
                    </span>
                    {remaining.remainingLoanAmount > 0 && (
                      <span className="card-metric-sub">
                        請求 {formatYen(remaining.remainingBilledAmount)} /
                        ローン・分割 {formatYen(remaining.remainingLoanAmount)}
                      </span>
                    )}
                    {remaining.remainingNeedsReviewAmount > 0 && (
                      <span className="warning-note">
                        要確認 {formatYen(remaining.remainingNeedsReviewAmount)}
                      </span>
                    )}
                  </div>

                  <div className="card-metric">
                    <span className="card-metric-label">最後の支払日</span>
                    <span className="card-metric-value">
                      {remaining.lastPaymentOn ?? "なし"}
                    </span>
                    {card.plannedCancel &&
                      remaining.totalRemainingAmount === 0 && (
                        <span className="ok-note">
                          残り支払いなし(解約の目安)
                        </span>
                      )}
                  </div>
                </div>

                {card.memo && <p className="card-memo">{card.memo}</p>}
              </li>
            ))}
          </ul>
        )}
      </section>

      {/* ローン・分割払い一覧・フォーム */}
      <section className="panel" aria-label="ローン・分割払い">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">ローン・分割払い</h2>
            <p className="muted-text section-subnote">
              基準日(今日)以前の支払日は支払済みとして残額と完済予定日を計算します。
            </p>
          </div>
          <div className="toolbar-actions">
            <label className="checkbox-inline">
              <input
                type="checkbox"
                checked={showInactiveLoans}
                onChange={(e) => setShowInactiveLoans(e.target.checked)}
              />
              <span>無効も表示</span>
            </label>
            <button
              type="button"
              className="button button-primary"
              onClick={openCreateLoanForm}
            >
              ローン・分割を追加
            </button>
          </div>
        </div>

        {loanFormMode.kind !== "closed" && (
          <form
            className="embedded-form"
            onSubmit={handleSubmitLoan}
            noValidate
          >
            <div className="panel-header-row">
              <h3 className="sub-title">
                {loanFormMode.kind === "create"
                  ? "ローン・分割を追加"
                  : "ローン・分割を編集"}
              </h3>
              <button
                type="button"
                className="button button-ghost button-small"
                onClick={() => setLoanFormMode({ kind: "closed" })}
              >
                閉じる
              </button>
            </div>

            <div className="form-grid">
              <div className="form-field">
                <label className="field-label" htmlFor="loan-name">
                  名称 <span className="required-mark">*</span>
                </label>
                <input
                  id="loan-name"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: 運転免許ローン / パソコン3回払い"
                  value={loanForm.name}
                  onChange={(e) =>
                    setLoanForm((prev) => ({ ...prev, name: e.target.value }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-kind">
                  種別 <span className="required-mark">*</span>
                </label>
                <select
                  id="loan-kind"
                  className="select-input"
                  value={loanForm.kind}
                  onChange={(e) =>
                    handleLoanKindChange(e.target.value as LoanKind)
                  }
                >
                  <option value="LOAN">ローン(毎月の返済を支出に数える)</option>
                  <option value="INSTALLMENT">
                    分割払い(買い物は計上済みのため数えない)
                  </option>
                </select>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-card">
                  紐づくカード・会社(任意)
                </label>
                <select
                  id="loan-card"
                  className="select-input"
                  value={loanForm.cardId}
                  onChange={(e) =>
                    setLoanForm((prev) => ({ ...prev, cardId: e.target.value }))
                  }
                >
                  <option value="">なし</option>
                  {loanCardOptions.map((c) => (
                    <option key={c.id} value={String(c.id)}>
                      {c.isActive ? c.name : `${c.name} (無効)`}
                    </option>
                  ))}
                </select>
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-total">
                  支払総額(円) <span className="required-mark">*</span>
                </label>
                <input
                  id="loan-total"
                  type="text"
                  inputMode="numeric"
                  className="text-input numeric-input"
                  placeholder="例: 300000"
                  value={loanForm.totalAmount}
                  onChange={(e) =>
                    setLoanForm((prev) => ({
                      ...prev,
                      totalAmount: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-monthly">
                  毎月の支払額(円) <span className="required-mark">*</span>
                </label>
                <input
                  id="loan-monthly"
                  type="text"
                  inputMode="numeric"
                  className="text-input numeric-input"
                  placeholder="例: 25000"
                  value={loanForm.monthlyAmount}
                  onChange={(e) =>
                    setLoanForm((prev) => ({
                      ...prev,
                      monthlyAmount: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-count">
                  支払回数 <span className="required-mark">*</span>
                </label>
                <input
                  id="loan-count"
                  type="text"
                  inputMode="numeric"
                  className="text-input numeric-input"
                  placeholder="例: 12"
                  value={loanForm.paymentCount}
                  onChange={(e) =>
                    setLoanForm((prev) => ({
                      ...prev,
                      paymentCount: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-first-date">
                  初回支払日(土日祝は翌平日に自動調整){" "}
                  <span className="required-mark">*</span>
                </label>
                <input
                  id="loan-first-date"
                  type="date"
                  className="text-input"
                  value={loanForm.firstPaymentOn}
                  onChange={(e) =>
                    setLoanForm((prev) => ({
                      ...prev,
                      firstPaymentOn: e.target.value,
                    }))
                  }
                  required
                />
              </div>

              <div className="form-field">
                <label className="field-label" htmlFor="loan-payment-day">
                  毎月の支払日 <span className="required-mark">*</span>
                </label>
                <select
                  id="loan-payment-day"
                  className="select-input"
                  value={loanForm.paymentDay}
                  onChange={(e) =>
                    setLoanForm((prev) => ({
                      ...prev,
                      paymentDay: e.target.value,
                    }))
                  }
                >
                  {DAY_OPTIONS.map((day) => (
                    <option key={day} value={String(day)}>
                      {formatDayOfMonth(day)}
                    </option>
                  ))}
                </select>
              </div>

              {finalAmountPreview && (
                <div className="form-field form-field-full">
                  <p
                    className={
                      finalAmountPreview.isInvalid
                        ? "error-text"
                        : "muted-text"
                    }
                  >
                    最終回の支払額(端数調整):{" "}
                    <strong>
                      {formatYen(finalAmountPreview.finalAmount)}
                    </strong>
                    {finalAmountPreview.isInvalid &&
                      " (総額・月額・回数を見直してください)"}
                  </p>
                </div>
              )}

              <div className="form-field form-field-full">
                <label
                  className="field-label"
                  htmlFor="card-email-tracking-since"
                >
                  利用通知メールを取り込み始めた日(任意)
                </label>
                <div className="input-with-action">
                  <input
                    id="card-email-tracking-since"
                    type="date"
                    className="text-input"
                    value={cardForm.emailTrackingSince}
                    onChange={(e) =>
                      setCardForm((prev) => ({
                        ...prev,
                        emailTrackingSince: e.target.value,
                      }))
                    }
                  />
                  {cardForm.emailTrackingSince && (
                    <button
                      type="button"
                      className="button button-secondary button-small"
                      onClick={() =>
                        setCardForm((prev) => ({
                          ...prev,
                          emailTrackingSince: "",
                        }))
                      }
                    >
                      クリア
                    </button>
                  )}
                </div>
                <span className="field-help">
                  この日以降の利用で、メールが届いていないCSV明細を「要確認」にします。空欄ならメールでは追っていないカードとして扱います。
                </span>
              </div>

              <div className="form-field form-field-full">
                <label
                  className="field-label"
                  htmlFor="card-bank-withdrawal-keyword"
                >
                  ゆうちょの出金の内容に含まれる文字(任意)
                </label>
                <input
                  id="card-bank-withdrawal-keyword"
                  type="text"
                  className="text-input"
                  maxLength={100}
                  placeholder="例: ラクテンカ-ド / ミツイスミトモカ-ド / ジエ-シ-ビ-"
                  value={cardForm.bankWithdrawalKeyword}
                  onChange={(e) =>
                    setCardForm((prev) => ({
                      ...prev,
                      bankWithdrawalKeyword: e.target.value,
                    }))
                  }
                />
                <span className="field-help">
                  ゆうちょ明細CSVの出金行と過去の請求額を照らし合わせるための文字です(半角カナ・長音・小書き文字の揺れは自動で吸収します)。
                </span>
              </div>

              <div className="form-field form-field-full">
                <label className="checkbox-inline">
                  <input
                    type="checkbox"
                    checked={loanForm.countAsExpense}
                    onChange={(e) =>
                      setLoanForm((prev) => ({
                        ...prev,
                        countAsExpense: e.target.checked,
                      }))
                    }
                  />
                  <span>毎月の返済を支出として数える</span>
                </label>
              </div>

              <div className="form-field form-field-full">
                <label className="field-label" htmlFor="loan-memo">
                  メモ(任意)
                </label>
                <textarea
                  id="loan-memo"
                  className="textarea-input"
                  rows={2}
                  maxLength={500}
                  value={loanForm.memo}
                  onChange={(e) =>
                    setLoanForm((prev) => ({ ...prev, memo: e.target.value }))
                  }
                />
              </div>
            </div>

            {loanFormError && (
              <p className="error-text form-error" role="alert">
                {loanFormError}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={isSavingLoan}
              >
                {isSavingLoan
                  ? "保存中..."
                  : loanFormMode.kind === "create"
                    ? "追加する"
                    : "変更を保存"}
              </button>
              <button
                type="button"
                className="button button-secondary"
                disabled={isSavingLoan}
                onClick={() => setLoanFormMode({ kind: "closed" })}
              >
                キャンセル
              </button>
            </div>
          </form>
        )}

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : loans.length === 0 ? (
          <p className="muted-text">
            登録されているローン・分割払いはありません。
          </p>
        ) : (
          <ul className="card-list">
            {loans.map((item) => {
              const { loan } = item;
              const percent = Math.round(
                (item.paidCount / Math.max(loan.paymentCount, 1)) * 100,
              );
              return (
                <li
                  key={loan.id}
                  className={
                    loan.isActive
                      ? "card-summary-item"
                      : "card-summary-item is-inactive"
                  }
                >
                  <div className="card-summary-header">
                    <div className="card-summary-title-group">
                      <span className="card-summary-name">{loan.name}</span>
                      <span className="badge badge-neutral">
                        {formatLoanKind(loan.kind)}
                      </span>
                      {loan.cardName && (
                        <span className="badge badge-accent">
                          {loan.cardName}
                        </span>
                      )}
                      {!loan.countAsExpense && (
                        <span className="badge badge-muted">支出計上なし</span>
                      )}
                      {!loan.isActive && (
                        <span className="badge badge-muted">無効</span>
                      )}
                    </div>
                    <div className="row-actions">
                      <button
                        type="button"
                        className="button button-small button-secondary"
                        onClick={() => openEditLoanForm(item)}
                      >
                        編集
                      </button>
                      <button
                        type="button"
                        className="button button-small button-ghost"
                        onClick={() => handleToggleLoanActive(item)}
                      >
                        {loan.isActive ? "無効にする" : "有効にする"}
                      </button>
                    </div>
                  </div>

                  <div className="loan-progress-block">
                    <div className="loan-progress-header">
                      <span className="loan-progress-count">
                        支払済み {item.paidCount}回 / 全{loan.paymentCount}回 (
                        {percent}%)
                      </span>
                      <span className="muted-text">
                        毎月{formatDayOfMonth(loan.paymentDay)}払い ・ 月額{" "}
                        {formatYen(loan.monthlyAmount)}
                        {loan.finalAmount !== loan.monthlyAmount &&
                          ` (最終回 ${formatYen(loan.finalAmount)})`}
                      </span>
                    </div>
                    <progress
                      className="loan-progress-bar"
                      value={item.paidCount}
                      max={loan.paymentCount}
                      aria-label={`${loan.name}の返済進捗`}
                    />
                  </div>

                  <div className="card-metrics-grid">
                    <div className="card-metric">
                      <span className="card-metric-label">残額</span>
                      <span className="card-metric-value">
                        {formatYen(item.remainingAmount)}
                      </span>
                      <span className="card-metric-sub">
                        総額 {formatYen(loan.totalAmount)} (済{" "}
                        {formatYen(item.paidAmount)})
                      </span>
                    </div>

                    <div className="card-metric">
                      <span className="card-metric-label">完済予定日</span>
                      <span className="card-metric-value">
                        {item.finalPaymentOn}
                      </span>
                      {item.remainingCount === 0 && (
                        <span className="ok-note">完済済み</span>
                      )}
                    </div>

                    <div className="card-metric">
                      <span className="card-metric-label">次回支払</span>
                      <span className="card-metric-value">
                        {item.nextActualPaymentOn ?? "なし"}
                      </span>
                      {item.nextPaymentIsShifted &&
                        item.nextScheduledPaymentOn &&
                        item.nextActualPaymentOn && (
                          <span className="shift-note">
                            {formatShiftNote(
                              item.nextScheduledPaymentOn,
                              item.nextActualPaymentOn,
                            )}
                          </span>
                        )}
                      {item.nextPaymentAmount !== null && (
                        <span className="card-metric-sub">
                          {formatYen(item.nextPaymentAmount)}
                        </span>
                      )}
                    </div>
                  </div>

                  {loan.memo && <p className="card-memo">{loan.memo}</p>}
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
