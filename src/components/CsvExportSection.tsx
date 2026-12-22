import { save } from "@tauri-apps/plugin-dialog";
import { useState, type FormEvent } from "react";
import { exportCsvToFile, type ExportKind } from "../api";
import {
  currentYearMonth,
  formatErrorMessage,
  shiftYearMonth,
} from "../utils/format";

function pad2(n: number): string {
  return String(n).padStart(2, "0");
}

function monthRangeStrings(year: number, month: number): [string, string] {
  const lastDay = new Date(year, month, 0).getDate();
  return [
    `${year}-${pad2(month)}-01`,
    `${year}-${pad2(month)}-${pad2(lastDay)}`,
  ];
}

function yearRangeStrings(year: number): [string, string] {
  return [`${year}-01-01`, `${year}-12-31`];
}

export function CsvExportSection() {
  const todayYm = currentYearMonth();
  const [initialStart, initialEnd] = yearRangeStrings(todayYm.year);

  const [kind, setKind] = useState<ExportKind>("EXPENSE");
  const [startDate, setStartDate] = useState<string>(initialStart);
  const [endDate, setEndDate] = useState<string>(initialEnd);
  const [isExporting, setIsExporting] = useState<boolean>(false);
  const [exportError, setExportError] = useState<string | null>(null);
  const [exportNotice, setExportNotice] = useState<string | null>(null);

  const applyPreset = (preset: "this_month" | "last_month" | "this_year" | "last_year") => {
    setExportError(null);
    setExportNotice(null);
    const nowYm = currentYearMonth();
    if (preset === "this_month") {
      const [s, e] = monthRangeStrings(nowYm.year, nowYm.month);
      setStartDate(s);
      setEndDate(e);
    } else if (preset === "last_month") {
      const prev = shiftYearMonth(nowYm, -1);
      const [s, e] = monthRangeStrings(prev.year, prev.month);
      setStartDate(s);
      setEndDate(e);
    } else if (preset === "this_year") {
      const [s, e] = yearRangeStrings(nowYm.year);
      setStartDate(s);
      setEndDate(e);
    } else {
      const [s, e] = yearRangeStrings(nowYm.year - 1);
      setStartDate(s);
      setEndDate(e);
    }
  };

  const handleExport = async (event: FormEvent) => {
    event.preventDefault();
    setExportError(null);
    setExportNotice(null);

    if (!startDate.trim() || !endDate.trim()) {
      setExportError("開始日と終了日を入力してください。");
      return;
    }
    if (startDate > endDate) {
      setExportError("開始日は終了日以前の日付を指定してください。");
      return;
    }

    const prefix = kind === "EXPENSE" ? "kakeibo-expenses" : "kakeibo-incomes";
    const defaultName = `${prefix}-${startDate.replaceAll("-", "")}-${endDate.replaceAll("-", "")}.csv`;

    setIsExporting(true);
    try {
      const destinationPath = await save({
        title: "CSV の保存先を選択",
        defaultPath: defaultName,
        filters: [{ name: "CSV ファイル", extensions: ["csv"] }],
      });
      if (!destinationPath) {
        return;
      }

      const result = await exportCsvToFile({
        kind,
        startDate,
        endDate,
        destinationPath,
      });
      const kindLabel = kind === "EXPENSE" ? "支出" : "収入";
      setExportNotice(
        `${kindLabel} ${result.rowCount}件を ${result.fileName} に書き出しました。`,
      );
    } catch (error: unknown) {
      setExportError(
        formatErrorMessage(error, "CSV の書き出しに失敗しました。"),
      );
    } finally {
      setIsExporting(false);
    }
  };

  return (
    <section className="panel" aria-label="CSV の書き出し">
      <h2 className="panel-title">書き出し (CSV)</h2>
      <p className="muted-text section-note">
        指定した期間の支出または収入を、Excel でもそのまま開ける UTF-8(BOM つき) の CSV として保存します(取り消し済みの明細は除きます)。
      </p>

      <form onSubmit={handleExport} noValidate>
        <div className="export-kind-row">
          <span className="field-label">種類</span>
          <div className="tab-list" role="group" aria-label="書き出すデータの種類">
            <button
              type="button"
              className={kind === "EXPENSE" ? "tab-button is-active" : "tab-button"}
              aria-pressed={kind === "EXPENSE"}
              onClick={() => setKind("EXPENSE")}
            >
              支出
            </button>
            <button
              type="button"
              className={kind === "INCOME" ? "tab-button is-active" : "tab-button"}
              aria-pressed={kind === "INCOME"}
              onClick={() => setKind("INCOME")}
            >
              収入
            </button>
          </div>
        </div>

        <div className="export-presets-row">
          <span className="field-label">期間の目安</span>
          <div className="row-actions">
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={() => applyPreset("this_month")}
            >
              今月
            </button>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={() => applyPreset("last_month")}
            >
              先月
            </button>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={() => applyPreset("this_year")}
            >
              今年
            </button>
            <button
              type="button"
              className="button button-secondary button-small"
              onClick={() => applyPreset("last_year")}
            >
              去年
            </button>
          </div>
        </div>

        <div className="form-grid">
          <div className="form-field">
            <label className="field-label" htmlFor="export-start-date">
              開始日 <span className="required-mark">*</span>
            </label>
            <input
              id="export-start-date"
              type="date"
              className="text-input"
              value={startDate}
              onChange={(e) => setStartDate(e.target.value)}
              required
            />
          </div>

          <div className="form-field">
            <label className="field-label" htmlFor="export-end-date">
              終了日 <span className="required-mark">*</span>
            </label>
            <input
              id="export-end-date"
              type="date"
              className="text-input"
              value={endDate}
              onChange={(e) => setEndDate(e.target.value)}
              required
            />
          </div>
        </div>

        <p className="muted-text export-columns-hint">
          {kind === "EXPENSE"
            ? "出力列: 日付、店名、カテゴリ、金額、支払方法、カード、状態、取り込み元、メモ"
            : "出力列: 日付、入金元、カテゴリ、金額、状態、取り込み元、メモ"}
        </p>

        {exportError && (
          <p className="error-text form-error" role="alert">
            {exportError}
          </p>
        )}
        {exportNotice && (
          <p className="success-notice" role="status">
            {exportNotice}
          </p>
        )}

        <div className="form-actions">
          <button
            type="submit"
            className="button button-primary"
            disabled={isExporting}
          >
            {isExporting ? "書き出し中..." : "保存先を選んで CSV を書き出す"}
          </button>
        </div>
      </form>
    </section>
  );
}
