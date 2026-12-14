import { type FormEvent, useState } from 'react'
import { api, json } from '../api'
import { today } from '../format'
import type { Category } from '../types'

export default function CashForm({ categories, onSaved }: { categories: Category[]; onSaved: () => void }) {
  const [usedOn, setUsedOn] = useState(today())
  const [amount, setAmount] = useState('')
  const [shop, setShop] = useState('')
  const [categoryId, setCategoryId] = useState('')
  const [error, setError] = useState('')

  async function submit(event: FormEvent) {
    event.preventDefault()
    try {
      await api('/transactions/manual', json('POST', { usedOn, amount: Number(amount), shop, categoryId }))
      onSaved()
    } catch (e) {
      setError((e as Error).message)
    }
  }

  return (
    <form className="panel row" onSubmit={submit}>
      <label>
        日付
        <input type="date" required value={usedOn} onChange={(e) => setUsedOn(e.target.value)} />
      </label>
      <label>
        金額(円)
        <input type="number" required min={1} step={1} value={amount} onChange={(e) => setAmount(e.target.value)} />
      </label>
      <label>
        店名
        <input required value={shop} onChange={(e) => setShop(e.target.value)} />
      </label>
      <label>
        カテゴリ
        <select value={categoryId} onChange={(e) => setCategoryId(e.target.value)}>
          <option value="">自動</option>
          {categories.map((c) => (
            <option key={c.id} value={c.id}>
              {c.name}
            </option>
          ))}
        </select>
      </label>
      <button className="primary">登録する</button>
      {error && <p className="error">{error}</p>}
    </form>
  )
}
