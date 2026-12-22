import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import {
  countNeedsReviewExpenses,
  countPendingDeposits,
  countUnreadAlerts,
  getAppInfo,
  takeStartupRestoreOutcome,
  type AlertsUpdatedPayload,
  type AppInfo,
  type CsvDetectedPayload,
  type EmailSyncedPayload,
  type StartupRestoreOutcome,
} from "./api";
import { AlertsPage } from "./pages/AlertsPage";
import { AnalyticsPage } from "./pages/AnalyticsPage";
import { CardsPage } from "./pages/CardsPage";
import { HomePage } from "./pages/HomePage";
import { IncomesPage } from "./pages/IncomesPage";
import { RecurringPage } from "./pages/RecurringPage";
import { ReviewPage } from "./pages/ReviewPage";
import { SettingsPage } from "./pages/SettingsPage";
import { TransactionsPage } from "./pages/TransactionsPage";
import {
  formatCardIssuer,
  formatErrorMessage,
  type YearMonth,
} from "./utils/format";

type PageId =
  | "home"
  | "transactions"
  | "review"
  | "alerts"
  | "incomes"
  | "cards"
  | "recurring"
  | "analytics"
  | "settings";

interface NavItem {
  id: PageId;
  label: string;
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: "home", label: "ホーム" },
  { id: "transactions", label: "明細" },
  { id: "review", label: "要確認" },
  { id: "alerts", label: "通知" },
  { id: "incomes", label: "収入" },
  { id: "cards", label: "カード" },
  { id: "recurring", label: "固定費" },
  { id: "analytics", label: "分析" },
  { id: "settings", label: "設定" },
];

type AppInfoState =
  | { status: "loading" }
  | { status: "ready"; data: AppInfo }
  | { status: "error"; message: string };

// StrictMode の二重実行でも一度限りの起動時復元結果を取りこぼさないよう Promise を共有する
let startupRestoreOutcomePromise: Promise<StartupRestoreOutcome | null> | null =
  null;

function fetchStartupRestoreOutcomeOnce(): Promise<StartupRestoreOutcome | null> {
  if (!startupRestoreOutcomePromise) {
    startupRestoreOutcomePromise = takeStartupRestoreOutcome();
  }
  return startupRestoreOutcomePromise;
}

