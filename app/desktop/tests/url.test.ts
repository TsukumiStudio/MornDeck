import { expect, test } from 'vitest'
import { normalizeUrl } from '../src/main/url'

test('mdeck app の URL を、省いたものや余分の付いたものでも受ける', () => {
  const want = 'https://mac.tail.ts.net/mdeck'
  for (const raw of [
    want,
    `${want}/`,
    `  ${want}\n`,
    'mac.tail.ts.net/mdeck',
    'mac.tail.ts.net',
    'https://MAC.tail.ts.net',
    `${want}/#token=abc`,
    `${want}?tab=x`,
  ])
    expect(normalizeUrl(raw), raw).toBe(want)
  expect(normalizeUrl('https://mac.tail.ts.net:8443/x/')).toBe('https://mac.tail.ts.net:8443/x')
})

test('平文で外へ出るものや、URL でないものは断る', () => {
  for (const raw of [
    '',
    'mac',
    'two words.example',
    'http://mac.tail.ts.net/mdeck',
    'file:///etc/passwd',
    'javascript:alert(1)',
    'https://user:pw@mac.tail.ts.net',
  ])
    expect(normalizeUrl(raw), raw).toBeNull()
  expect(normalizeUrl('http://127.0.0.1:9000')).toBe('http://127.0.0.1:9000/mdeck')
})
