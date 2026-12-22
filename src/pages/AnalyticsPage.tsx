import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ensurePlannedIncomes,
  getCategoryBreakdown,
  getMonthlyBalanceSummary,
  getMonthlyTrend,
  getPaymentMethodBreakdown,
  getSmallExpenseSummary,
  type CategoryBreakdown,
  type CategoryBreakdownItem,
  type MonthlyBalanceSummary,
  type MonthlyTrendPoint,
  type PaymentMethodBreakdown,
  type SmallExpenseSummary,
} from "../api";
import {
  ChartViewToggle,
  HorizontalSingleBarChart,
  MonthlyBalanceLineChart,
  MonthlyIncomeExpenseChart,
  type SingleBarDatum,
} from "../components/AnalyticsCharts";
import { AnnualSummaryTab } from "../components/AnnualSummaryTab";
import { ColorDot } from "../components/ColorDot";
import {
  currentYearMonth,
  formatErrorMessage,
  formatPercent,
  formatSignedPercent,
  formatSignedYen,
  formatYearMonth,
  formatYen,
  shiftYearMonth,
  type YearMonth,
} from "../utils/format";

interface AnalyticsPageProps {
  csvDetectedSeq: number;
  emailSyncedSeq: number;
  onOpenCategoryTransactions: (yearMonth: YearMonth, categoryId: number) => void;
  onNavigateReview: () => void;
  onNavigateRecurring: () => void;
  onNavigateSettings: () => void;
}

type AnalyticsTab = "monthly" | "annual";
type TrendSpan = 6 | 12;
type MomSortMode = "amount_desc" | "rate_desc" | "rate_asc";

interface DeltaDisplay {
  text: string;
  toneClass: string;
}

/**
 * 前月比の表示テキストと良し悪しクラスを作る。
 *
 * 色だけに頼らず ▲/▼ と「増」「減」の文字でも向きを示す。
 */
function buildDeltaDisplay(
  diff: number,
  rate: number | null,
  previousAmount: number,
  higherIsGood: boolean,
): DeltaDisplay {
  if (diff === 0) {
    return {
      text: "前月と同額",
      toneClass: "delta-neutral",
    };
  }

  const isIncrease = diff > 0;
  const arrow = isIncrease ? "▲" : "▼";
  const directionWord = isIncrease ? "増" : "減";
  const isGood = isIncrease ? higherIsGood : !higherIsGood;
  const toneClass = isGood ? "delta-good" : "delta-bad";

  const rateText =
    rate !== null
      ? ` (${formatSignedPercent(rate)})`
      : previousAmount === 0
        ? " (前月 ¥0)"
        : "";

  return {
    text: `${arrow} ${formatSignedYen(diff)}${rateText} ${directionWord}`,
    toneClass,
  };
}

