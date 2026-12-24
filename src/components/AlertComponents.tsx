import type { AlertSeverity, BudgetUsageStatus } from "../api";

interface AlertSeverityBadgeProps {
  severity: AlertSeverity;
}

/**
 * 通知の重要度を「アイコン + 文字」で示すバッジ(色だけに頼らない)。
 */
export function AlertSeverityBadge({ severity }: AlertSeverityBadgeProps) {
  if (severity === "CRITICAL") {
    return (
      <span className="severity-badge severity-badge-critical">
        <svg
          className="severity-icon"
          viewBox="0 0 16 16"
          aria-hidden="true"
          fill="none"
        >
          <circle
            cx="8"
            cy="8"
            r="6.75"
            stroke="currentColor"
            strokeWidth="1.5"
          />
          <path
            d="M8 4.4V8.8"
            stroke="currentColor"
            strokeWidth="1.7"
            strokeLinecap="round"
          />
          <circle cx="8" cy="11.4" r="0.95" fill="currentColor" />
        </svg>
        <span>重要</span>
      </span>
    );
  }

  if (severity === "WARNING") {
    return (
      <span className="severity-badge severity-badge-warning">
        <svg
          className="severity-icon"
          viewBox="0 0 16 16"
          aria-hidden="true"
          fill="none"
        >
          <path
            d="M8 2.2L14.2 13.2H1.8L8 2.2Z"
            stroke="currentColor"
            strokeWidth="1.4"
            strokeLinejoin="round"
          />
          <path
            d="M8 6.1V9.5"
            stroke="currentColor"
            strokeWidth="1.6"
            strokeLinecap="round"
          />
          <circle cx="8" cy="11.6" r="0.85" fill="currentColor" />
        </svg>
        <span>注意</span>
      </span>
    );
  }

  return (
    <span className="severity-badge severity-badge-info">
      <svg
        className="severity-icon"
        viewBox="0 0 16 16"
        aria-hidden="true"
        fill="none"
      >
        <circle
          cx="8"
          cy="8"
          r="6.75"
          stroke="currentColor"
          strokeWidth="1.4"
        />
        <circle cx="8" cy="5.1" r="0.9" fill="currentColor" />
        <path
          d="M8 7.3V11.4"
          stroke="currentColor"
          strokeWidth="1.6"
          strokeLinecap="round"
        />
      </svg>
      <span>お知らせ</span>
    </span>
  );
}

interface BudgetProgressBarProps {
  label: string;
  usageRate: number;
  status: BudgetUsageStatus;
}

/**
 * 80% と 100% の目盛り付き予算進捗バー。
 *
 * CSP の `style-src 'self'` を維持するため、インライン style ではなく SVG の属性で幅を描画する。
 */
export function BudgetProgressBar({
  label,
  usageRate,
  status,
}: BudgetProgressBarProps) {
  const clamped = Math.max(0, Math.min(usageRate, 100));
  const fillWidth = Number((clamped * 2).toFixed(2));
  const fillClass =
    status === "EXCEEDED"
      ? "budget-bar-fill budget-bar-fill-exceeded"
      : status === "WARNING"
        ? "budget-bar-fill budget-bar-fill-warning"
        : "budget-bar-fill budget-bar-fill-normal";

  return (
    <div
      className="budget-bar-wrap"
      role="progressbar"
      aria-label={`${label}の予算使用率`}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(usageRate)}
      aria-valuetext={`${usageRate.toFixed(0)}%`}
    >
      <svg
        className="budget-bar-svg"
        viewBox="0 0 200 14"
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        <rect
          x="0"
          y="2"
          width="200"
          height="10"
          rx="4"
          className="budget-bar-track"
        />
        {fillWidth > 0 && (
          <rect
            x="0"
            y="2"
            width={fillWidth}
            height="10"
            rx="4"
            className={fillClass}
          />
        )}
        {/* 80% 目盛り */}
        <line
          x1="160"
          y1="0"
          x2="160"
          y2="14"
          className="budget-bar-tick budget-bar-tick-80"
        />
        {/* 100% 目盛り */}
        <line
          x1="199"
          y1="0"
          x2="199"
          y2="14"
          className="budget-bar-tick budget-bar-tick-100"
        />
      </svg>
      <div className="budget-bar-scale" aria-hidden="true">
        <span className="budget-bar-scale-0">0%</span>
        <span className="budget-bar-scale-80">80%</span>
        <span className="budget-bar-scale-100">100%</span>
      </div>
    </div>
  );
}
