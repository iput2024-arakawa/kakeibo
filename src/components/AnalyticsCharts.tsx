import { useId } from "react";
import {
  Bar,
  BarChart,
  CartesianGrid,
  LabelList,
  Line,
  LineChart,
  ReferenceLine,
  ResponsiveContainer,
  Tooltip,
  XAxis,
  YAxis,
} from "recharts";
import type { MonthlyTrendPoint } from "../api";
import {
  formatAxisYen,
  formatPercent,
  formatSignedYen,
  formatTrendMonthLabel,
  formatYen,
} from "../utils/format";

/** グラフ/表の切り替えヘッダーつきセクション枠。 */
interface ChartViewToggleProps {
  showTable: boolean;
  onToggle: (showTable: boolean) => void;
  ariaLabel: string;
}

export function ChartViewToggle({
  showTable,
  onToggle,
  ariaLabel,
}: ChartViewToggleProps) {
  return (
    <div className="tab-list" role="group" aria-label={ariaLabel}>
      <button
        type="button"
        className={!showTable ? "tab-button is-active" : "tab-button"}
        aria-pressed={!showTable}
        onClick={() => onToggle(false)}
      >
        グラフ
      </button>
      <button
        type="button"
        className={showTable ? "tab-button is-active" : "tab-button"}
        aria-pressed={showTable}
        onClick={() => onToggle(true)}
      >
        表で見る
      </button>
    </div>
  );
}

/** 棒の上端のみ 4px 角丸にする SVG パスを生成する。 */
function buildTopRoundedRectPath(
  x: number,
  y: number,
  width: number,
  height: number,
  roundTop: boolean,
): string {
  if (width <= 0 || height <= 0) {
    return "";
  }
  const r = roundTop ? Math.min(4, width / 2, height) : 0;
  if (r <= 0) {
    return `M${x},${y} h${width} v${height} h${-width} Z`;
  }
  return [
    `M${x},${y + height}`,
    `V${y + r}`,
    `A${r},${r} 0 0 1 ${x + r},${y}`,
    `H${x + width - r}`,
    `A${r},${r} 0 0 1 ${x + width},${y + r}`,
    `V${y + height}`,
    "Z",
  ].join(" ");
}

interface TrendChartDatum extends MonthlyTrendPoint {
  label: string;
  solidExpense: number;
}

interface StackBarShapeProps {
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  fill?: string;
  payload?: TrendChartDatum;
}

function makeStackBarShape(
  shouldRoundTop: (datum: TrendChartDatum) => boolean,
) {
  return function StackBarShape(props: StackBarShapeProps) {
    const { x = 0, y = 0, width = 0, height = 0, fill = "none", payload } =
      props;
    if (width <= 0 || height <= 0) {
      return null;
    }
    const roundTop = payload ? shouldRoundTop(payload) : true;
    const d = buildTopRoundedRectPath(x, y, width, height, roundTop);
    return <path d={d} fill={fill} />;
  };
}

const IncomeConfirmedBarShape = makeStackBarShape(
  (datum) => datum.plannedIncome === 0,
);
const IncomePlannedBarShape = makeStackBarShape(() => true);
const ExpenseSolidBarShape = makeStackBarShape(
  (datum) => datum.provisionalExpense === 0,
);
const ExpenseProvisionalBarShape = makeStackBarShape(() => true);

interface CustomTooltipPayloadItem<T> {
  payload?: T;
}

interface CustomTooltipProps<T> {
  active?: boolean;
  payload?: CustomTooltipPayloadItem<T>[];
}

