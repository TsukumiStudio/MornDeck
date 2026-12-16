import { EventEmitter } from 'node:events'
import { expect, test, vi } from 'vitest'
import { checkForUpdates } from '../src/main/updates'
const mocks = vi.hoisted(() => ({
  show: vi.fn().mockResolvedValue({ response: 0 }),
  install: vi.fn(),
  check: vi.fn().mockResolvedValue({
    isUpdateAvailable: true,
    downloadPromise: Promise.resolve(),
    updateInfo: { version: '1.2.3' },
  }),
}))
vi.mock('electron', async () => ({
  app: { isPackaged: true },
  dialog: { showMessageBox: mocks.show },
  autoUpdater: new (await import('node:events')).EventEmitter(),
}))
vi.mock('electron-updater', () => ({
  default: { autoUpdater: { checkForUpdates: mocks.check, quitAndInstall: mocks.install } },
}))
vi.mock('../src/main/menu', () => ({ ja: () => true }))
test('macOS の準備が終わるまで再起動を勧めない', async () => {
  const { autoUpdater } = await import('electron')
  const native = autoUpdater as EventEmitter
  const old = process.platform
  Object.defineProperty(process, 'platform', { value: 'darwin', configurable: true })
  try {
    const progress = vi.fn()
    const job = checkForUpdates(true, progress)
    expect(progress).toHaveBeenLastCalledWith('更新を確認中…')
    await new Promise((resolve) => setImmediate(resolve))
    expect(progress).toHaveBeenCalledWith('更新をダウンロード中…')
    expect(progress).toHaveBeenLastCalledWith(expect.stringContaining('認証'))
    expect(mocks.show).not.toHaveBeenCalled()
    await checkForUpdates(true)
    expect(mocks.show).toHaveBeenCalledWith(
      expect.objectContaining({ message: expect.stringContaining('認証') }),
    )
    expect(mocks.install).not.toHaveBeenCalled()
    native.emit('update-downloaded')
    await job
    expect(progress).toHaveBeenLastCalledWith('')
    expect(mocks.install).toHaveBeenCalledOnce()
    expect(native.listenerCount('error')).toBe(0)
  } finally {
    Object.defineProperty(process, 'platform', { value: old, configurable: true })
  }
})
