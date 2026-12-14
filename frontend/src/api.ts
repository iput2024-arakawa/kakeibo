declare global {
  interface Window {
    /** Electronのpreloadが渡す */
    kakeibo?: { token: string }
  }
}

const token = window.kakeibo?.token ?? (import.meta.env.DEV ? (import.meta.env.VITE_API_TOKEN ?? 'dev-token') : '')

export async function api<T>(path: string, init: RequestInit = {}): Promise<T> {
  const headers = new Headers(init.headers)
  headers.set('X-Kakeibo-Token', token)
  if (typeof init.body === 'string') headers.set('Content-Type', 'application/json')
  const response = await fetch(`/api${path}`, { ...init, headers })
  if (!response.ok) {
    const problem = await response.json().catch(() => null)
    throw new Error(problem?.detail ?? `通信に失敗しました (${response.status})`)
  }
  const text = await response.text()
  return (text ? JSON.parse(text) : undefined) as T
}

export const json = (method: string, body?: unknown): RequestInit => ({
  method,
  body: body === undefined ? undefined : JSON.stringify(body),
})
