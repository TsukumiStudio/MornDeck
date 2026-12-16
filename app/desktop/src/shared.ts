import type { DeckEvent } from '@api/types'

/** つながらなかった理由。文言は画面の側で決める */
export type ConnectError =
  | 'bad_url'
  | 'dns'
  | 'refused'
  | 'timeout'
  | 'tls'
  | 'down'
  | 'not_morndeck'
  | 'old_server'
  | 'old_app'
  | 'not_owner'
  | 'no_identity'
  | 'funnel'
  | 'wrong_host'
  | 'unknown'

export type ConnectResult =
  { ok: true; url: string; version: string } | { ok: false; reason: ConnectError; detail?: string }

/** preload が window.morndeck に出すもの。画面はこれだけで外とやり取りする */
export interface Bridge {
  platform: string
  language: string
  /** 覚えている URL */
  notifications(change?: {
    field: 'notifyAsk' | 'notifyDone'
    value: boolean
  }): Promise<{ notifyAsk: boolean; notifyDone: boolean }>
  savedUrl(): Promise<string | null>
  connect(url: string): Promise<ConnectResult>
  disconnect(): Promise<void>
  /** MornDeck の API。body があれば POST */
  call(path: string, body?: unknown): Promise<unknown>
  onEvent(f: (e: DeckEvent) => void): void
  onUpdateProgress(f: (text: string) => void): void
  onOnline(f: (online: boolean) => void): void
  /** 通知を押した・メニューを選んだ */
  onCommand(f: (c: Command) => void): void
}

export type Command = { type: 'open'; tab: string } | { type: 'new-tab' | 'search' | 'settings' }
