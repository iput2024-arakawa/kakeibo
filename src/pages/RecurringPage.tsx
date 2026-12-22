import { useCallback, useEffect, useState } from "react";
import {
  getRecurringSummary,
  upsertRecurringMark,
  type RecurringMarkStatus,
  type RecurringPayment,
  type RecurringSummary,
} from "../api";
import { ColorDot } from "../components/ColorDot";
import {
  formatErrorMessage,
  formatPaymentMethod,
  formatRecurringKind,
  formatRecurringMarkStatus,
  formatYen,
} from "../utils/format";

interface RecurringPageProps {
  csvDetectedSeq: number;
  emailSyncedSeq: number;
}

const MARK_STATUS_OPTIONS: readonly {
  value: RecurringMarkStatus;
  label: string;
}[] = [
  { value: "KEEP", label: "必要" },
  { value: "CANCEL_PLANNED", label: "解約予定" },
  { value: "IGNORE", label: "固定費ではない" },
];

export function RecurringPage({
  csvDetectedSeq,
  emailSyncedSeq,
}: RecurringPageProps) {
  const [summary, setSummary] = useState<RecurringSummary | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busyShopKey, setBusyShopKey] = useState<string | null>(null);

  // 行ごとのメモ編集中ドラフト(shopKey -> 入力中テキスト)
  const [memoDrafts, setMemoDrafts] = useState<Record<string, string>>({});

  const loadData = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const data = await getRecurringSummary();
      setSummary(data);
      const nextDrafts: Record<string, string> = {};
      for (const item of data.items) {
        nextDrafts[item.shopKey] = item.memo ?? "";
      }
      for (const item of data.possiblyStoppedItems) {
        if (nextDrafts[item.shopKey] === undefined) {
          nextDrafts[item.shopKey] = item.memo ?? "";
        }
      }
      setMemoDrafts(nextDrafts);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "固定費・サブスクの検出に失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadData();
  }, [loadData, csvDetectedSeq, emailSyncedSeq]);

  const handleStatusChange = async (
    item: RecurringPayment,
    nextStatus: RecurringMarkStatus,
  ) => {
    setSaveError(null);
    setNotice(null);
    setBusyShopKey(item.shopKey);
    try {
      const currentMemo = memoDrafts[item.shopKey] ?? item.memo ?? "";
      await upsertRecurringMark({
        shopKey: item.shopKey,
        status: nextStatus,
        memo: currentMemo.trim().length > 0 ? currentMemo.trim() : null,
      });
      await loadData();
      setNotice(
        `「${item.shopName}」を「${formatRecurringMarkStatus(nextStatus)}」に更新しました。`,
      );
    } catch (error: unknown) {
      setSaveError(
        formatErrorMessage(error, "固定費の状態更新に失敗しました。"),
      );
    } finally {
      setBusyShopKey(null);
    }
  };

  const handleSaveMemo = async (item: RecurringPayment) => {
    setSaveError(null);
    setNotice(null);
    setBusyShopKey(item.shopKey);
    try {
      const rawMemo = memoDrafts[item.shopKey] ?? "";
      await upsertRecurringMark({
        shopKey: item.shopKey,
        status: item.markStatus,
        memo: rawMemo.trim().length > 0 ? rawMemo.trim() : null,
      });
      await loadData();
      setNotice(`「${item.shopName}」のメモを保存しました。`);
    } catch (error: unknown) {
      setSaveError(
        formatErrorMessage(error, "固定費メモの保存に失敗しました。"),
      );
    } finally {
      setBusyShopKey(null);
    }
  };

  return (
    <div className="page-stack">
      <section className="panel" aria-label="固定費の合計">
        <div className="summary-hero-header">
          <div>
            <h2 className="panel-title">毎月の固定費・年間の見込み</h2>
            <p className="muted-text section-subnote">
              直近6か月の支出から毎月繰り返される支払いを自動検出し、「固定費ではない」を除いて集計しています。
            </p>
          </div>
          <button
            type="button"
            className="button button-secondary button-small"
            disabled={isLoading}
            onClick={() => void loadData()}
          >
            {isLoading ? "更新中..." : "再検出"}
          </button>
        </div>

        <div className="recurring-hero-grid">
          <div className="recurring-hero-card">
            <span className="summary-metric-label">毎月の固定費</span>
            <p className="amount-hero">
              {formatYen(summary?.monthlyTotal ?? 0)}
            </p>
            <span className="muted-text recurring-hero-sub">
              対象 {summary?.activeCount ?? 0}件
            </span>
          </div>

          <div className="recurring-hero-card">
            <span className="summary-metric-label">年間の見込み(×12か月)</span>
            <p className="amount-hero">
              {formatYen(summary?.annualTotal ?? 0)}
            </p>
            <span className="muted-text recurring-hero-sub">
              基準日: {summary?.asOf ?? "—"}
            </span>
          </div>

          <div
            className={
              (summary?.cancelPlannedCount ?? 0) > 0
                ? "recurring-hero-card recurring-hero-card-cancel"
                : "recurring-hero-card"
            }
          >
            <span className="summary-metric-label">うち解約予定の分</span>
            <p className="recurring-cancel-amount">
              月 {formatYen(summary?.cancelPlannedMonthlyTotal ?? 0)}
            </p>
            <span className="recurring-cancel-annual">
              年間 {formatYen(summary?.cancelPlannedAnnualTotal ?? 0)} (
              {summary?.cancelPlannedCount ?? 0}件)
            </span>
          </div>
        </div>
      </section>

      <section className="panel" aria-label="検出された固定費・サブスク一覧">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">
              定期的な支払い一覧 ({summary?.items.length ?? 0}件)
            </h2>
            <p className="muted-text section-subnote">
              年間の見込みが大きい順に並んでいます。不要なものは「解約予定」にして見直しの目印にできます。
            </p>
          </div>
        </div>

        {loadError && (
          <p className="error-text form-error" role="alert">
            {loadError}
          </p>
        )}
        {saveError && (
          <p className="error-text form-error" role="alert">
            {saveError}
          </p>
        )}
        {notice && (
          <p className="info-banner watch-notice" role="status">
            {notice}
          </p>
        )}

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : !summary || summary.items.length === 0 ? (
          <p className="muted-text">
            定期的な支払いはまだ検出されていません。2か月以上続けて同じ店の支出が登録されると自動で表示されます。
          </p>
        ) : (
          <div className="table-scroll">
            <table className="data-table recurring-table">
              <thead>
                <tr>
                  <th>店名・メモ</th>
                  <th>種類</th>
                  <th>カテゴリ</th>
                  <th>支払方法</th>
                  <th className="col-numeric">月の平均</th>
                  <th className="col-numeric">年間の見込み</th>
                  <th>直近 / 次回予定</th>
                  <th>判定</th>
                </tr>
              </thead>
              <tbody>
                {summary.items.map((item) => {
                  const isBusy = busyShopKey === item.shopKey;
                  const draftMemo = memoDrafts[item.shopKey] ?? "";
                  const savedMemo = item.memo ?? "";
                  const isMemoDirty = draftMemo.trim() !== savedMemo;
                  const rowClass =
                    item.markStatus === "CANCEL_PLANNED"
                      ? "recurring-row-cancel"
                      : item.markStatus === "IGNORE"
                        ? "recurring-row-ignore"
                        : undefined;

                  return (
                    <tr key={item.shopKey} className={rowClass}>
                      <td className="recurring-shop-col">
                        <div className="recurring-shop-header">
                          <span className="shop-name">{item.shopName}</span>
                          {item.isNew && (
                            <span className="badge badge-accent">新しい</span>
                          )}
                          {item.markStatus === "CANCEL_PLANNED" && (
                            <span className="badge badge-warning">解約予定</span>
                          )}
                          {item.markStatus === "IGNORE" && (
                            <span className="badge badge-muted">集計外</span>
                          )}
                          {item.isPossiblyStopped &&
                            item.markStatus !== "IGNORE" && (
                              <span className="badge badge-neutral">
                                停止かも
                              </span>
                            )}
                        </div>
                        <div className="recurring-memo-row">
                          <input
                            type="text"
                            className="text-input recurring-memo-input"
                            aria-label={`${item.shopName}のメモ`}
                            maxLength={500}
                            placeholder="メモ(解約手順・更新月など)"
                            value={draftMemo}
                            disabled={isBusy}
                            onChange={(e) =>
                              setMemoDrafts((prev) => ({
                                ...prev,
                                [item.shopKey]: e.target.value,
                              }))
                            }
                            onKeyDown={(e) => {
                              if (e.key === "Enter" && isMemoDirty && !isBusy) {
                                e.preventDefault();
                                void handleSaveMemo(item);
                              }
                            }}
                          />
                          {isMemoDirty && (
                            <button
                              type="button"
                              className="button button-small button-secondary"
                              disabled={isBusy}
                              onClick={() => void handleSaveMemo(item)}
                            >
                              保存
                            </button>
                          )}
                        </div>
                      </td>
                      <td>
                        <span
                          className={
                            item.kind === "SUBSCRIPTION"
                              ? "badge badge-accent"
                              : "badge badge-neutral"
                          }
                        >
                          {formatRecurringKind(item.kind)}
                        </span>
                      </td>
                      <td>
                        <span className="category-chip">
                          <ColorDot color={item.categoryColor} />
                          <span>{item.categoryName}</span>
                        </span>
                      </td>
                      <td className="col-method">
                        {formatPaymentMethod(item.paymentMethod, item.cardName)}
                      </td>
                      <td className="col-numeric">
                        <div className="recurring-amount-cell">
                          <span className="amount-cell">
                            {formatYen(item.monthlyAverage)}
                          </span>
                          <span className="recurring-sub-meta">
                            {item.occurrenceMonths}か月検出
                          </span>
                        </div>
                      </td>
                      <td className="col-numeric amount-cell">
                        {formatYen(item.annualEstimate)}
                      </td>
                      <td className="col-date">
                        <div className="recurring-date-cell">
                          <span>直近: {item.latestDate}</span>
                          <span className="recurring-sub-meta">
                            予定: {item.nextExpectedOn}
                          </span>
                        </div>
                      </td>
                      <td>
                        <select
                          aria-label={`${item.shopName}の判定`}
                          className="select-input recurring-status-select"
                          value={item.markStatus}
                          disabled={isBusy}
                          onChange={(e) =>
                            void handleStatusChange(
                              item,
                              e.target.value as RecurringMarkStatus,
                            )
                          }
                        >
                          {MARK_STATUS_OPTIONS.map((opt) => (
                            <option key={opt.value} value={opt.value}>
                              {opt.label}
                            </option>
                          ))}
                        </select>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="panel" aria-label="止まったかもしれない支払い">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">
              止まったかもしれない支払い (
              {summary?.possiblyStoppedItems.length ?? 0}件)
            </h2>
            <p className="muted-text section-subnote">
              次の予定日から7日過ぎても今月の支払いが見つからない項目です。解約手続きが完了したかの確認に使えます。
            </p>
          </div>
        </div>

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : !summary || summary.possiblyStoppedItems.length === 0 ? (
          <p className="muted-text">
            現在、止まったかもしれない支払いはありません。
          </p>
        ) : (
          <ul className="stopped-recurring-list">
            {summary.possiblyStoppedItems.map((item) => (
              <li
                key={item.shopKey}
                className={
                  item.markStatus === "CANCEL_PLANNED"
                    ? "stopped-recurring-item stopped-recurring-item-cancel"
                    : "stopped-recurring-item"
                }
              >
                <div className="stopped-recurring-main">
                  <div className="recurring-shop-header">
                    <strong>{item.shopName}</strong>
                    <span
                      className={
                        item.kind === "SUBSCRIPTION"
                          ? "badge badge-accent"
                          : "badge badge-neutral"
                      }
                    >
                      {formatRecurringKind(item.kind)}
                    </span>
                    {item.markStatus === "CANCEL_PLANNED" && (
                      <span className="badge badge-warning">解約予定</span>
                    )}
                  </div>
                  <span className="muted-text stopped-recurring-meta">
                    直近: {item.latestDate} ／ 予定だった日:{" "}
                    {item.nextExpectedOn} ／{" "}
                    {formatPaymentMethod(item.paymentMethod, item.cardName)}
                    {item.memo ? ` ／ メモ: ${item.memo}` : ""}
                  </span>
                </div>
                <div className="stopped-recurring-amounts">
                  <span className="amount-cell">
                    月 {formatYen(item.monthlyAverage)}
                  </span>
                  <span className="recurring-sub-meta">
                    年間 {formatYen(item.annualEstimate)}
                  </span>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
