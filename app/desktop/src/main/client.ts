import { localRoute } from './lan'
import { API_VERSION, type DeckEvent, type Info, type Reply } from '@api/types'
import type { ConnectError, ConnectResult } from '../shared'
import { normalizeUrl } from './url'

const HEADERS = { 'X-MornDeck-App': '1' }
const TIMEOUT = 20_000
const MAX_WAIT = 15_000

/** 通信の失敗を、画面で説明できる理由にする */
export function reasonOf(e: unknown): ConnectError {
  if (e instanceof Error && e.name === 'TimeoutError') return 'timeout'
  const cause = (e as { cause?: { code?: string } })?.cause
  const code = cause?.code ?? (e as { code?: string })?.code ?? ''
  if (code === 'ENOTFOUND' || code === 'EAI_AGAIN') return 'dns'
  if (code === 'ECONNREFUSED') return 'refused'
  if (/TIMEOUT|EHOSTUNREACH|ENETUNREACH/.test(code)) return 'timeout'
  if (/CERT|TLS|SSL/.test(code)) return 'tls'
  return 'unknown'
}

function reasonOfReply(status: number, code: string | undefined): ConnectError {
  if (status === 403 && code) {
    if (
      code === 'not_owner' ||
      code === 'no_identity' ||
      code === 'funnel' ||
      code === 'wrong_host'
    )
      return code
  }
  // 0.5.43 までの MornDeck はトークンを求める
  if (status === 401) return 'old_server'
  // tailscale serve には届いたが、その先が動いていない
  if (status === 502 || status === 503 || status === 504) return 'down'
  return 'not_morndeck'
}

/** MornDeck との通信。画面 (renderer) からの通信には Origin が付いて断られるので、main プロセスで行う */
export class Client {
  private local: ReturnType<typeof localRoute> = null
  private remote: string | null = null

  private request(url: string, path: string, init: RequestInit) {
    return this.local?.base === url ? this.local.fetch(path, init) : fetch(url + path, init)
  }

  private base: string | null = null
  private stream: AbortController | null = null

  constructor(
    private onEvent: (e: DeckEvent) => void,
    private onOnline: (online: boolean) => void,
  ) {}

  async connect(raw: string): Promise<ConnectResult> {
    const url = normalizeUrl(raw)
    if (!url) return { ok: false, reason: 'bad_url' }
    const local = localRoute(raw)
    if (local) {
      try {
        const response = await local.fetch('/api/info', {
          headers: HEADERS,
          signal: AbortSignal.timeout(5000),
        })
        const info = (await response.json()) as Reply<Info>
        if (info.ok && info.name === 'MornDeck' && info.api === API_VERSION) {
          this.close()
          this.local = local
          this.remote = url
          this.base = local.base
          void this.listen(local.base)
          return { ok: true, url, version: info.version }
        }
      } catch (e) {
        if (url === local.base) {
          void local.close()
          return { ok: false, reason: reasonOf(e) }
        }
      }
      void local.close()
      if (url === local.base) return { ok: false, reason: 'not_morndeck' }
    }
    let status: number
    let v: Reply<Info> | null
    try {
      const r = await fetch(`${url}/api/info`, {
        headers: HEADERS,
        redirect: 'error',
        signal: AbortSignal.timeout(TIMEOUT),
      })
      status = r.status
      v = (await r.json().catch(() => null)) as Reply<Info> | null
    } catch (e) {
      return { ok: false, reason: reasonOf(e) }
    }
    if (!v?.ok || v.name !== 'MornDeck')
      return {
        ok: false,
        reason: reasonOfReply(status, v && !v.ok ? v.error?.code : undefined),
        detail: `HTTP ${status}`,
      }
    if (v.api > API_VERSION) return { ok: false, reason: 'old_app', detail: v.version }
    if (v.api < API_VERSION) return { ok: false, reason: 'old_server', detail: v.version }
    this.close()
    this.local = localRoute(raw)
    this.remote = url
    this.base = url
    void this.listen(url)
    return { ok: true, url, version: v.version }
  }

  close(): void {
    this.stream?.abort()
    this.stream = null
    void this.local?.close()
    this.local = null
    this.remote = null
    this.base = null
  }

  async call(path: string, body?: unknown): Promise<unknown> {
    const fail = (code: string, message: string) => ({ ok: false, error: { code, message } })
    if (!this.base) return fail('offline', 'not connected')
    // 画面から来る文字なので、API の外は呼ばせない
    if (!/^\/api\/[a-z/]+(\?[\w%=&.-]*)?$/.test(path)) return fail('invalid', 'bad path')
    try {
      const r = await this.request(this.base, path, {
        method: body === undefined ? 'GET' : 'POST',
        headers: body === undefined ? HEADERS : { ...HEADERS, 'Content-Type': 'application/json' },
        body: body === undefined ? undefined : JSON.stringify(body),
        redirect: 'error',
        signal: AbortSignal.timeout(TIMEOUT),
      })
      const v: unknown = await r.json().catch(() => null)
      return v ?? fail('bad_reply', `HTTP ${r.status}`)
    } catch (e) {
      return fail('offline', reasonOf(e))
    }
  }

  /** 1 行 1 JSON の知らせを読み続ける。切れたら間を空けてつなぎ直す */
  private async listen(url: string): Promise<void> {
    const abort = new AbortController()
    this.stream = abort
    let wait = 1000
    while (!abort.signal.aborted) {
      try {
        // サーバーは 20 秒おきに空の行を送る。それも来なければ切れている (スリープの後など)
        const quiet = new AbortController()
        let timer = setTimeout(() => quiet.abort(), 45_000)
        try {
          const r = await this.request(url, '/api/events', {
            headers: HEADERS,
            redirect: 'error',
            signal: AbortSignal.any([abort.signal, quiet.signal]),
          })
          if (!r.ok || !r.body) throw new Error(`HTTP ${r.status}`)
          if (abort.signal.aborted) return
          this.base = url
          this.onOnline(true)
          wait = 1000
          const text = new TextDecoder()
          let buf = ''
          for await (const chunk of r.body as unknown as AsyncIterable<Uint8Array>) {
            clearTimeout(timer)
            timer = setTimeout(() => quiet.abort(), 45_000)
            buf += text.decode(chunk, { stream: true })
            const lines = buf.split('\n')
            buf = lines.pop() ?? ''
            for (const l of lines) {
              if (!l.trim()) continue
              try {
                this.onEvent(JSON.parse(l) as DeckEvent)
              } catch {
                // 読めない行は飛ばす
              }
            }
          }
        } finally {
          clearTimeout(timer)
        }
      } catch {
        // 下でつなぎ直す
      }
      if (abort.signal.aborted) return
      this.onOnline(false)
      if (this.local && this.remote) url = url === this.local.base ? this.remote : this.local.base
      await new Promise((r) => setTimeout(r, wait))
      wait = Math.min(wait * 2, MAX_WAIT)
    }
  }
}
