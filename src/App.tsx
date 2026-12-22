import { useCallback, useEffect, useState } from "react";
import { countPendingDeposits, getAppInfo, type AppInfo } from "./api";
import { CardsPage } from "./pages/CardsPage";
import { HomePage } from "./pages/HomePage";
import { IncomesPage } from "./pages/IncomesPage";
import { SettingsPage } from "./pages/SettingsPage";
import { TransactionsPage } from "./pages/TransactionsPage";
import { formatErrorMessage } from "./utils/format";

type PageId =
  | "home"
  | "transactions"
  | "incomes"
  | "cards"
  | "analytics"
  | "settings";

interface NavItem {
  id: PageId;
  label: string;
}

const NAV_ITEMS: readonly NavItem[] = [
  { id: "home", label: "ホーム" },
  { id: "transactions", label: "明細" },
  { id: "incomes", label: "収入" },
  { id: "cards", label: "カード" },
  { id: "analytics", label: "分析" },
  { id: "settings", label: "設定" },
];

type AppInfoState =
  | { status: "loading" }
  | { status: "ready"; data: AppInfo }
  | { status: "error"; message: string };

export function App() {
  const [activePage, setActivePage] = useState<PageId>("home");
  const [appInfoState, setAppInfoState] = useState<AppInfoState>({
    status: "loading",
  });
  const [pendingDepositCount, setPendingDepositCount] = useState<number>(0);

  const refreshPendingDepositCount = useCallback(() => {
    countPendingDeposits()
      .then((count) => {
        setPendingDepositCount(count);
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

    return () => {
      cancelled = true;
    };
  }, []);

  const handleSelectPage = (page: PageId) => {
    setActivePage(page);
    refreshPendingDepositCount();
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
              const showBadge = item.id === "incomes" && pendingDepositCount > 0;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    className={isActive ? "nav-button is-active" : "nav-button"}
                    aria-current={isActive ? "page" : undefined}
                    onClick={() => handleSelectPage(item.id)}
                  >
                    <span>{item.label}</span>
                    {showBadge && (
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
        <header className="page-header">
          <h1 className="page-title">{currentNav.label}</h1>
        </header>

        {activePage === "home" && (
          <HomePage
            appInfoState={appInfoState}
            onNavigateTransactions={() => handleSelectPage("transactions")}
            onNavigateIncomes={() => handleSelectPage("incomes")}
            onNavigateCards={() => handleSelectPage("cards")}
          />
        )}
        {activePage === "transactions" && <TransactionsPage />}
        {activePage === "incomes" && (
          <IncomesPage onPendingCountChange={setPendingDepositCount} />
        )}
        {activePage === "cards" && <CardsPage />}
        {activePage === "settings" && <SettingsPage />}
        {activePage !== "home" &&
          activePage !== "transactions" &&
          activePage !== "incomes" &&
          activePage !== "cards" &&
          activePage !== "settings" && (
            <section className="panel" aria-label="画面の状態">
              <p className="placeholder-text">準備中</p>
            </section>
          )}
      </main>
    </div>
  );
}

export default App;
