import { useState } from 'react'
import { Bar, BarChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts'
import MonthPicker from '../components/MonthPicker'
import { addMonths, thisMonth, yen } from '../format'
import { useApi } from '../hooks'
import type { Category } from '../types'

interface CategoryTotal {
  month: string
  categoryId: string | null
  confirmed: number
  provisional: number
}

interface SmallPayments {
  threshold: number
  count: number
  total: number
  categories: { categoryId: string; count: number; total: number }[]
}

/**
 * カテゴリと色の固定の対応表。月が変わっても同じカテゴリは同じ色。
 * 見分けられる色は8色までなので、残りは「その他・未分類」にまとめる。
 */
const series = [
  { key: 'cat-food', name: '食費', color: 'var(--series-1)' },
  { key: 'cat-convenience', name: 'コンビニ', color: 'var(--series-2)' },
  { key: 'cat-drugstore', name: '薬局', color: 'var(--series-3)' },
  { key: 'cat-cafe', name: 'カフェ', color: 'var(--series-4)' },
  { key: 'cat-fastfood', name: 'ファストフード', color: 'var(--series-5)' },
  { key: 'cat-daily', name: '日用品', color: 'var(--series-6)' },
  { key: 'cat-transport', name: '交通', color: 'var(--series-7)' },
  { key: 'cat-online', name: '通販', color: 'var(--series-8)' },
  { key: 'rest', name: 'その他・未分類', color: 'var(--series-rest)' },
]

const seriesKey = (categoryId: string | null) => series.find((s) => s.key === categoryId)?.key ?? 'rest'

export default function Analytics({ version }: { version: number }) {
  const [month, setMonth] = useState(thisMonth())
  const from = addMonths(month, -5)
  const totals = useApi<CategoryTotal[]>(`/analytics/categories?from=${from}&to=${month}`, version)
  const small = useApi<SmallPayments>(`/analytics/small-payments?month=${month}`, version)
  const categories = useApi<Category[]>('/categories', version)
  const name = (id: string | null) => categories.data?.find((c) => c.id === id)?.name ?? '未分類'

  const data = Array.from({ length: 6 }, (_, i) => {
    const m = addMonths(from, i)
    const row: Record<string, string | number> = { month: m }
    for (const t of totals.data ?? []) {
      if (t.month !== m) continue
      const key = seriesKey(t.categoryId)
      row[key] = Number(row[key] ?? 0) + t.confirmed
      row[`${key}:p`] = Number(row[`${key}:p`] ?? 0) + t.provisional
    }
    return row
  })
  const used = series.filter((s) => data.some((row) => row[s.key] || row[`${s.key}:p`]))
  const selected = (totals.data ?? [])
    .filter((t) => t.month === month)
    .sort((a, b) => b.confirmed + b.provisional - (a.confirmed + a.provisional))

  return (
    <>
      <h1>分析</h1>
      <MonthPicker month={month} onChange={setMonth} />
      {totals.error && <p className="error">{totals.error}</p>}

      <h2>少額支払い</h2>
      {small.data && (
        <div className="tiles">
          <div className="panel">
            <span className="sub">{yen(small.data.threshold)}未満の支払い</span>
            <span className="big">
              {small.data.count}回 / {yen(small.data.total)}
            </span>
          </div>
          {small.data.categories.map((c) => (
            <div className="panel" key={c.categoryId}>
              <span className="sub">{name(c.categoryId)}</span>
              <span className="big">{yen(c.total)}</span>
              <span>{c.count}回</span>
            </div>
          ))}
        </div>
      )}

      <h2>カテゴリ別(6か月)</h2>
      <div className="panel">
        <ul className="legend">
          {used.map((s) => (
            <li key={s.key}>
              <span style={{ background: s.color }} />
              {s.name}
            </li>
          ))}
          <li>薄い色は暫定</li>
        </ul>
        <ResponsiveContainer width="100%" height={320}>
          <BarChart data={data} margin={{ top: 8, right: 8, left: 8 }}>
            <CartesianGrid vertical={false} stroke="var(--grid)" />
            <XAxis dataKey="month" stroke="var(--text-secondary)" tickLine={false} />
            <YAxis
              stroke="var(--text-secondary)"
              tickLine={false}
              axisLine={false}
              tickFormatter={(v: number) => yen(v)}
              width={80}
            />
            <Tooltip
              formatter={(v) => yen(Number(v))}
              cursor={{ fill: 'var(--grid)', opacity: 0.4 }}
              contentStyle={{ background: 'var(--surface)', borderColor: 'var(--border)' }}
              itemStyle={{ color: 'var(--text)' }}
              filterNull
            />
            {used.flatMap((s) => [
              <Bar key={s.key} dataKey={s.key} name={s.name} stackId="a" fill={s.color} stroke="var(--surface)" maxBarSize={48} />,
              <Bar
                key={`${s.key}:p`}
                dataKey={`${s.key}:p`}
                name={`${s.name}(暫定)`}
                stackId="a"
                fill={s.color}
                fillOpacity={0.4}
                stroke="var(--surface)"
                maxBarSize={48}
              />,
            ])}
          </BarChart>
        </ResponsiveContainer>
      </div>

      <h2>{Number(month.slice(5))}月の内訳</h2>
      <table>
        <thead>
          <tr>
            <th>カテゴリ</th>
            <th className="num">確定</th>
            <th className="num">暫定</th>
          </tr>
        </thead>
        <tbody>
          {selected.map((t) => (
            <tr key={t.categoryId ?? 'none'}>
              <td>{name(t.categoryId)}</td>
              <td className="num">{yen(t.confirmed)}</td>
              <td className="num">{yen(t.provisional)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {selected.length === 0 && <p className="sub">この月の支払いはありません。</p>}
    </>
  )
}
