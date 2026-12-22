import type { PaymentMethod } from "../api";

/** 年月を表す値。 */
export interface YearMonth {
  year: number;
  month: number;
}

/** 金額を `¥1,234` 形式に整形する。 */
export function formatYen(amount: number): string {
  return `¥${amount.toLocaleString("ja-JP")}`;
}

/** 今日の日付をローカル時間の `YYYY-MM-DD` 形式で返す。 */
export function todayDateString(): string {
  const now = new Date();
  const year = now.getFullYear();
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

/** 現在の年月(ローカル時間)を返す。 */
export function currentYearMonth(): YearMonth {
  const now = new Date();
  return {
    year: now.getFullYear(),
    month: now.getMonth() + 1,
  };
}

/** 年月を指定した月数だけ前後に移動する。 */
export function shiftYearMonth(ym: YearMonth, deltaMonths: number): YearMonth {
  const date = new Date(ym.year, ym.month - 1 + deltaMonths, 1);
  return {
    year: date.getFullYear(),
    month: date.getMonth() + 1,
  };
}

/** 年月を `2026年12月` の形式で整形する。 */
export function formatYearMonth(ym: YearMonth): string {
  return `${ym.year}年${ym.month}月`;
}

/** 支払方法の画面表示ラベル。 */
export function formatPaymentMethod(method: PaymentMethod): string {
  switch (method) {
    case "CASH":
      return "現金";
    case "CARD":
      return "カード";
  }
}

/** Tauri コマンドなどから返るエラーを日本語メッセージとして取り出す。 */
export function formatErrorMessage(error: unknown, fallback: string): string {
  if (typeof error === "string" && error.trim().length > 0) {
    return error;
  }
  if (error instanceof Error && error.message.trim().length > 0) {
    return error.message;
  }
  return fallback;
}
