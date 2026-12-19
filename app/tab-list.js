export function tabTitle(t) {
  return t.name || t.title || t.id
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

/**
 * mdeck のサイドバーと同じ並び。1 つだけのフォルダのタブを名前の順で先に、
 * そのあと 2 つ以上のフォルダを階層の順に見出しを付けて、中は名前の順
 */
export function groupTabs(tabs) {
  const map = new Map()
  for (const t of tabs) {
    const g = t.group && t.group !== '?' ? t.group : t.cwd || ''
    if (!map.has(g)) map.set(g, [])
    map.get(g).push(t)
  }
  const singles = [...map.values()].filter((l) => l.length === 1).flat()
  const multi = [...map].filter(([, l]) => l.length > 1).sort(([a], [b]) => byFolder(a, b))
  const names = labels(multi.map(([k]) => k))
  const groups = multi.map(([key, l], i) => ({
    key,
    label: names[i],
    tabs: l.sort(byName),
  }))
  // 分けるものが無ければ見出しは要らない
  if (groups.length === 1 && !singles.length) return [{ ...groups[0], label: null }]
  if (singles.length) groups.unshift({ key: '', label: null, tabs: singles.sort(byName) })
  return groups
}
