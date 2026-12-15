import { app, dialog } from 'electron'
import updater from 'electron-updater'
import { ja } from './menu'

const { autoUpdater } = updater
const t = (en: string, jp: string) => (ja() ? jp : en)
let busy = false

/**
 * 新しい版を探し、あれば裏で落として、次に終わるときに入れ替える。
 * 配布口は electron-builder.yml の publish (GitHub の Latest は MornDeck 本体のものなので使わない)
 */
export async function checkForUpdates(byUser = false): Promise<void> {
  if (!app.isPackaged) return
  if (busy) return
  busy = true
  try {
    const r = await autoUpdater.checkForUpdates()
    const found = r?.isUpdateAvailable
    if (byUser && !found)
      await dialog.showMessageBox({ message: t('You have the latest version.', '最新の版です。') })
    if (!found) return
    await r.downloadPromise
    const { response } = await dialog.showMessageBox({
      message: t(
        `MornDeckApp ${r.updateInfo.version} is ready.`,
        `MornDeckApp ${r.updateInfo.version} の準備ができました。`,
      ),
      detail: t(
        'It is installed when you quit. Agents keep running.',
        '終了したときに入れ替わります。エージェントは動いたままです。',
      ),
      buttons: [t('Restart Now', '今すぐ再起動'), t('Later', '後で')],
      defaultId: 0,
      cancelId: 1,
    })
    if (response === 0) autoUpdater.quitAndInstall()
  } catch (e) {
    if (byUser)
      await dialog.showMessageBox({
        type: 'warning',
        message: t('Could not check for updates.', '更新を確認できませんでした。'),
        detail: e instanceof Error ? e.message.split('\n')[0] : '',
      })
  } finally {
    busy = false
  }
}

export function watchForUpdates(): void {
  if (!app.isPackaged) return
  setTimeout(() => void checkForUpdates(), 30_000)
  setInterval(() => void checkForUpdates(), 24 * 60 * 60 * 1000)
}
