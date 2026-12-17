import { expect, test } from 'vitest'
import { execFileSync } from 'node:child_process'
import { X509Certificate } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { createServer } from 'node:https'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { localRoute } from '../src/main/lan'

test('LAN の証明書が一致したときだけ認証付きの HTTP を送る', async () => {
  const dir = mkdtempSync(join(tmpdir(), 'mdeck-test-'))
  const key = join(dir, 'key')
  try {
    const cert = execFileSync(
      'openssl',
      [
        'req',
        '-new',
        '-x509',
        '-newkey',
        'rsa:2048',
        '-nodes',
        '-subj',
        '/CN=localhost',
        '-keyout',
        key,
      ],
      { stdio: ['ignore', 'pipe', 'ignore'] },
    )
    const pin = new X509Certificate(cert).fingerprint256.replaceAll(':', '').toLowerCase()
    const link =
      'https://127.0.0.1:8766/mdeck/#token=' + 'b'.repeat(64) + '&lan=127.0.0.1:8766&pin='
    expect(localRoute(link)).toBeNull()
    let received = 0
    const server = createServer({ cert, key: readFileSync(key) }, (req, res) => {
      received++
      res.end(req.headers.authorization === 'Bearer ' + 'b'.repeat(64) ? 'ok' : 'bad')
    })
    await new Promise<void>((resolve, reject) =>
      server.once('error', reject).listen(8766, '127.0.0.1', resolve),
    )
    const bad = localRoute(link + '0'.repeat(64))!
    const good = localRoute(link + pin)!
    const named = localRoute(link.replaceAll('127.0.0.1', 'localhost') + pin)!
    try {
      await expect(bad.fetch('/api/info', {})).rejects.toThrow()
      expect(received).toBe(0)
      expect(await (await good.fetch('/api/info', {})).text()).toBe('ok')
      // localhost が IPv6 も返す環境で IPv4 だけの待ち受けにつなぐ。
      expect(await (await named.fetch('/api/info', {})).text()).toBe('ok')
      expect(received).toBe(2)
    } finally {
      await Promise.all([bad.close(), good.close(), named.close()])
      server.close()
    }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
