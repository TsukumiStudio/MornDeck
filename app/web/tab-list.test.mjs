import test from 'node:test'
import assert from 'node:assert/strict'
import { tabModel, tabState, tabTime, webGroups } from './tab-list.js'

test('モデル名に取得できた effort を省略せず添える', () => {
  const model = 'gpt-6.3-astra'
  assert.equal(tabModel({ model, effort: 'xhigh' }), 'gpt-6.3-astra(xhigh)')
  assert.equal(tabModel({ model, effort: null }), model)
  assert.equal(tabModel({ model: null, effort: 'high' }), null)
})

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

test('作業中は前の返事より新しい依頼や反応を使い、閲覧だけでは新着にしない', () => {
  const task = { id: 'a', state: 'working', last: { time: 10 }, updated_at: 30, last_used: 50 }
  const other = { id: 'b', last: { time: 20 } }
  const first = () => webGroups([other, task], null)[0].tabs[0]
  assert.equal(tabTime(task), 30)
  assert.equal(first(), task)
  assert.equal(tabTime({ ...task, question_at: 25 }), 30)
  assert.equal(tabTime({ ...task, last: { time: 40 } }), 40)
  assert.equal(tabTime({ ...task, last: null }), 30)
})

test('作業中の質問は要確認に表示し、新着順では質問の時刻を使う', () => {
  const task = { id: 'a', state: 'working', last: { time: 1 }, question_at: 3 }
  const other = { id: 'b', last: { time: 2 } }
  const first = () => webGroups([other, task], null)[0].tabs[0]
  assert.equal(tabState(task), 'waiting')
  assert.equal(task.state, 'working')
  assert.equal(first(), task)
  delete task.question_at
  assert.equal(tabState(task), 'working')
  assert.equal(first(), other)
})