function MonthlyIncomeExpenseTooltip({
  active,
  payload,
}: CustomTooltipProps<TrendChartDatum>) {
  if (!active || !payload || payload.length === 0 || !payload[0].payload) {
    return null;
  }
  const point = payload[0].payload;
  return (
    <div className="chart-tooltip">
      <div className="chart-tooltip-title">
        {point.year}年{point.month}月
      </div>
      <dl className="chart-tooltip-list">
        <div className="chart-tooltip-row">
          <dt>収入合計</dt>
          <dd>{formatYen(point.totalIncome)}</dd>
        </div>
        <div className="chart-tooltip-subrow">
          <dt>確定</dt>
          <dd>{formatYen(point.confirmedIncome)}</dd>
        </div>
        {point.plannedIncome > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>予定</dt>
            <dd>{formatYen(point.plannedIncome)}</dd>
          </div>
        )}
        <div className="chart-tooltip-row chart-tooltip-divider">
          <dt>支出合計</dt>
          <dd>{formatYen(point.totalExpense)}</dd>
        </div>
        <div className="chart-tooltip-subrow">
          <dt>確定</dt>
          <dd>{formatYen(point.confirmedExpense)}</dd>
        </div>
        {point.loanRepayment > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>ローン返済</dt>
            <dd>{formatYen(point.loanRepayment)}</dd>
          </div>
        )}
        {point.provisionalExpense > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>暫定</dt>
            <dd>{formatYen(point.provisionalExpense)}</dd>
          </div>
        )}
        {point.needsReviewExpense > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>要確認(合計外)</dt>
            <dd>{formatYen(point.needsReviewExpense)}</dd>
          </div>
        )}
      </dl>
    </div>
  );
}

interface MonthlyIncomeExpenseChartProps {
  points: MonthlyTrendPoint[];
}

/** 月ごとの収入と支出(グループ棒、確定は塗りつぶし・予定/暫定は45°斜線)。 */
export function MonthlyIncomeExpenseChart({
  points,
}: MonthlyIncomeExpenseChartProps) {
  const uid = useId().replaceAll(":", "");
  const incomeHatchId = `income-planned-hatch-${uid}`;
  const expenseHatchId = `expense-provisional-hatch-${uid}`;
  const legendIncomeHatchId = `legend-income-hatch-${uid}`;
  const legendExpenseHatchId = `legend-expense-hatch-${uid}`;

  const data: TrendChartDatum[] = points.map((point, index) => ({
    ...point,
    label: formatTrendMonthLabel(point.year, point.month, index === 0),
    solidExpense: point.confirmedExpense + point.loanRepayment,
  }));

  const barSize = points.length > 6 ? 12 : 18;

  return (
    <div className="chart-block">
      <div className="chart-legend" aria-label="グラフの凡例">
        <span className="chart-legend-item">
          <svg className="chart-legend-swatch" viewBox="0 0 14 14" aria-hidden="true">
            <rect width="14" height="14" rx="3" className="series-fill-income" />
          </svg>
          <span>収入(確定)</span>
        </span>
        <span className="chart-legend-item">
          <svg className="chart-legend-swatch" viewBox="0 0 14 14" aria-hidden="true">
            <defs>
              <pattern
                id={legendIncomeHatchId}
                width="6"
                height="6"
                patternUnits="userSpaceOnUse"
                patternTransform="rotate(45)"
              >
                <rect
                  width="6"
                  height="6"
                  className="series-fill-income-tint"
                />
                <line
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="6"
                  strokeWidth="2.5"
                  className="series-stroke-income"
                />
              </pattern>
            </defs>
            <rect
              width="14"
              height="14"
              rx="3"
              fill={`url(#${legendIncomeHatchId})`}
            />
          </svg>
          <span>収入(予定)</span>
        </span>
        <span className="chart-legend-item">
          <svg className="chart-legend-swatch" viewBox="0 0 14 14" aria-hidden="true">
            <rect width="14" height="14" rx="3" className="series-fill-expense" />
          </svg>
          <span>支出(確定・ローン)</span>
        </span>
        <span className="chart-legend-item">
          <svg className="chart-legend-swatch" viewBox="0 0 14 14" aria-hidden="true">
            <defs>
              <pattern
                id={legendExpenseHatchId}
                width="6"
                height="6"
                patternUnits="userSpaceOnUse"
                patternTransform="rotate(45)"
              >
                <rect
                  width="6"
                  height="6"
                  className="series-fill-expense-tint"
                />
                <line
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="6"
                  strokeWidth="2.5"
                  className="series-stroke-expense"
                />
              </pattern>
            </defs>
            <rect
              width="14"
              height="14"
              rx="3"
              fill={`url(#${legendExpenseHatchId})`}
            />
          </svg>
          <span>支出(暫定)</span>
        </span>
      </div>

      <div className="chart-canvas">
        <ResponsiveContainer width="100%" height={260}>
          <BarChart
            data={data}
            barGap={2}
            margin={{ top: 10, right: 12, bottom: 4, left: 4 }}
          >
            <defs>
              <pattern
                id={incomeHatchId}
                width="8"
                height="8"
                patternUnits="userSpaceOnUse"
                patternTransform="rotate(45)"
              >
                <rect
                  width="8"
                  height="8"
                  fill="var(--series-income)"
                  fillOpacity={0.18}
                />
                <line
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="8"
                  stroke="var(--series-income)"
                  strokeWidth={3}
                />
              </pattern>
              <pattern
                id={expenseHatchId}
                width="8"
                height="8"
                patternUnits="userSpaceOnUse"
                patternTransform="rotate(45)"
              >
                <rect
                  width="8"
                  height="8"
                  fill="var(--series-expense)"
                  fillOpacity={0.18}
                />
                <line
                  x1="0"
                  y1="0"
                  x2="0"
                  y2="8"
                  stroke="var(--series-expense)"
                  strokeWidth={3}
                />
              </pattern>
            </defs>
            <CartesianGrid
              stroke="var(--chart-grid)"
              vertical={false}
              strokeDasharray="2 2"
            />
            <XAxis
              dataKey="label"
              tickLine={false}
              axisLine={{ stroke: "var(--chart-axis)" }}
              tick={{ fill: "var(--text-secondary)", fontSize: 12 }}
            />
            <YAxis
              tickLine={false}
              axisLine={false}
              width={64}
              tickFormatter={(value: number) => formatAxisYen(value)}
              tick={{ fill: "var(--text-secondary)", fontSize: 12 }}
            />
            <Tooltip
              cursor={{ fill: "var(--chart-hover-band)" }}
              content={<MonthlyIncomeExpenseTooltip />}
            />
            <Bar
              dataKey="confirmedIncome"
              stackId="income"
              barSize={barSize}
              fill="var(--series-income)"
              shape={IncomeConfirmedBarShape}
              isAnimationActive={false}
            />
            <Bar
              dataKey="plannedIncome"
              stackId="income"
              barSize={barSize}
              fill={`url(#${incomeHatchId})`}
              shape={IncomePlannedBarShape}
              isAnimationActive={false}
            />
            <Bar
              dataKey="solidExpense"
              stackId="expense"
              barSize={barSize}
              fill="var(--series-expense)"
              shape={ExpenseSolidBarShape}
              isAnimationActive={false}
            />
            <Bar
              dataKey="provisionalExpense"
              stackId="expense"
              barSize={barSize}
              fill={`url(#${expenseHatchId})`}
              shape={ExpenseProvisionalBarShape}
              isAnimationActive={false}
            />
          </BarChart>
        </ResponsiveContainer>
      </div>
    </div>
  );
}

