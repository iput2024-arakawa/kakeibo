import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  connectGmail,
  createBudget,
  createCategory,
  deleteBudget,
  disconnectGmail,
  getGmailStatus,
  getGmailSyncState,
  getNotificationSettings,
  getSmallExpenseSettings,
  getWatchSettings,
  listBudgets,
  listCategories,
  listFailedEmailMessages,
  reorderCategories,
  saveGmailCredentials,
  setCategoryActive,
  syncGmailNow,
  updateBudget,
  updateCategory,
  updateGmailSyncStartOn,
  updateNotificationSettings,
  updateSmallExpenseSettings,
  updateWatchSettings,
  type Budget,
  type Category,
  type CategoryKind,
  type EmailSyncState,
  type FailedEmailMessage,
  type GmailConnectionState,
  type GmailStatus,
  type StartupRestoreOutcome,
  type WatchSettings,
} from "../api";
import { BackupSection } from "../components/BackupSection";
import {
  CATEGORY_COLOR_PRESETS,
  ColorDot,
  ColorPickerField,
} from "../components/ColorDot";
import { CsvExportSection } from "../components/CsvExportSection";
import { ShopCategoryRulesSection } from "../components/ShopCategoryRulesSection";
import {
  formatCardIssuer,
  formatDateTimeJst,
  formatErrorMessage,
  formatYen,
} from "../utils/format";

interface SettingsPageProps {
  emailSyncedSeq: number;
  startupRestoreOutcome: StartupRestoreOutcome | null;
  onDismissStartupRestoreOutcome: () => void;
}

function gmailStateLabel(state: GmailConnectionState): string {
  switch (state) {
    case "CONNECTED":
      return "接続済み";
    case "DISCONNECTED":
      return "未接続";
    case "UNCONFIGURED":
      return "未設定";
  }
}

function gmailStateBadgeClass(state: GmailConnectionState): string {
  switch (state) {
    case "CONNECTED":
      return "badge badge-accent";
    case "DISCONNECTED":
      return "badge badge-warning";
    case "UNCONFIGURED":
      return "badge badge-muted";
  }
}

const KIND_TABS: readonly { kind: CategoryKind; label: string }[] = [
  { kind: "EXPENSE", label: "支出カテゴリ" },
  { kind: "INCOME", label: "収入カテゴリ" },
];

