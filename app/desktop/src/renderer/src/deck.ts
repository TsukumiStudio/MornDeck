import type { Chat, Folders, Reply, Tab, TabState } from '@api/types'
import { reactive, ref } from 'vue'
import type { Command, ConnectResult } from '../../shared'

/** つないでいる MornDeck の状態。画面のどこからも同じものを見る */
export const tabs = ref<Tab[]>([])
export const loaded = ref(false)
export const online = ref(true)
export const chat = ref<(Chat & { id: string; force: boolean }) | null>(null)
export const chatError = ref('')
/** 書きかけの文。タブを切り替えても残す */
export const drafts = reactive<Record<string, string>>({})

/**
 * 止めた (Esc) タブ。claude は中断でフックを送らず、サーバーは作業中のままにするので、次の知らせまで待機として扱う。
 * その間の send は force を付ける (端末で打つのと同じ)
 */
const stopped = new Set<string>()
let current: string | null = null

const shown = (id: string, state: TabState | null | undefined) =>
  stopped.has(id) && state === 'working' ? 'idle' : state

const call = <T>(path: string, body?: unknown) =>
  window.morndeck.call(path, body) as Promise<Reply<T>>

export async function connect(url: string): Promise<ConnectResult> {
  const r = await window.morndeck.connect(url)
  if (r.ok) {
    tabs.value = []
    loaded.value = false
    online.value = true
    stopped.clear()
    await loadTabs()
  }
  return r
}

export async function loadTabs(): Promise<void> {
  const v = await call<{ tabs: Tab[] }>('/api/tabs')
  if (!v.ok) return
  tabs.value = v.tabs.map((t) => ({
    ...t,
    state: shown(t.id, t.state),
    busy: !stopped.has(t.id) && t.busy,
  }))
  loaded.value = true
}

export function openChat(id: string | null): void {
  current = id
  chat.value = null
  chatError.value = ''
  if (id) void loadChat()
}

/** 会話を読むとタブは既読になるので、見ていない間は読まない */
let issued = 0
let rendered = 0
export async function loadChat(): Promise<void> {
  const id = current
  if (!id || document.hidden) return
  const turn = ++issued
  const v = await call<Chat>(`/api/chat?tab=${encodeURIComponent(id)}`)
  if (id !== current || turn < rendered) return
  rendered = turn
  if (!v.ok) {
    if (v.error.code === 'no_such_tab') chat.value = null
    chatError.value = v.error.code
    return
  }
  chatError.value = ''
  let state = shown(id, v.state)
  // 確認で No を選んだ後など。サーバーは確認待ちのままにするので、選択肢が画面に無ければ送れるようにする
  const force = stopped.has(id) || (state === 'waiting' && !v.options?.length)
  if (force && state === 'waiting') state = 'idle'
  chat.value = { ...v, id, state, force }
  const t = tabs.value.find((t) => t.id === id)
  if (t) Object.assign(t, v.tab, { state, busy: !stopped.has(id) && v.tab?.busy, unread: false })
}

let timer: ReturnType<typeof setTimeout> | undefined
let withChat = false
function refreshSoon(chatToo: boolean): void {
  withChat ||= chatToo
  // 続けて届く知らせは 1 回にまとめる
  timer ??= setTimeout(() => {
    timer = undefined
    void loadTabs()
    if (withChat) void loadChat()
    withChat = false
  }, 150)
}

/** No を選んだときなどは画面が変わっても知らせが来ない。少し後に読み直す */
function settle(id: string): void {
  for (const ms of [1500, 4000]) setTimeout(() => current === id && void loadChat(), ms)
}

async function act(path: string, id: string, body: object): Promise<string | null> {
  const v = await call<object>(path, { tab: id, ...body })
  await loadChat()
  settle(id)
  return v.ok ? null : v.error.message || v.error.code
}

/** 下の操作は、失敗したときにその理由を返す */
export const send = (id: string, text: string) =>
  act('/api/send', id, {
    text,
    follow_up: chat.value?.state === 'working',
    force: !!chat.value?.force,
  })
export const choose = (id: string, n: number, label: string, question: string) =>
  act('/api/choose', id, { n, label, question })
export const answer = (id: string, text: string, question: string, decline: boolean) =>
  act('/api/answer', id, { text, question, decline })

export async function interrupt(id: string): Promise<void> {
  const v = await call<object>('/api/interrupt', { tab: id })
  if (v.ok) stopped.add(id)
  refreshSoon(true)
}

export const folders = () => call<Folders>('/api/folders')
export async function openTab(body: object): Promise<Reply<{ tab?: Tab }>> {
  const v = await call<{ tab?: Tab }>('/api/open', body)
  if (v.ok) await loadTabs()
  return v
}
export async function updateTab(body: object): Promise<Reply<object>> {
  const v = await call<object>('/api/update', body)
  if (v.ok) await loadTabs()
  return v
}
export async function closeTab(id: string): Promise<Reply<object>> {
  const v = await call<object>('/api/close', { tab: id, confirm: id })
  if (v.ok) await loadTabs()
  return v
}

/** 起動のときに 1 回だけ呼ぶ */
export function start(onCommand: (c: Command) => void): void {
  let lastOutput = 0
  let trailing: ReturnType<typeof setTimeout> | undefined
  function output(): void {
    trailing = undefined
    lastOutput = Date.now()
    void loadChat()
  }
  // 出力が止まってから会話記録に書かれる場合や、スリープ中の切断も拾う。
  setInterval(() => {
    if (!document.hidden) refreshSoon(!!current)
  }, 10000)
  window.morndeck.onEvent((e) => {
    if (e.event === 'output') {
      if (current && e.tabs?.includes(current) && !document.hidden) {
        trailing ??= setTimeout(output, Math.max(0, lastOutput + 1000 - Date.now()))
      }
      return
    }
    if (e.event === 'state' && e.tab) stopped.delete(e.tab.id)
    refreshSoon(e.event === 'hello' || e.tab?.id === current)
  })
  window.morndeck.onOnline((v) => (online.value = v))
  window.morndeck.onCommand(onCommand)
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden) refreshSoon(true)
  })
}
