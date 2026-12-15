import type { DeckEvent } from '@api/types'
import { createServer, type IncomingMessage, type ServerResponse } from 'node:http'
import type { AddressInfo } from 'node:net'
import { afterEach, expect, test, vi } from 'vitest'
import { Client, reasonOf } from '../src/main/client'

const closers: (() => void)[] = []
afterEach(() => closers.splice(0).forEach((f) => f()))

async function serve(handle: (q: IncomingMessage, r: ServerResponse) => void): Promise<string> {
  const s = createServer(handle).listen(0, '127.0.0.1')
  await new Promise((r) => s.once('listening', r))
  closers.push(() => {
    s.closeAllConnections()
    s.close()
  })
  return `http://127.0.0.1:${(s.address() as AddressInfo).port}/mdeck`
}
function client(
  onEvent = (() => {}) as (e: DeckEvent) => void,
  onOnline = (() => {}) as (v: boolean) => void,
): Client {
  const c = new Client(onEvent, onOnline)
  closers.push(() => c.close())
  return c
}
const json = (r: ServerResponse, status: number, v: unknown) =>
  r.writeHead(status).end(JSON.stringify(v))
const info = { ok: true, name: 'MornDeck', version: '1.0.0', api: 1 }

test('アプリのヘッダーを付け、Origin は付けない', async () => {
  const seen: IncomingMessage[] = []
  const url = await serve((q, r) => {
    seen.push(q)
    json(r, 200, q.url?.endsWith('/info') ? info : { ok: true })
  })
  const c = client()
  expect(await c.connect(url)).toEqual({ ok: true, url, version: '1.0.0' })
  expect(await c.call('/api/send', { tab: 'a', text: 'x' })).toEqual({ ok: true })
  expect(seen.length).toBeGreaterThanOrEqual(2)
  for (const q of seen) {
    expect(q.headers['x-morndeck-app']).toBe('1')
    expect(q.headers.origin).toBeUndefined()
  }
})

test('つながらない理由を見分ける', async () => {
  const cases: [number, unknown, string][] = [
    [403, { ok: false, error: { code: 'not_owner' } }, 'not_owner'],
    [403, { ok: false, error: { code: 'funnel' } }, 'funnel'],
    [401, { ok: false, error: { code: 'unauthorized' } }, 'old_server'],
    [502, 'bad gateway', 'down'],
    [200, { ok: true, name: 'Other' }, 'not_morndeck'],
    [404, 'nope', 'not_morndeck'],
    [200, { ...info, api: 2 }, 'old_app'],
  ]
  for (const [status, body, reason] of cases) {
    const url = await serve((_, r) => json(r, status, body))
    expect(await client().connect(url), reason).toMatchObject({ ok: false, reason })
  }
  expect(await client().connect('not a url')).toMatchObject({ reason: 'bad_url' })
  expect(await client().connect('http://127.0.0.1:1/mdeck')).toMatchObject({ ok: false })
  expect(reasonOf({ cause: { code: 'ENOTFOUND' } })).toBe('dns')
  expect(reasonOf({ cause: { code: 'ECONNREFUSED' } })).toBe('refused')
  expect(reasonOf({ cause: { code: 'ERR_TLS_CERT_ALTNAME_INVALID' } })).toBe('tls')
})

test('別の場所へ飛ばされても付いて行かない', async () => {
  const other = await serve((_, r) => json(r, 200, info))
  const url = await serve((_, r) => r.writeHead(302, { Location: `${other}/api/info` }).end())
  expect(await client().connect(url)).toMatchObject({ ok: false })
})

test('API の外は呼ばない', async () => {
  let hits = 0
  const url = await serve((q, r) => {
    if (!q.url?.endsWith('/info') && !q.url?.endsWith('/events')) hits++
    json(r, 200, info)
  })
  const c = client()
  expect(await c.call('/api/tabs')).toMatchObject({ error: { code: 'offline' } })
  await c.connect(url)
  for (const p of ['/', '/api/../x', '//evil/api/tabs', '/api/tabs#x', '/api/chat?tab=a b'])
    expect(await c.call(p), p).toMatchObject({ error: { code: 'invalid' } })
  expect(hits).toBe(0)
  await c.call('/api/chat?tab=a1')
  expect(hits).toBe(1)
})

test('知らせは途中で切れた行もつなげて読み、切れたらつなぎ直す', async () => {
  let streams = 0
  const url = await serve((q, r) => {
    if (!q.url?.endsWith('/events')) return json(r, 200, info)
    streams++
    r.writeHead(200)
    r.write('{"event":"hello"}\n\n{"event":"sta')
    setTimeout(() => r.end('te","state":"done"}\n'), 30)
  })
  const events: string[] = []
  const online: boolean[] = []
  await client(
    (e) => events.push(e.event),
    (v) => online.push(v),
  ).connect(url)
  await vi.waitFor(() => expect(streams).toBe(2), 5000)
  expect(events.slice(0, 2)).toEqual(['hello', 'state'])
  expect(online.slice(0, 2)).toEqual([true, false])
})
