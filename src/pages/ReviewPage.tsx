import { useCallback, useEffect, useState } from "react";
import {
  confirmReviewExpense,
  discardExpense,
  listNeedsReviewExpenses,
  type Expense,
} from "../api";
import { ColorDot } from "../components/ColorDot";
import {
  formatErrorMessage,
  formatPaymentMethod,
  formatYen,
} from "../utils/format";

interface ReviewPageProps {
  emailSyncedSeq: number;
  onNeedsReviewCountChange: (count: number) => void;
}

export function ReviewPage({
  emailSyncedSeq,
  onNeedsReviewCountChange,
}: ReviewPageProps) {
  const [items, setItems] = useState<Expense[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<number | null>(null);
  const [confirmDiscardId, setConfirmDiscardId] = useState<number | null>(null);

  const loadData = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const list = await listNeedsReviewExpenses();
      setItems(list);
      onNeedsReviewCountChange(list.length);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "要確認の明細の読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, [onNeedsReviewCountChange]);

  useEffect(() => {
    void loadData();
  }, [loadData, emailSyncedSeq]);

  const handleConfirm = async (id: number) => {
    setActionError(null);
    setConfirmDiscardId(null);
    setBusyId(id);
    try {
      await confirmReviewExpense(id);
      await loadData();
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "明細の確定に失敗しました。"),
      );
    } finally {
      setBusyId(null);
    }
  };

  const handleDiscard = async (id: number) => {
    setActionError(null);
    setBusyId(id);
    try {
      await discardExpense(id);
      setConfirmDiscardId(null);
      await loadData();
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "明細の取り消しに失敗しました。"),
      );
    } finally {
      setBusyId(null);
    }
  };

  const csvOnlyCount = items.filter((i) => i.reviewReason === "CSV_ONLY").length;
  const emailOnlyCount = items.filter(
    (i) => i.reviewReason === "EMAIL_ONLY",
  ).length;

  return (
    <div className="page-stack">
      <section className="panel" aria-label="要確認の明細一覧">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">要確認の明細</h2>
            <p className="muted-text section-subnote">
              明細CSVと利用通知メールの突き合わせで対応が見つからなかった利用です。内容を確認し、「確定する」か「取り消す」を選んでください。
            </p>
          </div>
          {!isLoading && items.length > 0 && (
            <div className="toolbar-actions">
              {csvOnlyCount > 0 && (
                <span className="badge badge-danger">
                  メール未着(CSVのみ) {csvOnlyCount}件
                </span>
              )}
              {emailOnlyCount > 0 && (
                <span className="badge badge-warning">
                  CSV未反映(メールのみ) {emailOnlyCount}件
                </span>
              )}
            </div>
          )}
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

        {isLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : items.length === 0 ? (
          <p className="muted-text">現在、要確認の明細はありません。</p>
        ) : (
          <ul className="review-list">
            {items.map((item) => {
              const isCsvOnly = item.reviewReason === "CSV_ONLY";
              const isBusy = busyId === item.id;
              const isConfirmingDiscard = confirmDiscardId === item.id;

              return (
                <li
                  key={item.id}
                  className={
                    isCsvOnly
                      ? "review-item review-item-danger"
                      : "review-item review-item-warning"
                  }
                >
                  {isCsvOnly ? (
                    <div className="review-alert review-alert-danger" role="alert">
                      <strong>要確認(CSVのみ):</strong>{" "}
                      メールが届いていない利用です。身に覚えがなければカード会社に連絡してください
                    </div>
                  ) : (
                    <div className="review-alert review-alert-warning">
                      <strong>要確認(メールのみ):</strong>{" "}
                      利用通知メールは届いていますが、明細CSVに見つかりませんでした(反映が遅れて次の明細に載ることもあります)。
                    </div>
                  )}

                  <div className="review-item-body">
                    <div className="review-item-main">
                      <div className="review-item-meta">
                        <span className="col-date">{item.usedOn}</span>
                        <span className="badge badge-neutral">
                          {formatPaymentMethod(item.paymentMethod, item.cardName)}
                        </span>
                        <span className="category-chip">
                          <ColorDot color={item.categoryColor} />
                          <span>{item.categoryName}</span>
                        </span>
                      </div>
                      <div className="review-item-shop">{item.shopName}</div>
                      {item.memo && (
                        <div className="shop-memo">{item.memo}</div>
                      )}
                    </div>

                    <div className="review-item-side">
                      <div className="review-item-amount">
                        {formatYen(item.amount)}
                      </div>
                      <div className="row-actions">
                        <button
                          type="button"
                          className="button button-small button-primary"
                          disabled={isBusy}
                          onClick={() => void handleConfirm(item.id)}
                        >
                          {isBusy ? "処理中..." : "確定する"}
                        </button>
                        <button
                          type="button"
                          className="button button-small button-danger-outline"
                          disabled={isBusy}
                          onClick={() =>
                            setConfirmDiscardId(
                              isConfirmingDiscard ? null : item.id,
                            )
                          }
                        >
                          取り消す
                        </button>
                      </div>
                    </div>
                  </div>

                  {isConfirmingDiscard && (
                    <div
                      className="inline-confirm"
                      role="alertdialog"
                      aria-label="要確認明細の取り消し確認"
                    >
                      <span className="inline-confirm-text">
                        「{item.shopName}」({formatYen(item.amount)})
                        を取り消しますか？(取り消した明細は一覧・集計に出なくなります)
                      </span>
                      <div className="inline-confirm-actions">
                        <button
                          type="button"
                          className="button button-small button-danger"
                          disabled={isBusy}
                          onClick={() => void handleDiscard(item.id)}
                        >
                          {isBusy ? "取り消し中..." : "取り消す"}
                        </button>
                        <button
                          type="button"
                          className="button button-small button-secondary"
                          disabled={isBusy}
                          onClick={() => setConfirmDiscardId(null)}
                        >
                          キャンセル
                        </button>
                      </div>
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </section>
    </div>
  );
}
