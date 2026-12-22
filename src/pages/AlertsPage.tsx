import { useCallback, useEffect, useState } from "react";
import {
  countUnreadAlerts,
  evaluateAlertsNow,
  listAlerts,
  markAlertRead,
  markAllAlertsRead,
  resolveAlert,
  type Alert,
  type AlertFilter,
} from "../api";
import { AlertSeverityBadge } from "../components/AlertComponents";
import { formatDateTimeJst, formatErrorMessage } from "../utils/format";

interface AlertsPageProps {
  alertsUpdatedSeq: number;
  onUnreadCountChange: (count: number) => void;
  onNavigateHome: () => void;
  onNavigateTransactions: () => void;
  onNavigateReview: () => void;
  onNavigateIncomes: () => void;
  onNavigateCards: () => void;
  onNavigateRecurring: () => void;
  onNavigateAnalytics: () => void;
  onNavigateSettings: () => void;
}

const FILTER_TABS: readonly { id: AlertFilter; label: string }[] = [
  { id: "UNREAD", label: "未読" },
  { id: "READ", label: "既読" },
  { id: "RESOLVED", label: "解決済み" },
  { id: "ALL", label: "すべて" },
];

export function AlertsPage({
  alertsUpdatedSeq,
  onUnreadCountChange,
  onNavigateHome,
  onNavigateTransactions,
  onNavigateReview,
  onNavigateIncomes,
  onNavigateCards,
  onNavigateRecurring,
  onNavigateAnalytics,
  onNavigateSettings,
}: AlertsPageProps) {
  const [filter, setFilter] = useState<AlertFilter>("UNREAD");
  const [alerts, setAlerts] = useState<Alert[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [isEvaluating, setIsEvaluating] = useState<boolean>(false);
  const [isMarkingAll, setIsMarkingAll] = useState<boolean>(false);

  const loadData = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const [items, unread] = await Promise.all([
        listAlerts(filter),
        countUnreadAlerts(),
      ]);
      setAlerts(items);
      onUnreadCountChange(unread);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "通知一覧の読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [filter, onUnreadCountChange]);

  useEffect(() => {
    void loadData();
  }, [loadData, alertsUpdatedSeq]);

  const handleMarkRead = async (id: number) => {
    setActionError(null);
    setNotice(null);
    setBusyId(id);
    try {
      await markAlertRead(id);
      await loadData();
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "既読の更新に失敗しました。"),
      );
    } finally {
      setBusyId(null);
    }
  };

  const handleResolve = async (id: number) => {
    setActionError(null);
    setNotice(null);
    setBusyId(id);
    try {
      await resolveAlert(id);
      await loadData();
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "解決済みの更新に失敗しました。"),
      );
    } finally {
      setBusyId(null);
    }
  };

  const handleMarkAllRead = async () => {
    setActionError(null);
    setNotice(null);
    setIsMarkingAll(true);
    try {
      const updatedCount = await markAllAlertsRead();
      await loadData();
      setNotice(
        updatedCount > 0
          ? `${updatedCount} 件の通知を既読にしました。`
          : "未読の通知はありません。",
      );
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "すべて既読にする処理に失敗しました。"),
      );
    } finally {
      setIsMarkingAll(false);
    }
  };

  const handleEvaluateNow = async () => {
    setActionError(null);
    setNotice(null);
    setIsEvaluating(true);
    try {
      const res = await evaluateAlertsNow();
      await loadData();
      if (res.createdCount === 0 && res.resolvedCount === 0) {
        setNotice("通知をチェックしました。新しい変化はありません。");
      } else {
        setNotice(
          `通知をチェックしました(新規 ${res.createdCount}件 / 自動解決 ${res.resolvedCount}件)。`,
        );
      }
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "通知の再チェックに失敗しました。"),
      );
    } finally {
      setIsEvaluating(false);
    }
  };

  const renderRelatedLink = (alert: Alert) => {
    if (alert.kind === "CSV_ONLY" || alert.kind === "EMAIL_ONLY") {
      if (alert.resolvedAt === null) {
        return (
          <button
            type="button"
            className="button button-small button-secondary"
            onClick={onNavigateReview}
          >
            要確認を見る
          </button>
        );
      }
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateTransactions}
        >
          明細を見る
        </button>
      );
    }

    if (alert.kind === "BUDGET_80" || alert.kind === "BUDGET_100") {
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateAnalytics}
        >
          分析を見る
        </button>
      );
    }

    if (alert.kind === "BALANCE_SHORTAGE") {
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateHome}
        >
          残高の見通しを見る
        </button>
      );
    }

    if (alert.kind === "BALANCE_STALE") {
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateIncomes}
        >
          ゆうちょCSVを取り込む
        </button>
      );
    }

    if (alert.kind === "RECURRING_NEW") {
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateRecurring}
        >
          固定費を見る
        </button>
      );
    }

    if (alert.relatedCardId !== null || alert.relatedLoanId !== null) {
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateCards}
        >
          カード・ローンを見る
        </button>
      );
    }

    if (alert.relatedTransactionId !== null) {
      return (
        <button
          type="button"
          className="button button-small button-secondary"
          onClick={onNavigateTransactions}
        >
          明細を見る
        </button>
      );
    }

    return null;
  };

  return (
    <div className="page-stack">
      <section className="panel" aria-label="通知一覧">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">通知一覧</h2>
            <p className="muted-text section-subnote">
              予算の超過・引き落とし前の残高不足・要確認の利用・解約予定カードの支払い完了などをお知らせします。
            </p>
          </div>
          <div className="row-actions">
            <button
              type="button"
              className="button button-secondary button-small"
              disabled={isEvaluating}
              onClick={() => void handleEvaluateNow()}
            >
              {isEvaluating ? "チェック中..." : "今すぐチェック"}
            </button>
            <button
              type="button"
              className="button button-secondary button-small"
              disabled={isMarkingAll}
              onClick={() => void handleMarkAllRead()}
            >
              {isMarkingAll ? "更新中..." : "すべて既読にする"}
            </button>
            <button
              type="button"
              className="button button-ghost button-small"
              onClick={onNavigateSettings}
            >
              通知設定
            </button>
          </div>
        </div>

        <div
          className="tab-list alert-filter-tabs"
          role="tablist"
          aria-label="通知の絞り込み"
        >
          {FILTER_TABS.map((tab) => {
            const isSelected = tab.id === filter;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={isSelected}
                className={isSelected ? "tab-button is-active" : "tab-button"}
                onClick={() => {
                  setNotice(null);
                  setFilter(tab.id);
                }}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        {loadError && (
          <p className="error-text form-error" role="alert">
            {loadError}
          </p>
        )}
        {actionError && (
          <p className="error-text form-error" role="alert">
            {actionError}
          </p>
        )}
        {notice && (
          <p className="info-banner watch-notice" role="status">
            {notice}
          </p>
        )}

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : alerts.length === 0 ? (
          <p className="muted-text">
            {filter === "UNREAD"
              ? "未読の通知はありません。"
              : filter === "READ"
                ? "既読(未解決)の通知はありません。"
                : filter === "RESOLVED"
                  ? "解決済みの通知はありません。"
                  : "通知はまだありません。"}
          </p>
        ) : (
          <ul className="alert-list">
            {alerts.map((alert) => {
              const isResolved = alert.resolvedAt !== null;
              const isRead = alert.readAt !== null;
              const isBusy = busyId === alert.id;
              const itemClass = isResolved
                ? "alert-item is-resolved"
                : alert.severity === "CRITICAL"
                  ? "alert-item alert-item-critical"
                  : alert.severity === "WARNING"
                    ? "alert-item alert-item-warning"
                    : "alert-item alert-item-info";

              return (
                <li key={alert.id} className={itemClass}>
                  <div className="alert-item-header">
                    <div className="alert-item-badges">
                      <AlertSeverityBadge severity={alert.severity} />
                      {isResolved ? (
                        <span className="badge badge-muted">解決済み</span>
                      ) : isRead ? (
                        <span className="badge badge-neutral">既読</span>
                      ) : (
                        <span className="badge badge-accent">未読</span>
                      )}
                      <span className="alert-item-time">
                        {formatDateTimeJst(alert.createdAt)}
                      </span>
                    </div>

                    <div className="row-actions">
                      {renderRelatedLink(alert)}
                      {!isResolved && !isRead && (
                        <button
                          type="button"
                          className="button button-small button-secondary"
                          disabled={isBusy}
                          onClick={() => void handleMarkRead(alert.id)}
                        >
                          既読にする
                        </button>
                      )}
                      {!isResolved && (
                        <button
                          type="button"
                          className="button button-small button-primary"
                          disabled={isBusy}
                          onClick={() => void handleResolve(alert.id)}
                        >
                          解決にする
                        </button>
                      )}
                    </div>
                  </div>

                  <h3 className="alert-item-title">{alert.title}</h3>
                  <p className="alert-item-message">{alert.message}</p>
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
