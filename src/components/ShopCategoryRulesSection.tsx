import { Fragment, useCallback, useEffect, useState, type FormEvent } from "react";
import {
  createCategoryRule,
  deleteCategoryRule,
  listCategoryRules,
  updateCategoryRule,
  type Category,
  type RuleMatchType,
  type RuleSource,
  type ShopCategoryRule,
} from "../api";
import { ColorDot } from "./ColorDot";
import {
  formatErrorMessage,
  formatRuleMatchType,
  formatRuleSource,
} from "../utils/format";

interface ShopCategoryRulesSectionProps {
  expenseCategories: Category[];
}

type SourceFilter = "ALL" | RuleSource;

const SOURCE_FILTER_TABS: readonly { id: SourceFilter; label: string }[] = [
  { id: "ALL", label: "すべて" },
  { id: "LEARNED", label: "学習" },
  { id: "MANUAL", label: "手動" },
  { id: "PRESET", label: "初期" },
];

function ruleSourceBadgeClass(source: RuleSource): string {
  switch (source) {
    case "LEARNED":
      return "badge badge-accent";
    case "MANUAL":
      return "badge badge-warning";
    case "PRESET":
      return "badge badge-neutral";
  }
}

export function ShopCategoryRulesSection({
  expenseCategories,
}: ShopCategoryRulesSectionProps) {
  const activeExpenseCategories = expenseCategories.filter((c) => c.isActive);

  const [rules, setRules] = useState<ShopCategoryRule[]>([]);
  const [isLoading, setIsLoading] = useState<boolean>(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [sourceFilter, setSourceFilter] = useState<SourceFilter>("ALL");
  const [searchQuery, setSearchQuery] = useState<string>("");

  // 追加フォーム
  const [newPattern, setNewPattern] = useState<string>("");
  const [newMatchType, setNewMatchType] = useState<RuleMatchType>("CONTAINS");
  const [newCategoryId, setNewCategoryId] = useState<string>("");
  const [isCreating, setIsCreating] = useState<boolean>(false);

  // インライン編集
  const [editingId, setEditingId] = useState<number | null>(null);
  const [editPattern, setEditPattern] = useState<string>("");
  const [editMatchType, setEditMatchType] = useState<RuleMatchType>("CONTAINS");
  const [editCategoryId, setEditCategoryId] = useState<string>("");
  const [isSavingEdit, setIsSavingEdit] = useState<boolean>(false);

  // 削除確認
  const [confirmDeleteId, setConfirmDeleteId] = useState<number | null>(null);
  const [isDeleting, setIsDeleting] = useState<boolean>(false);

  useEffect(() => {
    if (newCategoryId === "" && activeExpenseCategories.length > 0) {
      setNewCategoryId(String(activeExpenseCategories[0].id));
    }
  }, [activeExpenseCategories, newCategoryId]);

  const loadRules = useCallback(async () => {
    setIsLoading(true);
    setLoadError(null);
    try {
      const items = await listCategoryRules();
      setRules(items);
    } catch (error: unknown) {
      setLoadError(
        formatErrorMessage(error, "店名→カテゴリルールの読み込みに失敗しました。"),
      );
    } finally {
      setIsLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadRules();
  }, [loadRules]);

  const handleCreateRule = async (event: FormEvent) => {
    event.preventDefault();
    setActionError(null);
    setNotice(null);

    const trimmed = newPattern.trim();
    if (trimmed.length === 0) {
      setActionError("店名のパターンを入力してください。");
      return;
    }
    const categoryId = Number(newCategoryId);
    if (!Number.isSafeInteger(categoryId) || categoryId <= 0) {
      setActionError("カテゴリを選択してください。");
      return;
    }

    setIsCreating(true);
    try {
      await createCategoryRule({
        pattern: trimmed,
        matchType: newMatchType,
        categoryId,
      });
      setNewPattern("");
      await loadRules();
      setNotice("ルールを追加しました。");
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "ルールの追加に失敗しました。"),
      );
    } finally {
      setIsCreating(false);
    }
  };

  const startEdit = (rule: ShopCategoryRule) => {
    setActionError(null);
    setNotice(null);
    setConfirmDeleteId(null);
    setEditingId(rule.id);
    setEditPattern(rule.patternNormalized);
    setEditMatchType(rule.matchType);
    setEditCategoryId(String(rule.categoryId));
  };

  const cancelEdit = () => {
    setEditingId(null);
  };

  const handleSaveEdit = async (event: FormEvent) => {
    event.preventDefault();
    if (editingId === null) {
      return;
    }
    setActionError(null);
    setNotice(null);

    const trimmed = editPattern.trim();
    if (trimmed.length === 0) {
      setActionError("店名のパターンを入力してください。");
      return;
    }
    const categoryId = Number(editCategoryId);
    if (!Number.isSafeInteger(categoryId) || categoryId <= 0) {
      setActionError("カテゴリを選択してください。");
      return;
    }

    setIsSavingEdit(true);
    try {
      await updateCategoryRule({
        id: editingId,
        pattern: trimmed,
        matchType: editMatchType,
        categoryId,
      });
      setEditingId(null);
      await loadRules();
      setNotice("ルールを更新しました。");
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "ルールの更新に失敗しました。"),
      );
    } finally {
      setIsSavingEdit(false);
    }
  };

  const handleConfirmDelete = async (id: number) => {
    setActionError(null);
    setNotice(null);
    setIsDeleting(true);
    try {
      await deleteCategoryRule(id);
      setConfirmDeleteId(null);
      if (editingId === id) {
        setEditingId(null);
      }
      await loadRules();
      setNotice("ルールを削除しました。");
    } catch (error: unknown) {
      setActionError(
        formatErrorMessage(error, "ルールの削除に失敗しました。"),
      );
    } finally {
      setIsDeleting(false);
    }
  };

  const queryLower = searchQuery.trim().toLowerCase();
  const filteredRules = rules.filter((rule) => {
    if (sourceFilter !== "ALL" && rule.source !== sourceFilter) {
      return false;
    }
    if (queryLower.length > 0) {
      return (
        rule.patternNormalized.toLowerCase().includes(queryLower) ||
        rule.categoryName.toLowerCase().includes(queryLower)
      );
    }
    return true;
  });

  return (
    <section className="panel" aria-label="店名→カテゴリのルール">
      <div className="panel-header-row">
        <div>
          <h2 className="panel-title">
            店名→カテゴリのルール ({rules.length}件)
          </h2>
          <p className="muted-text section-subnote">
            メールやCSV取り込み時の自動分類と、手入力時のカテゴリ候補に使われます。優先順は「完全一致 ＞ 長い部分一致 ＞ 学習 ＞ 手動 ＞ 初期」です。
          </p>
        </div>
      </div>

      <form
        className="category-create-form"
        onSubmit={handleCreateRule}
        noValidate
      >
        <h3 className="sub-title">ルールを追加</h3>
        <div className="rule-form-grid">
          <div className="form-field">
            <label className="field-label" htmlFor="new-rule-pattern">
              店名パターン <span className="required-mark">*</span>
            </label>
            <input
              id="new-rule-pattern"
              type="text"
              className="text-input"
              maxLength={100}
              placeholder="例: セブンイレブン"
              value={newPattern}
              onChange={(e) => setNewPattern(e.target.value)}
              required
            />
          </div>

          <div className="form-field">
            <label className="field-label" htmlFor="new-rule-match-type">
              一致方法
            </label>
            <select
              id="new-rule-match-type"
              className="select-input"
              value={newMatchType}
              onChange={(e) =>
                setNewMatchType(e.target.value as RuleMatchType)
              }
            >
              <option value="CONTAINS">部分一致</option>
              <option value="EXACT">完全一致</option>
            </select>
          </div>

          <div className="form-field">
            <label className="field-label" htmlFor="new-rule-category">
              カテゴリ <span className="required-mark">*</span>
            </label>
            <select
              id="new-rule-category"
              className="select-input"
              value={newCategoryId}
              onChange={(e) => setNewCategoryId(e.target.value)}
              required
            >
              {activeExpenseCategories.map((cat) => (
                <option key={cat.id} value={String(cat.id)}>
                  {cat.name}
                </option>
              ))}
            </select>
          </div>
        </div>

        <div className="form-actions">
          <button
            type="submit"
            className="button button-primary"
            disabled={isCreating || activeExpenseCategories.length === 0}
          >
            {isCreating ? "追加中..." : "ルールを追加"}
          </button>
        </div>
      </form>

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

      <div className="rule-filter-bar">
        <div className="tab-list" role="tablist" aria-label="ルールの種類で絞り込み">
          {SOURCE_FILTER_TABS.map((tab) => {
            const isSelected = tab.id === sourceFilter;
            return (
              <button
                key={tab.id}
                type="button"
                role="tab"
                aria-selected={isSelected}
                className={isSelected ? "tab-button is-active" : "tab-button"}
                onClick={() => setSourceFilter(tab.id)}
              >
                {tab.label}
              </button>
            );
          })}
        </div>

        <div className="rule-search-box">
          <label className="sr-only" htmlFor="rule-search-input">
            ルールを絞り込み
          </label>
          <input
            id="rule-search-input"
            type="search"
            className="text-input"
            placeholder="店名パターンやカテゴリで検索"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
          />
        </div>
      </div>

      {isLoading ? (
        <p className="muted-text">読み込み中...</p>
      ) : filteredRules.length === 0 ? (
        <p className="muted-text">該当するルールはありません。</p>
      ) : (
        <div className="table-scroll">
          <table className="data-table">
            <thead>
              <tr>
                <th>店名パターン</th>
                <th>一致方法</th>
                <th>カテゴリ</th>
                <th>種類</th>
                <th className="col-numeric">一致回数</th>
                <th className="col-actions">操作</th>
              </tr>
            </thead>
            <tbody>
              {filteredRules.map((rule) => {
                const isEditing = editingId === rule.id;
                const isConfirmingDelete = confirmDeleteId === rule.id;

                // 編集時、現在のカテゴリが無効化されていた場合も選択肢に含める
                const editCategoryOptions = activeExpenseCategories.some(
                  (c) => c.id === rule.categoryId,
                )
                  ? activeExpenseCategories
                  : [
                      ...(expenseCategories.filter(
                        (c) => c.id === rule.categoryId,
                      ) ?? []),
                      ...activeExpenseCategories,
                    ];

                return (
                  <Fragment key={rule.id}>
                    {isEditing ? (
                      <tr>
                        <td colSpan={6}>
                          <form
                            className="rule-edit-form"
                            onSubmit={handleSaveEdit}
                            noValidate
                          >
                            <div className="rule-form-grid">
                              <div className="form-field">
                                <label
                                  className="field-label"
                                  htmlFor={`edit-rule-pattern-${rule.id}`}
                                >
                                  店名パターン
                                </label>
                                <input
                                  id={`edit-rule-pattern-${rule.id}`}
                                  type="text"
                                  className="text-input"
                                  maxLength={100}
                                  value={editPattern}
                                  onChange={(e) =>
                                    setEditPattern(e.target.value)
                                  }
                                  required
                                />
                              </div>

                              <div className="form-field">
                                <label
                                  className="field-label"
                                  htmlFor={`edit-rule-match-${rule.id}`}
                                >
                                  一致方法
                                </label>
                                <select
                                  id={`edit-rule-match-${rule.id}`}
                                  className="select-input"
                                  value={editMatchType}
                                  onChange={(e) =>
                                    setEditMatchType(
                                      e.target.value as RuleMatchType,
                                    )
                                  }
                                >
                                  <option value="CONTAINS">部分一致</option>
                                  <option value="EXACT">完全一致</option>
                                </select>
                              </div>

                              <div className="form-field">
                                <label
                                  className="field-label"
                                  htmlFor={`edit-rule-cat-${rule.id}`}
                                >
                                  カテゴリ
                                </label>
                                <select
                                  id={`edit-rule-cat-${rule.id}`}
                                  className="select-input"
                                  value={editCategoryId}
                                  onChange={(e) =>
                                    setEditCategoryId(e.target.value)
                                  }
                                  required
                                >
                                  {editCategoryOptions.map((cat) => (
                                    <option key={cat.id} value={String(cat.id)}>
                                      {cat.isActive
                                        ? cat.name
                                        : `${cat.name} (無効・変更が必要)`}
                                    </option>
                                  ))}
                                </select>
                              </div>
                            </div>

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
                        </td>
                      </tr>
                    ) : (
                      <tr>
                        <td>
                          <span className="shop-name">
                            {rule.patternNormalized}
                          </span>
                        </td>
                        <td>
                          <span className="badge badge-muted">
                            {formatRuleMatchType(rule.matchType)}
                          </span>
                        </td>
                        <td>
                          <span className="category-chip">
                            <ColorDot color={rule.categoryColor} />
                            <span>{rule.categoryName}</span>
                          </span>
                        </td>
                        <td>
                          <span className={ruleSourceBadgeClass(rule.source)}>
                            {formatRuleSource(rule.source)}
                          </span>
                        </td>
                        <td className="col-numeric">{rule.hitCount}回</td>
                        <td className="col-actions">
                          <div className="row-actions">
                            <button
                              type="button"
                              className="button button-small button-secondary"
                              onClick={() => startEdit(rule)}
                            >
                              編集
                            </button>
                            <button
                              type="button"
                              className="button button-small button-danger-outline"
                              onClick={() =>
                                setConfirmDeleteId(
                                  isConfirmingDelete ? null : rule.id,
                                )
                              }
                            >
                              削除
                            </button>
                          </div>
                        </td>
                      </tr>
                    )}

                    {isConfirmingDelete && !isEditing && (
                      <tr className="confirm-row">
                        <td colSpan={6}>
                          <div
                            className="inline-confirm"
                            role="alertdialog"
                            aria-label="ルール削除の確認"
                          >
                            <span className="inline-confirm-text">
                              ルール「{rule.patternNormalized}」を削除しますか？
                            </span>
                            <div className="inline-confirm-actions">
                              <button
                                type="button"
                                className="button button-small button-danger"
                                disabled={isDeleting}
                                onClick={() =>
                                  void handleConfirmDelete(rule.id)
                                }
                              >
                                {isDeleting ? "削除中..." : "削除する"}
                              </button>
                              <button
                                type="button"
                                className="button button-small button-secondary"
                                disabled={isDeleting}
                                onClick={() => setConfirmDeleteId(null)}
                              >
                                キャンセル
                              </button>
                            </div>
                          </div>
                        </td>
                      </tr>
                    )}
                  </Fragment>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </section>
  );
}
