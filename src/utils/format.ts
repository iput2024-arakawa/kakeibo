import type {
  AlertSeverity,
  BusinessDayShiftRule,
  CardIssuer,
  CardKind,
  ForecastEventKind,
  IncomeStatus,
  LoanKind,
  PaymentMethod,
  RecurringKind,
  RecurringMarkStatus,
  RuleMatchType,
  RuleSource,
  TransactionStatus,
  UpcomingPaymentKind,
} from "../api";

/** 年月を表す値。 */
export interface YearMonth {
  year: number;
  month: number;
}

/** 金額を `¥1,234` 形式に整形する(負の値は `-¥1,234`)。 */
export function formatYen(amount: number): string {
  if (amount < 0) {
    return `-¥${Math.abs(amount).toLocaleString("ja-JP")}`;
  }
  return `¥${amount.toLocaleString("ja-JP")}`;
}

/** 収支などの符号付き金額を `+¥1,234` / `-¥1,234` / `¥0` 形式に整形する。 */
export function formatSignedYen(amount: number): string {
  if (amount > 0) {
    return `+¥${amount.toLocaleString("ja-JP")}`;
  }
  return formatYen(amount);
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

/** `YYYY-MM-DD` を `M/D` 形式の短い表記にする。 */
export function formatShortMonthDay(dateStr: string): string {
  const match = /^\d{4}-(\d{2})-(\d{2})$/.exec(dateStr);
  if (!match) {
    return dateStr;
  }
  return `${Number(match[1])}/${Number(match[2])}`;
}

/** 銀行休業日(土日祝・年末年始)による支払日のずれ注記を作る(`銀行休業日のため◯/◯→◯/◯`)。 */
export function formatShiftNote(scheduled: string, actual: string): string {
  return `銀行休業日のため${formatShortMonthDay(scheduled)}→${formatShortMonthDay(actual)}`;
}

/** 日(1〜31)の表示ラベル(31 は「月末」)。 */
export function formatDayOfMonth(day: number): string {
  return day === 31 ? "月末" : `${day}日`;
}

/** 締め日・支払日ルールの表示ラベル。 */
export function formatBillingRuleLabel(
  closingDay: number,
  paymentDay: number,
  offset: number,
): string {
  const closing = closingDay === 31 ? "月末締め" : `${closingDay}日締め`;
  const offsetLabel = offset === 2 ? "翌々月" : "翌月";
  const payment = paymentDay === 31 ? "末払い" : `${paymentDay}日払い`;
  return `${closing}・${offsetLabel}${payment}`;
}

/** 支払方法の画面表示ラベル。 */
export function formatPaymentMethod(
  method: PaymentMethod,
  cardName?: string | null,
): string {
  switch (method) {
    case "CASH":
      return "現金";
    case "CARD":
      return cardName && cardName.trim().length > 0 ? cardName : "カード";
  }
}

/** カード会社の表示ラベル。 */
export function formatCardIssuer(issuer: CardIssuer): string {
  switch (issuer) {
    case "RAKUTEN":
      return "楽天カード";
    case "AMAZON_MASTERCARD":
      return "Amazon Mastercard";
    case "JCB":
      return "JCB";
    case "PAIDY":
      return "ペイディ";
    case "ORICO":
      return "オリコ";
    case "OTHER":
      return "その他";
  }
}

/** カードの種類の表示ラベル。 */
export function formatCardKind(kind: CardKind): string {
  switch (kind) {
    case "CREDIT":
      return "クレジット";
    case "BNPL":
      return "あと払い";
    case "LOAN":
      return "ローン";
  }
}

/** ローン・分割払いの種別ラベル。 */
export function formatLoanKind(kind: LoanKind): string {
  switch (kind) {
    case "LOAN":
      return "ローン";
    case "INSTALLMENT":
      return "分割払い";
  }
}

/** 今後の支払い予定の種別ラベル。 */
export function formatUpcomingPaymentKind(kind: UpcomingPaymentKind): string {
  switch (kind) {
    case "CARD_BILLING":
      return "カード請求";
    case "LOAN":
      return "ローン";
    case "INSTALLMENT":
      return "分割払い";
  }
}

/** 残高見通しイベントの種別ラベル。 */
export function formatForecastEventKind(kind: ForecastEventKind): string {
  switch (kind) {
    case "PLANNED_INCOME":
      return "予定収入";
    case "CARD_BILLING":
      return "カード請求";
    case "LOAN":
      return "ローン";
    case "INSTALLMENT":
      return "分割払い";
  }
}

/** 通知の重要度ラベル。 */
export function formatAlertSeverity(severity: AlertSeverity): string {
  switch (severity) {
    case "CRITICAL":
      return "重要";
    case "WARNING":
      return "注意";
    case "INFO":
      return "お知らせ";
  }
}

/** 支出明細状態の画面表示ラベル。 */
export function formatTransactionStatus(status: TransactionStatus): string {
  switch (status) {
    case "PROVISIONAL":
      return "暫定";
    case "CONFIRMED":
      return "確定";
    case "NEEDS_REVIEW":
      return "要確認";
    case "DISCARDED":
      return "取消";
  }
}

/** CSV 検出元の表示ラベル。 */
export function formatCsvFoundBy(foundBy: "MANUAL" | "WATCHER"): string {
  switch (foundBy) {
    case "MANUAL":
      return "手動選択";
    case "WATCHER":
      return "フォルダ監視";
  }
}

/** 収入状態の画面表示ラベル。 */
export function formatIncomeStatus(status: IncomeStatus): string {
  switch (status) {
    case "PLANNED":
      return "予定";
    case "CONFIRMED":
      return "確定";
    case "DISCARDED":
      return "取消";
  }
}

/** 休業日の扱いルールの画面表示ラベル。 */
export function formatShiftRule(rule: BusinessDayShiftRule): string {
  switch (rule) {
    case "BEFORE":
      return "前の営業日";
    case "AFTER":
      return "次の営業日";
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

/** RFC3339 形式の日時文字列を `YYYY/MM/DD HH:MM` 形式で整形する。 */
export function formatDateTimeJst(raw: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})/.exec(raw);
  if (match) {
    return `${match[1]}/${match[2]}/${match[3]} ${match[4]}:${match[5]}`;
  }
  return raw;
}

/** RFC3339 形式の日時文字列を `YYYY/MM/DD HH:MM:SS` 形式で整形する。 */
export function formatDateTimeJstSeconds(raw: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})/.exec(raw);
  if (match) {
    return `${match[1]}/${match[2]}/${match[3]} ${match[4]}:${match[5]}:${match[6]}`;
  }
  return formatDateTimeJst(raw);
}

