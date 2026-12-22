import { type FormEvent, useEffect, useState } from 'react'
import { api, json } from '../api'
import { useApi } from '../hooks'
import type { Card, Category, Rule } from '../types'

interface Props {
  version: number
  onChanged: () => void
}

type Run = (action: () => Promise<unknown>, done?: string) => Promise<boolean>

export default function Settings({ version, onChanged }: Props) {
  const [message, setMessage] = useState('')

  const run: Run = async (action, done) => {
    try {
      await action()
      setMessage(done ?? '')
      onChanged()
      return true
    } catch (e) {
      setMessage((e as Error).message)
      return false
    }
  }

  return (
    <>
      <h1>設定</h1>
      {message && <p className="notice">{message}</p>}
      <Cards version={version} run={run} />
      <Gmail version={version} run={run} />
      <General version={version} run={run} />
      <Rules version={version} run={run} />
    </>
  )
}

const emptyCard = {
  id: '',
  name: '',
  issuer: 'RAKUTEN' as Card['issuer'],
  closingDay: 99,
  paymentDay: 27,
  paymentMonthOffset: 1,
  last4: '',
}

function Cards({ version, run }: { version: number; run: Run }) {
  const cards = useApi<Card[]>('/cards', version)
  const [form, setForm] = useState(emptyCard)

  async function submit(event: FormEvent) {
    event.preventDefault()
    const { id, ...body } = form
    const ok = await run(() => api(id ? `/cards/${id}` : '/cards', json(id ? 'PUT' : 'POST', body)), '保存しました')
    if (ok) setForm(emptyCard)
  }

  const day = (d: number) => (d === 99 ? '月末' : `${d}日`)

  return (
    <section>
      <h2>カード</h2>
      <ul className="list">
        {cards.data?.map((c) => (
          <li key={c.id}>
            {c.name}: {day(c.closingDay)}締め・{c.paymentMonthOffset}か月後の{c.paymentDay}日払い
            <button onClick={() => setForm({ ...c, last4: c.last4 ?? '' })}>編集</button>
          </li>
        ))}
      </ul>
      <form className="panel row" onSubmit={submit}>
        <label>
          カード名
          <input required value={form.name} onChange={(e) => setForm({ ...form, name: e.target.value })} />
        </label>
        <label>
          カード会社
          <select value={form.issuer} onChange={(e) => setForm({ ...form, issuer: e.target.value as Card['issuer'] })}>
            <option value="RAKUTEN">楽天カード</option>
            <option value="OTHER">その他(自動取り込み未対応)</option>
          </select>
        </label>
        <label>
          締め日
          <select value={form.closingDay} onChange={(e) => setForm({ ...form, closingDay: Number(e.target.value) })}>
            {Array.from({ length: 30 }, (_, i) => (
              <option key={i + 1} value={i + 1}>
                {i + 1}日
              </option>
            ))}
            <option value={99}>月末</option>
          </select>
        </label>
        <label>
          支払日
          <input
            type="number"
            min={1}
            max={31}
            required
            value={form.paymentDay}
            onChange={(e) => setForm({ ...form, paymentDay: Number(e.target.value) })}
          />
        </label>
        <label>
          何か月後払い
          <input
            type="number"
            min={0}
            max={3}
            required
            value={form.paymentMonthOffset}
            onChange={(e) => setForm({ ...form, paymentMonthOffset: Number(e.target.value) })}
          />
        </label>
        <label>
          下4桁(任意)
          <input
            inputMode="numeric"
            pattern="\d{4}"
            maxLength={4}
            value={form.last4}
            onChange={(e) => setForm({ ...form, last4: e.target.value })}
          />
        </label>
        <button className="primary">{form.id ? '更新する' : '追加する'}</button>
        {form.id && (
          <button type="button" onClick={() => setForm(emptyCard)}>
            やめる
          </button>
        )}
      </form>
    </section>
  )
}

