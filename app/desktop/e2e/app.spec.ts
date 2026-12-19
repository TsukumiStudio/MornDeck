import { _electron, chromium, expect, type Page, test } from '@playwright/test'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fakeDeck } from './fake'

let deck: Awaited<ReturnType<typeof fakeDeck>>
let app: { close(): Promise<void> }
let page: Page
let data: string
const shots = process.env['SHOTS']
const shot = async (name: string) => {
  if (!shots) return
  for (const colorScheme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme })
    await page.screenshot({ path: join(shots, `${name}-${colorScheme}.png`) })
  }
  await page.emulateMedia({ colorScheme: null })
}

async function launch(): Promise<void> {
  const lang = `(${process.env['APP_LANG'] ?? 'en'})`
  const args = [`--user-data-dir=${data}`, '-AppleLanguages', lang]
  const packed = process.env['MORNDECKAPP']
  if (!packed) {
    const electron = await _electron.launch({ args: ['.', ...args] })
    app = electron
    page = await electron.firstWindow()
    return
  }
  // 配るものは Node の調査口を閉じてあるので、画面の側の口からつなぐ
  const child = spawn(packed, ['--remote-debugging-port=0', ...args], {
    stdio: ['ignore', 'ignore', 'pipe'],
  })
  const url = await new Promise<string>((done, fail) => {
    let err = ''
    child.stderr.on('data', (d) => {
      err += d
      const m = err.match(/DevTools listening on (ws:\S+)/)
      if (m) done(m[1]!)
    })
    child.once('exit', (code) => fail(new Error(`exit ${code}: ${err}`)))
  })
  const browser = await chromium.connectOverCDP(url)
  const context = browser.contexts()[0]!
  page = context.pages()[0] ?? (await context.waitForEvent('page'))
  app = {
    close: async () => {
      const exited = once(child, 'exit')
      child.kill()
      await exited
    },
  }
}
test.beforeAll(async () => {
  deck = await fakeDeck()
  data = mkdtempSync(join(tmpdir(), 'morndeckapp-'))
  await launch()
})
test.afterAll(async () => {
  await app?.close()
  deck?.stop()
  rmSync(data, { recursive: true, force: true })
})

test('URL を入れるだけでつながり、次からは覚えている', async () => {
  const url = page.locator('#url')
  await url.fill('http://mac.tail.ts.net/mdeck')
  await page.locator('button[type=submit]').click()
  await expect(page.getByRole('alert')).toBeVisible()
  await shot('connect-error')
  await url.fill(deck.url)
  await page.locator('button[type=submit]').click()
  await expect(page.locator('.tab')).toHaveCount(6)
  await app.close()
  await launch()
  await expect(page.locator('.tab')).toHaveCount(6)
  await expect(page.locator('.side h2')).toHaveText(['infra', 'shop'])
})

test('フォルダを開閉する', async () => {
  const group = page.locator('.group-toggle').first()
  await group.click()
  await expect(page.locator('.tab')).toHaveCount(4)
  await group.click()
  await expect(page.locator('.tab')).toHaveCount(6)
})

test('実行順に切り替えても開いた会話と折りたたみを保ち、再読込で並び順を戻す', async () => {
  const order = page.locator('.tab-order')
  const rows = page.locator('.tab-name')
  await expect(order).toHaveValue('name')
  await page.locator('.tab', { hasText: 'payments' }).click()
  await page.locator('.group-toggle', { hasText: 'infra' }).click()
  await order.selectOption('execution')
  await expect(rows).toHaveText(['search', 'payments', 'storefront', 'docs'])
  await expect(page.locator('.tab[aria-current] .tab-name')).toHaveText('payments')
  await page.reload()
  await expect(order).toHaveValue('execution')
  await expect(rows.first()).toHaveText('search')
  await shot('execution')
  await order.selectOption('name')
  await expect(rows.first()).toHaveText('docs')
})

test('アプリ通知を本体の設定に触れず保存する', async () => {
  const open = page.locator('.preferences-button')
  await open.click()
  await expect(page.locator('.preferences h2')).toContainText('MornDeckApp')
  const done = page.locator('[name=notifyDone]')
  await expect(done).not.toBeChecked()
  await done.check()
  await expect(done).toBeEnabled()
  await page.locator('.preferences header button').click()
  await open.click()
  await expect(done).toBeChecked()
  await done.uncheck()
  await page.locator('.preferences header button').click()
  expect(deck.calls.some((c) => c.path === '/api/settings')).toBe(false)
})

test('許可の確認に答える', async () => {
  await page.locator('.tab', { hasText: 'payments' }).click()
  await expect(page.locator('.ask')).toContainText('git push origin main')
  await expect(page.locator('.bubble td').first()).toHaveText('40.00')
  await shot('ask')
  await page.locator('.option').first().click()
  await expect(page.locator('.busy')).toBeVisible()
  expect(deck.calls.at(-1)).toMatchObject({ path: '/api/choose', body: { tab: 't2', n: 1 } })
})

