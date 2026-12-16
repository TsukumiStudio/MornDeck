import { contextBridge, ipcRenderer } from 'electron'
import type { Bridge } from '../shared'

const env = ipcRenderer.sendSync('env') as { platform: string; language: string }

const bridge: Bridge = {
  ...env,
  notifications: (change) => ipcRenderer.invoke('notifications', change),
  savedUrl: () => ipcRenderer.invoke('saved-url'),
  connect: (url) => ipcRenderer.invoke('connect', url),
  disconnect: () => ipcRenderer.invoke('disconnect'),
  call: (path, body) => ipcRenderer.invoke('call', path, body),
  onEvent: (f) => void ipcRenderer.on('event', (_e, v) => f(v)),
  onUpdateProgress: (f) => void ipcRenderer.on('update-progress', (_e, text) => f(text)),
  onOnline: (f) => void ipcRenderer.on('online', (_e, v) => f(v)),
  onCommand: (f) => void ipcRenderer.on('command', (_e, v) => f(v)),
}

contextBridge.exposeInMainWorld('morndeck', bridge)
