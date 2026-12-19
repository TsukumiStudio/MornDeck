import type { Question, Tab } from '@api/types'
import { folderOf } from '../../../../tab-list.js'
import { lang, tr } from './i18n'

export { folderOf, groupTabs, tabTitle } from '../../../../tab-list.js'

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
