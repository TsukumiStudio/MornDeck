// @vitest-environment jsdom
import type { Tab } from '@api/types'
import { mount } from '@vue/test-utils'
import { expect, test } from 'vitest'
import { h } from 'vue'
import { loadTabOrder, saveTabOrder } from '../../tab-list.js'
import { MarkdownText } from '../src/renderer/src/markdown'
import { groupTabs, previewOf, questionText } from '../src/renderer/src/tabs'

const tab = (id: string, group: string, x: Partial<Tab> = {}): Tab => ({
  id,
  name: id,
  group,
  ...x,
})
const md = (text: string) =>
  mount({ render: () => h('div', h(MarkdownText, { text })) }).element.innerHTML

test('mdeck のサイドバーと同じ並びにする', () => {
  const g = groupTabs([
    tab('zeta', '/w/z'),
    tab('b10', '/w/a/app'),
    tab('b2', '/w/a/app'),
    tab('alpha', '/w/q'),
    tab('y1', '/w/b/app'),
    tab('y2', '/w/b/app'),
  ])
  expect(g.map((x) => [x.label, x.tabs.map((t) => t.id)])).toEqual([
    [null, ['alpha', 'zeta']],
    ['a/app', ['b2', 'b10']],
    ['b/app', ['y1', 'y2']],
  ])
  expect(groupTabs([tab('a', '/x'), tab('b', '/x')])[0]!.label).toBeNull()
  expect(groupTabs([])).toEqual([])
})

test('実行中の先頭タブでフォルダを並べ、同じ状態では新しい順、同時刻は名前順にする', () => {
  const source = [
    tab('a', 'A', { last_used: 90 }),
    tab('b', 'A', { state: 'working', last_used: 30 }),
    tab('c', 'B', { last_used: 50 }),
    tab('d', 'B', { state: null, busy: true, last_used: 40 }),
    tab('e', 'E'),
    tab('g', 'G', { last_used: 80 }),
    tab('f', 'F', { state: 'waiting', last_used: 80 }),
  ]
  const ordered = () => groupTabs(source, 'execution')
  expect(ordered().map((g) => [g.label, g.tabs.map((t) => t.id).join('')])).toEqual([
    ['B', 'dc'],
    ['A', 'ba'],
    [null, 'f'],
    [null, 'g'],
    [null, 'e'],
  ])
  source[3]!.busy = false
  expect(
    ordered()
      .flatMap((g) => g.tabs.map((t) => t.id))
      .join(''),
  ).toBe('bafgcde')
  expect(
    groupTabs(source)
      .flatMap((g) => g.tabs.map((t) => t.id))
      .join(''),
  ).toBe('efgabcd')
})

test('並び順を端末に保存し、知らない設定は名前順に戻す', () => {
  localStorage.setItem('morndeck.tabOrder', 'unknown')
  expect(loadTabOrder()).toBe('name')
  saveTabOrder('execution')
  expect(loadTabOrder()).toBe('execution')
  saveTabOrder('name')
  expect(loadTabOrder()).toBe('name')
  localStorage.removeItem('morndeck.tabOrder')
})

test('返事の HTML は文字のまま、リンクは http だけ', () => {
  const html = md(
    '<img src=x onerror=alert(1)> [x](javascript:alert(1)) **b** `c` https://a.example/b.',
  )
  expect(html).not.toContain('<img')
  expect(html).not.toContain('href="javascript')
  expect(html).toContain('<strong>b</strong>')
  expect(html).toContain('<code>c</code>')
  expect(html).toContain('href="https://a.example/b"')
})

test('見出し・入れ子の箇条書き・表・コードを描く', () => {
  const html = md(
    '## T\n- a\n  - b\n- c\n\n3. x\n4. y\n\n| h | i |\n|---|---|\n| 1 | 2 |\n\n```js\n<b>\n```',
  )
  expect(html).toContain('<h3>T</h3>')
  expect(html).toContain('<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>')
  expect(html).toContain('<ol start="3"><li>x</li><li>y</li></ol>')
  expect(html).toContain('<td>2</td>')
  expect(html).toContain('&lt;b&gt;')
  // 閉じていないコードや壊れた表でも止まらない
  expect(md('```\nx')).toContain('x')
  expect(md('| a |\nb')).toContain('b')
})

test('一覧の 1 行と質問の文', () => {
  expect(
    previewOf(tab('a', '', { last: { time: 1, role: 'agent', text: '# **Hi**\n|a|b|\n|--|--|' } })),
  ).toBe('Hi ab')
  expect(questionText({ tool: 'Bash', input: { command: 'ls' } })).toEqual({
    title: 'Allow Bash?',
    detail: 'ls',
  })
  expect(
    questionText({ tool: 'AskUserQuestion', input: { questions: [{ question: 'Q?' }] } }).title,
  ).toBe('Q?')
  expect(questionText(null)).toEqual({ title: '', detail: '' })
})
