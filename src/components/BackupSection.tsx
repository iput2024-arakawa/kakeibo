import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  createBackupNow,
  getBackupOverview,
  prepareRestoreFromBackup,
  prepareRestoreFromFile,
  relaunchForRestore,
  updateBackupSettings,
  type BackupOverview,
  type StartupRestoreOutcome,
} from "../api";
import {
  formatDateTimeJstSeconds,
  formatErrorMessage,
  formatFileSize,
} from "../utils/format";

type RestoreCandidate =
  | { kind: "backup"; fileName: string; createdAt: string }
  | { kind: "file"; path: string };

interface BackupSectionProps {
  startupRestoreOutcome: StartupRestoreOutcome | null;
  onDismissStartupRestoreOutcome: () => void;
}

export function BackupSection({
  startupRestoreOutcome,
  onDismissStartupRestoreOutcome,
}: BackupSectionProps) {
  const [overview, setOverview] = useState<BackupOverview | null>(null);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);

  const [isBackingUp, setIsBackingUp] = useState<boolean>(false);
  const [isRestoring, setIsRestoring] = useState<boolean>(false);
  const [isRelaunching, setIsRelaunching] = useState<boolean>(false);
  const [restoreCandidate, setRestoreCandidate] =
    useState<RestoreCandidate | null>(null);

  // 追加の保存先設定
  const [extraEnabled, setExtraEnabled] = useState<boolean>(false);
  const [extraDir, setExtraDir] = useState<string>("");
  const [isSavingExtra, setIsSavingExtra] = useState<boolean>(false);

  const [actionError, setActionError] = useState<string | null>(null);
  const [actionNotice, setActionNotice] = useState<string | null>(null);
  const [extraCopyWarning, setExtraCopyWarning] = useState<string | null>(null);

  const loadOverview = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const data = await getBackupOverview();
      setOverview(data);
      setExtraEnabled(data.settings.extraEnabled);
      setExtraDir(data.settings.extraDir ?? "");
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "バックアップ情報の読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadOverview();
  }, [loadOverview]);

  const handleBackupNow = async () => {
    setActionError(null);
    setActionNotice(null);
    setExtraCopyWarning(null);
    setIsBackingUp(true);
    try {
      const res = await createBackupNow();
      await loadOverview();
      const extraMsg = res.copiedToExtra ? " (追加の保存先にも保存済み)" : "";
      setActionNotice(
        `バックアップを作成しました: ${res.entry.fileName}${extraMsg}`,
      );
      if (res.extraCopyError) {
        setExtraCopyWarning(res.extraCopyError);
      }
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "バックアップの作成に失敗しました。"),
      );
    } finally {
      setIsBackingUp(false);
    }
  };

  const handlePickRestoreFile = async () => {
    setActionError(null);
    setActionNotice(null);
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        title: "復元する家計簿のバックアップファイルを選択",
        filters: [{ name: "SQLite データベース", extensions: ["db", "sqlite", "sqlite3"] }],
      });
      if (typeof selected === "string" && selected.trim().length > 0) {
        setRestoreCandidate({ kind: "file", path: selected });
      }
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "ファイルの選択に失敗しました。"),
      );
    }
  };

  const handleConfirmRestore = async () => {
    if (!restoreCandidate) {
      return;
    }
    setActionError(null);
    setActionNotice(null);
    setIsRestoring(true);
    try {
      const res =
        restoreCandidate.kind === "backup"
          ? await prepareRestoreFromBackup(restoreCandidate.fileName)
          : await prepareRestoreFromFile(restoreCandidate.path);
      setRestoreCandidate(null);
      await loadOverview();
      setActionNotice(
        `${res.message} 復元前の安全バックアップ(${res.safetyBackup.fileName})を作成しました。`,
      );
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "復元の準備に失敗しました。"),
      );
    } finally {
      setIsRestoring(false);
    }
  };

  const handleRelaunch = async () => {
    setActionError(null);
    setIsRelaunching(true);
    try {
      await relaunchForRestore();
    } catch (error: unknown) {
      setIsRelaunching(false);
      setActionError(
        formatErrorMessage(error, "アプリの再起動に失敗しました。手動で再起動してください。"),
      );
    }
  };

  const handlePickExtraDir = async () => {
    setActionError(null);
    setActionNotice(null);
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "バックアップの追加の保存先フォルダを選択",
        defaultPath: extraDir.trim() || undefined,
      });
      if (typeof selected === "string" && selected.trim().length > 0) {
        setExtraDir(selected);
      }
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "フォルダの選択に失敗しました。"),
      );
    }
  };

  const handleSaveExtraSettings = async (event: FormEvent) => {
    event.preventDefault();
    setActionError(null);
    setActionNotice(null);
    setExtraCopyWarning(null);

    const trimmedDir = extraDir.trim();
    if (extraEnabled && trimmedDir.length === 0) {
      setActionError(
        "追加の保存先をオンにするには、保存先フォルダを選んでください。",
      );
      return;
    }

    setIsSavingExtra(true);
    try {
      const saved = await updateBackupSettings(
        extraEnabled,
        trimmedDir.length > 0 ? trimmedDir : null,
      );
      setExtraEnabled(saved.extraEnabled);
      setExtraDir(saved.extraDir ?? "");
      await loadOverview();
      setActionNotice(
        saved.extraEnabled
          ? "追加の保存先設定を保存しました。"
          : "追加の保存先をオフにしました。",
      );
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "追加の保存先設定の保存に失敗しました。"),
      );
    } finally {
      setIsSavingExtra(false);
    }
  };

  return (
    <section className="panel" aria-label="バックアップと復元">
      <div className="panel-header-row">
        <h2 className="panel-title">バックアップ</h2>
        <div className="row-actions">
          <button
            type="button"
            className="button button-primary button-small"
            disabled={isBackingUp || isRestoring || isLoading}
            onClick={handleBackupNow}
          >
            {isBackingUp ? "バックアップ中..." : "今すぐバックアップ"}
          </button>
          <button
            type="button"
            className="button button-secondary button-small"
            disabled={isBackingUp || isRestoring || isLoading}
            onClick={handlePickRestoreFile}
          >
            ファイルを選んで復元
          </button>
        </div>
      </div>

      <p className="muted-text section-note">
        アプリ起動時に、最後のバックアップから 24 時間以上経っていれば自動でバックアップを作成します(新しい順に 14 件を残し、古いものは自動で削除されます)。
      </p>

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
          <button
            type="button"
            className="button button-small button-ghost"
            onClick={onDismissStartupRestoreOutcome}
          >
            閉じる
          </button>
        </div>
      )}

      {overview?.hasPendingRestore && (
        <div className="backup-restore-pending-box" role="status">
          <div className="backup-restore-pending-text">
            <strong>復元の準備ができています</strong>
            <span>アプリを再起動すると復元されます。</span>
          </div>
          <button
            type="button"
            className="button button-primary button-small"
            disabled={isRelaunching}
            onClick={handleRelaunch}
          >
            {isRelaunching ? "再起動中..." : "今すぐ再起動"}
          </button>
        </div>
      )}

      {restoreCandidate && (
        <div className="backup-confirm-box" role="alertdialog" aria-label="復元の確認">
          <p className="backup-confirm-title">このバックアップから復元しますか？</p>
          <p className="muted-text">
            対象:{" "}
            <strong>
              {restoreCandidate.kind === "backup"
                ? `${formatDateTimeJstSeconds(restoreCandidate.createdAt)} (${restoreCandidate.fileName})`
                : restoreCandidate.path}
            </strong>
          </p>
          <p className="muted-text">
            復元を予約する前に、現在のデータのバックアップを自動で作成します。使用中のデータはすぐには書き換わらず、アプリを再起動したときに復元されます。
          </p>
          <div className="form-actions">
            <button
              type="button"
              className="button button-danger button-small"
              disabled={isRestoring}
              onClick={handleConfirmRestore}
            >
              {isRestoring ? "準備中..." : "復元を予約する"}
            </button>
            <button
              type="button"
              className="button button-secondary button-small"
              disabled={isRestoring}
              onClick={() => setRestoreCandidate(null)}
            >
              キャンセル
            </button>
          </div>
        </div>
      )}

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
      {extraCopyWarning && (
        <div className="warning-notice-box" role="status">
          {extraCopyWarning}
        </div>
      )}
      {actionNotice && (
        <p className="success-notice" role="status">
          {actionNotice}
        </p>
      )}

      {isLoading && !overview ? (
        <p className="muted-text">読み込み中...</p>
      ) : (
        overview && (
          <>
            <p className="muted-text backup-dir-path">
              保存先: <code>{overview.backupsDir}</code>
            </p>

            <div className="backup-list-block">
              <h3 className="sub-title">保存済みバックアップ一覧</h3>
              {overview.backups.length === 0 ? (
                <p className="muted-text">まだバックアップがありません。</p>
              ) : (
                <div className="table-scroll">
                  <table className="data-table">
                    <thead>
                      <tr>
                        <th>日時</th>
                        <th className="col-numeric">大きさ</th>
                        <th>ファイル名</th>
                        <th className="col-actions">操作</th>
                      </tr>
                    </thead>
                    <tbody>
                      {overview.backups.map((item) => (
                        <tr key={item.fileName}>
                          <td className="col-date">
                            {formatDateTimeJstSeconds(item.createdAt)}
                          </td>
                          <td className="col-numeric">
                            {formatFileSize(item.sizeBytes)}
                          </td>
                          <td>
                            <code className="backup-file-code">
                              {item.fileName}
                            </code>
                          </td>
                          <td className="col-actions">
                            <button
                              type="button"
                              className="button button-secondary button-small"
                              disabled={isBackingUp || isRestoring}
                              onClick={() =>
                                setRestoreCandidate({
                                  kind: "backup",
                                  fileName: item.fileName,
                                  createdAt: item.createdAt,
                                })
                              }
                            >
                              復元
                            </button>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>

            <form
              className="backup-extra-form"
              onSubmit={handleSaveExtraSettings}
              noValidate
            >
              <h3 className="sub-title">追加の保存先(任意)</h3>

              <div className="warning-notice-box">
                バックアップには家計のすべてのデータが入っています。共有フォルダやクラウドに置く場合は注意してください
              </div>

              <label className="checkbox-label backup-extra-toggle">
                <input
                  type="checkbox"
                  checked={extraEnabled}
                  onChange={(e) => setExtraEnabled(e.target.checked)}
                />
                <span>追加の保存先にもバックアップの写しを保存する</span>
              </label>

              <div className="backup-extra-picker-row">
                <input
                  type="text"
                  className="text-input"
                  value={extraDir}
                  placeholder="フォルダが未選択です"
                  readOnly
                  aria-label="追加の保存先フォルダ"
                />
                <button
                  type="button"
                  className="button button-secondary"
                  disabled={isSavingExtra}
                  onClick={handlePickExtraDir}
                >
                  フォルダを選ぶ
                </button>
              </div>

              <div className="form-actions">
                <button
                  type="submit"
                  className="button button-primary button-small"
                  disabled={isSavingExtra}
                >
                  {isSavingExtra ? "保存中..." : "追加の保存先を保存"}
                </button>
              </div>
            </form>
          </>
        )
      )}
    </section>
  );
}
