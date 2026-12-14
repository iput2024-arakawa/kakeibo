import { useCallback, useEffect, useState } from 'react'
import { api } from './api'

/** 画面の一番上でデータを取得するための小さなフック */
export function useApi<T>(path: string, version = 0) {
  const [data, setData] = useState<T>()
  const [error, setError] = useState('')
  const [local, setLocal] = useState(0)

  useEffect(() => {
    let active = true
    api<T>(path)
      .then((result) => {
        if (!active) return
        setData(result)
        setError('')
      })
      .catch((e: Error) => active && setError(e.message))
    return () => {
      active = false
    }
  }, [path, version, local])

  const reload = useCallback(() => setLocal((n) => n + 1), [])
  return { data, error, reload }
}
