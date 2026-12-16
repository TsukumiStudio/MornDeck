import type { Question, Tab } from '@api/types'
import { lang, tr } from './i18n'

export function tabTitle(t: Tab): string {
  return t.name || t.title || t.id
}

const parts = (path: string) => path.split(/[\\/]/).filter(Boolean)

export function folderOf(t: Tab): string {
  return parts(t.cwd ?? '').pop() ?? ''
}

export interface Group {
  key: string
  /** 見出し。出さないグループは null */
  label: string | null
  tabs: Tab[]
}

const byName = (a: Tab, b: Tab) =>
  tabTitle(a).localeCompare(tabTitle(b), undefined, { sensitivity: 'base', numeric: true })

function byFolder(a: string, b: string): number {
  const x = parts(a.toLowerCase())
  const y = parts(b.toLowerCase())
  for (let i = 0; i < Math.min(x.length, y.length); i++)
    if (x[i] !== y[i]) return x[i]! < y[i]! ? -1 : 1
  return x.length - y.length
}

/** 最後のフォルダ名。ほかと同じなら、区別できるまで親の名前を前に足す */
function labels(keys: string[]): string[] {
  const all = keys.map(parts)
  const tail = (p: string[], d: number) => p.slice(-d).join('/')
  return keys.map((k, i) => {
    const p = all[i]!
    for (let d = 1; d <= p.length; d++)
      if (all.every((o, j) => j === i || tail(o, d) !== tail(p, d))) return tail(p, d)
    return p.join('/') || k || '?'
  })
}

/**
 * mdeck のサイドバーと同じ並び。1 つだけのフォルダのタブを名前の順で先に、
 * そのあと 2 つ以上のフォルダを階層の順に見出しを付けて、中は名前の順
 */
export function groupTabs(tabs: Tab[]): Group[] {
  const map = new Map<string, Tab[]>()
  for (const t of tabs) {
    const g = t.group && t.group !== '?' ? t.group : t.cwd || ''
    map.set(g, [...(map.get(g) ?? []), t])
  }
  const singles = [...map.values()].filter((l) => l.length === 1).flat()
  const multi = [...map].filter(([, l]) => l.length > 1).sort(([a], [b]) => byFolder(a, b))
  const names = labels(multi.map(([k]) => k))
  const groups: Group[] = multi.map(([key, l], i) => ({
    key,
    label: names[i]!,
    tabs: l.sort(byName),
  }))
  // 分けるものが無ければ見出しは要らない
  if (groups.length === 1 && !singles.length) return [{ ...groups[0]!, label: null }]
  if (singles.length) groups.unshift({ key: '', label: null, tabs: singles.sort(byName) })
  return groups
}

/** 一覧に出す 1 行。Markdown の記号を外し、表はセルを空白でつなぐ */
export function previewOf(t: Tab): string {
  if (t.state === 'working') return tr('previewWorking')
  if (t.state === 'waiting' || t.state === 'blocked') return tr('previewWaiting')
  if (!t.last) return folderOf(t)
  const text = String(t.last.text ?? '')
    .slice(0, 400)
    .replace(/^\s*\|?[\s:|-]*-[\s:|-]*\|?\s*$/gm, '')
    .replace(/```[^\n]*|[*`|]|^#+\s*/gm, '')
    .replace(/\s+/g, ' ')
    .trim()
  return t.last.role === 'user' ? tr('you', { text }) : text
}

export function questionText(q: Question | string | null | undefined): {
  title: string
  detail: string
} {
  if (!q) return { title: '', detail: '' }
  if (typeof q === 'string') return { title: q, detail: '' }
  const first = q.input?.questions?.[0]
  if (first) return { title: first.question || first.header || '', detail: '' }
  if (q.prompt) return { title: q.prompt, detail: (q.details ?? []).join('\n') }
  if (q.tool === 'request_user_input') return { title: q.message || '', detail: '' }
  if (q.tool) {
    const i = q.input ?? {}
    const detail = i['command'] || i['file_path'] || i['plan'] || i['url'] || i['description'] || ''
    return { title: tr('allowTool', { tool: q.tool }), detail: String(detail) }
  }
  return { title: q.message ?? '', detail: '' }
}

const time = new Intl.DateTimeFormat(lang, { hour: '2-digit', minute: '2-digit' })
const date = new Intl.DateTimeFormat(lang, { month: 'short', day: 'numeric' })
const day = new Intl.DateTimeFormat(lang, { weekday: 'short', month: 'short', day: 'numeric' })
const today = (d: Date) => d.toDateString() === new Date().toDateString()

export const clock = (sec: number) => time.format(new Date(sec * 1000))
export function shortTime(sec?: number | null): string {
  if (!sec) return ''
  const d = new Date(sec * 1000)
  return (today(d) ? time : date).format(d)
}
export function dayName(sec: number): string {
  const d = new Date(sec * 1000)
  return today(d) ? tr('today') : day.format(d)
}
