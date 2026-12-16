import { app, dialog, autoUpdater as native } from 'electron'
import updater from 'electron-updater'
import { ja } from './menu'

const { autoUpdater } = updater
const t = (en: string, jp: string) => (ja() ? jp : en)
let busy = false
let preparing = false
const authHint = () =>
  t(
    'macOS is preparing the update. Check for an authorization prompt. If it fails, quit the app and upgrade it with Homebrew.',
    'macOS が更新を準備中です。認証画面が出ていないか確認してください。更新できない場合はアプリを終了し、Homebrew で更新してください。',
  )

/**
 * 新しい版を探し、あれば裏で落として、次に終わるときに入れ替える。
 * 配布口は build/app-update.yml (GitHub の Latest は MornDeck 本体のものなので使わない)
 */
export async function checkForUpdates(
  byUser = false,
  progress: (text: string) => void = () => {},
): Promise<void> {
  if (!app.isPackaged) return
  if (busy) {
    if (byUser)
      await dialog.showMessageBox({
        message: preparing
          ? authHint()
          : t('Checking or downloading an update…', '更新の確認・ダウンロード中です。'),
      })
    return
  }
  // MacではZIPの転送が終わっても、署名の検証や認証がまだ残っている。
  let complete!: (ready: boolean) => void
  const prepared = new Promise<boolean>((resolve) => {
    complete = resolve
  })
  const ready = () => complete(true)
  const failed = () => complete(false)
  const mac = process.platform === 'darwin'
  if (mac) {
    native.once('update-downloaded', ready)
    native.once('error', failed)
  }
  let hint: ReturnType<typeof setTimeout> | undefined
  let deadline: ReturnType<typeof setTimeout> | undefined
  busy = true
  try {
    progress(t('Checking for updates…', '更新を確認中…'))
    const r = await autoUpdater.checkForUpdates()
    const found = r?.isUpdateAvailable
    if (!found) progress('')
    if (byUser && !found)
      await dialog.showMessageBox({ message: t('You have the latest version.', '最新の版です。') })
    if (!found) return
    progress(t('Downloading the update…', '更新をダウンロード中…'))
    await r.downloadPromise
    if (mac) {
      preparing = true
      progress(
        t(
          'Preparing the update. Check for a macOS authorization prompt.',
          '更新を準備中です。macOS の認証画面をご確認ください。',
        ),
      )
      hint = setTimeout(() => {
        void dialog.showMessageBox({ message: authHint() })
      }, 30000)
      deadline = setTimeout(failed, 10 * 60 * 1000)
      const ok = await prepared
      clearTimeout(deadline)
      clearTimeout(hint)
      preparing = false
      progress('')
      if (!ok) {
        await dialog.showMessageBox({
          type: 'warning',
          message: t('macOS could not prepare the update.', 'macOS が更新を準備できませんでした。'),
          detail: t(
            'Quit the app and try updating with Homebrew.',
            'アプリを終了し、Homebrew で更新してください。',
          ),
        })
        return
      }
    }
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
    progress('')
    if (byUser)
      await dialog.showMessageBox({
        type: 'warning',
        message: t('Could not check for updates.', '更新を確認できませんでした。'),
        detail: e instanceof Error ? e.message.split('\n')[0] : '',
      })
  } finally {
    if (mac) {
      native.removeListener('update-downloaded', ready)
      native.removeListener('error', failed)
    }
    clearTimeout(hint)
    clearTimeout(deadline)
    preparing = false
    busy = false
    progress('')
  }
}

export function watchForUpdates(): void {
  if (!app.isPackaged) return
  setTimeout(() => void checkForUpdates(), 30_000)
  setInterval(() => void checkForUpdates(), 60 * 60 * 1000)
}
