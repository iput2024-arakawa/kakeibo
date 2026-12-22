import { useEffect, useState } from "react";
import { getAppInfo, type AppInfo } from "./api";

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

function formatErrorMessage(error: unknown): string {
  if (typeof error === "string" && error.trim().length > 0) {
    return error;
  }
  return "アプリ情報の取得に失敗しました。";
}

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
            message: formatErrorMessage(error),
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

        <section className="panel" aria-label="画面の状態">
          <p className="placeholder-text">準備中</p>
        </section>

        {activePage === "home" && (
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
        )}
      </main>
    </div>
  );
}

export default App;
