import { useEffect, useState } from "react";
import {
  ensurePlannedIncomes,
  getCategoryBreakdown,
  getDefaultBankAccount,
  getMonthlyExpenseTotal,
  getMonthlyIncomeSummary,
  listUpcomingPayments,
  type AppInfo,
  type BankAccount,
  type CategoryBreakdown,
  type MonthlyIncomeSummary,
  type UpcomingPayment,
} from "../api";
import {
  ChartViewToggle,
  HorizontalSingleBarChart,
  type SingleBarDatum,
} from "../components/AnalyticsCharts";
import { ColorDot } from "../components/ColorDot";
import {
  currentYearMonth,
  formatErrorMessage,
  formatPercent,
  formatShiftNote,
  formatSignedYen,
  formatUpcomingPaymentKind,
  formatYearMonth,
  formatYen,
  type YearMonth,
} from "../utils/format";

type AppInfoState =
  | { status: "loading" }
  | { status: "ready"; data: AppInfo }
  | { status: "error"; message: string };

type MonthlyTotalState =
  | { status: "loading" }
  | { status: "ready"; total: number }
  | { status: "error"; message: string };

type MonthlyIncomeState =
  | { status: "loading" }
  | { status: "ready"; summary: MonthlyIncomeSummary }
  | { status: "error"; message: string };

type BankAccountState =
  | { status: "loading" }
  | { status: "ready"; account: BankAccount }
  | { status: "error"; message: string };

type UpcomingState =
  | { status: "loading" }
  | { status: "ready"; items: UpcomingPayment[] }
  | { status: "error"; message: string };

type CategoryBreakdownState =
  | { status: "loading" }
  | { status: "ready"; breakdown: CategoryBreakdown }
  | { status: "error"; message: string };

interface HomePageProps {
  appInfoState: AppInfoState;
  onNavigateTransactions: () => void;
  onNavigateIncomes: () => void;
  onNavigateCards: () => void;
  onNavigateAnalytics: () => void;
  onOpenCategoryTransactions: (yearMonth: YearMonth, categoryId: number) => void;
}

const HOME_UPCOMING_DAYS = 30;

