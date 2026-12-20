// MornDeck が出す HTTP の API の型。説明は README.md。変えるときは backend/src/web.rs と一緒に変える

export type TabState =
  | 'starting'
  | 'blocked'
  | 'idle'
  | 'working'
  | 'waiting'
  | 'done'
  | 'auth_required'

export interface Tab {
  id: string
  name?: string | null
  title?: string | null
  agent?: string | null
  /** シェルだけのタブは null */
  state?: TabState | null
  owner?: string | null
  cwd?: string | null
  /** 同じ見出しにまとめるフォルダ (git ならリポジトリのいちばん上) */
  group?: string | null
  /** 作業中のエージェント、またはコマンドを実行中のシェル */
  busy?: boolean
  /** 入力や API からの閲覧を含む最終利用時刻 (Unix 秒) */
  last_used?: number | null
  /** 作成・依頼・エージェントの反応のうち最新の時刻 (Unix 秒)。閲覧では変わらない */
  updated_at?: number | null
  /** 現在の作業の開始時刻 (Unix 秒) */
  working_since?: number | null
  auto_yes?: boolean
  unread?: boolean
  model?: string | null
  effort?: string | null
  /** 作業中に届き、まだ返信していない Codex の質問の時刻 (Unix 秒) */
  question_at?: number
  last?: Message | null
}

export type Usage = { name: string } & (
  | { used: null }
  | { used: number; elapsed: number; pace: 'within' | 'ahead' | 'high'
      difference: string; left: string; resets_at: number; window: number }
)

export interface Tabs {
  tabs: Tab[]
  usage: Usage[] | null
}

export interface Message {
  /** unix 秒 */
  time: number
  role: 'user' | 'agent'
  kind?: 'send' | 'choose' | 'shell' | 'question' | 'notice'
  /** 返信候補。端末の選択肢とは独立している */
  suggestions?: string[]
  text?: string | null
  question?: Question | string | null
  source?: 'app' | 'terminal' | 'api' | 'transcript'
}

/** 中身はエージェントと経路で違う (フックの tool と input、画面から読んだ prompt と details) */
export interface Question {
  tool?: string
  input?: Record<string, unknown> & { questions?: { question?: string; header?: string }[] }
  prompt?: string
  details?: string[]
  message?: string
}

export interface Option {
  n: number
  label: string
  selected?: boolean
}

export interface ApiError {
  code: string
  message: string
}

export type Reply<T> = ({ ok: true } & T) | { ok: false; error: ApiError }

export interface Info {
  name: string
  version: string
  /** 前の画面が使えなくなる変え方をしたときに上がる番号 */
  api: number
}

export interface Chat {
  tab?: Tab | null
  state?: TabState | null
  question?: Question | string | null
  options?: Option[] | null
  messages: Message[]
}

export interface Folders {
  folders: string[]
  home?: string | null
}

/** `GET /api/events` の 1 行 */
export interface DeckEvent {
  question?: Question
  tabs?: string[]
  event: 'hello' | 'state' | 'choices' | string
  state?: TabState
  tab?: Tab
}

/** アプリから開いたタブの owner */
export const APP_OWNER = 'morndeck-app'
/** このアプリが話せる API の番号 */
export const API_VERSION = 2