/** バイト数を読みやすいファイルサイズ表記(`B` / `KB` / `MB`)に整形する。 */
export function formatFileSize(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

/** 割合(%)を小数第1位まで整形する(例: `24.5%`)。 */
export function formatPercent(value: number): string {
  return `${value.toFixed(1)}%`;
}

/** 増減率(%)を符号付きで整形する(例: `+12.3%` / `-4.5%` / `0.0%`)。 */
export function formatSignedPercent(value: number): string {
  if (value > 0) {
    return `+${value.toFixed(1)}%`;
  }
  if (value < 0) {
    return `-${Math.abs(value).toFixed(1)}%`;
  }
  return "0.0%";
}

/** グラフの金額軸向けに短い表記へ整形する(例: `¥20万`, `-¥5千`, `¥0`)。 */
export function formatAxisYen(amount: number): string {
  const abs = Math.abs(amount);
  const sign = amount < 0 ? "-" : "";
  if (abs === 0) {
    return "¥0";
  }
  if (abs >= 10_000) {
    const man = abs / 10_000;
    const label = Number.isInteger(man)
      ? man.toLocaleString("ja-JP")
      : man.toFixed(1);
    return `${sign}¥${label}万`;
  }
  return `${sign}¥${abs.toLocaleString("ja-JP")}`;
}

/** 推移グラフの月ラベル(`2026-01` -> `26/1` または `2月`)。 */
export function formatTrendMonthLabel(
  year: number,
  month: number,
  showYear: boolean,
): string {
  if (showYear || month === 1) {
    return `${String(year).slice(-2)}/${month}`;
  }
  return `${month}月`;
}

/** 店名→カテゴリルールの種類の表示ラベル。 */
export function formatRuleSource(source: RuleSource): string {
  switch (source) {
    case "PRESET":
      return "初期";
    case "LEARNED":
      return "学習";
    case "MANUAL":
      return "手動";
  }
}

/** 店名→カテゴリルールの一致方法の表示ラベル。 */
export function formatRuleMatchType(matchType: RuleMatchType): string {
  switch (matchType) {
    case "EXACT":
      return "完全一致";
    case "CONTAINS":
      return "部分一致";
  }
}

/** 固定費・サブスクの種類の表示ラベル。 */
export function formatRecurringKind(kind: RecurringKind): string {
  switch (kind) {
    case "SUBSCRIPTION":
      return "サブスク";
    case "FIXED":
      return "固定費";
  }
}

/** 固定費マークの状態の表示ラベル。 */
export function formatRecurringMarkStatus(status: RecurringMarkStatus): string {
  switch (status) {
    case "KEEP":
      return "必要";
    case "CANCEL_PLANNED":
      return "解約予定";
    case "IGNORE":
      return "固定費ではない";
  }
}
