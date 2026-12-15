import { app, Menu, type MenuItemConstructorOptions, shell } from 'electron'
import type { Command } from '../shared'
import type { Settings } from './settings'

export const ja = () => (app.getPreferredSystemLanguages()[0] ?? app.getLocale()).startsWith('ja')

interface Parts {
  conf: Settings
  command: (c: Command) => void
  update: (c: Partial<Settings>) => void
  checkForUpdates: () => void
}

export function buildMenu({ conf, command, update, checkForUpdates }: Parts): Menu {
  const t = (en: string, jp: string) => (ja() ? jp : en)
  const updates: MenuItemConstructorOptions = {
    label: t('Check for Updates…', '更新を確認…'),
    click: checkForUpdates,
  }
  const connection: MenuItemConstructorOptions = {
    label: t('Connection…', '接続先…'),
    accelerator: 'CmdOrCtrl+,',
    click: () => command({ type: 'settings' }),
  }
  const mac: MenuItemConstructorOptions[] = [
    {
      label: app.name,
      submenu: [
        { role: 'about' },
        updates,
        { type: 'separator' },
        connection,
        { type: 'separator' },
        { role: 'hide' },
        { role: 'hideOthers' },
        { role: 'unhide' },
        { type: 'separator' },
        { role: 'quit' },
      ],
    },
  ]
  const isMac = process.platform === 'darwin'
  return Menu.buildFromTemplate([
    ...(isMac ? mac : []),
    {
      label: t('File', 'ファイル'),
      submenu: [
        {
          label: t('New Tab…', '新しいタブ…'),
          accelerator: 'CmdOrCtrl+N',
          click: () => command({ type: 'new-tab' }),
        },
        {
          label: t('Find Tab', 'タブを探す'),
          accelerator: 'CmdOrCtrl+K',
          click: () => command({ type: 'search' }),
        },
        { type: 'separator' },
        ...(isMac ? [] : [connection, updates, { type: 'separator' as const }]),
        isMac ? { role: 'close' } : { role: 'quit' },
      ],
    },
    { role: 'editMenu' },
    {
      label: t('Notifications', '通知'),
      submenu: [
        {
          label: t('When an answer is needed', '回答が必要なとき'),
          type: 'checkbox',
          checked: conf.notifyAsk,
          click: (i) => update({ notifyAsk: i.checked }),
        },
        {
          label: t('When an agent replies', '返事が来たとき'),
          type: 'checkbox',
          checked: conf.notifyDone,
          click: (i) => update({ notifyDone: i.checked }),
        },
      ],
    },
    {
      label: t('View', '表示'),
      submenu: [
        { role: 'resetZoom' },
        { role: 'zoomIn' },
        { role: 'zoomOut' },
        { type: 'separator' },
        { role: 'togglefullscreen' },
        ...(app.isPackaged ? [] : [{ role: 'toggleDevTools' as const }]),
      ],
    },
    { role: 'windowMenu' },
    {
      role: 'help',
      submenu: [
        {
          label: t('MornDeck on GitHub', 'GitHub の MornDeck'),
          click: () => void shell.openExternal('https://github.com/TsukumiStudio/MornDeck'),
        },
      ],
    },
  ])
}
