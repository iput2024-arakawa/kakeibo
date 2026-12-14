const { contextBridge, ipcRenderer } = require('electron')

// 画面にはAPIのトークンだけを渡す
contextBridge.exposeInMainWorld('kakeibo', { token: ipcRenderer.sendSync('token') })
