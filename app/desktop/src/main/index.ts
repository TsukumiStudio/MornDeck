import type { DeckEvent } from '@api/types'
import {
  app,
  BrowserWindow,
  ipcMain,
  Menu,
  Notification,
  safeStorage,
  screen,
  session,
  shell,
} from 'electron'
import { join } from 'node:path'
import type { Command } from '../shared'
import { Client } from './client'
import { buildMenu, ja } from './menu'
import * as settings from './settings'
import { checkForUpdates, watchForUpdates } from './updates'

// 試すときに、ふだんの設定と分ける
const dir = app.commandLine.getSwitchValue('user-data-dir')
if (dir) app.setPath('userData', dir)

const mac = process.platform === 'darwin'
let win: BrowserWindow | null = null
let conf = settings.load()
/** 押されたときに捨てられないよう、出した通知を持っておく */
const shown = new Map<string, Notification>()

const client = new Client(
  (e) => {
    win?.webContents.send('event', e)
    notify(e)
  },
  (online) => win?.webContents.send('online', online),
)

function update(change: Partial<settings.Settings>): void {
  conf = { ...conf, ...change }
  settings.save(conf)
}

function command(c: Command): void {
  if (!win) createWindow()
  if (win?.isMinimized()) win.restore()
  win?.show()
  win?.webContents.send('command', c)
}

/** 見ていないときに知らせる。会話の中身は出さない (通知センターに残るため) */
function notify(e: DeckEvent): void {
  if (!e.tab || win?.isFocused()) return
  const ask =
    e.event === 'choices' &&
    (!e.tab.auto_yes || ['AskUserQuestion', 'request_user_input'].includes(e.question?.tool ?? ''))
  const done = e.event === 'state' && e.state === 'done'
  if (!(ask && conf.notifyAsk) && !(done && conf.notifyDone)) return
  const { id } = e.tab
  const n = new Notification({
    title: e.tab.name || e.tab.title || id,
    body: ask
      ? ja()
        ? '回答が必要です'
        : 'Needs your answer'
      : ja()
        ? '返事が来ました'
        : 'Replied',
  })
  n.on('click', () => command({ type: 'open', tab: id }))
  n.on('close', () => shown.get(id) === n && shown.delete(id))
  shown.get(id)?.close()
  shown.set(id, n)
  n.show()
}

function onScreen(b: settings.Settings['bounds']): boolean {
  const { x, y } = b
  if (x === undefined || y === undefined) return false
  return screen.getAllDisplays().some(({ workArea: a }) => {
    return x >= a.x - 50 && y >= a.y - 50 && x < a.x + a.width - 100 && y < a.y + a.height - 100
  })
}

function createWindow(): void {
  const { x, y, width, height } = conf.bounds
  win = new BrowserWindow({
    ...(onScreen(conf.bounds) ? { x, y } : {}),
    width,
    height,
    minWidth: 720,
    minHeight: 480,
    show: false,
    title: 'MornDeckApp',
    // Mac は一覧の上に信号のボタンを重ねる。ほかの OS はふつうの枠
    ...(mac
      ? { titleBarStyle: 'hiddenInset' as const, trafficLightPosition: { x: 16, y: 18 } }
      : {}),
    webPreferences: {
      preload: join(import.meta.dirname, '../preload/index.cjs'),
      sandbox: true,
      contextIsolation: true,
      nodeIntegration: false,
    },
  })
  const w = win
  w.once('ready-to-show', () => w.show())
  w.on('close', () => update({ bounds: w.getNormalBounds() }))
  w.on('closed', () => (win = null))
  // 画面は同梱したものだけ。リンクは既定のブラウザで開く
  w.webContents.on('will-navigate', (e) => e.preventDefault())
  w.webContents.setWindowOpenHandler(({ url }) => {
    if (/^https?:\/\//.test(url)) void shell.openExternal(url)
    return { action: 'deny' }
  })
  const dev = process.env['ELECTRON_RENDERER_URL']
  if (!app.isPackaged && dev) void w.loadURL(dev)
  else void w.loadFile(join(import.meta.dirname, '../renderer/index.html'))
}

if (!app.requestSingleInstanceLock()) app.quit()
else {
  app.on('second-instance', () => {
    if (win?.isMinimized()) win.restore()
    win?.focus()
  })
  void app.whenReady().then(() => {
    // カメラや位置情報などは何も使わない
    session.defaultSession.setPermissionRequestHandler((_w, _p, done) => done(false))
    // 画面の言葉は main に合わせる
    ipcMain.on('env', (e) => {
      e.returnValue = { platform: process.platform, language: ja() ? 'ja' : 'en' }
    })
    ipcMain.handle('saved-url', () => conf.url)
    ipcMain.handle('connect', async (_e, url: unknown) => {
      let input = String(url).trim()
      if (input === conf.url && conf.pairing) {
        try {
          input = safeStorage.decryptString(Buffer.from(conf.pairing, 'base64'))
        } catch {
          /* 別の Mac の設定 */
        }
      }
      const r = await client.connect(input)
      if (r.ok) {
        const pairing =
          input.includes('&lan=') && safeStorage.isEncryptionAvailable()
            ? safeStorage.encryptString(input).toString('base64')
            : undefined
        update({ url: r.url, pairing })
      }
      return r
    })
    ipcMain.handle('disconnect', () => {
      client.close()
      update({ url: null, pairing: undefined })
    })
    ipcMain.handle('call', (_e, path: unknown, body: unknown) => client.call(String(path), body))
    const menu = () =>
      Menu.setApplicationMenu(
        buildMenu({
          conf,
          command,
          update: (c) => {
            update(c)
            menu()
          },
          checkForUpdates: () => {
            if (!win) createWindow()
            if (win?.isMinimized()) win.restore()
            win?.show()
            void checkForUpdates(true, (text) => win?.webContents.send('update-progress', text))
          },
        }),
      )
    ipcMain.handle('notifications', (_event, change) => {
      if (
        change &&
        (change.field === 'notifyAsk' || change.field === 'notifyDone') &&
        typeof change.value === 'boolean'
      ) {
        update({ [change.field]: change.value })
        menu()
      }
      return { notifyAsk: conf.notifyAsk, notifyDone: conf.notifyDone }
    })
    menu()
    createWindow()
    watchForUpdates()
    app.on('activate', () => {
      if (!win) createWindow()
    })
  })
  app.on('window-all-closed', () => {
    if (!mac) app.quit()
  })
}
