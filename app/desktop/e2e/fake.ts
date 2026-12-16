import type { Message, Tab } from '@api/types'
import { createServer, type ServerResponse } from 'node:http'
import type { AddressInfo } from 'node:net'

const now = Math.floor(Date.now() / 1000)
const tab = (id: string, name: string, group: string, x: Partial<Tab>): Tab => ({
  id,
  name,
  group: `/Users/me/git/${group}`,
  cwd: `/Users/me/git/${group}`,
  agent: 'claude',
  state: 'idle',
  model: 'opus-5-5',
  effort: 'medium',
  ...x,
})
const say = (
  ago: number,
  role: Message['role'],
  text: string,
  x: Partial<Message> = {},
): Message => ({
  time: now - ago,
  role,
  text,
  ...x,
})

/** 本物と同じ形で答える、見本の MornDeck */
export async function fakeDeck() {
  const tabs: Tab[] = [
    tab('t1', 'docs', 'handbook', {
      state: 'done',
      unread: true,
      last: say(900, 'agent', 'Fixed the 3 broken links in the install page.'),
    }),
    tab('t2', 'payments', 'shop', {
      state: 'waiting',
      owner: 'release-bot',
      last: say(60, 'agent', ''),
    }),
    tab('t3', 'search', 'shop', {
      state: 'working',
      agent: 'codex',
      model: 'gpt-6.3',
      last: say(30, 'user', 'Speed up the product search'),
    }),
    tab('t4', 'storefront', 'shop', {
      last: say(4000, 'agent', 'The header no longer jumps on load.'),
    }),
    tab('t5', 'logs', 'infra', { agent: null, state: null, model: null, effort: null }),
    tab('t6', 'deploy', 'infra', {
      state: 'waiting',
      last: say(90000, 'agent', 'Staging is on the new image.'),
    }),
  ]
  const chats: Record<string, Message[]> = {
    t2: [
      say(1500, 'user', 'Refunds over 100 dollars fail. Find out why and fix it.', {
        source: 'app',
      }),
      say(
        900,
        'agent',
        'The refund job reads the amount as **cents**, but large refunds arrive in dollars.\n\n| Amount | Before | After |\n| --- | --- | --- |\n| 40.00 | ok | ok |\n| 120.00 | rejected | ok |\n\n- Converted both paths in `refund.ts`\n- Added a test for each\n\n```ts\nconst cents = Math.round(amount * 100)\n```',
      ),
      say(120, 'user', 'Good. Run the tests, then push.', { source: 'terminal' }),
    ],
    t4: Array.from({ length: 40 }, (_, i) =>
      say(4000 - i * 10, i % 2 ? 'agent' : 'user', `Message ${i + 1}`),
    ),
  }
  const calls: { path: string; body: Record<string, unknown> }[] = []
  const streams = new Set<ServerResponse>()
  const push = (e: object) => streams.forEach((s) => s.write(`${JSON.stringify(e)}\n`))
  const find = (id: unknown) => tabs.find((t) => t.id === id)!

  const server = createServer((q, r) => {
    const url = new URL(q.url ?? '/', 'http://x')
    const path = url.pathname.replace(/^\/mdeck/, '')
    const reply = (v: object, status = 200) =>
      r.writeHead(status).end(JSON.stringify({ ok: status === 200, ...v }))
    if (q.headers.origin || q.headers['x-morndeck-app'] !== '1')
      return reply({ error: { code: 'app_only', message: 'no' } }, 403)
    if (path === '/api/events') {
      r.writeHead(200).write('{"event":"hello"}\n')
      streams.add(r)
      r.on('close', () => streams.delete(r))
      return
    }
    let raw = ''
    q.on('data', (d) => (raw += d))
    q.on('end', () => {
      const body = raw ? (JSON.parse(raw) as Record<string, unknown>) : {}
      if (raw) calls.push({ path, body })
      const t = find(url.searchParams.get('tab') ?? body['tab'])
      switch (path) {
        case '/api/settings':
          return reply({
            destinations: [
              { owner: 'work', host: 'https://example.org/…', id: 'abc123' },
              { owner: 'release-bot', host: 'https://example.org/…', id: 'abcdef' },
            ],
          })
        case '/api/info':
          return reply({ name: 'MornDeck', version: '0.6.0', api: 1 })
        case '/api/tabs':
          return reply({ tabs })
        case '/api/chat':
          t.unread = false
          if (t.id === 't6' && t.state === 'waiting')
            return reply({
              tab: t,
              state: t.state,
              messages: [],
              question: { tool: 'request_user_input', prompt: 'Which target?' },
              options: [
                { n: 1, label: 'Staging' },
                { n: 2, label: 'Production' },
              ],
            })
          return reply({
            tab: t,
            state: t.state,
            messages: chats[t.id] ?? [],
            ...(t.state === 'waiting'
              ? {
                  question: { tool: 'Bash', input: { command: 'git push origin main' } },
                  options: [
                    { n: 1, label: 'Yes' },
                    { n: 2, label: 'Yes, and do not ask again for git push' },
                    { n: 3, label: 'No' },
                  ],
                }
              : {}),
          })
        case '/api/choose':
          t.state = 'working'
          ;(chats[t.id] ??= []).push(
            say(0, 'user', String(body['label']), { kind: 'choose', question: 'Allow Bash?' }),
          )
          return reply({})
        case '/api/send':
          ;(chats[t.id] ??= []).push(say(0, 'user', String(body['text']), { source: 'app' }))
          t.state = 'working'
          setTimeout(() => {
            chats[t.id]!.push(say(0, 'agent', `echo: ${String(body['text'])}`))
            t.state = 'done'
            push({ event: 'state', state: 'done', tab: t })
          }, 300)
          return reply({})
        case '/api/folders':
          return reply({
            folders: ['/Users/me/git/shop', '/Users/me/git/infra'],
            home: '/Users/me',
          })
        case '/api/open': {
          const made = tab('t9', String(body['name'] || 'new'), 'shop', { owner: 'morndeck-app' })
          tabs.push(made)
          return reply({ tab: made })
        }
        case '/api/update':
          Object.assign(t, { name: body['name'], owner: body['owner'], auto_yes: body['auto_yes'] })
          return reply({ tab: t })
        case '/api/close':
          if (t.owner && t.owner !== 'morndeck-app' && body['confirm'] !== t.id)
            return reply({ error: { code: 'confirm', message: 'confirm' } }, 409)
          tabs.splice(tabs.indexOf(t), 1)
          return reply({})
        default:
          return reply({ error: { code: 'not_found', message: 'x' } }, 404)
      }
    })
  })
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
  const { port } = server.address() as AddressInfo
  return {
    url: `http://127.0.0.1:${port}/mdeck`,
    tabs,
    calls,
    push,
    output: (id: string, text: string) => {
      ;(chats[id] ??= []).push(say(0, 'agent', text))
      push({ event: 'output', tabs: [id] })
    },
    drop: () => server.closeAllConnections(),
    stop: () => {
      server.closeAllConnections()
      server.close()
    },
  }
}