function Gmail({ version, run }: { version: number; run: Run }) {
  const status = useApi<{ hasCredentials: boolean; connected: boolean }>('/email/status', version)
  const [clientId, setClientId] = useState('')
  const [clientSecret, setClientSecret] = useState('')
  const reload = status.reload

  // ブラウザでの認可が終わったことを反映する
  useEffect(() => {
    const timer = setInterval(reload, 3000)
    return () => clearInterval(timer)
  }, [reload])

  async function save(event: FormEvent) {
    event.preventDefault()
    const ok = await run(() => api('/email/credentials', json('PUT', { clientId, clientSecret })), '保存しました')
    if (ok) {
      setClientId('')
      setClientSecret('')
    }
  }

  const connect = () =>
    run(async () => {
      const { url } = await api<{ url: string }>('/email/oauth/start', { method: 'POST' })
      window.open(url, '_blank', 'noopener')
    })

  const sync = () =>
    run(async () => {
      await api('/email/sync', { method: 'POST' })
    }, 'Gmailを取り込みました')

  return (
    <section>
      <h2>Gmail連携(読み取り専用)</h2>
      <p>状態: {status.data?.connected ? '接続済み' : '未接続'}</p>
      <div className="row">
        {status.data?.hasCredentials && <button onClick={connect}>{status.data.connected ? '接続し直す' : 'Gmailに接続'}</button>}
        {status.data?.connected && (
          <>
            <button onClick={sync}>今すぐ取り込む</button>
            <button onClick={() => run(() => api('/email/connection', { method: 'DELETE' }))}>接続を解除</button>
          </>
        )}
      </div>
      <details>
        <summary>OAuthクライアントの設定(Google Cloudで作成)</summary>
        <form className="panel row" onSubmit={save}>
          <label>
            クライアントID
            <input required value={clientId} onChange={(e) => setClientId(e.target.value)} />
          </label>
          <label>
            クライアントシークレット
            <input type="password" required value={clientSecret} onChange={(e) => setClientSecret(e.target.value)} />
          </label>
          <button>保存</button>
        </form>
      </details>
    </section>
  )
}

function General({ version, run }: { version: number; run: Run }) {
  const settings = useApi<{ smallPaymentThreshold: number; watchFolder: string }>('/settings', version)
  const categories = useApi<Category[]>('/categories', version)

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    void run(
      () =>
        api(
          '/settings',
          json('PUT', {
            smallPaymentThreshold: Number(form.get('threshold')),
            watchFolder: String(form.get('folder')),
          }),
        ),
      '保存しました',
    )
  }

  return (
    <section>
      <h2>CSVの監視と少額支払い</h2>
      {settings.data && (
        <form className="panel row" onSubmit={submit}>
          <label>
            監視フォルダ(空欄で停止)
            <input name="folder" defaultValue={settings.data.watchFolder} />
          </label>
          <label>
            少額のしきい値(円未満)
            <input name="threshold" type="number" min={1} required defaultValue={settings.data.smallPaymentThreshold} />
          </label>
          <button className="primary">保存</button>
        </form>
      )}
      <p>少額集計の対象カテゴリ</p>
      <div className="row">
        {categories.data?.map((c) => (
          <label className="check" key={c.id}>
            <input
              type="checkbox"
              checked={c.smallPaymentTarget}
              onChange={(e) =>
                void run(() => api(`/categories/${c.id}`, json('PATCH', { smallPaymentTarget: e.target.checked })))
              }
            />
            {c.name}
          </label>
        ))}
      </div>
    </section>
  )
}

function Rules({ version, run }: { version: number; run: Run }) {
  const rules = useApi<Rule[]>('/category-rules', version)
  const categories = useApi<Category[]>('/categories', version)
  const [pattern, setPattern] = useState('')
  const [categoryId, setCategoryId] = useState('')

  async function submit(event: FormEvent) {
    event.preventDefault()
    const ok = await run(() => api('/category-rules', json('POST', { pattern, categoryId, priority: 10 })))
    if (ok) setPattern('')
  }

  return (
    <section>
      <h2>店名→カテゴリのルール</h2>
      <form className="panel row" onSubmit={submit}>
        <label>
          店名に含まれる文字
          <input required value={pattern} onChange={(e) => setPattern(e.target.value)} />
        </label>
        <label>
          カテゴリ
          <select required value={categoryId} onChange={(e) => setCategoryId(e.target.value)}>
            <option value="">選ぶ</option>
            {categories.data?.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
        <button className="primary">追加</button>
      </form>
      <ul className="list">
        {rules.data?.map((r) => (
          <li key={r.id}>
            {r.pattern} → {categories.data?.find((c) => c.id === r.categoryId)?.name}
            <button onClick={() => void run(() => api(`/category-rules/${r.id}`, { method: 'DELETE' }))}>削除</button>
          </li>
        ))}
      </ul>
    </section>
  )
}
