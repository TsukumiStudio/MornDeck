import { type FunctionalComponent, h, type VNodeChild } from 'vue'

/** 返事に出る Markdown の一部だけを描く。HTML は文字のまま、リンクは http(s) だけ */
const INLINE =
  /(`[^`\n]+`)|\*\*([^*\n]+)\*\*|\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)|(https?:\/\/[^\s<>()]+[^\s<>().,;:!?'"、。）」])/g

function inline(text: string): VNodeChild[] {
  const out: VNodeChild[] = []
  let at = 0
  for (const m of text.matchAll(INLINE)) {
    if (m.index > at) out.push(text.slice(at, m.index))
    const [, code, bold, label, href, url] = m
    if (code) out.push(h('code', code.slice(1, -1)))
    else if (bold) out.push(h('strong', inline(bold)))
    else out.push(h('a', { href: href ?? url, target: '_blank', rel: 'noreferrer' }, label ?? url))
    at = m.index + m[0].length
  }
  if (at < text.length) out.push(text.slice(at))
  return out
}

const FENCE = /^\s*```/
const ITEM = /^(\s*)(?:[-*•]|(\d+)[.)])\s+(.*)$/
const ROW = /^\s*\|.*\|\s*$/
const cells = (l: string) =>
  l
    .trim()
    .replace(/^\||\|$/g, '')
    .split('|')
    .map((c) => c.trim())

/** 字下げの深いものを入れ子にした箇条書き。読んだ次の行の番号も返す */
function list(lines: string[], from: number): [VNodeChild, number] {
  const first = lines[from]!.match(ITEM)!
  const depth = first[1]!.length
  const ordered = !!first[2]
  const items: VNodeChild[][] = []
  let i = from
  while (i < lines.length) {
    const m = lines[i]!.match(ITEM)
    if (!m || m[1]!.length < depth) break
    if (m[1]!.length > depth && items.length) {
      const [inner, next] = list(lines, i)
      items[items.length - 1]!.push(inner)
      i = next
      continue
    }
    if (!!m[2] !== ordered) break
    items.push(inline(m[3]!))
    i++
  }
  const start = ordered ? Number(first[2]) : 1
  return [
    h(
      ordered ? 'ol' : 'ul',
      start > 1 ? { start } : {},
      items.map((c) => h('li', c)),
    ),
    i,
  ]
}

export function render(src: string): VNodeChild[] {
  const out: VNodeChild[] = []
  const lines = src.replace(/\r\n/g, '\n').split('\n')
  let para: string[] = []
  const flush = () => {
    if (para.length)
      out.push(
        h(
          'p',
          para.flatMap((l, k) => (k ? [h('br'), ...inline(l)] : inline(l))),
        ),
      )
    para = []
  }
  let i = 0
  while (i < lines.length) {
    const line = lines[i]!
    const head = line.match(/^(#{1,6})\s+(.*)$/)
    if (FENCE.test(line)) {
      flush()
      const body: string[] = []
      for (i++; i < lines.length && !FENCE.test(lines[i]!); i++) body.push(lines[i]!)
      i++
      out.push(h('pre', { tabindex: 0 }, h('code', body.join('\n'))))
    } else if (head) {
      flush()
      out.push(h(head[1]!.length <= 2 ? 'h3' : 'h4', inline(head[2]!)))
      i++
    } else if (ROW.test(line) && /^\s*\|[\s:|-]+\|\s*$/.test(lines[i + 1] ?? '')) {
      flush()
      const rows = [
        h(
          'tr',
          cells(line).map((c) => h('th', inline(c))),
        ),
      ]
      for (i += 2; i < lines.length && ROW.test(lines[i]!); i++)
        rows.push(
          h(
            'tr',
            cells(lines[i]!).map((c) => h('td', inline(c))),
          ),
        )
      out.push(h('div', { class: 'table' }, h('table', rows)))
    } else if (ITEM.test(line)) {
      flush()
      const [node, next] = list(lines, i)
      out.push(node)
      i = next
    } else {
      if (line.trim()) para.push(line)
      else flush()
      i++
    }
  }
  flush()
  return out
}

export const MarkdownText: FunctionalComponent<{ text: string }> = (props) => render(props.text)
MarkdownText.props = ['text']
