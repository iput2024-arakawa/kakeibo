/** 落ち着いた配色プリセット(カテゴリ追加・編集時の候補)。 */
export const CATEGORY_COLOR_PRESETS: readonly string[] = [
  "#4f8a5b",
  "#c97b3a",
  "#4e8b9c",
  "#c79a2e",
  "#4a73a8",
  "#3f8c7d",
  "#7a6855",
  "#c25d6b",
  "#8364a8",
  "#b86b99",
  "#556b9c",
  "#9e4f4f",
  "#7a8280",
];

interface ColorDotProps {
  color: string;
  size?: "sm" | "md";
}

/**
 * カテゴリの色を示すドット。
 *
 * CSP の `style-src 'self'` を維持したまま任意の `#rrggbb` を描画するため、
 * インライン style ではなく SVG の `fill` 属性を使う。
 */
export function ColorDot({ color, size = "sm" }: ColorDotProps) {
  return (
    <svg
      className={size === "md" ? "color-dot color-dot-md" : "color-dot"}
      viewBox="0 0 12 12"
      aria-hidden="true"
    >
      <circle cx="6" cy="6" r="5.5" fill={color} />
    </svg>
  );
}

interface ColorPickerFieldProps {
  id: string;
  value: string;
  onChange: (color: string) => void;
  ariaLabel?: string;
}

/** プリセット選択とカラーピッカーを組み合わせた色選択 UI。 */
export function ColorPickerField({
  id,
  value,
  onChange,
  ariaLabel = "カテゴリの色",
}: ColorPickerFieldProps) {
  const normalized = value.toLowerCase();

  return (
    <div className="color-picker-group">
      <div className="color-presets" role="group" aria-label="おすすめの色">
        {CATEGORY_COLOR_PRESETS.map((preset) => {
          const isSelected = normalized === preset;
          return (
            <button
              key={preset}
              type="button"
              className={
                isSelected
                  ? "color-preset-button is-selected"
                  : "color-preset-button"
              }
              aria-label={`色 ${preset}`}
              aria-pressed={isSelected}
              onClick={() => onChange(preset)}
            >
              <svg className="color-preset-swatch" viewBox="0 0 16 16" aria-hidden="true">
                <rect x="0" y="0" width="16" height="16" rx="4" fill={preset} />
              </svg>
            </button>
          );
        })}
      </div>
      <div className="color-custom-row">
        <input
          id={id}
          type="color"
          className="color-input"
          value={normalized}
          aria-label={ariaLabel}
          onChange={(e) => onChange(e.target.value.toLowerCase())}
        />
        <span className="color-code">{normalized}</span>
      </div>
    </div>
  );
}