export function AnalyticsPage({
  csvDetectedSeq,
  emailSyncedSeq,
  onOpenCategoryTransactions,
  onNavigateReview,
  onNavigateRecurring,
  onNavigateSettings,
}: AnalyticsPageProps) {
  const [activeTab, setActiveTab] = useState<AnalyticsTab>("monthly");
  const [yearMonth, setYearMonth] = useState<YearMonth>(currentYearMonth);
  const [trendSpan, setTrendSpan] = useState<TrendSpan>(6);

  const [summary, setSummary] = useState<MonthlyBalanceSummary | null>(null);
  const [trend, setTrend] = useState<MonthlyTrendPoint[]>([]);
  const [categoryBreakdown, setCategoryBreakdown] =
    useState<CategoryBreakdown | null>(null);
  const [paymentBreakdown, setPaymentBreakdown] =
    useState<PaymentMethodBreakdown | null>(null);
  const [smallExpense, setSmallExpense] = useState<SmallExpenseSummary | null>(
    null,
  );

  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  // 各グラフの「表で見る」切り替え状態
  const [showIncomeExpenseTable, setShowIncomeExpenseTable] =
    useState<boolean>(false);
  const [showBalanceTable, setShowBalanceTable] = useState<boolean>(false);
  const [showCategoryTable, setShowCategoryTable] = useState<boolean>(false);
  const [showPaymentMethodTable, setShowPaymentMethodTable] =
    useState<boolean>(false);

  // 前月比テーブルの並び替え状態
  const [momSortMode, setMomSortMode] = useState<MomSortMode>("amount_desc");

  const loadAnalytics = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      // 定期収入の予定が未生成なら先に揃えておく
      await ensurePlannedIncomes();
      const [
        summaryData,
        trendData,
        categoryData,
        paymentData,
        smallExpenseData,
      ] = await Promise.all([
        getMonthlyBalanceSummary(yearMonth.year, yearMonth.month),
        getMonthlyTrend(yearMonth.year, yearMonth.month, trendSpan),
        getCategoryBreakdown(yearMonth.year, yearMonth.month),
        getPaymentMethodBreakdown(yearMonth.year, yearMonth.month),
        getSmallExpenseSummary(yearMonth.year, yearMonth.month),
      ]);

      setSummary(summaryData);
      setTrend(trendData);
      setCategoryBreakdown(categoryData);
      setPaymentBreakdown(paymentData);
      setSmallExpense(smallExpenseData);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "分析データの読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [yearMonth.year, yearMonth.month, trendSpan]);

  useEffect(() => {
    void loadAnalytics();
  }, [loadAnalytics, csvDetectedSeq, emailSyncedSeq]);

  const currentMonthCategories = useMemo(
    () =>
      (categoryBreakdown?.items ?? []).filter((item) => item.amount > 0),
    [categoryBreakdown],
  );

  const categoryBarData: SingleBarDatum[] = useMemo(
    () =>
      currentMonthCategories.map((item) => ({
        key:
          item.categoryId !== null
            ? `cat-${item.categoryId}`
            : `cat-name-${item.categoryName}`,
        label: item.categoryName,
        amount: item.amount,
        share: item.share,
        dotColor: item.categoryColor,
        confirmedAmount: item.confirmedAmount,
        provisionalAmount: item.provisionalAmount,
        loanAmount: item.loanAmount,
        clickable: item.categoryId !== null,
      })),
    [currentMonthCategories],
  );

  const paymentBarData: SingleBarDatum[] = useMemo(
    () =>
      (paymentBreakdown?.items ?? []).map((item) => ({
        key: item.key,
        label: item.label,
        amount: item.amount,
        share: item.share,
        confirmedAmount: item.confirmedAmount,
        provisionalAmount: item.provisionalAmount,
        loanAmount: item.loanAmount,
        count: item.count,
        clickable: false,
      })),
    [paymentBreakdown],
  );

  const sortedMomItems: CategoryBreakdownItem[] = useMemo(() => {
    const items = [...(categoryBreakdown?.items ?? [])];
    if (momSortMode === "amount_desc") {
      return items;
    }
    return items.sort((a, b) => {
      if (a.changeRate === null && b.changeRate === null) {
        return b.amount - a.amount;
      }
      if (a.changeRate === null) {
        return 1;
      }
      if (b.changeRate === null) {
        return -1;
      }
      return momSortMode === "rate_desc"
        ? b.changeRate - a.changeRate
        : a.changeRate - b.changeRate;
    });
  }, [categoryBreakdown, momSortMode]);

  const handleSelectCategoryBar = (datum: SingleBarDatum) => {
    const match = currentMonthCategories.find(
      (item) =>
        (item.categoryId !== null
          ? `cat-${item.categoryId}`
          : `cat-name-${item.categoryName}`) === datum.key,
    );
    if (match && match.categoryId !== null) {
      onOpenCategoryTransactions(yearMonth, match.categoryId);
    }
  };

  const handleCycleRateSort = () => {
    setMomSortMode((prev) => {
      if (prev === "rate_desc") {
        return "rate_asc";
      }
      if (prev === "rate_asc") {
        return "amount_desc";
      }
      return "rate_desc";
    });
  };

  const todayYm = currentYearMonth();
  const isCurrentMonth =
    yearMonth.year === todayYm.year && yearMonth.month === todayYm.month;

  const incomeDelta = summary
    ? buildDeltaDisplay(
        summary.incomeDiff,
        summary.incomeChangeRate,
        summary.previous.totalIncome,
        true,
      )
    : null;
  const expenseDelta = summary
    ? buildDeltaDisplay(
        summary.expenseDiff,
        summary.expenseChangeRate,
        summary.previous.totalExpense,
        false,
      )
    : null;
  const balanceDelta = summary
    ? buildDeltaDisplay(
        summary.balanceDiff,
        summary.balanceChangeRate,
        summary.previous.balance,
        true,
      )
    : null;

  return (
    <div className="page-stack">
      {/* タブ切り替え: 月次分析 / 年間まとめ */}
      <div className="analytics-mode-tabs" role="tablist" aria-label="分析の表示切り替え">
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "monthly"}
          className={
            activeTab === "monthly" ? "tab-button is-active" : "tab-button"
          }
          onClick={() => setActiveTab("monthly")}
        >
          月次分析
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeTab === "annual"}
          className={
            activeTab === "annual" ? "tab-button is-active" : "tab-button"
          }
          onClick={() => setActiveTab("annual")}
        >
          年間まとめ
        </button>
      </div>

      {activeTab === "annual" ? (
        <AnnualSummaryTab
          csvDetectedSeq={csvDetectedSeq}
          emailSyncedSeq={emailSyncedSeq}
          onNavigateReview={onNavigateReview}
          onNavigateRecurring={onNavigateRecurring}
        />
      ) : (
        <>
      {/* 期間の切り替え: 月選択と 6か月/12か月 を1行にまとめる */}
      <section className="panel analytics-period-bar" aria-label="期間の切り替え">
        <div className="month-switcher">
          <button
            type="button"
            className="button button-secondary button-small"
            onClick={() => setYearMonth((prev) => shiftYearMonth(prev, -1))}
          >
            前月
          </button>
          <span className="month-label">{formatYearMonth(yearMonth)}</span>
          <button
            type="button"
            className="button button-secondary button-small"
            onClick={() => setYearMonth((prev) => shiftYearMonth(prev, 1))}
          >
            翌月
          </button>
          {!isCurrentMonth && (
            <button
              type="button"
              className="button button-ghost button-small"
              onClick={() => setYearMonth(currentYearMonth())}
            >
              今月へ
            </button>
          )}
        </div>

        <div className="analytics-span-group">
          <span className="field-label">推移の期間</span>
          <div className="tab-list" role="group" aria-label="推移の表示期間">
            <button
              type="button"
              className={
                trendSpan === 6 ? "tab-button is-active" : "tab-button"
              }
              aria-pressed={trendSpan === 6}
              onClick={() => setTrendSpan(6)}
            >
              6か月
            </button>
            <button
              type="button"
              className={
                trendSpan === 12 ? "tab-button is-active" : "tab-button"
              }
              aria-pressed={trendSpan === 12}
              onClick={() => setTrendSpan(12)}
            >
              12か月
            </button>
          </div>
        </div>
      </section>

      {loadError && (
        <section className="panel" role="alert">
          <p className="error-text">{loadError}</p>
        </section>
      )}

      {isLoading && !summary ? (
        <section className="panel">
          <p className="muted-text">読み込み中...</p>
        </section>
      ) : (
        summary && (
          <>
            {/* 1. 指定月の収入・支出・収支の大きな数字3つと前月比 */}
            <section
              className="analytics-kpi-grid"
              aria-label="指定月の収支サマリー"
            >
              <div className="panel analytics-kpi-card">
                <div className="analytics-kpi-label">収入</div>
                <p className="analytics-kpi-value">
                  {formatYen(summary.current.totalIncome)}
                </p>
                {incomeDelta && (
                  <p className={`analytics-kpi-delta ${incomeDelta.toneClass}`}>
                    前月比 {incomeDelta.text}
                  </p>
                )}
                <p className="analytics-kpi-breakdown">
                  確定 {formatYen(summary.current.confirmedIncome)} ／ 予定{" "}
                  {formatYen(summary.current.plannedIncome)}
                </p>
              </div>

              <div className="panel analytics-kpi-card">
                <div className="analytics-kpi-label">支出</div>
                <p className="analytics-kpi-value">
                  {formatYen(summary.current.totalExpense)}
                </p>
                {expenseDelta && (
                  <p className={`analytics-kpi-delta ${expenseDelta.toneClass}`}>
                    前月比 {expenseDelta.text}
                  </p>
                )}
                <p className="analytics-kpi-breakdown">
                  確定 {formatYen(summary.current.confirmedExpense)} ／ 暫定{" "}
                  {formatYen(summary.current.provisionalExpense)}
                  {summary.current.loanRepayment > 0
                    ? ` ／ ローン返済 ${formatYen(summary.current.loanRepayment)}`
                    : ""}
                </p>
                {summary.current.needsReviewExpense > 0 && (
                  <p className="analytics-needs-review-note">
                    ほかに要確認 {formatYen(summary.current.needsReviewExpense)}
                    (合計に含まず)
                    <button
                      type="button"
                      className="link-button"
                      onClick={onNavigateReview}
                    >
                      要確認を開く
                    </button>
                  </p>
                )}
              </div>

              <div className="panel analytics-kpi-card">
                <div className="analytics-kpi-label">収支</div>
                <p className="analytics-kpi-value">
                  {formatSignedYen(summary.current.balance)}
                </p>
                {balanceDelta && (
                  <p className={`analytics-kpi-delta ${balanceDelta.toneClass}`}>
                    前月比 {balanceDelta.text}
                  </p>
                )}
                <p className="analytics-kpi-breakdown">
                  収入(確定＋予定) − 支出(確定＋暫定＋ローン返済)
                </p>
              </div>
            </section>

            {/* 2a. 月ごとの収入と支出 */}
            <section className="panel" aria-label="月ごとの収入と支出">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">
                    月ごとの収入と支出({trendSpan}か月)
                  </h2>
                  <p className="muted-text section-subnote">
                    塗りつぶしが確定(ローン返済を含む)、斜線が予定・暫定です。
                  </p>
                </div>
                <ChartViewToggle
                  showTable={showIncomeExpenseTable}
                  onToggle={setShowIncomeExpenseTable}
                  ariaLabel="月ごとの収入と支出の表示切り替え"
                />
              </div>

              {showIncomeExpenseTable ? (
                <div className="table-scroll">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>月</th>
                        <th className="col-numeric">収入(確定)</th>
                        <th className="col-numeric">収入(予定)</th>
                        <th className="col-numeric">収入合計</th>
                        <th className="col-numeric">支出(確定)</th>
                        <th className="col-numeric">ローン返済</th>
                        <th className="col-numeric">支出(暫定)</th>
                        <th className="col-numeric">支出合計</th>
                      </tr>
                    </thead>
                    <tbody>
                      {trend.map((point) => (
                        <tr key={point.yearMonth}>
                          <td className="col-date">
                            {point.year}年{point.month}月
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.confirmedIncome)}
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.plannedIncome)}
                          </td>
                          <td className="col-numeric amount-cell">
                            {formatYen(point.totalIncome)}
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.confirmedExpense)}
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.loanRepayment)}
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.provisionalExpense)}
                          </td>
                          <td className="col-numeric amount-cell">
                            {formatYen(point.totalExpense)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <MonthlyIncomeExpenseChart points={trend} />
              )}
            </section>

            {/* 2b. 月ごとの収支(折れ線グラフ) */}
            <section className="panel" aria-label="月ごとの収支">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">月ごとの収支({trendSpan}か月)</h2>
                  <p className="muted-text section-subnote">
                    点線が ¥0 の基準線です。
                  </p>
                </div>
                <ChartViewToggle
                  showTable={showBalanceTable}
                  onToggle={setShowBalanceTable}
                  ariaLabel="月ごとの収支の表示切り替え"
                />
              </div>

              {showBalanceTable ? (
                <div className="table-scroll">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>月</th>
                        <th className="col-numeric">収入合計</th>
                        <th className="col-numeric">支出合計</th>
                        <th className="col-numeric">収支</th>
                      </tr>
                    </thead>
                    <tbody>
                      {trend.map((point) => (
                        <tr key={point.yearMonth}>
                          <td className="col-date">
                            {point.year}年{point.month}月
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.totalIncome)}
                          </td>
                          <td className="col-numeric">
                            {formatYen(point.totalExpense)}
                          </td>
                          <td className="col-numeric amount-cell">
                            {formatSignedYen(point.balance)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              ) : (
                <MonthlyBalanceLineChart points={trend} />
              )}
            </section>

            {/* 3. カテゴリ別の支出(単色の横棒・クリックで明細へ) */}
            <section className="panel" aria-label="カテゴリ別の支出">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">カテゴリ別の支出</h2>
                  <p className="muted-text section-subnote">
                    棒またはカテゴリ名を押すと、その月の「明細」画面を絞り込んで開きます。
                  </p>
                </div>
                <ChartViewToggle
                  showTable={showCategoryTable}
                  onToggle={setShowCategoryTable}
                  ariaLabel="カテゴリ別の支出の表示切り替え"
                />
              </div>

              {showCategoryTable ? (
                currentMonthCategories.length === 0 ? (
                  <p className="muted-text">この月の支出はありません。</p>
                ) : (
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>カテゴリ</th>
                          <th className="col-numeric">金額</th>
                          <th className="col-numeric">割合</th>
                          <th className="col-actions">明細</th>
                        </tr>
                      </thead>
                      <tbody>
                        {currentMonthCategories.map((item) => (
                          <tr
                            key={
                              item.categoryId ?? `virtual-${item.categoryName}`
                            }
                          >
                            <td>
                              <span className="category-label-inline">
                                <ColorDot color={item.categoryColor} />
                                <span>{item.categoryName}</span>
                              </span>
                            </td>
                            <td className="col-numeric amount-cell">
                              {formatYen(item.amount)}
                            </td>
                            <td className="col-numeric">
                              {formatPercent(item.share)}
                            </td>
                            <td className="col-actions">
                              {item.categoryId !== null ? (
                                <button
                                  type="button"
                                  className="button button-secondary button-small"
                                  onClick={() =>
                                    onOpenCategoryTransactions(
                                      yearMonth,
                                      item.categoryId!,
                                    )
                                  }
                                >
                                  明細を見る
                                </button>
                              ) : (
                                <span className="muted-text">—</span>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )
              ) : (
                <HorizontalSingleBarChart
                  items={categoryBarData}
                  onSelectItem={handleSelectCategoryBar}
                  clickHint="クリックで明細を絞り込んで開く"
                  emptyMessage="この月の支出はありません。"
                />
              )}
            </section>

            {/* 4. 前月比の表(増減率で並べ替え可) */}
            <section className="panel" aria-label="カテゴリ別の前月比">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">前月比の表</h2>
                  <p className="muted-text section-subnote">
                    {formatYearMonth(yearMonth)} と前月(
                    {formatYearMonth({
                      year: summary.previous.year,
                      month: summary.previous.month,
                    })}
                    )の比較です。
                  </p>
                </div>
                <div className="tab-list" role="group" aria-label="並べ替え">
                  <button
                    type="button"
                    className={
                      momSortMode === "amount_desc"
                        ? "tab-button is-active"
                        : "tab-button"
                    }
                    aria-pressed={momSortMode === "amount_desc"}
                    onClick={() => setMomSortMode("amount_desc")}
                  >
                    金額順
                  </button>
                  <button
                    type="button"
                    className={
                      momSortMode === "rate_desc"
                        ? "tab-button is-active"
                        : "tab-button"
                    }
                    aria-pressed={momSortMode === "rate_desc"}
                    onClick={() => setMomSortMode("rate_desc")}
                  >
                    増減率 高い順
                  </button>
                  <button
                    type="button"
                    className={
                      momSortMode === "rate_asc"
                        ? "tab-button is-active"
                        : "tab-button"
                    }
                    aria-pressed={momSortMode === "rate_asc"}
                    onClick={() => setMomSortMode("rate_asc")}
                  >
                    増減率 低い順
                  </button>
                </div>
              </div>

              {sortedMomItems.length === 0 ? (
                <p className="muted-text">
                  今月・前月ともに支出データがありません。
                </p>
              ) : (
                <div className="table-scroll">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>カテゴリ</th>
                        <th className="col-numeric">今月</th>
                        <th className="col-numeric">先月</th>
                        <th className="col-numeric">増減額</th>
                        <th className="col-numeric">
                          <button
                            type="button"
                            className="table-sort-button"
                            onClick={handleCycleRateSort}
                          >
                            増減率
                            {momSortMode === "rate_desc"
                              ? " ▼"
                              : momSortMode === "rate_asc"
                                ? " ▲"
                                : ""}
                          </button>
                        </th>
                      </tr>
                    </thead>
                    <tbody>
                      {sortedMomItems.map((item) => {
                        const toneClass =
                          item.diff > 0
                            ? "delta-bad"
                            : item.diff < 0
                              ? "delta-good"
                              : "delta-neutral";
                        const arrow =
                          item.diff > 0 ? "▲ " : item.diff < 0 ? "▼ " : "";
                        return (
                          <tr
                            key={
                              item.categoryId ?? `virtual-${item.categoryName}`
                            }
                          >
                            <td>
                              <span className="category-label-inline">
                                <ColorDot color={item.categoryColor} />
                                <span>{item.categoryName}</span>
                              </span>
                            </td>
                            <td className="col-numeric amount-cell">
                              {formatYen(item.amount)}
                            </td>
                            <td className="col-numeric">
                              {formatYen(item.previousAmount)}
                            </td>
                            <td className={`col-numeric ${toneClass}`}>
                              {arrow}
                              {formatSignedYen(item.diff)}
                            </td>
                            <td className={`col-numeric ${toneClass}`}>
                              {item.changeRate !== null
                                ? formatSignedPercent(item.changeRate)
                                : "—"}
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </section>

            {/* 5. 支払方法別(単色の横棒) */}
            <section className="panel" aria-label="支払方法別の支出">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">支払方法別</h2>
                  <p className="muted-text section-subnote">
                    現金とカードごとの合計です(ローン返済も含みます)。
                  </p>
                </div>
                <ChartViewToggle
                  showTable={showPaymentMethodTable}
                  onToggle={setShowPaymentMethodTable}
                  ariaLabel="支払方法別の表示切り替え"
                />
              </div>

              {showPaymentMethodTable ? (
                paymentBarData.length === 0 ? (
                  <p className="muted-text">この月の支出はありません。</p>
                ) : (
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>支払方法</th>
                          <th className="col-numeric">件数</th>
                          <th className="col-numeric">金額</th>
                          <th className="col-numeric">割合</th>
                        </tr>
                      </thead>
                      <tbody>
                        {(paymentBreakdown?.items ?? []).map((item) => (
                          <tr key={item.key}>
                            <td>{item.label}</td>
                            <td className="col-numeric">{item.count}件</td>
                            <td className="col-numeric amount-cell">
                              {formatYen(item.amount)}
                            </td>
                            <td className="col-numeric">
                              {formatPercent(item.share)}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )
              ) : (
                <HorizontalSingleBarChart
                  items={paymentBarData}
                  emptyMessage="この月の支出はありません。"
                />
              )}
            </section>

            {/* 6. 少額の支払い */}
            {smallExpense && (
              <section className="panel" aria-label="少額の支払い">
                <div className="panel-header-row">
                  <div>
                    <h2 className="panel-title">少額の支払い</h2>
                    <p className="muted-text section-subnote">
                      条件: {formatYen(smallExpense.threshold)} 未満 ／ 対象:{" "}
                      {smallExpense.targetCategories.length > 0
                        ? smallExpense.targetCategories
                            .map((c) => c.name)
                            .join("・")
                        : "未設定"}
                    </p>
                  </div>
                  <button
                    type="button"
                    className="button button-secondary button-small"
                    onClick={onNavigateSettings}
                  >
                    設定で変更
                  </button>
                </div>

                <div className="small-expense-summary-row">
                  <div className="summary-metric">
                    <span className="summary-metric-label">回数</span>
                    <span className="summary-metric-value">
                      {smallExpense.totalCount}回
                    </span>
                  </div>
                  <div className="summary-metric">
                    <span className="summary-metric-label">合計</span>
                    <span className="summary-metric-value">
                      {formatYen(smallExpense.totalAmount)}
                    </span>
                  </div>
                </div>

                {smallExpense.byCategory.length === 0 ? (
                  <p className="muted-text">
                    この月の対象カテゴリに {formatYen(smallExpense.threshold)}{" "}
                    未満の支出はありません。
                  </p>
                ) : (
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>カテゴリ</th>
                          <th className="col-numeric">回数</th>
                          <th className="col-numeric">合計</th>
                        </tr>
                      </thead>
                      <tbody>
                        {smallExpense.byCategory.map((item) => (
                          <tr key={item.categoryId}>
                            <td>
                              <span className="category-label-inline">
                                <ColorDot color={item.categoryColor} />
                                <span>{item.categoryName}</span>
                              </span>
                            </td>
                            <td className="col-numeric">{item.count}回</td>
                            <td className="col-numeric amount-cell">
                              {formatYen(item.totalAmount)}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </section>
            )}
          </>
        )
      )}
        </>
      )}
    </div>
  );
}