export function HomePage({
  appInfoState,
  onNavigateTransactions,
  onNavigateIncomes,
  onNavigateCards,
  onNavigateAnalytics,
  onOpenCategoryTransactions,
}: HomePageProps) {
  const thisMonth = currentYearMonth();
  const [expenseTotalState, setExpenseTotalState] = useState<MonthlyTotalState>(
    {
      status: "loading",
    },
  );
  const [incomeState, setIncomeState] = useState<MonthlyIncomeState>({
    status: "loading",
  });
  const [bankAccountState, setBankAccountState] = useState<BankAccountState>({
    status: "loading",
  });
  const [upcomingState, setUpcomingState] = useState<UpcomingState>({
    status: "loading",
  });
  const [categoryTopState, setCategoryTopState] =
    useState<CategoryBreakdownState>({
      status: "loading",
    });
  const [showTopCategoryTable, setShowTopCategoryTable] =
    useState<boolean>(false);

  useEffect(() => {
    let cancelled = false;
    setExpenseTotalState({ status: "loading" });

    getMonthlyExpenseTotal(thisMonth.year, thisMonth.month)
      .then((total) => {
        if (!cancelled) {
          setExpenseTotalState({ status: "ready", total });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setExpenseTotalState({
            status: "error",
            message: formatErrorMessage(
              error,
              "今月の支出合計の取得に失敗しました。",
            ),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [thisMonth.year, thisMonth.month]);

  useEffect(() => {
    let cancelled = false;
    setIncomeState({ status: "loading" });

    ensurePlannedIncomes()
      .then(() => getMonthlyIncomeSummary(thisMonth.year, thisMonth.month))
      .then((summary) => {
        if (!cancelled) {
          setIncomeState({ status: "ready", summary });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setIncomeState({
            status: "error",
            message: formatErrorMessage(
              error,
              "今月の収入合計の取得に失敗しました。",
            ),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [thisMonth.year, thisMonth.month]);

  useEffect(() => {
    let cancelled = false;
    setBankAccountState({ status: "loading" });

    getDefaultBankAccount()
      .then((account) => {
        if (!cancelled) {
          setBankAccountState({ status: "ready", account });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setBankAccountState({
            status: "error",
            message: formatErrorMessage(
              error,
              "口座残高の取得に失敗しました。",
            ),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setUpcomingState({ status: "loading" });

    listUpcomingPayments(HOME_UPCOMING_DAYS)
      .then((items) => {
        if (!cancelled) {
          setUpcomingState({ status: "ready", items });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setUpcomingState({
            status: "error",
            message: formatErrorMessage(
              error,
              "今後の支払い予定の取得に失敗しました。",
            ),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    setCategoryTopState({ status: "loading" });

    getCategoryBreakdown(thisMonth.year, thisMonth.month)
      .then((breakdown) => {
        if (!cancelled) {
          setCategoryTopState({ status: "ready", breakdown });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setCategoryTopState({
            status: "error",
            message: formatErrorMessage(
              error,
              "今月のカテゴリ別支出の取得に失敗しました。",
            ),
          });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [thisMonth.year, thisMonth.month]);

  const upcomingTotal =
    upcomingState.status === "ready"
      ? upcomingState.items.reduce((sum, item) => sum + item.amount, 0)
      : 0;

  const monthlyIncomeCombined =
    incomeState.status === "ready"
      ? incomeState.summary.confirmedTotal + incomeState.summary.plannedTotal
      : null;

  const monthlyBalance =
    monthlyIncomeCombined !== null && expenseTotalState.status === "ready"
      ? monthlyIncomeCombined - expenseTotalState.total
      : null;

  const top5Categories =
    categoryTopState.status === "ready"
      ? categoryTopState.breakdown.items
          .filter((item) => item.amount > 0)
          .slice(0, 5)
      : [];

  const top5BarData: SingleBarDatum[] = top5Categories.map((item) => ({
    key:
      item.categoryId !== null
        ? `home-cat-${item.categoryId}`
        : `home-cat-${item.categoryName}`,
    label: item.categoryName,
    amount: item.amount,
    share: item.share,
    dotColor: item.categoryColor,
    confirmedAmount: item.confirmedAmount,
    provisionalAmount: item.provisionalAmount,
    loanAmount: item.loanAmount,
    clickable: item.categoryId !== null,
  }));

  const handleSelectTopCategory = (datum: SingleBarDatum) => {
    const match = top5Categories.find(
      (item) =>
        (item.categoryId !== null
          ? `home-cat-${item.categoryId}`
          : `home-cat-${item.categoryName}`) === datum.key,
    );
    if (match && match.categoryId !== null) {
      onOpenCategoryTransactions(thisMonth, match.categoryId);
    }
  };

  return (
    <div className="page-stack">
      <div className="home-summary-grid" aria-label="今月の収支と口座残高">
        {/* 今月の収入 */}
        <section className="panel summary-card" aria-label="今月の収入">
          <div className="summary-hero-header">
            <div>
              <h2 className="panel-title">今月の収入</h2>
              <p className="muted-text">{formatYearMonth(thisMonth)}</p>
            </div>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={onNavigateIncomes}
            >
              収入を見る
            </button>
          </div>

          <div className="summary-hero-value">
            {incomeState.status === "loading" && (
              <p className="muted-text">読み込み中...</p>
            )}
            {incomeState.status === "error" && (
              <p className="error-text" role="alert">
                {incomeState.message}
              </p>
            )}
            {incomeState.status === "ready" && (
              <>
                <p className="amount-hero-sm">
                  {formatYen(
                    incomeState.summary.confirmedTotal +
                      incomeState.summary.plannedTotal,
                  )}
                </p>
                <p className="summary-breakdown">
                  確定 {formatYen(incomeState.summary.confirmedTotal)} ／ 予定{" "}
                  {formatYen(incomeState.summary.plannedTotal)}
                </p>
              </>
            )}
          </div>
        </section>

        {/* 今月の支出 */}
        <section className="panel summary-card" aria-label="今月の支出">
          <div className="summary-hero-header">
            <div>
              <h2 className="panel-title">今月の支出</h2>
              <p className="muted-text">{formatYearMonth(thisMonth)}</p>
            </div>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={onNavigateTransactions}
            >
              明細を見る
            </button>
          </div>

          <div className="summary-hero-value">
            {expenseTotalState.status === "loading" && (
              <p className="muted-text">読み込み中...</p>
            )}
            {expenseTotalState.status === "error" && (
              <p className="error-text" role="alert">
                {expenseTotalState.message}
              </p>
            )}
            {expenseTotalState.status === "ready" && (
              <p className="amount-hero-sm">
                {formatYen(expenseTotalState.total)}
              </p>
            )}
          </div>
        </section>

        {/* 今月の収支 */}
        <section className="panel summary-card" aria-label="今月の収支">
          <div className="summary-hero-header">
            <div>
              <h2 className="panel-title">今月の収支</h2>
              <p className="muted-text">収入(確定＋予定) − 支出</p>
            </div>
          </div>

          <div className="summary-hero-value">
            {(incomeState.status === "loading" ||
              expenseTotalState.status === "loading") && (
              <p className="muted-text">読み込み中...</p>
            )}
            {(incomeState.status === "error" ||
              expenseTotalState.status === "error") && (
              <p className="error-text" role="alert">
                収支を計算できませんでした。
              </p>
            )}
            {monthlyBalance !== null && (
              <p
                className={
                  monthlyBalance >= 0
                    ? "amount-hero-sm balance-positive"
                    : "amount-hero-sm balance-negative"
                }
              >
                {formatSignedYen(monthlyBalance)}
              </p>
            )}
          </div>
        </section>

        {/* 口座の残高 */}
        <section className="panel summary-card" aria-label="口座の残高">
          <div className="summary-hero-header">
            <div>
              <h2 className="panel-title">
                口座の残高
                {bankAccountState.status === "ready"
                  ? `(${bankAccountState.account.name})`
                  : ""}
              </h2>
              <p className="muted-text">
                {bankAccountState.status === "ready" &&
                bankAccountState.account.lastBalanceOn
                  ? `${bankAccountState.account.lastBalanceOn} 時点`
                  : "CSV取り込み後に反映"}
              </p>
            </div>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={onNavigateIncomes}
            >
              CSV取り込み
            </button>
          </div>

          <div className="summary-hero-value">
            {bankAccountState.status === "loading" && (
              <p className="muted-text">読み込み中...</p>
            )}
            {bankAccountState.status === "error" && (
              <p className="error-text" role="alert">
                {bankAccountState.message}
              </p>
            )}
            {bankAccountState.status === "ready" &&
              (bankAccountState.account.lastBalance !== null ? (
                <p className="amount-hero-sm">
                  {formatYen(bankAccountState.account.lastBalance)}
                </p>
              ) : (
                <p className="muted-text">未取り込み</p>
              ))}
          </div>
        </section>
      </div>

      <section className="panel" aria-label="今月のカテゴリ別支出 上位5件">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">今月のカテゴリ別支出(上位5件)</h2>
            <p className="muted-text section-subnote">
              {formatYearMonth(thisMonth)} の支出が多いカテゴリです(ローン返済を含む)。
            </p>
          </div>
          <div className="row-actions">
            <ChartViewToggle
              showTable={showTopCategoryTable}
              onToggle={setShowTopCategoryTable}
              ariaLabel="今月のカテゴリ別支出の表示切り替え"
            />
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={onNavigateAnalytics}
            >
              分析を見る
            </button>
          </div>
        </div>

        {categoryTopState.status === "loading" && (
          <p className="muted-text">読み込み中...</p>
        )}
        {categoryTopState.status === "error" && (
          <p className="error-text" role="alert">
            {categoryTopState.message}
          </p>
        )}
        {categoryTopState.status === "ready" &&
          (showTopCategoryTable ? (
            top5Categories.length === 0 ? (
              <p className="muted-text">今月の支出はまだありません。</p>
            ) : (
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>カテゴリ</th>
                      <th className="col-numeric">金額</th>
                      <th className="col-numeric">割合</th>
                    </tr>
                  </thead>
                  <tbody>
                    {top5Categories.map((item) => (
                      <tr
                        key={
                          item.categoryId ?? `home-virtual-${item.categoryName}`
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
              items={top5BarData}
              compact
              onSelectItem={handleSelectTopCategory}
              clickHint="クリックで明細を絞り込んで開く"
              emptyMessage="今月の支出はまだありません。"
            />
          ))}
      </section>

      <section className="panel" aria-label="今後30日の支払い予定">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">今後30日の支払い予定</h2>
            {upcomingState.status === "ready" &&
              upcomingState.items.length > 0 && (
                <p className="muted-text">
                  合計 {formatYen(upcomingTotal)} ({upcomingState.items.length}
                  件)
                </p>
              )}
          </div>
          <button
            type="button"
            className="button button-secondary"
            onClick={onNavigateCards}
          >
            カード・ローンを見る
          </button>
        </div>

        {upcomingState.status === "loading" && (
          <p className="muted-text">読み込み中...</p>
        )}
        {upcomingState.status === "error" && (
          <p className="error-text" role="alert">
            {upcomingState.message}
          </p>
        )}
        {upcomingState.status === "ready" &&
          (upcomingState.items.length === 0 ? (
            <p className="muted-text">今後30日以内の支払い予定はありません。</p>
          ) : (
            <div className="table-scroll">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>支払日</th>
                    <th>種別</th>
                    <th>カード・ローン名</th>
                    <th className="col-numeric">金額</th>
                  </tr>
                </thead>
                <tbody>
                  {upcomingState.items.map((item) => {
                    const rowKey = `${item.kind}-${item.sourceId}-${item.actualPaymentOn}-${item.installmentNumber ?? 0}`;
                    return (
                      <tr key={rowKey}>
                        <td className="col-date">
                          <div className="date-cell">
                            <span>{item.actualPaymentOn}</span>
                            {item.isShifted && (
                              <span className="shift-note">
                                {formatShiftNote(
                                  item.scheduledPaymentOn,
                                  item.actualPaymentOn,
                                )}
                              </span>
                            )}
                          </div>
                        </td>
                        <td>
                          <span className="badge badge-neutral">
                            {formatUpcomingPaymentKind(item.kind)}
                          </span>
                        </td>
                        <td>
                          <div className="shop-cell">
                            <span className="shop-name">{item.name}</span>
                            {item.installmentNumber !== null &&
                              item.paymentCount !== null && (
                                <span className="shop-memo">
                                  {item.installmentNumber}/{item.paymentCount}
                                  回目
                                  {item.cardName ? ` ・ ${item.cardName}` : ""}
                                </span>
                              )}
                          </div>
                        </td>
                        <td className="col-numeric amount-cell">
                          <div>{formatYen(item.amount)}</div>
                          {item.needsReviewAmount > 0 && (
                            <div className="warning-note">
                              要確認 {formatYen(item.needsReviewAmount)}
                            </div>
                          )}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          ))}
      </section>

      <section className="panel" aria-label="アプリ情報">
        <h2 className="panel-title">アプリ情報</h2>
        {appInfoState.status === "loading" && (
          <p className="muted-text">読み込み中...</p>
        )}
        {appInfoState.status === "error" && (
          <p className="error-text" role="alert">
            {appInfoState.message}
          </p>
        )}
        {appInfoState.status === "ready" && (
          <dl className="info-list">
            <div className="info-row">
              <dt>アプリバージョン</dt>
              <dd>v{appInfoState.data.appVersion}</dd>
            </div>
            <div className="info-row">
              <dt>DBスキーマバージョン</dt>
              <dd>v{appInfoState.data.schemaVersion}</dd>
            </div>
          </dl>
        )}
      </section>
    </div>
  );
}
