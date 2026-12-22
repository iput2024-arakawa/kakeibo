import { useEffect, useState } from "react";
import { getMonthlyExpenseTotal, type AppInfo } from "../api";
import {
  currentYearMonth,
  formatErrorMessage,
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

interface HomePageProps {
  appInfoState: AppInfoState;
  onNavigateTransactions: () => void;
}

export function HomePage({
  appInfoState,
  onNavigateTransactions,
}: HomePageProps) {
  const thisMonth = currentYearMonth();
  const [totalState, setTotalState] = useState<MonthlyTotalState>({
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