test('文を送ると返事が届き、書きかけはタブを替えても残る', async () => {
  await page.locator('.tab', { hasText: 'storefront' }).click()
  const box = page.locator('.composer textarea')
  await expect(page.locator('.bubble')).toHaveCount(40)
  // 開いたら最新が見えている
  await expect(page.locator('.bubble').last()).toBeInViewport()
  await box.fill('half written')
  await page.locator('.tab', { hasText: 'deploy' }).click()
  await expect(box).toHaveValue('')
  await page.locator('.tab', { hasText: 'storefront' }).click()
  await expect(box).toHaveValue('half written')
  await box.fill('line 1')
  await box.press('Shift+Enter')
  await box.pressSequentially('line 2')
  await box.press('Enter')
  await expect(page.locator('.bubble').last()).toContainText('echo: line 1')
  expect(deck.calls.at(-1)!.body).toMatchObject({ tab: 't4', text: 'line 1\nline 2' })
  await expect(box).toHaveValue('')
  await expect(page.locator('.bubble').last()).toBeInViewport()
})

test('開いたまま出力を読み、作業中にも送れる', async () => {
  await page.locator('.tab', { hasText: 'search' }).click()
  await expect(page.locator('.busy')).toBeVisible()
  deck.output('t3', 'partial reply')
  await expect(page.locator('.bubble').last()).toHaveText('partial reply')
  const box = page.locator('.composer textarea')
  await box.fill('follow up')
  await box.press('Enter')
  await expect(page.locator('.bubble').last()).toContainText('echo: follow up')
  expect(deck.calls.at(-1)!.body).toMatchObject({ tab: 't3', follow_up: true })
})

test('Codexの質問に選択肢で答える', async () => {
  await page.locator('.tab', { hasText: 'deploy' }).click()
  await expect(page.locator('.ask-q')).toHaveText('Which target?')
  await page.locator('.option', { hasText: 'Production' }).click()
  await expect(page.locator('.busy')).toBeVisible()
  expect(deck.calls.at(-1)).toMatchObject({
    path: '/api/choose',
    body: { tab: 't6', n: 2, label: 'Production' },
  })
})

test('タブを絞り込み、開き、閉じる', async () => {
  const filter = page.locator('input[type=search]')
  await filter.fill('pay')
  await expect(page.locator('.tab')).toHaveCount(1)
  await filter.press('Enter')
  await expect(page.locator('.chat-title h1')).toHaveText('payments')
  await page.locator('.chat-head .icon').first().click()
  await expect(page.locator('#confirm')).toHaveCount(0)
  await page.locator('.manage-webhooks').click()
  await expect(page.locator('.webhooks')).toContainText('example.org')
  const url = page.locator('.webhooks input[type=password]')
  await expect(url).toHaveCount(1)
  expect(await url.evaluate((el) => el.clientWidth)).toBeGreaterThan(480)
  await page.locator('.webhooks header button').click()
  await expect(page.locator('.webhooks')).toHaveCount(0)
  await page.locator('.dialog .primary').click()
  await expect(page.locator('.dialog')).toHaveCount(0)
  expect(deck.calls.at(-1)?.body).toMatchObject({ tab: 't2', confirm: 't2' })
  await page.locator('.chat-head .icon').last().click()
  const close = page.locator('.dialog .danger')
  await expect(close).toBeEnabled()
  await expect(page.locator('.dialog input')).toHaveCount(0)
  await expect(page.locator('.dialog')).toContainText('release-bot')
  await shot('close')
  await close.click()
  await expect(page.locator('.tab')).toHaveCount(5)
  await page.locator('.side-head .icon').first().click()
  await expect(page.locator('#cwd')).toHaveValue('/Users/me/git/shop')
  await page.locator('#name').fill('fresh')
  await shot('new-tab')
  await page.locator('.dialog .primary').click()
  await expect(page.locator('.chat-title h1')).toHaveText('fresh')
})

test('画面共有なしでタブ設定を保存する', async () => {
  await page.locator('.chat-head .icon').first().click()
  await page.locator('#edit-name').fill('renamed')
  await expect(page.locator('input#edit-owner')).toHaveCount(0)
  await page.locator('select#edit-owner').selectOption('work')
  await page.locator('.dialog input[type=checkbox]').uncheck()
  await page.locator('.dialog .primary').click()
  await expect(page.locator('.chat-title h1')).toHaveText('renamed')
  expect(deck.calls.at(-1)?.body).toMatchObject({ tab: 't9', owner: 'work', auto_yes: false })
  expect(deck.calls.some((c) => c.path === '/api/console')).toBe(false)
})

test('切れたら知らせ、つながったら戻る', async () => {
  deck.drop()
  await expect(page.locator('.offline')).toBeVisible()
  await expect(page.locator('.offline')).toBeHidden({ timeout: 10_000 })
})

test('画面は外へ出られず、Node も使えない', async () => {
  const r = await page.evaluate(async () => ({
    node: typeof (globalThis as Record<string, unknown>)['require'],
    fetched: await fetch('https://example.com').then(
      () => true,
      () => false,
    ),
  }))
  expect(r).toEqual({ node: 'undefined', fetched: false })
  const before = page.url()
  await page.evaluate(() => void (location.href = 'https://example.com'))
  await page.waitForTimeout(300)
  expect(page.url()).toBe(before)
})