export function App() {
  const [activePage, setActivePage] = useState<PageId>("home");
  const [appInfoState, setAppInfoState] = useState<AppInfoState>({
    status: "loading",
  });
  const [pendingDepositCount, setPendingDepositCount] = useState<number>(0);
  const [needsReviewCount, setNeedsReviewCount] = useState<number>(0);
  const [unreadAlertCount, setUnreadAlertCount] = useState<number>(0);
  const [detectedCsvBanner, setDetectedCsvBanner] =
    useState<CsvDetectedPayload | null>(null);
  const [startupRestoreOutcome, setStartupRestoreOutcome] =
    useState<StartupRestoreOutcome | null>(null);
  const [csvDetectedSeq, setCsvDetectedSeq] = useState<number>(0);
  const [emailSyncedSeq, setEmailSyncedSeq] = useState<number>(0);
  const [alertsUpdatedSeq, setAlertsUpdatedSeq] = useState<number>(0);
  const [transactionsInitialFilter, setTransactionsInitialFilter] = useState<{
    yearMonth: YearMonth;
    categoryId: number;
    seq: number;
  } | null>(null);

  const refreshBadgeCounts = useCallback(() => {
    countPendingDeposits()
      .then((count) => {
        setPendingDepositCount(count);
      })
      .catch(() => {
        // ナビゲーションバッジ取得失敗時は既存表示を維持する
      });

    countNeedsReviewExpenses()
      .then((count) => {
        setNeedsReviewCount(count);
      })
      .catch(() => {
        // ナビゲーションバッジ取得失敗時は既存表示を維持する
      });

    countUnreadAlerts()
      .then((count) => {
        setUnreadAlertCount(count);
      })
      .catch(() => {
        // ナビゲーションバッジ取得失敗時は既存表示を維持する
      });
  }, []);

  useEffect(() => {
    let cancelled = false;

    getAppInfo()
      .then((data) => {
        if (!cancelled) {
          setAppInfoState({ status: "ready", data });
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setAppInfoState({
            status: "error",
            message: formatErrorMessage(
              error,
              "アプリ情報の取得に失敗しました。",
            ),
          });
        }
      });

    countPendingDeposits()
      .then((count) => {
        if (!cancelled) {
          setPendingDepositCount(count);
        }
      })
      .catch(() => {
        // 初期取得失敗時は 0 のままにする
      });

    countNeedsReviewExpenses()
      .then((count) => {
        if (!cancelled) {
          setNeedsReviewCount(count);
        }
      })
      .catch(() => {
        // 初期取得失敗時は 0 のままにする
      });

    countUnreadAlerts()
      .then((count) => {
        if (!cancelled) {
          setUnreadAlertCount(count);
        }
      })
      .catch(() => {
        // 初期取得失敗時は 0 のままにする
      });

    fetchStartupRestoreOutcomeOnce()
      .then((outcome) => {
        if (!cancelled && outcome) {
          setStartupRestoreOutcome(outcome);
        }
      })
      .catch(() => {
        // 起動時復元結果の取得失敗時は非表示のままにする
      });

    return () => {
      cancelled = true;
    };
  }, []);

  // フォルダ監視からの新しい CSV 検出イベントを受信する
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;

    void listen<CsvDetectedPayload>("csv-detected", (event) => {
      if (disposed) {
        return;
      }
      setDetectedCsvBanner(event.payload);
      setCsvDetectedSeq((seq) => seq + 1);
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // イベントリスナー登録失敗時は無視(Tauri 外プレビュー時など)
      });

    return () => {
      disposed = true;
      if (unlisten) {
        unlisten();
      }
    };
  }, []);

  // Gmail からのメール取り込み完了イベントを受信して画面と件数バッジを更新する
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;

    void listen<EmailSyncedPayload>("email-synced", () => {
      if (disposed) {
        return;
      }
      setEmailSyncedSeq((seq) => seq + 1);
      refreshBadgeCounts();
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // イベントリスナー登録失敗時は無視(Tauri 外プレビュー時など)
      });

    return () => {
      disposed = true;
      if (unlisten) {
        unlisten();
      }
    };
  }, [refreshBadgeCounts]);

  // バックエンドからの通知更新イベントを受信して未読バッジと通知一覧を更新する
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;

    void listen<AlertsUpdatedPayload>("alerts-updated", (event) => {
      if (disposed) {
        return;
      }
      setUnreadAlertCount(event.payload.unreadCount);
      setAlertsUpdatedSeq((seq) => seq + 1);
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {
        // イベントリスナー登録失敗時は無視(Tauri 外プレビュー時など)
      });

    return () => {
      disposed = true;
      if (unlisten) {
        unlisten();
      }
    };
  }, []);

  const handleSelectPage = (page: PageId) => {
    if (page !== "transactions") {
      setTransactionsInitialFilter(null);
    }
    setActivePage(page);
    refreshBadgeCounts();
  };

  const handleOpenCategoryTransactions = (
    yearMonth: YearMonth,
    categoryId: number,
  ) => {
    setTransactionsInitialFilter((prev) => ({
      yearMonth,
      categoryId,
      seq: (prev?.seq ?? 0) + 1,
    }));
    setActivePage("transactions");
    refreshBadgeCounts();
  };

  const currentNav =
    NAV_ITEMS.find((item) => item.id === activePage) ?? NAV_ITEMS[0];

  return (
    <div className="app-shell">
      <aside className="sidebar" aria-label="メインナビゲーション">
        <div className="sidebar-brand">
          <span className="sidebar-title">家計簿</span>
        </div>
        <nav className="sidebar-nav">
          <ul className="nav-list">
            {NAV_ITEMS.map((item) => {
              const isActive = item.id === activePage;
              const showIncomeBadge =
                item.id === "incomes" && pendingDepositCount > 0;
              const showReviewBadge =
                item.id === "review" && needsReviewCount > 0;
              const showAlertBadge =
                item.id === "alerts" && unreadAlertCount > 0;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    className={isActive ? "nav-button is-active" : "nav-button"}
                    aria-current={isActive ? "page" : undefined}
                    onClick={() => handleSelectPage(item.id)}
                  >
                    <span>{item.label}</span>
                    {showReviewBadge && (
                      <span
                        className="nav-badge nav-badge-danger"
                        aria-label={`要確認の明細 ${needsReviewCount}件`}
                      >
                        {needsReviewCount}
                      </span>
                    )}
                    {showAlertBadge && (
                      <span
                        className="nav-badge nav-badge-danger"
                        aria-label={`未読の通知 ${unreadAlertCount}件`}
                      >
                        {unreadAlertCount}
                      </span>
                    )}
                    {showIncomeBadge && (
                      <span
                        className="nav-badge"
                        aria-label={`未確認の入金 ${pendingDepositCount}件`}
                      >
                        {pendingDepositCount}
                      </span>
                    )}
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>
      </aside>

      <main className="content">
        {detectedCsvBanner && (
          <div className="csv-detected-banner" role="status">
            <div className="csv-detected-banner-text">
              <strong>新しいCSVが見つかりました</strong>
              <span>
                {detectedCsvBanner.kind === "CARD"
                  ? `${detectedCsvBanner.issuer ? formatCardIssuer(detectedCsvBanner.issuer) : "カード"}の明細CSV`
                  : "ゆうちょ銀行の入出金明細CSV"}
                : {detectedCsvBanner.fileName}
              </span>
            </div>
            <div className="row-actions">
              <button
                type="button"
                className="button button-small button-primary"
                onClick={() => {
                  const target: PageId =
                    detectedCsvBanner.kind === "CARD"
                      ? "transactions"
                      : "incomes";
                  setDetectedCsvBanner(null);
                  handleSelectPage(target);
                }}
              >
                {detectedCsvBanner.kind === "CARD"
                  ? "明細で確認する"
                  : "収入で確認する"}
              </button>
              <button
                type="button"
                className="button button-small button-ghost"
                onClick={() => setDetectedCsvBanner(null)}
              >
                閉じる
              </button>
            </div>
          </div>
        )}

        <header className="page-header">
          <h1 className="page-title">{currentNav.label}</h1>
        </header>

        {activePage === "home" && (
          <HomePage
            appInfoState={appInfoState}
            alertsUpdatedSeq={alertsUpdatedSeq}
            startupRestoreOutcome={startupRestoreOutcome}
            onDismissStartupRestoreOutcome={() => setStartupRestoreOutcome(null)}
            onNavigateTransactions={() => handleSelectPage("transactions")}
            onNavigateIncomes={() => handleSelectPage("incomes")}
            onNavigateCards={() => handleSelectPage("cards")}
            onNavigateAnalytics={() => handleSelectPage("analytics")}
            onNavigateAlerts={() => handleSelectPage("alerts")}
            onNavigateSettings={() => handleSelectPage("settings")}
            onOpenCategoryTransactions={handleOpenCategoryTransactions}
          />
        )}
        {activePage === "transactions" && (
          <TransactionsPage
            csvDetectedSeq={csvDetectedSeq}
            emailSyncedSeq={emailSyncedSeq}
            initialFilter={transactionsInitialFilter}
            onNeedsReviewCountChange={setNeedsReviewCount}
            onNavigateReview={() => handleSelectPage("review")}
          />
        )}
        {activePage === "review" && (
          <ReviewPage
            emailSyncedSeq={emailSyncedSeq}
            onNeedsReviewCountChange={setNeedsReviewCount}
          />
        )}
        {activePage === "alerts" && (
          <AlertsPage
            alertsUpdatedSeq={alertsUpdatedSeq}
            onUnreadCountChange={setUnreadAlertCount}
            onNavigateHome={() => handleSelectPage("home")}
            onNavigateTransactions={() => handleSelectPage("transactions")}
            onNavigateReview={() => handleSelectPage("review")}
            onNavigateIncomes={() => handleSelectPage("incomes")}
            onNavigateCards={() => handleSelectPage("cards")}
            onNavigateRecurring={() => handleSelectPage("recurring")}
            onNavigateAnalytics={() => handleSelectPage("analytics")}
            onNavigateSettings={() => handleSelectPage("settings")}
          />
        )}
        {activePage === "incomes" && (
          <IncomesPage
            csvDetectedSeq={csvDetectedSeq}
            onPendingCountChange={setPendingDepositCount}
          />
        )}
        {activePage === "cards" && <CardsPage />}
        {activePage === "recurring" && (
          <RecurringPage
            csvDetectedSeq={csvDetectedSeq}
            emailSyncedSeq={emailSyncedSeq}
          />
        )}
        {activePage === "analytics" && (
          <AnalyticsPage
            csvDetectedSeq={csvDetectedSeq}
            emailSyncedSeq={emailSyncedSeq}
            onOpenCategoryTransactions={handleOpenCategoryTransactions}
            onNavigateReview={() => handleSelectPage("review")}
            onNavigateRecurring={() => handleSelectPage("recurring")}
            onNavigateSettings={() => handleSelectPage("settings")}
          />
        )}
        {activePage === "settings" && (
          <SettingsPage
            emailSyncedSeq={emailSyncedSeq}
            startupRestoreOutcome={startupRestoreOutcome}
            onDismissStartupRestoreOutcome={() => setStartupRestoreOutcome(null)}
          />
        )}
      </main>
    </div>
  );
}

export default App;
