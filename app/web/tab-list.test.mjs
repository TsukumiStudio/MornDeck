import test from 'node:test'
import assert from 'node:assert/strict'
import { webGroups } from './tab-list.js'

test('未読はフォルダをまたいで新着順。開いたタブは既読の並びに戻す', () => {
  const tabs = [
    { id: 'a', group: 'A', last: { time: 10 }, last_used: 80 },
    { id: 'b', group: 'A', last: { time: 30 }, unread: true },
    { id: 'c', group: 'C', last_used: 40, unread: true },
    { id: 'd', group: 'D', last_used: 60, busy: true },
  ]
  const rows = (current, order) => webGroups(tabs, current, order).flatMap(g => g.tabs.map(t => t.id))
  assert.deepEqual(rows(null), ['c', 'b', 'd', 'a'])
  assert.deepEqual(rows('c'), ['b', 'd', 'c', 'a'])
  assert.deepEqual(rows(null, 'name'), ['c', 'b', 'a', 'd'])
  assert.deepEqual(rows(null, 'execution'), ['c', 'b', 'd', 'a'])
  assert.deepEqual(tabs.map(t => t.id), ['a', 'b', 'c', 'd'])
})
