import { useCallback, useState } from 'react'
import CsvImportPanel from './components/CsvImportPanel'
import Analytics from './screens/Analytics'
import Home from './screens/Home'
import Review from './screens/Review'
import Settings from './screens/Settings'
import Transactions from './screens/Transactions'

const screens = {
  home: 'ホーム',
  transactions: '明細一覧',
  review: '要確認',
  analytics: '分析',
  settings: '設定',
} as const

export type Screen = keyof typeof screens

export default function App() {
  const [screen, setScreen] = useState<Screen>('home')
  // データが変わったら増やして、表示中の画面を読み直す
  const [version, setVersion] = useState(0)
  const changed = useCallback(() => setVersion((n) => n + 1), [])

  return (
    <>
      <nav>
        <strong>家計簿</strong>
        {(Object.keys(screens) as Screen[]).map((key) => (
          <button key={key} aria-current={screen === key ? 'page' : undefined} onClick={() => setScreen(key)}>
            {screens[key]}
          </button>
        ))}
      </nav>
      <main>
        <CsvImportPanel version={version} onChanged={changed} />
        {screen === 'home' && <Home version={version} onChanged={changed} onNavigate={setScreen} />}
        {screen === 'transactions' && <Transactions version={version} onChanged={changed} />}
        {screen === 'review' && <Review version={version} onChanged={changed} />}
        {screen === 'analytics' && <Analytics version={version} />}
        {screen === 'settings' && <Settings version={version} onChanged={changed} />}
      </main>
    </>
  )
}
