/**
 * 利用者が入れた文字を、API の土台の URL (末尾の / 無し) にする。だめなら null。
 * `mdeck app` の出す URL のほか、https:// や /mdeck を省いたものも受ける。
 * トークン付きのリンク (iPhone 用) を貼られても、# から後ろは捨てる
 */
export function normalizeUrl(raw: string): string | null {
  const text = raw.trim()
  if (!text || /\s/.test(text)) return null
  let u: URL
  try {
    u = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : `https://${text}`)
  } catch {
    return null
  }
  const local = ['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname)
  // 平文で外へは出さない
  if (u.protocol !== 'https:' && !(u.protocol === 'http:' && local)) return null
  if (u.username || u.password || (!local && !u.hostname.includes('.'))) return null
  const path = u.pathname.replace(/\/+$/, '')
  return `${u.origin}${path || '/mdeck'}`
}
