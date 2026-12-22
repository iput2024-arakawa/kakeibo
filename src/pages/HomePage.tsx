import { useEffect, useState } from "react";
import {
  getMonthlyExpenseTotal,
  listUpcomingPayments,
  type AppInfo,
  type UpcomingPayment,
} from "../api";
import {
  currentYearMonth,
  formatErrorMessage,
  formatShiftNote,
  formatUpcomingPaymentKind,
  formatYearMonth,
  formatYen,
} from "../utils/format";

type AppInfoState =
  | { status: "loading" }
  | { status: "ready"; data: AppInfo }
  | { status: "error"; message: string };

type MonthlyTotalState =
  | { status: "loading" }
  | { status: "ready"; total: number }
  | { status: "error"; message: string };

type UpcomingState =
  | { status: "loading" }
  | { status: "ready"; items: UpcomingPayment[] }
  | { status: "error"; message: string };

interface HomePageProps {
  appInfoState: AppInfoState;
  onNavigateTransactions: () => void;
  onNavigateCards: () => void;
}

const HOME_UPCOMING_DAYS = 30;

export function HomePage({
  appInfoState,
  onNavigateTransactions,
  onNavigateCards,
}: HomePageProps) {
  const thisMonth = currentYearMonth();
  const [totalState, setTotalState] = useState<MonthlyTotalState>({
    status: "loading",
  });
  const [upcomingState, setUpcomingState] = useState<UpcomingState>({
    status: "loading",
  });

  useEffect(() => {
    let cancelled = false;
    setTotalState({ status: "loading" });

    getMonthlyExpenseTotal(thisMonth.year, thisMonth.month)
      .then((total) => {
        if (!cancelled) {
          setTotalState({ status: "ready", total });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setTotalState({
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

  const upcomingTotal =
    upcomingState.status === "ready"
      ? upcomingState.items.reduce((sum, item) => sum + item.amount, 0)
      : 0;

  return (
    <div className="page-stack">
      <section className="panel summary-hero" aria-label="今月の支出合計">
        <div className="summary-hero-header">
          <div>
            <h2 className="panel-title">今月の支出</h2>
            <p className="muted-text">{formatYearMonth(thisMonth)}</p>
          </div>
          <button
            type="button"
            className="button button-secondary"
            onClick={onNavigateTransactions}
          >
            明細を見る
          </button>
        </div>

        <div className="summary-hero-value">
          {totalState.status === "loading" && (
            <p className="muted-text">読み込み中...</p>
          )}
          {totalState.status === "error" && (
            <p className="error-text" role="alert">
              {totalState.message}
            </p>
          )}
          {totalState.status === "ready" && (
            <p className="amount-hero">{formatYen(totalState.total)}</p>
          )}
        </div>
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
