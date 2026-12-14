import { addMonths } from '../format'

export default function MonthPicker({ month, onChange }: { month: string; onChange: (m: string) => void }) {
  return (
    <div className="month">
      <button onClick={() => onChange(addMonths(month, -1))} aria-label="前の月">
        ‹
      </button>
      <span>
        {month.slice(0, 4)}年{Number(month.slice(5))}月
      </span>
      <button onClick={() => onChange(addMonths(month, 1))} aria-label="次の月">
        ›
      </button>
    </div>
  )
}