function MonthlyBalanceTooltip({
  active,
  payload,
}: CustomTooltipProps<TrendChartDatum>) {
  if (!active || !payload || payload.length === 0 || !payload[0].payload) {
    return null;
  }
  const point = payload[0].payload;
  return (
    <div className="chart-tooltip">
      <div className="chart-tooltip-title">
        {point.year}年{point.month}月
      </div>
      <dl className="chart-tooltip-list">
        <div className="chart-tooltip-row">
          <dt>収支</dt>
          <dd>{formatSignedYen(point.balance)}</dd>
        </div>
        <div className="chart-tooltip-subrow">
          <dt>収入</dt>
          <dd>{formatYen(point.totalIncome)}</dd>
        </div>
        <div className="chart-tooltip-subrow">
          <dt>支出</dt>
          <dd>{formatYen(point.totalExpense)}</dd>
        </div>
      </dl>
    </div>
  );
}

interface MonthlyBalanceLineChartProps {
  points: MonthlyTrendPoint[];
}

/** 月ごとの収支(折れ線グラフ、線幅 2px、0 の線と縦の補助線つき)。 */
export function MonthlyBalanceLineChart({
  points,
}: MonthlyBalanceLineChartProps) {
  const data: TrendChartDatum[] = points.map((point, index) => ({
    ...point,
    label: formatTrendMonthLabel(point.year, point.month, index === 0),
    solidExpense: point.confirmedExpense + point.loanRepayment,
  }));

  return (
    <div className="chart-canvas">
      <ResponsiveContainer width="100%" height={220}>
        <LineChart
          data={data}
          margin={{ top: 12, right: 16, bottom: 4, left: 4 }}
        >
          <CartesianGrid
            stroke="var(--chart-grid)"
            vertical={false}
            strokeDasharray="2 2"
          />
          <XAxis
            dataKey="label"
            tickLine={false}
            axisLine={{ stroke: "var(--chart-axis)" }}
            tick={{ fill: "var(--text-secondary)", fontSize: 12 }}
          />
          <YAxis
            tickLine={false}
            axisLine={false}
            width={68}
            tickFormatter={(value: number) => formatAxisYen(value)}
            tick={{ fill: "var(--text-secondary)", fontSize: 12 }}
          />
          <ReferenceLine
            y={0}
            stroke="var(--chart-zero-line)"
            strokeWidth={1}
            strokeDasharray="4 3"
          />
          <Tooltip
            cursor={{
              stroke: "var(--chart-axis)",
              strokeWidth: 1,
              strokeDasharray: "3 3",
            }}
            content={<MonthlyBalanceTooltip />}
          />
          <Line
            type="monotone"
            dataKey="balance"
            stroke="var(--series-single)"
            strokeWidth={2}
            dot={{ r: 3.5, fill: "var(--series-single)", strokeWidth: 0 }}
            activeDot={{
              r: 5,
              fill: "var(--series-single)",
              stroke: "var(--bg-surface)",
              strokeWidth: 2,
            }}
            isAnimationActive={false}
          />
        </LineChart>
      </ResponsiveContainer>
    </div>
  );
}

