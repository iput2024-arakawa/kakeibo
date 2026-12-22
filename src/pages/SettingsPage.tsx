import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  createCategory,
  getWatchSettings,
  listCategories,
  reorderCategories,
  setCategoryActive,
  updateCategory,
  updateWatchSettings,
  type Category,
  type CategoryKind,
  type WatchSettings,
} from "../api";
import {
  CATEGORY_COLOR_PRESETS,
  ColorDot,
  ColorPickerField,
} from "../components/ColorDot";
import { formatErrorMessage } from "../utils/format";

const KIND_TABS: readonly { kind: CategoryKind; label: string }[] = [
  { kind: "EXPENSE", label: "支出カテゴリ" },
  { kind: "INCOME", label: "収入カテゴリ" },
];

export function SettingsPage() {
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

  return (
    <div className="page-stack">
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
