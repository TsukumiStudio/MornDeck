export function tabTitle(t) {
  return t.name || t.title || t.id
}

export function tabModel(t) {
  return t.model && t.effort ? `${t.model}(${t.effort})` : t.model
}

// 作業を続けたまま質問できる。要確認の表示だけを変え、送信方法や実行順は変えない。
export function tabState(t) {
  if (t.question_at && t.state === 'working') return 'waiting'
  return t.state ?? (t.busy ? 'working' : null)
}

export function elapsedTime(since, now = Date.now() / 1000) {
  const seconds = Math.max(0, Math.floor(now - since))
  const minutes = Math.floor(seconds / 60)
  const pad = n => String(n).padStart(2, '0')
  const prefix = minutes < 60 ? minutes : Math.floor(minutes / 60) + ':' + pad(minutes % 60)
  return prefix + ':' + pad(seconds % 60)
}

const parts = (path) => path.split(/[\\/]/).filter(Boolean)

export function folderOf(t) {
  return parts(t.cwd ?? '').pop() ?? ''
}

const byName = (a, b) =>
  tabTitle(a).localeCompare(tabTitle(b), undefined, { sensitivity: 'base', numeric: true })

function byFolder(a, b) {
  const x = parts(a.toLowerCase())
  const y = parts(b.toLowerCase())
  for (let i = 0; i < Math.min(x.length, y.length); i++)
    if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1
  return x.length - y.length
}

/** 最後のフォルダ名。ほかと同じなら、区別できるまで親の名前を前に足す */
function labels(keys) {
  const all = keys.map(parts)
  const tail = (p, d) => p.slice(-d).join('/')
  return keys.map((k, i) => {
    const p = all[i]
    for (let d = 1; d <= p.length; d++)
      if (all.every((o, j) => j === i || tail(o, d) !== tail(p, d))) return tail(p, d)
    return p.join('/') || k || '?'
  })
}

const orderKey = 'morndeck.tabOrder'

export function loadTabOrder(fallback = 'name') {
  const saved = localStorage.getItem(orderKey)
  return saved === 'execution' || saved === 'name' ? saved : fallback
}

export function saveTabOrder(order) {
  localStorage.setItem(orderKey, order)
}

const running = (t) => Number(t.busy || t.state === 'working')
const byExecution = (a, b) => running(b) - running(a) || (b.last_used ?? 0) - (a.last_used ?? 0)

// last_used は閲覧でも進むので、更新記録がない旧版のタブにだけ使う。
export function tabTime(t) {
  return Math.max(t.updated_at ?? 0, t.question_at ?? 0, t.last?.time ?? 0) || t.last_used || 0
}

export function newestTabs(tabs) {
  return [...tabs].sort((a, b) => tabTime(b) - tabTime(a) || byName(a, b))
}

export function webGroups(tabs, order = 'recent') {
  if (order === 'recent') return [{ key: '', label: null, tabs: newestTabs(tabs) }]
  const map = new Map()
  for (const t of tabs) {
    const g = t.group && t.group !== '?' ? t.group : t.cwd || ''
    if (!map.has(g)) map.set(g, [])
    map.get(g).push(t)
  }

  const execution = order === 'execution'
  const compare = execution ? (a, b) => byExecution(a, b) || byName(a, b) : byName
  const singles = [...map.values()]
    .filter((l) => l.length === 1)
    .flat()
    .sort(compare)
  const multi = [...map].filter(([, l]) => l.length > 1).sort(([a], [b]) => byFolder(a, b))
  const names = labels(multi.map(([k]) => k))
  const groups = multi.map(([key, l], i) => ({
    key,
    label: names[i],
    tabs: l.sort(compare),
  }))
  // 分けるものが無ければ見出しは要らない
  if (groups.length === 1 && !singles.length) return [{ ...groups[0], label: null }]
  if (!execution) {
    if (singles.length) groups.unshift({ key: '', label: null, tabs: singles })
    return groups
  }
  // 実行順はフォルダの先頭タブと単独のタブを比較する。同順位は元の名前順を保つ。
  const loose = singles.map((t) => ({ key: t.id, label: null, tabs: [t] }))
  return [...loose, ...groups].sort((a, b) => byExecution(a.tabs[0], b.tabs[0]))
}
