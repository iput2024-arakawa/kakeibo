const { app, BrowserWindow, Menu, Notification, Tray, dialog, ipcMain, nativeImage, safeStorage, shell } = require('electron')
const { spawn } = require('node:child_process')
const crypto = require('node:crypto')
const fs = require('node:fs')
const net = require('node:net')
const path = require('node:path')

const JAR = path.join(__dirname, '..', 'backend', 'build', 'libs', 'kakeibo.jar')
const DIST = path.join(__dirname, '..', 'frontend', 'dist')

const token = crypto.randomBytes(32).toString('hex')
let origin
let backend
let window
let tray
let quitting = false

/** 秘密情報の暗号鍵。鍵そのものは safeStorage(OSのキーチェーン)で暗号化して保存する */
function secretKey() {
  if (!safeStorage.isEncryptionAvailable()) return ''
  const file = path.join(app.getPath('userData'), 'secret.key')
  if (fs.existsSync(file)) return safeStorage.decryptString(fs.readFileSync(file))
  const key = crypto.randomBytes(32).toString('base64')
  fs.writeFileSync(file, safeStorage.encryptString(key), { mode: 0o600 })
  return key
}

function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer()
    server.on('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address()
      server.close(() => resolve(port))
    })
  })
}

async function api(pathname) {
  const response = await fetch(origin + pathname, { headers: { 'X-Kakeibo-Token': token } })
  if (!response.ok) throw new Error(String(response.status))
  return response.json()
}

async function startBackend() {
  const port = await freePort()
  origin = `http://127.0.0.1:${port}`
  const dataDir = app.getPath('userData')
  fs.mkdirSync(dataDir, { recursive: true })

  const java = process.env.JAVA_HOME ? path.join(process.env.JAVA_HOME, 'bin', 'java') : 'java'
  backend = spawn(java, ['-jar', JAR, `--spring.web.resources.static-locations=file:${DIST}/`], {
    env: {
      ...process.env,
      SERVER_PORT: String(port),
      KAKEIBO_API_TOKEN: token,
      KAKEIBO_DATA_DIR: dataDir,
      KAKEIBO_SECRET_KEY: secretKey(),
    },
    stdio: 'inherit',
  })
  const failed = new Promise((_, reject) => {
    backend.on('error', reject)
    backend.on('exit', (code) => {
      reject(new Error(`サーバーが終了しました (${code})`))
      if (!quitting) app.quit()
    })
  })

  const ready = (async () => {
    for (let i = 0; i < 120; i++) {
      try {
        await api('/api/settings')
        return
      } catch {
        await new Promise((r) => setTimeout(r, 500))
      }
    }
    throw new Error('サーバーの起動がタイムアウトしました')
  })()
  await Promise.race([ready, failed])
}

function showWindow() {
  if (window) {
    window.show()
    window.focus()
    return
  }
  window = new BrowserWindow({
    width: 1100,
    height: 780,
    webPreferences: { preload: path.join(__dirname, 'preload.js') },
  })
  // 外部のページはアプリ内で開かない。Googleの認可画面だけ普段のブラウザで開く
  window.webContents.setWindowOpenHandler(({ url }) => {
    if (url.startsWith('https://accounts.google.com/')) shell.openExternal(url)
    return { action: 'deny' }
  })
  window.webContents.on('will-navigate', (event, url) => {
    if (new URL(url).origin !== origin) event.preventDefault()
  })
  // 閉じてもトレイに残る
  window.on('close', (event) => {
    if (!quitting) {
      event.preventDefault()
      window.hide()
    }
  })
  window.loadURL(origin)
}

function notify(title, body) {
  const notification = new Notification({ title, body })
  notification.on('click', showWindow)
  notification.show()
}

const seen = new Set()

/** 新しいアラートと仮登録のCSVをOS通知で知らせる。通知に店名や金額は出さない */
async function poll() {
  try {
    const alerts = (await api('/api/alerts?unread=true')).filter((a) => !seen.has(a.id))
    alerts.forEach((a) => seen.add(a.id))
    const high = alerts.filter((a) => a.severity === 'HIGH').length
    if (high > 0) notify('不正利用の疑い', `メール通知の無い利用が ${high} 件あります`)
    else if (alerts.length > 0) notify('家計簿', `確認が必要な項目が ${alerts.length} 件あります`)

    const imports = (await api('/api/csv-imports')).filter((i) => !seen.has(i.id))
    imports.forEach((i) => seen.add(i.id))
    if (imports.length > 0) notify('明細CSVを見つけました', 'アプリを開いて取り込みを確認してください')
  } catch {
    // 次の回でもう一度試す
  }
}

if (!app.requestSingleInstanceLock()) {
  app.quit()
} else {
  app.on('second-instance', () => origin && showWindow())
  app.on('activate', () => origin && showWindow())
  app.on('before-quit', () => {
    quitting = true
  })
  app.on('will-quit', () => backend?.kill())
  app.on('window-all-closed', () => {})

  ipcMain.on('token', (event) => {
    event.returnValue = event.senderFrame.url.startsWith(origin) ? token : ''
  })

  app.whenReady().then(async () => {
    try {
      await startBackend()
    } catch (e) {
      dialog.showErrorBox('起動できません', `${e.message}\n先に npm run build:app を実行したか確認してください。`)
      app.quit()
      return
    }
    tray = new Tray(nativeImage.createEmpty())
    tray.setTitle('¥')
    tray.setToolTip('家計簿')
    tray.setContextMenu(
      Menu.buildFromTemplate([
        { label: '開く', click: showWindow },
        { label: '終了', click: () => app.quit() },
      ]),
    )
    showWindow()
    poll()
    setInterval(poll, 30_000)
  })
}
