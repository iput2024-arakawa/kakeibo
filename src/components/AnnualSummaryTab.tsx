import { useCallback, useEffect, useMemo, useState } from "react";
import {
  ensurePlannedIncomes,
  getAnnualSummary,
  type AnnualSummary,
} from "../api";
import {
  AnnualMonthlyBalanceBarChart,
  ChartViewToggle,
  HorizontalSingleBarChart,
  type SingleBarDatum,
} from "./AnalyticsCharts";
import { ColorDot } from "./ColorDot";
import {
  currentYearMonth,
  formatErrorMessage,
  formatPercent,
  formatSignedYen,
  formatYen,
} from "../utils/format";

interface AnnualSummaryTabProps {
  csvDetectedSeq: number;
  emailSyncedSeq: number;
  onNavigateReview: () => void;
  onNavigateRecurring: () => void;
}

export function AnnualSummaryTab({
  csvDetectedSeq,
  emailSyncedSeq,
  onNavigateReview,
  onNavigateRecurring,
}: AnnualSummaryTabProps) {
  const currentYear = currentYearMonth().year;
  const [year, setYear] = useState<number>(currentYear);
  const [summary, setSummary] = useState<AnnualSummary | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [showCategoryTable, setShowCategoryTable] = useState<boolean>(false);

  const loadAnnual = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      await ensurePlannedIncomes();
      const data = await getAnnualSummary(year);
      setSummary(data);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "年間まとめの読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [year]);

  useEffect(() => {
    void loadAnnual();
  }, [loadAnnual, csvDetectedSeq, emailSyncedSeq]);

  const categoryBarData: SingleBarDatum[] = useMemo(
    () =>
      (summary?.categories ?? []).map((item) => ({
        key:
          item.categoryId !== null
            ? `annual-cat-${item.categoryId}`
            : `annual-cat-name-${item.categoryName}`,
        label: item.categoryName,
        amount: item.amount,
        share: item.share,
        dotColor: item.categoryColor,
        confirmedAmount: item.confirmedAmount,
        provisionalAmount: item.provisionalAmount,
        loanAmount: item.loanAmount,
        clickable: false,
      })),
    [summary],
  );

  const isCurrentYear = year === currentYear;

  return (
    <div className="page-stack">
      {/* 年の選択バー */}
      <section className="panel analytics-period-bar" aria-label="年の選択">
        <div className="month-switcher">
          <button
            type="button"
            className="button button-secondary button-small"
            onClick={() => setYear((prev) => Math.max(1900, prev - 1))}
          >
            前年
          </button>
          <span className="month-label">{year}年</span>
          <button
            type="button"
            className="button button-secondary button-small"
            onClick={() => setYear((prev) => Math.min(9999, prev + 1))}
          >
            翌年
          </button>
          {!isCurrentYear && (
            <button
              type="button"
              className="button button-ghost button-small"
              onClick={() => setYear(currentYear)}
            >
              今年へ
            </button>
          )}
        </div>
        <p className="muted-text section-subnote">
          {year}年1月〜12月の集計(取り消し済みは除外・要確認は別枠)
        </p>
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
            {/* 1. 年の合計 KPI カード3つ */}
            <section className="analytics-kpi-grid" aria-label="年間の収支合計">
              <div className="panel analytics-kpi-card">
                <div className="analytics-kpi-label">{summary.year}年の収入</div>
                <p className="analytics-kpi-value">
                  {formatYen(summary.totalIncome)}
                </p>
                <p className="analytics-kpi-breakdown">
                  確定 {formatYen(summary.totalConfirmedIncome)} ／ 予定{" "}
                  {formatYen(summary.totalPlannedIncome)}
                </p>
              </div>

              <div className="panel analytics-kpi-card">
                <div className="analytics-kpi-label">{summary.year}年の支出</div>
                <p className="analytics-kpi-value">
                  {formatYen(summary.totalExpense)}
                </p>
                <p className="analytics-kpi-breakdown">
                  確定 {formatYen(summary.totalConfirmedExpense)} ／ 暫定{" "}
                  {formatYen(summary.totalProvisionalExpense)}
                  {summary.totalLoanRepayment > 0
                    ? ` ／ ローン返済 ${formatYen(summary.totalLoanRepayment)}`
                    : ""}
                </p>
                {summary.totalNeedsReviewExpense > 0 && (
                  <p className="analytics-needs-review-note">
                    ほかに要確認 {formatYen(summary.totalNeedsReviewExpense)}
                    ({summary.totalNeedsReviewCount}件・合計に含まず)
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
                <div className="analytics-kpi-label">{summary.year}年の収支</div>
                <p className="analytics-kpi-value">
                  {formatSignedYen(summary.totalBalance)}
                </p>
                <p className="analytics-kpi-breakdown">
                  収入(確定＋予定) − 支出(確定＋暫定＋ローン返済)
                </p>
              </div>
            </section>

            {/* 2. 12か月の収支の棒グラフ */}
            <section className="panel" aria-label="月ごとの収支(棒グラフ)">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">
                    {summary.year}年 月ごとの収支
                  </h2>
                  <p className="muted-text section-subnote">
                    点線が ¥0 の基準線です。棒にカーソルを合わせると収入・支出の内訳を表示します。
                  </p>
                </div>
              </div>
              <AnnualMonthlyBalanceBarChart months={summary.months} />
            </section>

            {/* 3. 12か月の収入・支出・収支の表と年の合計 */}
            <section className="panel" aria-label="12か月の収入・支出・収支">
              <h2 className="panel-title">12か月の収支一覧</h2>
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>月</th>
                      <th className="col-numeric">収入合計</th>
                      <th className="col-numeric">収入(確定 / 予定)</th>
                      <th className="col-numeric">支出合計</th>
                      <th className="col-numeric">ローン返済</th>
                      <th className="col-numeric">収支</th>
                    </tr>
                  </thead>
                  <tbody>
                    {summary.months.map((m) => (
                      <tr key={m.yearMonth}>
                        <td className="col-date">{m.month}月</td>
                        <td className="col-numeric amount-cell">
                          {formatYen(m.totalIncome)}
                        </td>
                        <td className="col-numeric muted-text">
                          {formatYen(m.confirmedIncome)} /{" "}
                          {formatYen(m.plannedIncome)}
                        </td>
                        <td className="col-numeric amount-cell">
                          {formatYen(m.totalExpense)}
                        </td>
                        <td className="col-numeric">
                          {formatYen(m.loanRepayment)}
                        </td>
                        <td className="col-numeric amount-cell">
                          {formatSignedYen(m.balance)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                  <tfoot>
                    <tr className="annual-total-row">
                      <td>年合計</td>
                      <td className="col-numeric amount-cell">
                        {formatYen(summary.totalIncome)}
                      </td>
                      <td className="col-numeric">
                        {formatYen(summary.totalConfirmedIncome)} /{" "}
                        {formatYen(summary.totalPlannedIncome)}
                      </td>
                      <td className="col-numeric amount-cell">
                        {formatYen(summary.totalExpense)}
                      </td>
                      <td className="col-numeric">
                        {formatYen(summary.totalLoanRepayment)}
                      </td>
                      <td className="col-numeric amount-cell">
                        {formatSignedYen(summary.totalBalance)}
                      </td>
                    </tr>
                  </tfoot>
                </table>
              </div>
            </section>

            {/* 4. カテゴリ別の年間合計(単色の横棒) */}
            <section className="panel" aria-label="カテゴリ別の年間支出">
              <div className="panel-header-row">
                <div>
                  <h2 className="panel-title">カテゴリ別の年間支出</h2>
                  <p className="muted-text section-subnote">
                    {summary.year}年の合計金額が多い順に並べています(ローン返済を含みます)。
                  </p>
                </div>
                <ChartViewToggle
                  showTable={showCategoryTable}
                  onToggle={setShowCategoryTable}
                  ariaLabel="カテゴリ別の年間支出の表示切り替え"
                />
              </div>

              {showCategoryTable ? (
                summary.categories.length === 0 ? (
                  <p className="muted-text">この年の支出はありません。</p>
                ) : (
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>カテゴリ</th>
                          <th className="col-numeric">年間合計</th>
                          <th className="col-numeric">割合</th>
                        </tr>
                      </thead>
                      <tbody>
                        {summary.categories.map((item) => (
                          <tr
                            key={
                              item.categoryId ??
                              `annual-virtual-${item.categoryName}`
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
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )
              ) : (
                <HorizontalSingleBarChart
                  items={categoryBarData}
                  emptyMessage="この年の支出はありません。"
                />
              )}
            </section>

            {/* 5. 医療費と固定費の年間見込み */}
            <section
              className="annual-highlights-grid"
              aria-label="医療費と固定費の年間見込み"
            >
              <div className="panel annual-highlight-card">
                <h2 className="panel-title">医療費(「医療・薬」の年間合計)</h2>
                <p className="analytics-kpi-value">
                  {formatYen(summary.medical.totalAmount)}
                </p>
                <p className="analytics-kpi-breakdown">
                  対象明細 {summary.medical.itemCount}件(確定{" "}
                  {formatYen(summary.medical.confirmedAmount)}
                  {summary.medical.provisionalAmount > 0
                    ? ` ／ 暫定 ${formatYen(summary.medical.provisionalAmount)}`
                    : ""}
                  )
                </p>
                {summary.medical.needsReviewAmount > 0 && (
                  <p className="analytics-needs-review-note">
                    ほかに要確認 {formatYen(summary.medical.needsReviewAmount)}
                    ({summary.medical.needsReviewCount}件・合計に含まず)
                  </p>
                )}
                <div className="annual-medical-note">
                  <p>
                    医療費控除は、1年の医療費が10万円(所得が200万円未満の人は所得の5%)を超えると受けられる場合があります。対象になるかは国税庁の案内で確かめてください
                  </p>
                  <p className="muted-text">
                    ※ このアプリは確定申告用の書類は作成しません。
                  </p>
                </div>
              </div>

              <div className="panel annual-highlight-card">
                <div className="panel-header-row">
                  <h2 className="panel-title">固定費の年間見込み</h2>
                  <button
                    type="button"
                    className="button button-secondary button-small"
                    onClick={onNavigateRecurring}
                  >
                    固定費を見る
                  </button>
                </div>
                <p className="analytics-kpi-value">
                  {formatYen(summary.recurringEstimate.annualTotal)}
                </p>
                <p className="analytics-kpi-breakdown">
                  月額合計 {formatYen(summary.recurringEstimate.monthlyTotal)} ×
                  12か月(対象 {summary.recurringEstimate.activeCount}件・
                  {summary.recurringEstimate.asOf} 時点の直近明細から算出)
                </p>
                {summary.recurringEstimate.cancelPlannedCount > 0 && (
                  <p className="annual-recurring-cancel-note">
                    うち解約予定({summary.recurringEstimate.cancelPlannedCount}
                    件): 年間見込み{" "}
                    <strong>
                      {formatYen(
                        summary.recurringEstimate.cancelPlannedAnnualTotal,
                      )}
                    </strong>
                  </p>
                )}
                <p className="muted-text section-subnote">
                  「固定費ではない」とマークした項目は含みません。
                </p>
              </div>
            </section>
          </>
        )
      )}
    </div>
  );
}
