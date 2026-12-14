import type { Status } from './types'

export const yen = (value: number) => `¥${value.toLocaleString('ja-JP')}`

/** 端末の時刻でのYYYY-MM-DD */
export function today(): string {
  const now = new Date()
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`
}

export const thisMonth = () => today().slice(0, 7)

export function addMonths(month: string, diff: number): string {
  const [y, m] = month.split('-').map(Number)
  const date = new Date(y, m - 1 + diff, 1)
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}`
}

const pad = (n: number) => String(n).padStart(2, '0')

export const statusLabel: Record<Status, string> = {
  PROVISIONAL: '暫定',
  CONFIRMED: '確定',
  RESOLVED: '確定',
  UNMATCHED_PROVISIONAL: '要確認',
  UNMATCHED_CSV: '不正利用の疑い',
}