/** 単色の横棒グラフ用データ項目。 */
export interface SingleBarDatum {
  key: string;
  label: string;
  amount: number;
  share: number;
  dotColor?: string;
  confirmedAmount?: number;
  provisionalAmount?: number;
  loanAmount?: number;
  count?: number;
  clickable?: boolean;
}

interface HorizontalSingleBarTooltipProps {
  active?: boolean;
  payload?: CustomTooltipPayloadItem<SingleBarDatum>[];
  clickHint?: string;
}

function HorizontalSingleBarTooltip({
  active,
  payload,
  clickHint,
}: HorizontalSingleBarTooltipProps) {
  if (!active || !payload || payload.length === 0 || !payload[0].payload) {
    return null;
  }
  const item = payload[0].payload;
  return (
    <div className="chart-tooltip">
      <div className="chart-tooltip-title">{item.label}</div>
      <dl className="chart-tooltip-list">
        <div className="chart-tooltip-row">
          <dt>金額</dt>
          <dd>{formatYen(item.amount)}</dd>
        </div>
        <div className="chart-tooltip-row">
          <dt>割合</dt>
          <dd>{formatPercent(item.share)}</dd>
        </div>
        {item.confirmedAmount !== undefined && item.confirmedAmount > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>確定</dt>
            <dd>{formatYen(item.confirmedAmount)}</dd>
          </div>
        )}
        {item.provisionalAmount !== undefined && item.provisionalAmount > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>暫定</dt>
            <dd>{formatYen(item.provisionalAmount)}</dd>
          </div>
        )}
        {item.loanAmount !== undefined && item.loanAmount > 0 && (
          <div className="chart-tooltip-subrow">
            <dt>ローン返済</dt>
            <dd>{formatYen(item.loanAmount)}</dd>
          </div>
        )}
        {item.count !== undefined && (
          <div className="chart-tooltip-subrow">
            <dt>件数</dt>
            <dd>{item.count}件</dd>
          </div>
        )}
      </dl>
      {item.clickable && clickHint && (
        <div className="chart-tooltip-hint">{clickHint}</div>
      )}
    </div>
  );
}

interface CategoryYAxisTickProps {
  x?: number;
  y?: number;
  payload?: { value?: string };
  itemsByKey: Map<string, SingleBarDatum>;
  onSelect?: (item: SingleBarDatum) => void;
  labelWidth: number;
}

function truncateLabel(text: string, maxChars: number): string {
  const chars = Array.from(text);
  if (chars.length <= maxChars) {
    return text;
  }
  return `${chars.slice(0, maxChars - 1).join("")}…`;
}

