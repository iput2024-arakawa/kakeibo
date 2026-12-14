import { useRef, useState } from 'react'
import { api, json } from '../api'
import MonthPicker from '../components/MonthPicker'
import { statusLabel, thisMonth, yen } from '../format'
import { useApi } from '../hooks'
import type { Card, Category, Transaction } from '../types'

export default function Transactions({ version, onChanged }: { version: number; onChanged: () => void }) {
  const [month, setMonth] = useState(thisMonth())
  const [cardId, setCardId] = useState('')
  const [categoryId, setCategoryId] = useState('')
  const [status, setStatus] = useState('')
  const [error, setError] = useState('')
  const [suggest, setSuggest] = useState<{ shop: string; category: Category }>()
  const [deleting, setDeleting] = useState('')
  const file = useRef<HTMLInputElement>(null)

  const query = new URLSearchParams({ month, cardId, categoryId, status })
  const list = useApi<Transaction[]>(`/transactions?${query}`, version)
  const cards = useApi<Card[]>('/cards', version)
  const categories = useApi<Category[]>('/categories', version)

  async function run(action: () => Promise<unknown>) {
    try {
      await action()
      setError('')
      onChanged()
    } catch (e) {
      setError((e as Error).message)
    }
  }

  function upload(selected: File) {
    const form = new FormData()
    form.append('file', selected)
    void run(() => api('/csv-imports', { method: 'POST', body: form }))
  }

  function changeCategory(t: Transaction, id: string) {
    void run(async () => {
      await api(`/transactions/${t.id}`, json('PATCH', { categoryId: id }))
      const category = categories.data?.find((c) => c.id === id)
      setSuggest(category ? { shop: t.shopRaw, category } : undefined)
    })
  }

  return (
    <>
      <h1>明細一覧</h1>
      <div className="row">
        <MonthPicker month={month} onChange={setMonth} />
        <select value={cardId} onChange={(e) => setCardId(e.target.value)} aria-label="カード">
          <option value="">すべてのカード+現金</option>
          <option value="cash">現金</option>
          {cards.data?.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
        <select value={categoryId} onChange={(e) => setCategoryId(e.target.value)} aria-label="カテゴリ">
          <option value="">すべてのカテゴリ</option>
          <option value="none">未分類</option>
          {categories.data?.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
        <select value={status} onChange={(e) => setStatus(e.target.value)} aria-label="状態">
          <option value="">すべての状態</option>
          <option value="PROVISIONAL">暫定</option>
          <option value="CONFIRMED,RESOLVED">確定</option>
          <option value="UNMATCHED_PROVISIONAL">要確認</option>
          <option value="UNMATCHED_CSV">不正利用の疑い</option>
        </select>
        <button onClick={() => file.current?.click()}>CSVを取り込む</button>
        <input
          ref={file}
          type="file"
          accept=".csv"
          hidden
          onChange={(e) => {
            const selected = e.target.files?.[0]
            if (selected) upload(selected)
            e.target.value = ''
          }}
        />
      </div>

      {(error || list.error) && <p className="error">{error || list.error}</p>}
      {suggest && (
        <p className="notice">
          「{suggest.shop}」は次からも「{suggest.category.name}」にしますか?
          <button
            onClick={() => {
              void run(() =>
                api('/category-rules', json('POST', { pattern: suggest.shop, categoryId: suggest.category.id, priority: 10 })),
              )
              setSuggest(undefined)
            }}
          >
            はい
          </button>
          <button onClick={() => setSuggest(undefined)}>いいえ</button>
        </p>
      )}

      <table>
        <thead>
          <tr>
            <th>日付</th>
            <th>店名</th>
            <th className="num">金額</th>
            <th>カード</th>
            <th>カテゴリ</th>
            <th>状態</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {list.data?.map((t) => (
            <tr key={t.id} className={t.status === 'PROVISIONAL' ? 'provisional' : ''}>
              <td>{t.usedOn}</td>
              <td>{t.shopRaw}</td>
              <td className="num">{yen(t.amount)}</td>
              <td>{t.cardId ? cards.data?.find((c) => c.id === t.cardId)?.name : '現金'}</td>
              <td>
                <select value={t.categoryId ?? ''} onChange={(e) => changeCategory(t, e.target.value)}>
                  <option value="">未分類</option>
                  {categories.data?.map((c) => (
                    <option key={c.id} value={c.id}>
                      {c.name}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <span className={`badge ${t.status}`}>{statusLabel[t.status]}</span>
              </td>
              <td>
                {t.source === 'MANUAL' &&
                  (deleting === t.id ? (
                    <button
                      className="danger"
                      onClick={() => void run(() => api(`/transactions/${t.id}`, { method: 'DELETE' }))}
                    >
                      本当に削除
                    </button>
                  ) : (
                    <button onClick={() => setDeleting(t.id)}>削除</button>
                  ))}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
      {list.data?.length === 0 && <p className="sub">この条件の明細はありません。</p>}
    </>
  )
}
