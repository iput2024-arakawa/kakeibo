import { useEffect, useState } from "react";
import {
  ensurePlannedIncomes,
  getBalanceForecast,
  getCategoryBreakdown,
  getDefaultBankAccount,
  getMonthlyBudgetProgress,
  getMonthlyExpenseTotal,
  getMonthlyIncomeSummary,
  listAlerts,
  listUpcomingPayments,
  type Alert,
  type AppInfo,
  type BalanceForecast,
  type BankAccount,
  type CategoryBreakdown,
  type MonthlyBudgetProgress,
  type MonthlyIncomeSummary,
  type StartupRestoreOutcome,
  type UpcomingPayment,
} from "../api";
import {
  AlertSeverityBadge,
  BudgetProgressBar,
} from "../components/AlertComponents";
import {
  ChartViewToggle,
  HorizontalSingleBarChart,
  type SingleBarDatum,
} from "../components/AnalyticsCharts";
import { ColorDot } from "../components/ColorDot";
import {
  currentYearMonth,
  formatErrorMessage,
  formatForecastEventKind,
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

type BudgetProgressState =
  | { status: "loading" }
  | { status: "ready"; progress: MonthlyBudgetProgress }
  | { status: "error"; message: string };

type ForecastState =
  | { status: "loading" }
  | { status: "ready"; forecast: BalanceForecast }
  | { status: "error"; message: string };

interface HomePageProps {
  appInfoState: AppInfoState;
  alertsUpdatedSeq: number;
  startupRestoreOutcome: StartupRestoreOutcome | null;
  onDismissStartupRestoreOutcome: () => void;
  onNavigateTransactions: () => void;
  onNavigateIncomes: () => void;
  onNavigateCards: () => void;
  onNavigateAnalytics: () => void;
  onNavigateAlerts: () => void;
  onNavigateSettings: () => void;
  onOpenCategoryTransactions: (yearMonth: YearMonth, categoryId: number) => void;
}

const HOME_UPCOMING_DAYS = 30;
const HOME_FORECAST_DAYS = 60;

export function HomePage({
  appInfoState,
  alertsUpdatedSeq,
  startupRestoreOutcome,
  onDismissStartupRestoreOutcome,
  onNavigateTransactions,
  onNavigateIncomes,
  onNavigateCards,
  onNavigateAnalytics,
  onNavigateAlerts,
  onNavigateSettings,
  onOpenCategoryTransactions,
}: HomePageProps) {
  const thisMonth = currentYearMonth();
  const [criticalUnreadAlerts, setCriticalUnreadAlerts] = useState<Alert[]>([]);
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
  const [budgetProgressState, setBudgetProgressState] =
    useState<BudgetProgressState>({
      status: "loading",
    });
  const [forecastState, setForecastState] = useState<ForecastState>({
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

    listAlerts("UNREAD")
      .then((items) => {
        if (!cancelled) {
          setCriticalUnreadAlerts(
            items.filter((item) => item.severity === "CRITICAL"),
          );
        }
      })
      .catch(() => {
        // 重要通知バナーの取得失敗時は非表示のままにする
      });

    return () => {
      cancelled = true;
    };
  }, [alertsUpdatedSeq]);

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
    setForecastState({ status: "loading" });

    ensurePlannedIncomes()
      .then(() =>
        Promise.all([
          getMonthlyIncomeSummary(thisMonth.year, thisMonth.month),
          getBalanceForecast(HOME_FORECAST_DAYS),
        ]),
      )
      .then(([summary, forecast]) => {
        if (!cancelled) {
          setIncomeState({ status: "ready", summary });
          setForecastState({ status: "ready", forecast });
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
          setForecastState({
            status: "error",
            message: formatErrorMessage(
              error,
              "残高の見通しの取得に失敗しました。",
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
    setBudgetProgressState({ status: "loading" });

    getMonthlyBudgetProgress(thisMonth.year, thisMonth.month)
      .then((progress) => {
        if (!cancelled) {
          setBudgetProgressState({ status: "ready", progress });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setBudgetProgressState({
            status: "error",
            message: formatErrorMessage(
              error,
              "今月の予算の進み具合の取得に失敗しました。",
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
      {startupRestoreOutcome && (
        <div
          className={
            startupRestoreOutcome.status === "FAILED"
              ? "backup-restore-result-banner is-failed"
              : "backup-restore-result-banner is-restored"
          }
          role={startupRestoreOutcome.status === "FAILED" ? "alert" : "status"}
        >
          <div className="backup-restore-result-text">
            <strong>
              {startupRestoreOutcome.status === "FAILED"
                ? "復元できませんでした。今のデータのまま起動しました"
                : "復元しました"}
            </strong>
            {startupRestoreOutcome.status === "FAILED" &&
              startupRestoreOutcome.reason && (
                <span>理由: {startupRestoreOutcome.reason}</span>
              )}
          </div>
          <div className="row-actions">
            {startupRestoreOutcome.status === "FAILED" && (
              <button
                type="button"
                className="button button-small button-secondary"
                onClick={onNavigateSettings}
              >
                設定で確認する
              </button>
            )}
            <button
              type="button"
              className="button button-small button-ghost"
              onClick={onDismissStartupRestoreOutcome}
            >
              閉じる
            </button>
          </div>
        </div>
      )}

      {criticalUnreadAlerts.length > 0 && (
        <div className="home-critical-banner" role="alert">
          <div className="home-critical-banner-main">
            <AlertSeverityBadge severity="CRITICAL" />
            <span className="home-critical-banner-text">
              {criticalUnreadAlerts[0].title}
              {criticalUnreadAlerts.length > 1
                ? ` (ほか ${criticalUnreadAlerts.length - 1} 件の重要な通知)`
                : ""}
            </span>
          </div>
          <button
            type="button"
            className="button button-small button-danger"
            onClick={onNavigateAlerts}
          >
            通知を見る
          </button>
        </div>
      )}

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

      {/* 今月の予算の進み具合 */}
      <section className="panel" aria-label="今月の予算の進み具合">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">今月の予算の進み具合</h2>
            <p className="muted-text section-subnote">
              {formatYearMonth(thisMonth)} の確定＋暫定支出とローン返済を予算と比べます(80%・100%に目盛り)。
            </p>
          </div>
          <button
            type="button"
            className="button button-secondary button-small"
            onClick={onNavigateSettings}
          >
            予算を設定
          </button>
        </div>

        {budgetProgressState.status === "loading" && (
          <p className="muted-text">読み込み中...</p>
        )}
        {budgetProgressState.status === "error" && (
          <p className="error-text" role="alert">
            {budgetProgressState.message}
          </p>
        )}
        {budgetProgressState.status === "ready" &&
          (budgetProgressState.progress.items.length === 0 ? (
            <p className="muted-text">
              予算がまだ設定されていません。「予算を設定」から支出全体やカテゴリごとの月間予算を登録できます。
            </p>
          ) : (
            <ul className="budget-progress-list">
              {budgetProgressState.progress.items.map((item) => {
                const isExceeded = item.status === "EXCEEDED";
                const isWarning = item.status === "WARNING";
                return (
                  <li key={item.budgetId} className="budget-progress-item">
                    <div className="budget-progress-header">
                      <div className="budget-progress-title-group">
                        {item.categoryColor && (
                          <ColorDot color={item.categoryColor} />
                        )}
                        <span className="budget-progress-name">
                          {item.categoryName}
                        </span>
                        {isExceeded && (
                          <span className="badge badge-danger">超過</span>
                        )}
                        {isWarning && (
                          <span className="badge badge-warning">80%超</span>
                        )}
                      </div>
                      <div className="budget-progress-numbers">
                        <span className="budget-progress-ratio">
                          {formatYen(item.spentAmount)} /{" "}
                          {formatYen(item.monthlyLimit)} (
                          {Math.round(item.usageRate)}%)
                        </span>
                        <span
                          className={
                            item.remainingAmount < 0
                              ? "budget-progress-remaining is-exceeded"
                              : "budget-progress-remaining"
                          }
                        >
                          {item.remainingAmount < 0
                            ? `超過 ${formatYen(Math.abs(item.remainingAmount))}`
                            : `残り ${formatYen(item.remainingAmount)}`}
                        </span>
                      </div>
                    </div>
                    <BudgetProgressBar
                      label={item.categoryName}
                      usageRate={item.usageRate}
                      status={item.status}
                    />
                  </li>
                );
              })}
            </ul>
          ))}
      </section>

      {/* 残高の見通し(今後60日) */}
      <section className="panel" aria-label="残高の見通し">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">残高の見通し(今後60日)</h2>
            {forecastState.status === "ready" && (
              <p className="muted-text section-subnote">
                {forecastState.forecast.currentBalance !== null &&
                forecastState.forecast.balanceOn
                  ? `${forecastState.forecast.bankAccountName}: ${formatYen(forecastState.forecast.currentBalance)} (${forecastState.forecast.balanceOn} 時点)`
                  : `${forecastState.forecast.bankAccountName}: 残高未登録`}
              </p>
            )}
          </div>
          <button
            type="button"
            className="button button-secondary button-small"
            onClick={onNavigateIncomes}
          >
            ゆうちょCSV取り込み
          </button>
        </div>

        {forecastState.status === "loading" && (
          <p className="muted-text">読み込み中...</p>
        )}
        {forecastState.status === "error" && (
          <p className="error-text" role="alert">
            {forecastState.message}
          </p>
        )}
        {forecastState.status === "ready" && (
          <div className="forecast-body">
            {forecastState.forecast.reliability === "MISSING" && (
              <p className="warning-banner" role="status">
                口座残高がまだ登録されていないため、引き落とし後の見込み残高を計算できません。ゆうちょのCSVを取り込むと残高の見通しが正確になります。
              </p>
            )}
            {forecastState.forecast.reliability === "STALE" && (
              <p className="warning-banner" role="status">
                口座残高が{" "}
                {forecastState.forecast.balanceAgeDays !== null
                  ? `${forecastState.forecast.balanceAgeDays} 日前`
                  : "14日以上前"}
                ({forecastState.forecast.balanceOn})の情報です。ゆうちょのCSVを取り込むと残高の見通しが正確になります。
              </p>
            )}
            {forecastState.forecast.firstShortage && (
              <div className="forecast-shortage-alert" role="alert">
                <AlertSeverityBadge severity="CRITICAL" />
                <span>
                  <strong>残高不足の見込み:</strong>{" "}
                  {forecastState.forecast.firstShortage.date} の{" "}
                  {forecastState.forecast.firstShortage.paymentName} (
                  {formatYen(
                    forecastState.forecast.firstShortage.paymentAmount,
                  )}
                  ) で{" "}
                  <strong>
                    {formatYen(
                      forecastState.forecast.firstShortage.shortageAmount,
                    )}{" "}
                    不足
                  </strong>
                  します。
                </span>
              </div>
            )}

            {forecastState.forecast.events.length === 0 ? (
              <p className="muted-text">
                残高日付より後・今後60日以内の引き落としや予定の収入はありません。
              </p>
            ) : (
              <div className="table-scroll">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>日付</th>
                      <th>種別</th>
                      <th>内容</th>
                      <th className="col-numeric">増減</th>
                      <th className="col-numeric">見込み残高</th>
                    </tr>
                  </thead>
                  <tbody>
                    {forecastState.forecast.events.map((ev) => {
                      const rowKey = `${ev.kind}-${ev.sourceId}-${ev.date}-${ev.installmentNumber ?? 0}`;
                      return (
                        <tr
                          key={rowKey}
                          className={
                            ev.isShortage ? "forecast-row-shortage" : undefined
                          }
                        >
                          <td className="col-date">
                            <div className="date-cell">
                              <span>{ev.date}</span>
                              {ev.isShifted && ev.scheduledDate && (
                                <span className="shift-note">
                                  {formatShiftNote(ev.scheduledDate, ev.date)}
                                </span>
                              )}
                            </div>
                          </td>
                          <td>
                            <span
                              className={
                                ev.kind === "PLANNED_INCOME"
                                  ? "badge badge-accent"
                                  : "badge badge-neutral"
                              }
                            >
                              {formatForecastEventKind(ev.kind)}
                            </span>
                          </td>
                          <td>
                            <div className="shop-cell">
                              <span className="shop-name">{ev.name}</span>
                              {ev.installmentNumber !== null &&
                                ev.paymentCount !== null && (
                                  <span className="shop-memo">
                                    {ev.installmentNumber}/{ev.paymentCount}
                                    回目
                                    {ev.cardName ? ` ・ ${ev.cardName}` : ""}
                                  </span>
                                )}
                            </div>
                          </td>
                          <td
                            className={
                              ev.delta >= 0
                                ? "col-numeric amount-cell balance-positive"
                                : "col-numeric amount-cell"
                            }
                          >
                            {formatSignedYen(ev.delta)}
                          </td>
                          <td
                            className={
                              ev.isShortage
                                ? "col-numeric amount-cell balance-negative"
                                : "col-numeric amount-cell"
                            }
                          >
                            {ev.projectedBalance !== null ? (
                              <span className="forecast-balance-cell">
                                {ev.isShortage && (
                                  <span className="badge badge-danger">
                                    不足
                                  </span>
                                )}
                                <span>{formatYen(ev.projectedBalance)}</span>
                              </span>
                            ) : (
                              <span className="muted-text">—</span>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}
      </section>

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
