import { useEffect, useState } from "react";
import { getAppInfo, type AppInfo } from "./api";
import { CardsPage } from "./pages/CardsPage";
import { HomePage } from "./pages/HomePage";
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

    return () => {
      cancelled = true;
    };
  }, []);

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
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    className={isActive ? "nav-button is-active" : "nav-button"}
                    aria-current={isActive ? "page" : undefined}
                    onClick={() => setActivePage(item.id)}
                  >
                    {item.label}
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
            onNavigateTransactions={() => setActivePage("transactions")}
            onNavigateCards={() => setActivePage("cards")}
          />
        )}
        {activePage === "transactions" && <TransactionsPage />}
        {activePage === "cards" && <CardsPage />}
        {activePage === "settings" && <SettingsPage />}
        {activePage !== "home" &&
          activePage !== "transactions" &&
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
