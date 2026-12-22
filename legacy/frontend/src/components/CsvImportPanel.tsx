import { useEffect, useState } from 'react'
import { api } from '../api'
import { useApi } from '../hooks'
import type { Card, CsvPreview, MatchSummary } from '../types'

/** 仮登録されたCSVの確認。フォルダ監視で見つかったものもここに出る。 */
export default function CsvImportPanel({ version, onChanged }: { version: number; onChanged: () => void }) {
  const pending = useApi<CsvPreview[]>('/csv-imports', version)
  const cards = useApi<Card[]>('/cards', version)
  const [selected, setSelected] = useState<Record<string, string>>({})
  const [message, setMessage] = useState('')
  const reload = pending.reload

  useEffect(() => {
    const timer = setInterval(reload, 5000)
    return () => clearInterval(timer)
  }, [reload])

  async function confirm(item: CsvPreview, cardId: string) {
    try {
      const s = await api<MatchSummary>(`/csv-imports/${item.id}/confirm?cardId=${encodeURIComponent(cardId)}`, {
        method: 'POST',
      })
      setMessage(
        `取り込みました: 確定 ${s.confirmed}件 / CSVのみ ${s.csvOnly}件 / メールのみ ${s.provisionalOnly}件 / ` +
          `件数不一致 ${s.countMismatch}組 / 記録済み ${s.alreadyRecorded}件`,
      )
      onChanged()
    } catch (e) {
      setMessage((e as Error).message)
    }
  }

  async function cancel(item: CsvPreview) {
    await api(`/csv-imports/${item.id}/cancel`, { method: 'POST' })
    onChanged()
  }

  return (
    <>
      {message && (
        <p className="notice">
          {message} <button onClick={() => setMessage('')}>閉じる</button>
        </p>
      )}
      {pending.data?.map((item) => {
        const cardId = selected[item.id] ?? item.cardId ?? ''
        const card = cards.data?.find((c) => c.id === cardId)
        return (
          <section className="panel highlight" key={item.id}>
            <p>
              <strong>
                {card ? `${card.name}${card.last4 ? `(下4桁 ${card.last4})` : ''}の` : ''}明細 {item.rowCount}
                件を取り込みますか?
              </strong>
              <br />
              期間 {item.periodStart} 〜 {item.periodEnd} / {item.fileName}
            </p>
            {item.errors.length > 0 && (
              <ul className="error">
                {item.errors.map((e) => (
                  <li key={e.line}>
                    {e.line}行目: {e.message}(取り込みません)
                  </li>
                ))}
              </ul>
            )}
            <div className="row">
              <select value={cardId} onChange={(e) => setSelected({ ...selected, [item.id]: e.target.value })}>
                <option value="">カードを選ぶ</option>
                {cards.data?.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
              </select>
              <button className="primary" disabled={!cardId} onClick={() => confirm(item, cardId)}>
                取り込む
              </button>
              <button onClick={() => cancel(item)}>取り消す</button>
            </div>
          </section>
        )
      })}
    </>
  )
}