export function SettingsPage({
  emailSyncedSeq,
  startupRestoreOutcome,
  onDismissStartupRestoreOutcome,
}: SettingsPageProps) {
  const [activeKind, setActiveKind] = useState<CategoryKind>("EXPENSE");
  const [categories, setCategories] = useState<Category[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [listError, setListError] = useState<string | null>(null);

  // 追加フォーム
  const [newName, setNewName] = useState<string>("");
  const [newColor, setNewColor] = useState<string>(CATEGORY_COLOR_PRESETS[0]);
  const [createError, setCreateError] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState<boolean>(false);

  // インライン編集
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editName, setEditName] = useState<string>("");
  const [editColor, setEditColor] = useState<string>(CATEGORY_COLOR_PRESETS[0]);
  const [editError, setEditError] = useState<string | null>(null);
  const [isSavingEdit, setIsSavingEdit] = useState<boolean>(false);

  // 並べ替え・有効無効切替の操作中フラグ
  const [isMutatingRow, setIsMutatingRow] = useState<boolean>(false);

  // 予算設定
  const [budgets, setBudgets] = useState<Budget[]>([]);
  const [budgetLoading, setBudgetLoading] = useState<boolean>(true);
  const [budgetTargetInput, setBudgetTargetInput] = useState<string>("OVERALL");
  const [budgetLimitInput, setBudgetLimitInput] = useState<string>("");
  const [budgetCreating, setBudgetCreating] = useState<boolean>(false);
  const [editingBudgetId, setEditingBudgetId] = useState<number | null>(null);
  const [editBudgetLimitInput, setEditBudgetLimitInput] = useState<string>("");
  const [budgetMutating, setBudgetMutating] = useState<boolean>(false);
  const [budgetError, setBudgetError] = useState<string | null>(null);
  const [budgetNotice, setBudgetNotice] = useState<string | null>(null);

  // 通知設定
  const [osNotifyEnabled, setOsNotifyEnabled] = useState<boolean>(true);
  const [notifyIncludeDetails, setNotifyIncludeDetails] =
    useState<boolean>(false);
  const [notifyLoading, setNotifyLoading] = useState<boolean>(true);
  const [notifySaving, setNotifySaving] = useState<boolean>(false);
  const [notifyError, setNotifyError] = useState<string | null>(null);
  const [notifyNotice, setNotifyNotice] = useState<string | null>(null);

  // CSV フォルダ監視設定
  const [watchSettings, setWatchSettings] = useState<WatchSettings | null>(
    null,
  );
  const [watchEnabled, setWatchEnabled] = useState<boolean>(false);
  const [watchFolder, setWatchFolder] = useState<string>("");
  const [watchLoading, setWatchLoading] = useState<boolean>(true);
  const [watchSaving, setWatchSaving] = useState<boolean>(false);
  const [watchError, setWatchError] = useState<string | null>(null);
  const [watchNotice, setWatchNotice] = useState<string | null>(null);

  // 分析(少額の支払い)設定
  const [expenseCategoriesForSmall, setExpenseCategoriesForSmall] = useState<
    Category[]
  >([]);
  const [smallThresholdInput, setSmallThresholdInput] = useState<string>("1000");
  const [smallCategoryIds, setSmallCategoryIds] = useState<number[]>([]);
  const [smallLoading, setSmallLoading] = useState<boolean>(true);
  const [smallSaving, setSmallSaving] = useState<boolean>(false);
  const [smallError, setSmallError] = useState<string | null>(null);
  const [smallNotice, setSmallNotice] = useState<string | null>(null);

  // Gmail 連携
  const [gmailStatus, setGmailStatus] = useState<GmailStatus | null>(null);
  const [syncState, setSyncState] = useState<EmailSyncState | null>(null);
  const [failedEmails, setFailedEmails] = useState<FailedEmailMessage[]>([]);
  const [gmailLoading, setGmailLoading] = useState<boolean>(true);
  const [clientIdInput, setClientIdInput] = useState<string>("");
  const [clientSecretInput, setClientSecretInput] = useState<string>("");
  const [syncStartInput, setSyncStartInput] = useState<string>("");
  const [isSavingCredentials, setIsSavingCredentials] =
    useState<boolean>(false);
  const [isConnectingGmail, setIsConnectingGmail] = useState<boolean>(false);
  const [isDisconnectingGmail, setIsDisconnectingGmail] =
    useState<boolean>(false);
  const [confirmDisconnect, setConfirmDisconnect] = useState<boolean>(false);
  const [isSavingSyncStart, setIsSavingSyncStart] = useState<boolean>(false);
  const [isSyncingGmail, setIsSyncingGmail] = useState<boolean>(false);
  const [gmailError, setGmailError] = useState<string | null>(null);
  const [gmailNotice, setGmailNotice] = useState<string | null>(null);

  const loadGmailData = useCallback(async () => {
    setGmailLoading(true);
    setGmailError(null);
    try {
      const [status, state, failed] = await Promise.all([
        getGmailStatus(),
        getGmailSyncState(),
        listFailedEmailMessages(),
      ]);
      setGmailStatus(status);
      setClientIdInput(status.clientId ?? "");
      setSyncState(state);
      setSyncStartInput(state.syncStartOn);
      setFailedEmails(failed);
    } catch (error: unknown) {
      setGmailError(
        formatErrorMessage(error, "Gmail 連携情報の読み込みに失敗しました。"),
      );
    } finally {
      setGmailLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadGmailData();
  }, [loadGmailData, emailSyncedSeq]);

  const handleSaveGmailCredentials = async (event: FormEvent) => {
    event.preventDefault();
    setGmailError(null);
    setGmailNotice(null);

    const trimmedId = clientIdInput.trim();
    if (trimmedId.length === 0) {
      setGmailError("クライアントIDを入力してください。");
      return;
    }

    const trimmedSecret = clientSecretInput.trim();
    if (trimmedSecret.length === 0 && !gmailStatus?.hasClientSecret) {
      setGmailError("クライアントシークレットを入力してください。");
      return;
    }

    setIsSavingCredentials(true);
    try {
      const updated = await saveGmailCredentials(
        trimmedId,
        trimmedSecret.length > 0 ? trimmedSecret : null,
      );
      setGmailStatus(updated);
      setClientIdInput(updated.clientId ?? "");
      // シークレットは保存後ただちに画面入力から消去する
      setClientSecretInput("");
      setConfirmDisconnect(false);
      setGmailNotice(
        "認証情報を保存しました(シークレットは macOS キーチェーンに安全に保存され、再表示されません)。",
      );
    } catch (error: unknown) {
      setGmailError(
        formatErrorMessage(error, "認証情報の保存に失敗しました。"),
      );
    } finally {
      setIsSavingCredentials(false);
    }
  };

  const handleConnectGmail = async () => {
    setGmailError(null);
    setGmailNotice(null);
    setConfirmDisconnect(false);
    setIsConnectingGmail(true);
    try {
      const updated = await connectGmail();
      setGmailStatus(updated);
      setGmailNotice("Google アカウント(Gmail 読み取り専用)に接続しました。");
    } catch (error: unknown) {
      setGmailError(
        formatErrorMessage(error, "Google への接続に失敗しました。"),
      );
    } finally {
      setIsConnectingGmail(false);
    }
  };

  const handleDisconnectGmail = async () => {
    setGmailError(null);
    setGmailNotice(null);
    setIsDisconnectingGmail(true);
    try {
      const updated = await disconnectGmail();
      setGmailStatus(updated);
      setConfirmDisconnect(false);
      setGmailNotice(
        "Google との連携を切断し、保存済みトークンを削除しました。",
      );
    } catch (error: unknown) {
      setGmailError(
        formatErrorMessage(error, "Google との切断に失敗しました。"),
      );
    } finally {
      setIsDisconnectingGmail(false);
    }
  };

  const handleSaveSyncStartOn = async (event: FormEvent) => {
    event.preventDefault();
    setGmailError(null);
    setGmailNotice(null);
    if (!syncStartInput.trim()) {
      setGmailError("取り込み開始日を入力してください。");
      return;
    }

    setIsSavingSyncStart(true);
    try {
      const updated = await updateGmailSyncStartOn(syncStartInput);
      setSyncState(updated);
      setSyncStartInput(updated.syncStartOn);
      setGmailNotice("取り込み開始日を保存しました。");
    } catch (error: unknown) {
      setGmailError(
        formatErrorMessage(error, "取り込み開始日の保存に失敗しました。"),
      );
    } finally {
      setIsSavingSyncStart(false);
    }
  };

  const handleSyncGmailNow = async () => {
    setGmailError(null);
    setGmailNotice(null);
    setIsSyncingGmail(true);
    try {
      const result = await syncGmailNow();
      setSyncState(result.syncState);
      const [status, failed] = await Promise.all([
        getGmailStatus(),
        listFailedEmailMessages(),
      ]);
      setGmailStatus(status);
      setFailedEmails(failed);
      setGmailNotice(
        `メールを取り込みました(取り込み ${result.importedCount}件・明細 ${result.transactionCount}件 / 無視 ${result.ignoredCount}件 / 失敗 ${result.failedCount}件)。`,
      );
    } catch (error: unknown) {
      setGmailError(
        formatErrorMessage(error, "メールの取り込みに失敗しました。"),
      );
      try {
        const [status, state] = await Promise.all([
          getGmailStatus(),
          getGmailSyncState(),
        ]);
        setGmailStatus(status);
        setSyncState(state);
      } catch {
        // 状態再取得失敗時はエラー表示のみ維持
      }
    } finally {
      setIsSyncingGmail(false);
    }
  };

  const loadWatchSettings = useCallback(async () => {
    setWatchLoading(true);
    setWatchError(null);
    try {
      const data = await getWatchSettings();
      setWatchSettings(data);
      setWatchEnabled(data.enabled);
      setWatchFolder(data.folderPath ?? data.defaultFolderCandidate ?? "");
    } catch (error: unknown) {
      setWatchError(
        formatErrorMessage(error, "フォルダ監視設定の読み込みに失敗しました。"),
      );
    } finally {
      setWatchLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadWatchSettings();
  }, [loadWatchSettings]);

  const loadSmallExpenseSettings = useCallback(async () => {
    setSmallLoading(true);
    setSmallError(null);
    try {
      const [settings, expenseCats] = await Promise.all([
        getSmallExpenseSettings(),
        listCategories({ kind: "EXPENSE", includeInactive: true }),
      ]);
      setExpenseCategoriesForSmall(expenseCats);
      setSmallThresholdInput(String(settings.threshold));
      setSmallCategoryIds(settings.categoryIds);
    } catch (error: unknown) {
      setSmallError(
        formatErrorMessage(error, "少額の支払い設定の読み込みに失敗しました。"),
      );
    } finally {
      setSmallLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadSmallExpenseSettings();
  }, [loadSmallExpenseSettings]);

  const loadBudgets = useCallback(async () => {
    setBudgetLoading(true);
    setBudgetError(null);
    try {
      const items = await listBudgets();
      setBudgets(items);
    } catch (error: unknown) {
      setBudgetError(
        formatErrorMessage(error, "予算設定の読み込みに失敗しました。"),
      );
    } finally {
      setBudgetLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadBudgets();
  }, [loadBudgets]);

  // 予算追加後などに選択中の対象が追加済みになったら、残りの先頭候補へ切り替える
  useEffect(() => {
    const hasOverall = budgets.some((b) => b.categoryId === null);
    const usedIds = new Set(
      budgets.map((b) => b.categoryId).filter((id): id is number => id !== null),
    );
    const availableCats = expenseCategoriesForSmall.filter(
      (c) => c.isActive && !usedIds.has(c.id),
    );
    if (budgetTargetInput === "OVERALL" && hasOverall) {
      if (availableCats.length > 0) {
        setBudgetTargetInput(String(availableCats[0].id));
      }
    } else if (budgetTargetInput !== "OVERALL") {
      const selectedId = Number(budgetTargetInput);
      if (!availableCats.some((c) => c.id === selectedId)) {
        if (!hasOverall) {
          setBudgetTargetInput("OVERALL");
        } else if (availableCats.length > 0) {
          setBudgetTargetInput(String(availableCats[0].id));
        }
      }
    }
  }, [budgets, expenseCategoriesForSmall, budgetTargetInput]);

  const loadNotificationSettings = useCallback(async () => {
    setNotifyLoading(true);
    setNotifyError(null);
    try {
      const settings = await getNotificationSettings();
      setOsNotifyEnabled(settings.osNotificationsEnabled);
      setNotifyIncludeDetails(settings.includeDetails);
    } catch (error: unknown) {
      setNotifyError(
        formatErrorMessage(error, "通知設定の読み込みに失敗しました。"),
      );
    } finally {
      setNotifyLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadNotificationSettings();
  }, [loadNotificationSettings]);

  const parseBudgetAmount = (raw: string): number | null => {
    const cleaned = raw.trim().replaceAll(",", "");
    if (!/^\d+$/.test(cleaned)) {
      return null;
    }
    const parsed = Number(cleaned);
    if (!Number.isSafeInteger(parsed) || parsed < 1 || parsed > 100_000_000) {
      return null;
    }
    return parsed;
  };

  const handleCreateBudget = async (event: FormEvent) => {
    event.preventDefault();
    setBudgetError(null);
    setBudgetNotice(null);

    const amount = parseBudgetAmount(budgetLimitInput);
    if (amount === null) {
      setBudgetError("予算額は 1〜100,000,000 円の整数で入力してください。");
      return;
    }

    const categoryId =
      budgetTargetInput === "OVERALL" ? null : Number(budgetTargetInput);

    setBudgetCreating(true);
    try {
      await createBudget({ categoryId, monthlyLimit: amount });
      setBudgetLimitInput("");
      await loadBudgets();
      setBudgetNotice("予算を追加しました。");
    } catch (error: unknown) {
      setBudgetError(formatErrorMessage(error, "予算の追加に失敗しました。"));
    } finally {
      setBudgetCreating(false);
    }
  };

  const handleSaveEditBudget = async (event: FormEvent) => {
    event.preventDefault();
    if (editingBudgetId === null) {
      return;
    }
    setBudgetError(null);
    setBudgetNotice(null);

    const amount = parseBudgetAmount(editBudgetLimitInput);
    if (amount === null) {
      setBudgetError("予算額は 1〜100,000,000 円の整数で入力してください。");
      return;
    }

    setBudgetMutating(true);
    try {
      await updateBudget({ id: editingBudgetId, monthlyLimit: amount });
      setEditingBudgetId(null);
      await loadBudgets();
      setBudgetNotice("予算を変更しました。");
    } catch (error: unknown) {
      setBudgetError(formatErrorMessage(error, "予算の変更に失敗しました。"));
    } finally {
      setBudgetMutating(false);
    }
  };

  const handleDeleteBudget = async (id: number) => {
    setBudgetError(null);
    setBudgetNotice(null);
    setBudgetMutating(true);
    try {
      await deleteBudget(id);
      if (editingBudgetId === id) {
        setEditingBudgetId(null);
      }
      await loadBudgets();
      setBudgetNotice("予算を削除しました。");
    } catch (error: unknown) {
      setBudgetError(formatErrorMessage(error, "予算の削除に失敗しました。"));
    } finally {
      setBudgetMutating(false);
    }
  };

  const handleSaveNotificationSettings = async (event: FormEvent) => {
    event.preventDefault();
    setNotifyError(null);
    setNotifyNotice(null);
    setNotifySaving(true);
    try {
      const updated = await updateNotificationSettings(
        osNotifyEnabled,
        notifyIncludeDetails,
      );
      setOsNotifyEnabled(updated.osNotificationsEnabled);
      setNotifyIncludeDetails(updated.includeDetails);
      setNotifyNotice("通知設定を保存しました。");
    } catch (error: unknown) {
      setNotifyError(
        formatErrorMessage(error, "通知設定の保存に失敗しました。"),
      );
    } finally {
      setNotifySaving(false);
    }
  };

  const handleToggleSmallCategory = (categoryId: number) => {
    setSmallNotice(null);
    setSmallCategoryIds((prev) =>
      prev.includes(categoryId)
        ? prev.filter((id) => id !== categoryId)
        : [...prev, categoryId],
    );
  };

  const handleSaveSmallExpenseSettings = async (event: FormEvent) => {
    event.preventDefault();
    setSmallError(null);
    setSmallNotice(null);

    const cleaned = smallThresholdInput.trim().replaceAll(",", "");
    if (!/^\d+$/.test(cleaned)) {
      setSmallError("しきい値は 1 円以上の整数で入力してください。");
      return;
    }
    const parsedThreshold = Number(cleaned);
    if (
      !Number.isSafeInteger(parsedThreshold) ||
      parsedThreshold < 1 ||
      parsedThreshold > 100_000_000
    ) {
      setSmallError("しきい値は 1〜100,000,000 円の範囲で入力してください。");
      return;
    }
    if (smallCategoryIds.length === 0) {
      setSmallError("対象カテゴリを 1 つ以上選んでください。");
      return;
    }

    setSmallSaving(true);
    try {
      const updated = await updateSmallExpenseSettings(
        parsedThreshold,
        smallCategoryIds,
      );
      setSmallThresholdInput(String(updated.threshold));
      setSmallCategoryIds(updated.categoryIds);
      setSmallNotice("少額の支払いの設定を保存しました。");
    } catch (error: unknown) {
      setSmallError(
        formatErrorMessage(error, "少額の支払い設定の保存に失敗しました。"),
      );
    } finally {
      setSmallSaving(false);
    }
  };

  const handleChooseWatchFolder = async () => {
    setWatchError(null);
    setWatchNotice(null);
    try {
      const selected = await open({
        directory: true,
        multiple: false,
        title: "CSV を監視するフォルダを選択",
        defaultPath:
          watchFolder.trim() ||
          watchSettings?.defaultFolderCandidate ||
          undefined,
      });
      if (typeof selected === "string" && selected.trim().length > 0) {
        setWatchFolder(selected);
      }
    } catch (error: unknown) {
      setWatchError(
        formatErrorMessage(error, "フォルダの選択に失敗しました。"),
      );
    }
  };

  const handleSaveWatchSettings = async (event: FormEvent) => {
    event.preventDefault();
    setWatchError(null);
    setWatchNotice(null);

    const trimmedFolder = watchFolder.trim();
    if (watchEnabled && trimmedFolder.length === 0) {
      setWatchError("監視をオンにするには、監視するフォルダを選んでください。");
      return;
    }

    setWatchSaving(true);
    try {
      const updated = await updateWatchSettings(
        watchEnabled,
        trimmedFolder.length > 0 ? trimmedFolder : null,
      );
      setWatchSettings(updated);
      setWatchEnabled(updated.enabled);
      setWatchFolder(
        updated.folderPath ?? updated.defaultFolderCandidate ?? "",
      );
      setWatchNotice(
        updated.enabled
          ? "フォルダ監視を開始しました。"
          : "フォルダ監視を停止しました。",
      );
    } catch (error: unknown) {
      setWatchError(
        formatErrorMessage(error, "フォルダ監視設定の保存に失敗しました。"),
      );
    } finally {
      setWatchSaving(false);
    }
  };

  const loadCategories = useCallback(async (kind: CategoryKind) => {
    setIsLoading(true);
    setListError(null);
    try {
      const items = await listCategories({ kind, includeInactive: true });
      setCategories(items);
      if (kind === "EXPENSE") {
        setExpenseCategoriesForSmall(items);
      }
    } catch (error: unknown) {
      setListError(
        formatErrorMessage(error, "カテゴリの読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    setEditingId(null);
    setEditError(null);
    setCreateError(null);
    void loadCategories(activeKind);
  }, [activeKind, loadCategories]);

  const handleCreate = async (event: FormEvent) => {
    event.preventDefault();
    setCreateError(null);

    const trimmed = newName.trim();
    if (trimmed.length === 0) {
      setCreateError("カテゴリ名を入力してください。");
      return;
    }

    setIsCreating(true);
    try {
      await createCategory({
        name: trimmed,
        kind: activeKind,
        color: newColor,
      });
      setNewName("");
      await loadCategories(activeKind);
    } catch (error: unknown) {
      setCreateError(
        formatErrorMessage(error, "カテゴリの追加に失敗しました。"),
      );
    } finally {
      setIsCreating(false);
    }
  };

  const startEdit = (category: Category) => {
    setEditingId(category.id);
    setEditName(category.name);
    setEditColor(category.color);
    setEditError(null);
  };

  const cancelEdit = () => {
    setEditingId(null);
    setEditError(null);
  };

  const handleSaveEdit = async (event: FormEvent) => {
    event.preventDefault();
    if (editingId === null) {
      return;
    }
    setEditError(null);

    const trimmed = editName.trim();
    if (trimmed.length === 0) {
      setEditError("カテゴリ名を入力してください。");
      return;
    }

    setIsSavingEdit(true);
    try {
      await updateCategory({
        id: editingId,
        name: trimmed,
        color: editColor,
      });
      setEditingId(null);
      await loadCategories(activeKind);
    } catch (error: unknown) {
      setEditError(
        formatErrorMessage(error, "カテゴリの更新に失敗しました。"),
      );
    } finally {
      setIsSavingEdit(false);
    }
  };

  const handleMove = async (index: number, direction: -1 | 1) => {
    const targetIndex = index + direction;
    if (targetIndex < 0 || targetIndex >= categories.length) {
      return;
    }

    const nextIds = categories.map((c) => c.id);
    const moved = nextIds[index];
    nextIds[index] = nextIds[targetIndex];
    nextIds[targetIndex] = moved;

    setListError(null);
    setIsMutatingRow(true);
    try {
      const updated = await reorderCategories(activeKind, nextIds);
      setCategories(updated);
    } catch (error: unknown) {
      setListError(
        formatErrorMessage(error, "カテゴリの並べ替えに失敗しました。"),
      );
    } finally {
      setIsMutatingRow(false);
    }
  };

  const handleToggleActive = async (category: Category) => {
    setListError(null);
    setIsMutatingRow(true);
    try {
      await setCategoryActive(category.id, !category.isActive);
      await loadCategories(activeKind);
    } catch (error: unknown) {
      setListError(
        formatErrorMessage(error, "カテゴリの状態変更に失敗しました。"),
      );
    } finally {
      setIsMutatingRow(false);
    }
  };

  const configuredOverallBudget = budgets.some((b) => b.categoryId === null);
  const configuredBudgetCategoryIds = new Set(
    budgets.map((b) => b.categoryId).filter((id): id is number => id !== null),
  );
  const availableBudgetCategories = expenseCategoriesForSmall.filter(
    (c) => c.isActive && !configuredBudgetCategoryIds.has(c.id),
  );

  return (
    <div className="page-stack">
      <section className="panel" aria-label="予算の設定">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">予算の設定</h2>
            <p className="muted-text section-subnote">
              支出全体と支出カテゴリごとの月間予算を設定します。80%・100%を超えると「通知」でお知らせします。
            </p>
          </div>
        </div>

        {budgetLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : (
          <div className="budget-settings-stack">
            <form
              className="embedded-form"
              onSubmit={handleCreateBudget}
              noValidate
            >
              <h3 className="sub-title">予算を追加</h3>
              <div className="form-grid">
                <div className="form-field">
                  <label className="field-label" htmlFor="budget-target">
                    対象 <span className="required-mark">*</span>
                  </label>
                  <select
                    id="budget-target"
                    className="select-input"
                    value={budgetTargetInput}
                    onChange={(e) => setBudgetTargetInput(e.target.value)}
                  >
                    {!configuredOverallBudget && (
                      <option value="OVERALL">支出全体</option>
                    )}
                    {availableBudgetCategories.map((cat) => (
                      <option key={cat.id} value={String(cat.id)}>
                        {cat.name}
                      </option>
                    ))}
                    {configuredOverallBudget &&
                      availableBudgetCategories.length === 0 && (
                        <option value="OVERALL" disabled>
                          追加できる対象がありません
                        </option>
                      )}
                  </select>
                </div>

                <div className="form-field">
                  <label className="field-label" htmlFor="budget-limit">
                    月間予算額(円) <span className="required-mark">*</span>
                  </label>
                  <input
                    id="budget-limit"
                    type="text"
                    inputMode="numeric"
                    className="text-input numeric-input"
                    placeholder="例: 40000"
                    value={budgetLimitInput}
                    onChange={(e) => {
                      setBudgetNotice(null);
                      setBudgetLimitInput(e.target.value);
                    }}
                  />
                </div>
              </div>

              <div className="form-actions">
                <button
                  type="submit"
                  className="button button-primary"
                  disabled={
                    budgetCreating ||
                    (configuredOverallBudget &&
                      availableBudgetCategories.length === 0)
                  }
                >
                  {budgetCreating ? "追加中..." : "予算を追加"}
                </button>
              </div>
            </form>

            {budgetError && (
              <p className="error-text form-error" role="alert">
                {budgetError}
              </p>
            )}
            {budgetNotice && (
              <p className="info-banner watch-notice" role="status">
                {budgetNotice}
              </p>
            )}

            {budgets.length === 0 ? (
              <p className="muted-text">設定されている予算はまだありません。</p>
            ) : (
              <ul className="category-list">
                {budgets.map((budget) => {
                  const isEditing = editingBudgetId === budget.id;
                  return (
                    <li key={budget.id} className="category-item">
                      {isEditing ? (
                        <form
                          className="budget-edit-row"
                          onSubmit={handleSaveEditBudget}
                          noValidate
                        >
                          <div className="category-row-main">
                            {budget.categoryColor && (
                              <ColorDot color={budget.categoryColor} size="md" />
                            )}
                            <span className="category-item-name">
                              {budget.categoryName}
                            </span>
                            <input
                              type="text"
                              inputMode="numeric"
                              aria-label={`${budget.categoryName}の月間予算額`}
                              className="text-input numeric-input budget-inline-input"
                              value={editBudgetLimitInput}
                              onChange={(e) =>
                                setEditBudgetLimitInput(e.target.value)
                              }
                            />
                            <span className="muted-text">円 / 月</span>
                          </div>
                          <div className="row-actions">
                            <button
                              type="submit"
                              className="button button-small button-primary"
                              disabled={budgetMutating}
                            >
                              保存
                            </button>
                            <button
                              type="button"
                              className="button button-small button-secondary"
                              disabled={budgetMutating}
                              onClick={() => setEditingBudgetId(null)}
                            >
                              キャンセル
                            </button>
                          </div>
                        </form>
                      ) : (
                        <div className="category-row">
                          <div className="category-row-main">
                            {budget.categoryColor && (
                              <ColorDot color={budget.categoryColor} size="md" />
                            )}
                            <span className="category-item-name">
                              {budget.categoryName}
                            </span>
                            {budget.categoryId === null && (
                              <span className="badge badge-neutral">全体</span>
                            )}
                          </div>
                          <div className="row-actions">
                            <span className="amount-cell">
                              {formatYen(budget.monthlyLimit)} / 月
                            </span>
                            <button
                              type="button"
                              className="button button-small button-secondary"
                              disabled={budgetMutating}
                              onClick={() => {
                                setBudgetError(null);
                                setBudgetNotice(null);
                                setEditingBudgetId(budget.id);
                                setEditBudgetLimitInput(
                                  String(budget.monthlyLimit),
                                );
                              }}
                            >
                              変更
                            </button>
                            <button
                              type="button"
                              className="button button-small button-danger-outline"
                              disabled={budgetMutating}
                              onClick={() => void handleDeleteBudget(budget.id)}
                            >
                              削除
                            </button>
                          </div>
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        )}
      </section>

      <section className="panel" aria-label="通知の設定">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">通知の設定</h2>
            <p className="muted-text section-subnote">
              重要な通知(要確認の利用・残高不足・予算超過・3日以内の引き落としなど)を macOS の通知で受け取るかどうかを設定します。
            </p>
          </div>
        </div>

        {notifyLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : (
          <form
            className="watch-settings-form"
            onSubmit={handleSaveNotificationSettings}
            noValidate
          >
            <div className="form-field">
              <label className="checkbox-inline">
                <input
                  type="checkbox"
                  checked={osNotifyEnabled}
                  onChange={(e) => {
                    setNotifyNotice(null);
                    setOsNotifyEnabled(e.target.checked);
                  }}
                />
                <span>OSの通知を出す</span>
              </label>
              <span className="field-help">
                macOS で通知が許可されていない場合でも、アプリ内の「通知」画面はそのまま利用できます。
              </span>
            </div>

            <div className="form-field">
              <label className="checkbox-inline">
                <input
                  type="checkbox"
                  checked={notifyIncludeDetails}
                  disabled={!osNotifyEnabled}
                  onChange={(e) => {
                    setNotifyNotice(null);
                    setNotifyIncludeDetails(e.target.checked);
                  }}
                />
                <span>通知に金額や店名を出す</span>
              </label>
              <span className="field-help">
                既定はオフです。オフのときはロック画面や画面共有で見えないよう、「家計簿: 要確認の利用があります」のように中身を伏せて通知します。
              </span>
            </div>

            {notifyError && (
              <p className="error-text form-error" role="alert">
                {notifyError}
              </p>
            )}
            {notifyNotice && (
              <p className="info-banner watch-notice" role="status">
                {notifyNotice}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={notifySaving}
              >
                {notifySaving ? "保存中..." : "通知設定を保存"}
              </button>
            </div>
          </form>
        )}
      </section>

      <section className="panel" aria-label="Gmail 連携">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">Gmail 連携</h2>
            <p className="muted-text section-subnote">
              カード会社(楽天カード・Amazon Mastercard・JCB・ペイディ)の利用通知メールを読み取り、暫定の支出として自動で取り込みます。
            </p>
          </div>
          {!gmailLoading && gmailStatus && (
            <span className={gmailStateBadgeClass(gmailStatus.state)}>
              {gmailStateLabel(gmailStatus.state)}
            </span>
          )}
        </div>

        <p className="info-banner">
          このアプリはメールを読むだけで、送信・削除はできません。本文は保存しません。
        </p>

        <details
          className="gmail-guide"
          open={gmailStatus?.state === "UNCONFIGURED"}
        >
          <summary className="gmail-guide-summary">
            初期設定の手順(Google Cloud Console)
          </summary>
          <ol className="gmail-guide-steps">
            <li>Google Cloud Console でプロジェクトを作る</li>
            <li>「API とサービス」から Gmail API を有効にする</li>
            <li>
              OAuth 同意画面を設定し、テストユーザーに自分の Gmail アドレスを追加する
            </li>
            <li>
              「認証情報」で種類「デスクトップアプリ」の OAuth クライアントIDを作る
            </li>
            <li>
              作成したクライアントIDとクライアントシークレットを下の欄に入力して保存し、「Google に接続」を押す
            </li>
          </ol>
        </details>

        {gmailLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : (
          <div className="gmail-sections">
            <form
              className="embedded-form gmail-form"
              onSubmit={handleSaveGmailCredentials}
              noValidate
            >
              <h3 className="sub-title">OAuth クライアント情報</h3>
              <div className="form-grid">
                <div className="form-field form-field-full">
                  <label className="field-label" htmlFor="gmail-client-id">
                    クライアントID <span className="required-mark">*</span>
                  </label>
                  <input
                    id="gmail-client-id"
                    type="text"
                    className="text-input"
                    autoComplete="off"
                    placeholder="xxxxxxxxxxxx-xxxxxxxxxxxxxxxx.apps.googleusercontent.com"
                    value={clientIdInput}
                    onChange={(e) => setClientIdInput(e.target.value)}
                  />
                </div>

                <div className="form-field form-field-full">
                  <label className="field-label" htmlFor="gmail-client-secret">
                    クライアントシークレット{" "}
                    {!gmailStatus?.hasClientSecret && (
                      <span className="required-mark">*</span>
                    )}
                  </label>
                  <input
                    id="gmail-client-secret"
                    type="password"
                    className="text-input"
                    autoComplete="off"
                    placeholder={
                      gmailStatus?.hasClientSecret
                        ? "保存済み(変更する場合のみ入力)"
                        : "GOCSPX-..."
                    }
                    value={clientSecretInput}
                    onChange={(e) => setClientSecretInput(e.target.value)}
                  />
                  <span className="field-help">
                    {gmailStatus?.hasClientSecret
                      ? "シークレットは macOS キーチェーンに保存済みです(セキュリティのため再表示しません)。"
                      : "シークレットは macOS キーチェーンに保存され、データベースやファイルには書き込みません。"}
                  </span>
                </div>
              </div>

              <div className="form-actions">
                <button
                  type="submit"
                  className="button button-secondary"
                  disabled={
                    isSavingCredentials ||
                    isConnectingGmail ||
                    isDisconnectingGmail
                  }
                >
                  {isSavingCredentials ? "保存中..." : "認証情報を保存"}
                </button>
                <button
                  type="button"
                  className="button button-primary"
                  disabled={
                    !gmailStatus ||
                    gmailStatus.state === "UNCONFIGURED" ||
                    isSavingCredentials ||
                    isConnectingGmail ||
                    isDisconnectingGmail
                  }
                  onClick={() => void handleConnectGmail()}
                >
                  {isConnectingGmail
                    ? "ブラウザで同意待ち..."
                    : gmailStatus?.state === "CONNECTED"
                      ? "Google に再接続"
                      : "Google に接続"}
                </button>
                {gmailStatus?.state === "CONNECTED" && (
                  <button
                    type="button"
                    className="button button-danger-outline"
                    disabled={
                      isConnectingGmail ||
                      isDisconnectingGmail ||
                      isSyncingGmail
                    }
                    onClick={() =>
                      setConfirmDisconnect((prev) => !prev)
                    }
                  >
                    切断
                  </button>
                )}
              </div>

              {confirmDisconnect && (
                <div
                  className="inline-confirm gmail-confirm"
                  role="alertdialog"
                  aria-label="Gmail 連携の切断確認"
                >
                  <span className="inline-confirm-text">
                    Google との連携を切断しますか？キーチェーンのトークンを削除し、Google 側にも失効を依頼します。
                  </span>
                  <div className="inline-confirm-actions">
                    <button
                      type="button"
                      className="button button-small button-danger"
                      disabled={isDisconnectingGmail}
                      onClick={() => void handleDisconnectGmail()}
                    >
                      {isDisconnectingGmail ? "切断中..." : "切断する"}
                    </button>
                    <button
                      type="button"
                      className="button button-small button-secondary"
                      disabled={isDisconnectingGmail}
                      onClick={() => setConfirmDisconnect(false)}
                    >
                      キャンセル
                    </button>
                  </div>
                </div>
              )}
            </form>

            {gmailError && (
              <p className="error-text form-error" role="alert">
                {gmailError}
              </p>
            )}
            {gmailNotice && (
              <p className="info-banner watch-notice" role="status">
                {gmailNotice}
              </p>
            )}

            <div className="gmail-sync-box">
              <form
                className="gmail-sync-start-row"
                onSubmit={handleSaveSyncStartOn}
                noValidate
              >
                <div className="form-field gmail-sync-date-field">
                  <label className="field-label" htmlFor="gmail-sync-start">
                    取り込み開始日
                  </label>
                  <input
                    id="gmail-sync-start"
                    type="date"
                    className="text-input"
                    value={syncStartInput}
                    onChange={(e) => setSyncStartInput(e.target.value)}
                  />
                  <span className="field-help">
                    既定は今日の30日前です。アプリ起動中(接続済み)は30分ごとに自動で取り込みます。
                  </span>
                </div>

                <div className="row-actions">
                  <button
                    type="submit"
                    className="button button-secondary"
                    disabled={isSavingSyncStart || isSyncingGmail}
                  >
                    {isSavingSyncStart ? "保存中..." : "開始日を保存"}
                  </button>
                  <button
                    type="button"
                    className="button button-primary"
                    disabled={
                      gmailStatus?.state !== "CONNECTED" ||
                      isSyncingGmail ||
                      gmailStatus.isSyncing
                    }
                    onClick={() => void handleSyncGmailNow()}
                  >
                    {isSyncingGmail || gmailStatus?.isSyncing
                      ? "取り込み中..."
                      : "今すぐ取り込む"}
                  </button>
                </div>
              </form>

              {syncState && (
                <div className="gmail-last-sync">
                  <div className="card-metrics-grid">
                    <div className="card-metric">
                      <span className="card-metric-label">
                        最後の取り込み日時
                      </span>
                      <span className="card-metric-sub">
                        {syncState.lastSyncedAt
                          ? formatDateTimeJst(syncState.lastSyncedAt)
                          : "まだ取り込んでいません"}
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">
                        取り込んだ件数
                      </span>
                      <span className="card-metric-value">
                        {syncState.lastImportedCount} 通
                      </span>
                      <span className="card-metric-sub">
                        明細 {syncState.lastTransactionCount} 件
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">無視</span>
                      <span className="card-metric-value">
                        {syncState.lastIgnoredCount} 件
                      </span>
                    </div>
                    <div className="card-metric">
                      <span className="card-metric-label">失敗</span>
                      <span className="card-metric-value">
                        {syncState.lastFailedCount} 件
                      </span>
                      {syncState.lastNoCardCount > 0 && (
                        <span className="card-metric-sub">
                          カード未登録 {syncState.lastNoCardCount} 件
                        </span>
                      )}
                    </div>
                  </div>
                  {syncState.lastError && (
                    <p className="error-text form-error" role="alert">
                      前回のエラー: {syncState.lastError}
                    </p>
                  )}
                </div>
              )}
            </div>

            <div className="gmail-failed-section">
              <div className="panel-header-row">
                <h3 className="sub-title">
                  解析できなかったメール ({failedEmails.length}件)
                </h3>
              </div>
              {failedEmails.length === 0 ? (
                <p className="muted-text">
                  解析できなかったメールはありません。
                </p>
              ) : (
                <>
                  <p className="muted-text section-note">
                    本文は保存していません。実物のメール形式を確認してパーサーを調整する際の手がかりにしてください。
                  </p>
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>受信日時</th>
                          <th>カード会社</th>
                          <th>件名・送信元</th>
                          <th>理由</th>
                        </tr>
                      </thead>
                      <tbody>
                        {failedEmails.map((item) => (
                          <tr key={item.id}>
                            <td className="col-date">
                              {formatDateTimeJst(item.receivedAt)}
                            </td>
                            <td>
                              {item.issuer ? (
                                <span className="badge badge-neutral">
                                  {formatCardIssuer(item.issuer)}
                                </span>
                              ) : (
                                <span className="badge badge-muted">不明</span>
                              )}
                            </td>
                            <td>
                              <div className="shop-cell">
                                <span className="shop-name">
                                  {item.subject || "(件名なし)"}
                                </span>
                                <span className="shop-memo">
                                  {item.fromAddress}
                                </span>
                              </div>
                            </td>
                            <td className="muted-text">
                              {item.failureReason ?? "解析できませんでした"}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </>
              )}
            </div>
          </div>
        )}
      </section>

      <section className="panel" aria-label="CSVのフォルダ監視">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">CSVのフォルダ監視</h2>
            <p className="muted-text section-subnote">
              選んだフォルダにカード会社やゆうちょ銀行の明細 CSV が保存されたら、自動で「取り込み待ち」へ追加してお知らせします(既定はオフ)。
            </p>
          </div>
          {!watchLoading && watchSettings && (
            <span
              className={
                watchSettings.isRunning
                  ? "badge badge-accent"
                  : "badge badge-muted"
              }
            >
              {watchSettings.isRunning ? "監視中" : "停止中"}
            </span>
          )}
        </div>

        {watchLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : (
          <form
            className="watch-settings-form"
            onSubmit={handleSaveWatchSettings}
            noValidate
          >
            <div className="form-field">
              <label className="checkbox-inline">
                <input
                  type="checkbox"
                  checked={watchEnabled}
                  onChange={(e) => {
                    setWatchNotice(null);
                    setWatchEnabled(e.target.checked);
                  }}
                />
                <span>フォルダを監視する</span>
              </label>
            </div>

            <div className="form-field">
              <label className="field-label" htmlFor="watch-folder-path">
                監視するフォルダ
              </label>
              <div className="input-with-action">
                <input
                  id="watch-folder-path"
                  type="text"
                  className="text-input"
                  value={watchFolder}
                  readOnly
                  placeholder="フォルダを選択してください"
                />
                <button
                  type="button"
                  className="button button-secondary"
                  disabled={watchSaving}
                  onClick={() => void handleChooseWatchFolder()}
                >
                  フォルダを選ぶ
                </button>
              </div>
              {watchSettings?.defaultFolderCandidate && (
                <span className="field-help">
                  候補(ダウンロードフォルダ): {watchSettings.defaultFolderCandidate}
                </span>
              )}
              <span className="field-help">
                対象は .csv ファイルのみ(10MB 以下、書き込み完了から 2 秒後に読み取り)。.crdownload などの一時ファイルや隠しファイルは無視します。
              </span>
            </div>

            {watchError && (
              <p className="error-text form-error" role="alert">
                {watchError}
              </p>
            )}
            {watchNotice && (
              <p className="info-banner watch-notice" role="status">
                {watchNotice}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={watchSaving}
              >
                {watchSaving ? "保存中..." : "監視設定を保存"}
              </button>
            </div>
          </form>
        )}
      </section>

      <section className="panel" aria-label="少額の支払いの設定">
        <div className="panel-header-row">
          <div>
            <h2 className="panel-title">分析(少額の支払い)の設定</h2>
            <p className="muted-text section-subnote">
              「分析」画面の「少額の支払い」で集計するしきい値(金額未満)と対象カテゴリを設定します(既定: 1,000円未満・食費/日用品/その他)。
            </p>
          </div>
        </div>

        {smallLoading ? (
          <p className="muted-text">読み込み中...</p>
        ) : (
          <form
            className="watch-settings-form"
            onSubmit={handleSaveSmallExpenseSettings}
            noValidate
          >
            <div className="form-field small-threshold-field">
              <label className="field-label" htmlFor="small-expense-threshold">
                しきい値(この金額未満を集計・円)
              </label>
              <input
                id="small-expense-threshold"
                type="text"
                inputMode="numeric"
                className="text-input numeric-input"
                value={smallThresholdInput}
                onChange={(e) => {
                  setSmallNotice(null);
                  setSmallThresholdInput(e.target.value);
                }}
              />
            </div>

            <div className="form-field">
              <span className="field-label">対象カテゴリ</span>
              <div className="category-checkbox-grid">
                {expenseCategoriesForSmall.map((cat) => {
                  const checked = smallCategoryIds.includes(cat.id);
                  return (
                    <label
                      key={cat.id}
                      className={
                        cat.isActive
                          ? "category-checkbox-item"
                          : "category-checkbox-item is-inactive"
                      }
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => handleToggleSmallCategory(cat.id)}
                      />
                      <ColorDot color={cat.color} />
                      <span>
                        {cat.name}
                        {!cat.isActive ? " (無効)" : ""}
                      </span>
                    </label>
                  );
                })}
              </div>
            </div>

            {smallError && (
              <p className="error-text form-error" role="alert">
                {smallError}
              </p>
            )}
            {smallNotice && (
              <p className="info-banner watch-notice" role="status">
                {smallNotice}
              </p>
            )}

            <div className="form-actions">
              <button
                type="submit"
                className="button button-primary"
                disabled={smallSaving}
              >
                {smallSaving ? "保存中..." : "少額の支払い設定を保存"}
              </button>
            </div>
          </form>
        )}
      </section>

      <ShopCategoryRulesSection
        expenseCategories={expenseCategoriesForSmall}
      />

      <BackupSection
        startupRestoreOutcome={startupRestoreOutcome}
        onDismissStartupRestoreOutcome={onDismissStartupRestoreOutcome}
      />

      <CsvExportSection />

      <section className="panel" aria-label="カテゴリ管理">
        <div className="panel-header-row">
          <h2 className="panel-title">カテゴリ管理</h2>
          <div className="tab-list" role="tablist" aria-label="カテゴリの種類">
            {KIND_TABS.map((tab) => {
              const isSelected = tab.kind === activeKind;
              return (
                <button
                  key={tab.kind}
                  type="button"
                  role="tab"
                  aria-selected={isSelected}
                  className={
                    isSelected ? "tab-button is-active" : "tab-button"
                  }
                  onClick={() => setActiveKind(tab.kind)}
                >
                  {tab.label}
                </button>
              );
            })}
          </div>
        </div>

        <p className="muted-text section-note">
          使わなくなったカテゴリは「無効にする」で非表示にできます(過去の明細はそのまま残ります)。
        </p>

        <form
          className="category-create-form"
          onSubmit={handleCreate}
          noValidate
        >
          <h3 className="sub-title">
            {activeKind === "EXPENSE" ? "支出カテゴリを追加" : "収入カテゴリを追加"}
          </h3>
          <div className="category-form-grid">
            <div className="form-field">
              <label className="field-label" htmlFor="new-category-name">
                カテゴリ名 <span className="required-mark">*</span>
              </label>
              <input
                id="new-category-name"
                type="text"
                className="text-input"
                maxLength={50}
                placeholder="例: カフェ"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                required
              />
            </div>

            <div className="form-field">
              <label className="field-label" htmlFor="new-category-color">
                色
              </label>
              <ColorPickerField
                id="new-category-color"
                value={newColor}
                onChange={setNewColor}
                ariaLabel="新しいカテゴリの色"
              />
            </div>
          </div>

          {createError && (
            <p className="error-text form-error" role="alert">
              {createError}
            </p>
          )}

          <div className="form-actions">
            <button
              type="submit"
              className="button button-primary"
              disabled={isCreating}
            >
              {isCreating ? "追加中..." : "カテゴリを追加"}
            </button>
          </div>
        </form>

        <div className="category-list-section">
          <h3 className="sub-title">登録済みカテゴリ</h3>

          {listError && (
            <p className="error-text form-error" role="alert">
              {listError}
            </p>
          )}

          {isLoading ? (
            <p className="muted-text">読み込み中...</p>
          ) : categories.length === 0 ? (
            <p className="muted-text">カテゴリがありません。</p>
          ) : (
            <ul className="category-list">
              {categories.map((category, index) => {
                const isEditing = editingId === category.id;
                return (
                  <li
                    key={category.id}
                    className={
                      category.isActive
                        ? "category-item"
                        : "category-item is-inactive"
                    }
                  >
                    {isEditing ? (
                      <form
                        className="category-edit-form"
                        onSubmit={handleSaveEdit}
                        noValidate
                      >
                        <div className="category-form-grid">
                          <div className="form-field">
                            <label
                              className="field-label"
                              htmlFor={`edit-category-name-${category.id}`}
                            >
                              カテゴリ名
                            </label>
                            <input
                              id={`edit-category-name-${category.id}`}
                              type="text"
                              className="text-input"
                              maxLength={50}
                              value={editName}
                              onChange={(e) => setEditName(e.target.value)}
                              required
                            />
                          </div>

                          <div className="form-field">
                            <label
                              className="field-label"
                              htmlFor={`edit-category-color-${category.id}`}
                            >
                              色
                            </label>
                            <ColorPickerField
                              id={`edit-category-color-${category.id}`}
                              value={editColor}
                              onChange={setEditColor}
                              ariaLabel={`${category.name}の色`}
                            />
                          </div>
                        </div>

                        {editError && (
                          <p className="error-text form-error" role="alert">
                            {editError}
                          </p>
                        )}

                        <div className="form-actions">
                          <button
                            type="submit"
                            className="button button-small button-primary"
                            disabled={isSavingEdit}
                          >
                            {isSavingEdit ? "保存中..." : "保存"}
                          </button>
                          <button
                            type="button"
                            className="button button-small button-secondary"
                            disabled={isSavingEdit}
                            onClick={cancelEdit}
                          >
                            キャンセル
                          </button>
                        </div>
                      </form>
                    ) : (
                      <div className="category-row">
                        <div className="category-row-main">
                          <div className="reorder-buttons">
                            <button
                              type="button"
                              className="button button-icon"
                              aria-label={`${category.name}を上へ移動`}
                              disabled={index === 0 || isMutatingRow}
                              onClick={() => handleMove(index, -1)}
                            >
                              ↑
                            </button>
                            <button
                              type="button"
                              className="button button-icon"
                              aria-label={`${category.name}を下へ移動`}
                              disabled={
                                index === categories.length - 1 || isMutatingRow
                              }
                              onClick={() => handleMove(index, 1)}
                            >
                              ↓
                            </button>
                          </div>

                          <ColorDot color={category.color} size="md" />
                          <span className="category-item-name">
                            {category.name}
                          </span>
                          <span className="color-code">{category.color}</span>
                          {!category.isActive && (
                            <span className="status-badge">無効</span>
                          )}
                        </div>

                        <div className="row-actions">
                          <button
                            type="button"
                            className="button button-small button-secondary"
                            disabled={isMutatingRow}
                            onClick={() => startEdit(category)}
                          >
                            編集
                          </button>
                          <button
                            type="button"
                            className="button button-small button-secondary"
                            disabled={isMutatingRow}
                            onClick={() => handleToggleActive(category)}
                          >
                            {category.isActive ? "無効にする" : "有効にする"}
                          </button>
                        </div>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </div>
      </section>
    </div>
  );
}
