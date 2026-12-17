import { Agent, buildConnector, fetch as request } from 'undici'
import { TLSSocket } from 'node:tls'

export function localRoute(raw: string) {
  const fragment = new URLSearchParams(raw.split('#')[1])
  const host = fragment.get('lan'),
    pin = fragment.get('pin'),
    token = fragment.get('token')
  if (
    !host ||
    !/^[a-z0-9.-]+:8766$/i.test(host) ||
    !pin ||
    !/^[a-f0-9]{64}$/.test(pin) ||
    !token ||
    !/^[a-f0-9]{64}$/i.test(token)
  )
    return null
  const base = 'https://' + host.toLowerCase() + '/mdeck'
  // HTTP の書き込みを許す前に QR と同じ証明書かを確認する。共有セッションは使わない。
  const dial = buildConnector({
    // 同じ Mac の .local はループバックを先に返すことがある。次の候補も試す。
    autoSelectFamily: true,
    rejectUnauthorized: false,
    maxCachedSessions: 0,
    timeout: 3500,
  })
  const dispatcher = new Agent({
    connect(options, done) {
      dial(options, (error, socket) => {
        if (error) return done(error, null)
        if (
          !(socket instanceof TLSSocket) ||
          socket.getPeerCertificate().fingerprint256?.replaceAll(':', '').toLowerCase() !== pin
        ) {
          socket.destroy()
          return done(
            Object.assign(new Error('Unexpected LAN certificate'), { code: 'CERT_MISMATCH' }),
            null,
          )
        }
        done(null, socket)
      })
    },
  })
  return {
    base,
    close: () => dispatcher.destroy(),
    fetch: (path: string, init: RequestInit) =>
      request(base + path, {
        ...init,
        headers: { ...init.headers, Authorization: 'Bearer ' + token },
        dispatcher,
        redirect: 'error',
      } as Parameters<typeof request>[1]),
  }
}