function HorizontalBarYAxisTick({
  x = 0,
  y = 0,
  payload,
  itemsByKey,
  onSelect,
  labelWidth,
}: CategoryYAxisTickProps) {
  const key = payload?.value ?? "";
  const item = itemsByKey.get(key);
  if (!item) {
    return null;
  }
  const hasDot = Boolean(item.dotColor);
  const maxChars = Math.max(6, Math.floor((labelWidth - (hasDot ? 24 : 8)) / 13));
  const display = truncateLabel(item.label, maxChars);
  const isClickable = Boolean(item.clickable && onSelect);

  return (
    <g
      transform={`translate(0, ${y})`}
      className={isClickable ? "chart-y-tick is-clickable" : "chart-y-tick"}
      onClick={isClickable ? () => onSelect?.(item) : undefined}
    >
      {hasDot && item.dotColor && (
        <circle cx={6} cy={0} r={4.5} fill={item.dotColor} />
      )}
      <text
        x={hasDot ? 18 : 2}
        y={0}
        dy={4}
        textAnchor="start"
        fill="var(--text-primary)"
        fontSize={13}
      >
        {display}
      </text>
      <title>{item.label}</title>
      {/* x はラベル領域右端として参照されるため未使用警告回避 */}
      {x < 0 ? null : null}
    </g>
  );
}

interface HorizontalSingleBarChartProps {
  items: SingleBarDatum[];
  compact?: boolean;
  onSelectItem?: (item: SingleBarDatum) => void;
  clickHint?: string;
  emptyMessage?: string;
}

/**
 * 単色(`--series-single`)の横棒グラフ。
 *
 * - カテゴリ色を使う場合はラベル横の小さな丸にのみ使い、棒はすべて単色。
 * - 棒は細め・端は 4px の角丸・棒と棒のすき間は 2px。
 * - 棒の右横に金額と割合を通常文字色で表示する。
 */
export function HorizontalSingleBarChart({
  items,
  compact = false,
  onSelectItem,
  clickHint,
  emptyMessage = "対象月の支出はありません。",
}: HorizontalSingleBarChartProps) {
  if (items.length === 0) {
    return <p className="muted-text">{emptyMessage}</p>;
  }

  const itemsByKey = new Map<string, SingleBarDatum>();
  for (const item of items) {
    itemsByKey.set(item.key, item);
  }

  const data = items.map((item) => ({
    ...item,
    valueLabel: `${formatYen(item.amount)} (${formatPercent(item.share)})`,
  }));

  const rowHeight = compact ? 30 : 34;
  const chartHeight = Math.max(rowHeight + 28, items.length * rowHeight + 28);
  const labelWidth = compact ? 116 : 148;
  const rightMargin = compact ? 124 : 140;
  const barSize = compact ? 12 : 14;

  const handleBarClick = (entry: unknown) => {
    if (!onSelectItem || !entry || typeof entry !== "object") {
      return;
    }
    const maybePayload =
      "payload" in entry &&
      entry.payload &&
      typeof entry.payload === "object"
        ? (entry.payload as SingleBarDatum)
        : (entry as SingleBarDatum);
    if (maybePayload.key) {
      const target = itemsByKey.get(maybePayload.key);
      if (target && target.clickable) {
        onSelectItem(target);
      }
    }
  };

  return (
    <div
      className={
        onSelectItem
          ? "chart-canvas chart-canvas-clickable"
          : "chart-canvas"
      }
    >
      <ResponsiveContainer width="100%" height={chartHeight}>
        <BarChart
          data={data}
          layout="vertical"
          barGap={2}
          barCategoryGap={compact ? 10 : 12}
          margin={{ top: 4, right: rightMargin, bottom: 4, left: 4 }}
        >
          <CartesianGrid
            stroke="var(--chart-grid)"
            horizontal={false}
            strokeDasharray="2 2"
          />
          <XAxis
            type="number"
            tickLine={false}
            axisLine={{ stroke: "var(--chart-axis)" }}
            tickFormatter={(value: number) => formatAxisYen(value)}
            tick={{ fill: "var(--text-secondary)", fontSize: 11 }}
            domain={[0, "dataMax"]}
          />
          <YAxis
            type="category"
            dataKey="key"
            width={labelWidth}
            tickLine={false}
            axisLine={false}
            interval={0}
            tick={(tickProps) => (
              <HorizontalBarYAxisTick
                x={Number(tickProps.x)}
                y={Number(tickProps.y)}
                payload={tickProps.payload}
                itemsByKey={itemsByKey}
                onSelect={onSelectItem}
                labelWidth={labelWidth}
              />
            )}
          />
          <Tooltip
            cursor={{ fill: "var(--chart-hover-band)" }}
            content={<HorizontalSingleBarTooltip clickHint={clickHint} />}
          />
          <Bar
            dataKey="amount"
            barSize={barSize}
            fill="var(--series-single)"
            radius={[0, 4, 4, 0]}
            isAnimationActive={false}
            onClick={handleBarClick}
          >
            <LabelList
              dataKey="valueLabel"
              position="right"
              offset={8}
              fill="var(--text-primary)"
              fontSize={12}
            />
          </Bar>
        </BarChart>
      </ResponsiveContainer>
    </div>
  );
}

