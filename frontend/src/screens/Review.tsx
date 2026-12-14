import { useState } from 'react'
import { api, json } from '../api'
import { statusLabel, yen } from '../format'
import { useApi } from '../hooks'
import type { Alert, Card, Transaction } from '../types'

export default function Review({ version, onChanged }: { version: number; onChanged: () => void }) {
  const list = useApi<Transaction[]>('/transactions?status=UNMATCHED_PROVISIONAL,UNMATCHED_CSV', version)
  const alerts = useApi<Alert[]>('/alerts?unread=true', version)
  const cards = useApi<Card[]>('/cards', version)
  const [later, setLater] = useState<string[]>([])
  const [bulk, setBulk] = useState(false)
  const [error, setError] = useState('')

  async function run(action: () => Promise<unknown>) {
    try {
      await action()
      setError('')
    } catch (e) {
      setError((e as Error).message)
    }
    onChanged()
  }

  const resolve = (id: string, action: 'CONFIRM' | 'DISCARD') =>
    api(`/transactions/${id}/resolve`, json('POST', { action }))

  // CSVのみ(不正利用の疑い)を上に、「後で」にしたものは下に
  const rank = (t: Transaction) => (later.includes(t.id) ? 2 : t.status === 'UNMATCHED_CSV' ? 0 : 1)
  const rows = [...(list.data ?? [])].sort((a, b) => rank(a) - rank(b))
  const csvOnly = rows.filter((t) => t.status === 'UNMATCHED_CSV')
  const parseFailures = alerts.data?.filter((a) => a.type === 'PARSE_FAILED') ?? []

  return (
    <>
      <h1>要確認</h1>
      {(error || list.error) && <p className="error">{error || list.error}</p>}

      {parseFailures.map((a) => (
        <p className="notice" key={a.id}>
          メールを取り込めませんでした: {a.detail}
          <button onClick={() => void run(() => api(`/alerts/${a.id}/read`, { method: 'PUT' }))}>確認した</button>
        </p>
      ))}

      {csvOnly.length > 1 && (
        <p className="row">
          {bulk ? (
            <>
              <span>下の「CSVのみ」{csvOnly.length}件すべてに身に覚えがありますか?</span>
              <button
                className="primary"
                onClick={() => {
                  setBulk(false)
                  void run(async () => {
                    for (const t of csvOnly) await resolve(t.id, 'CONFIRM')
                  })
                }}
              >
                すべて確定する
              </button>
              <button onClick={() => setBulk(false)}>やめる</button>
            </>
          ) : (
            <button onClick={() => setBulk(true)}>CSVのみの明細をまとめて確定…</button>
          )}
        </p>
      )}

      <table>
        <thead>
          <tr>
            <th>状態</th>
            <th>日付</th>
            <th>店名</th>
            <th className="num">金額</th>
            <th>カード</th>
            <th>理由</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {rows.map((t) => {
            const alert = alerts.data?.find((a) => a.transactionId === t.id)
            const mismatch = alert?.type === 'COUNT_MISMATCH'
            return (
              <tr key={t.id} className={later.includes(t.id) ? 'provisional' : ''}>
                <td>
                  <span className={`badge ${mismatch ? 'UNMATCHED_PROVISIONAL' : t.status}`}>
                    {mismatch ? '件数不一致' : statusLabel[t.status]}
                  </span>
                </td>
                <td>{t.usedOn}</td>
                <td>{t.shopRaw}</td>
                <td className="num">{yen(t.amount)}</td>
                <td>{cards.data?.find((c) => c.id === t.cardId)?.name}</td>
                <td className="sub">
                  {mismatch
                    ? `${alert.detail}(${t.source === 'CSV' ? 'CSV側' : 'メール側'})`
                    : t.status === 'UNMATCHED_CSV'
                      ? 'CSVにあるがメールが無い'
                      : 'メールはあるがCSVに無い'}
                </td>
                <td className="row">
                  <button onClick={() => void run(() => resolve(t.id, 'CONFIRM'))}>確定する</button>
                  <button onClick={() => void run(() => resolve(t.id, 'DISCARD'))}>削除する</button>
                  <button onClick={() => setLater([...later, t.id])}>後で</button>
                </td>
              </tr>
            )
          })}
        </tbody>
      </table>
      {list.data?.length === 0 && <p className="sub">確認が必要な明細はありません。</p>}
    </>
  )
}
