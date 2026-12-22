import { useState } from 'react'
import type { Screen } from '../App'
import CashForm from '../components/CashForm'
import { thisMonth, yen } from '../format'
import { useApi } from '../hooks'
import type { Billing, Card, Category } from '../types'

interface Summary {
  confirmed: number
  provisional: number
  unreadAlerts: number
  unreadHighAlerts: number
}

interface Props {
  version: number
  onChanged: () => void
  onNavigate: (screen: Screen) => void
}

export default function Home({ version, onChanged, onNavigate }: Props) {
  const summary = useApi<Summary>(`/summary/monthly?month=${thisMonth()}`, version)
  const cards = useApi<Card[]>('/cards', version)
  const categories = useApi<Category[]>('/categories', version)
  const [adding, setAdding] = useState(false)
  const s = summary.data

  return (
    <>
      <h1>今月</h1>
      {summary.error && <p className="error">{summary.error}</p>}
      {s && s.unreadHighAlerts > 0 && (
        <button className="danger-banner" onClick={() => onNavigate('review')}>
          ⚠ 不正利用の疑いがある明細が {s.unreadHighAlerts} 件あります
        </button>
      )}
      <div className="tiles">
        <div className="panel">
          <span className="sub">今月の合計</span>
          <span className="big">{s ? yen(s.confirmed + s.provisional) : '—'}</span>
          {s && <span className="sub">うち暫定 {yen(s.provisional)}</span>}
        </div>
        <button className="panel" onClick={() => onNavigate('review')}>
          <span className="sub">未確認アラート</span>
          <span className="big">{s ? `${s.unreadAlerts}件` : '—'}</span>
        </button>
      </div>

      <button className="primary" onClick={() => setAdding(!adding)}>
        現金払いを追加
      </button>
      {adding && (
        <CashForm
          categories={categories.data ?? []}
          onSaved={() => {
            setAdding(false)
            onChanged()
          }}
        />
      )}

      <h2>カード別の次回支払い</h2>
      {cards.data?.length === 0 && <p className="sub">「設定」からカードを登録してください。</p>}
      <div className="tiles">
        {cards.data?.map((card) => (
          <CardBilling key={card.id} card={card} version={version} />
        ))}
      </div>
    </>
  )
}

function CardBilling({ card, version }: { card: Card; version: number }) {
  const { data: b } = useApi<Billing>(`/cards/${card.id}/billing`, version)
  if (!b) return null
  return (
    <div className="panel">
      <strong>{card.name}</strong>
      <span className="big">{yen(b.confirmedAmount + b.provisionalAmount)}</span>
      <span>
        支払日 {b.paymentDate}
        {b.paymentOnWeekend && '(土日のため翌営業日の可能性)'}
      </span>
      <span className="sub">
        利用期間 {b.periodStart} 〜 {b.periodEnd}
      </span>
      {b.provisionalAmount > 0 && <span className="sub">うち暫定 {yen(b.provisionalAmount)}</span>}
      {b.unmatchedCsvAmount > 0 && (
        <span className="error">ほかに未確認のCSV明細 {yen(b.unmatchedCsvAmount)}(合計に含みません)</span>
      )}
    </div>
  )
}