/** 棒の上端または下端のみ 4px 角丸にする SVG パス(正の収支は上端、負の収支は下端を丸める)。 */
function buildSignedVerticalBarPath(
  x: number,
  y: number,
  width: number,
  height: number,
  isNegative: boolean,
): string {
  const absH = Math.abs(height);
  if (width <= 0 || absH <= 0) {
    return "";
  }
  const top = height >= 0 ? y : y + height;
  const r = Math.min(4, width / 2, absH);
  if (r <= 0) {
    return `M${x},${top} h${width} v${absH} h${-width} Z`;
  }
  if (!isNegative) {
    return [
      `M${x},${top + absH}`,
      `V${top + r}`,
      `A${r},${r} 0 0 1 ${x + r},${top}`,
      `H${x + width - r}`,
      `A${r},${r} 0 0 1 ${x + width},${top + r}`,
      `V${top + absH}`,
      "Z",
    ].join(" ");
  }
  return [
    `M${x},${top}`,
    `H${x + width}`,
    `V${top + absH - r}`,
    `A${r},${r} 0 0 1 ${x + width - r},${top + absH}`,
    `H${x + r}`,
    `A${r},${r} 0 0 1 ${x},${top + absH - r}`,
    "Z",
  ].join(" ");
}

interface AnnualBalanceBarDatum extends MonthlyTrendPoint {
  label: string;
}

interface SignedBarShapeProps {
  x?: number;
  y?: number;
  width?: number;
  height?: number;
  fill?: string;
  payload?: AnnualBalanceBarDatum;
}

function AnnualBalanceBarShape(props: SignedBarShapeProps) {
  const { x = 0, y = 0, width = 0, height = 0, fill = "none", payload } = props;
  if (width <= 0 || height === 0) {
    return null;
  }
  const isNegative = (payload?.balance ?? 0) < 0 || height < 0;
  const d = buildSignedVerticalBarPath(x, y, width, height, isNegative);
  return <path d={d} fill={fill} />;
}

interface AnnualMonthlyBalanceBarChartProps {
  months: MonthlyTrendPoint[];
}

/** 年間まとめの 12 か月ごとの収支棒グラフ(単色 `--series-single`、0 の線つき、端 4px 角丸)。 */
export function AnnualMonthlyBalanceBarChart({
  months,
}: AnnualMonthlyBalanceBarChartProps) {
  const data: AnnualBalanceBarDatum[] = months.map((point) => ({
    ...point,
    label: `${point.month}月`,
  }));

  return (
    <div className="chart-canvas">
      <ResponsiveContainer width="100%" height={240}>
        <BarChart
          data={data}
          barGap={2}
          margin={{ top: 12, right: 16, bottom: 4, left: 4 }}
        >
          <CartesianGrid
            stroke="var(--chart-grid)"
            vertical={false}
            strokeDasharray="2 2"
          />
          <XAxis
            dataKey="label"
            tickLine={false}
            axisLine={{ stroke: "var(--chart-axis)" }}
            tick={{ fill: "var(--text-secondary)", fontSize: 12 }}
          />
          <YAxis
            tickLine={false}
            axisLine={false}
            width={68}
            tickFormatter={(value: number) => formatAxisYen(value)}
            tick={{ fill: "var(--text-secondary)", fontSize: 12 }}
          />
          <ReferenceLine
            y={0}
            stroke="var(--chart-zero-line)"
            strokeWidth={1}
            strokeDasharray="4 3"
          />
          <Tooltip
            cursor={{ fill: "var(--chart-hover-band)" }}
            content={<MonthlyBalanceTooltip />}
          />
          <Bar
            dataKey="balance"
            barSize={18}
            fill="var(--series-single)"
            shape={AnnualBalanceBarShape}
            isAnimationActive={false}
          />
        </BarChart>
      </ResponsiveContainer>
    </div>
  );
}
