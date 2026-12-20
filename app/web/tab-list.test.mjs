import test from 'node:test'
import assert from 'node:assert/strict'
import { elapsedTime, tabModel, tabState, tabTime, webGroups } from './tab-list.js'

test('経過時間は分秒で表示し、1時間から時も添える', () => {
  assert.equal(elapsedTime(100, 99), '0:00')
  assert.equal(elapsedTime(100, 165.9), '1:05')
  assert.equal(elapsedTime(100, 3699), '59:59')
  assert.equal(elapsedTime(100, 3700), '1:00:00')
  assert.equal(elapsedTime(100, 90162), '25:01:02')
})

test('モデル名に取得できた effort を省略せず添える', () => {
  const model = 'gpt-6.3-astra'
  assert.equal(tabModel({ model, effort: 'xhigh' }), 'gpt-6.3-astra(xhigh)')
  assert.equal(tabModel({ model, effort: null }), model)
  assert.equal(tabModel({ model: null, effort: 'high' }), null)
})

test('未読も選んだ順に並べ、既読にしても移動しない', () => {
  const tabs = [
    { id: 'a', group: 'A', last: { time: 10 }, last_used: 80 },
    { id: 'b', group: 'A', last: { time: 30 }, unread: true },
    { id: 'c', group: 'C', last_used: 40, unread: true },
    { id: 'd', group: 'D', last_used: 60, busy: true },
  ]
  const rows = order => webGroups(tabs, order).flatMap(g => g.tabs.map(t => t.id))
  assert.deepEqual(rows(), ['d', 'c', 'b', 'a'])
  assert.deepEqual(rows('name'), ['c', 'd', 'a', 'b'])
  assert.deepEqual(rows('execution'), ['d', 'a', 'b', 'c'])
  tabs[2].unread = false
  assert.deepEqual(rows(), ['d', 'c', 'b', 'a'])
  assert.deepEqual(tabs.map(t => t.id), ['a', 'b', 'c', 'd'])
})

test('作業中は前の返事より新しい依頼や反応を使い、閲覧だけでは新着にしない', () => {
  const task = { id: 'a', state: 'working', last: { time: 10 }, updated_at: 30, last_used: 50 }
  const other = { id: 'b', last: { time: 20 } }
  const first = () => webGroups([other, task])[0].tabs[0]
  assert.equal(tabTime(task), 30)
  assert.equal(first(), task)
  assert.equal(tabTime({ ...task, question_at: 25 }), 30)
  assert.equal(tabTime({ ...task, last: { time: 40 } }), 40)
  assert.equal(tabTime({ ...task, last: null }), 30)
})

test('作業中の質問は要確認に表示し、新着順では質問の時刻を使う', () => {
  const task = { id: 'a', state: 'working', last: { time: 1 }, question_at: 3 }
  const other = { id: 'b', last: { time: 2 } }
  const first = () => webGroups([other, task])[0].tabs[0]
  assert.equal(tabState(task), 'waiting')
  assert.equal(task.state, 'working')
  assert.equal(first(), task)
  delete task.question_at
  assert.equal(tabState(task), 'working')
  assert.equal(first(), other)
})
