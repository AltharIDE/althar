import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

import { budget } from '@althar/testing'
import { afterAll, assert, beforeAll, describe, it } from 'vitest'

import { clients, pathWith, timeless, type UsageQuestion } from './bothClients'
import { answer, chunked, type Played, playedServer, type PlayedServer } from './playedServer'
import { program } from './rustClient'

/*
 * The two clients reading an account's plan usage: from a provider's address, played by one server that is also the proxy
 * they go by, and from an agent's own program, a stand-in that keeps what it was given and asked. What each makes of an
 * answer is the same, and so is what each sends.
 */

const HOSTS = ['chatgpt.com', 'api.anthropic.com', 'api.kimi.com', 'cli-chat-proxy.grok.com']
const TOKEN = 'made-up-for-a-test'

const LIMITS = JSON.stringify({
  rate_limit: { primary_window: { used_percent: 42.5, reset_at: 1_760_540_400, limit_window_seconds: 18_000 }, plan: 'plus – été' },
})

/** Each account's sign-in, where its agent keeps it, and what its provider answers. */
const ACCOUNTS = [
  {
    source: 'codex-chatgpt',
    agent: 'codex',
    provider: 'openai',
    file: 'auth.json',
    kept: { tokens: { access_token: TOKEN, refresh_token: 'never-read', account_id: 'acct-1' } },
    body: LIMITS,
  },
  {
    source: 'claude-oauth',
    agent: 'claude-code',
    provider: 'anthropic',
    file: '.credentials.json',
    kept: { claudeAiOauth: { accessToken: TOKEN, refreshToken: 'never-read' } },
    body: '{"five_hour":{"utilization":3}}',
  },
  {
    source: 'kimi-usages',
    agent: 'kimi',
    provider: 'moonshot',
    file: 'credentials/kimi-code.json',
    kept: { access_token: TOKEN },
    body: '{"usage":{"limit":10,"used":1}}',
  },
  {
    source: 'grok-billing',
    agent: 'grok',
    provider: 'xai',
    file: 'auth.json',
    kept: { 'https://auth.x.ai::x': { key: TOKEN, user_id: 'user-7' } },
    body: '{"creditUsagePercent":10}',
  },
] as const

describe.skipIf(program === undefined)('the Rust client and the TypeScript one, reading a plan’s usage', () => {
  let both: ReturnType<typeof clients>
  let server: PlayedServer
  beforeAll(async () => {
    both = clients()
    server = await playedServer(HOSTS)
  })
  afterAll(async () => {
    await server.close()
    rmSync(both.folder, { recursive: true, force: true })
  })

  const question = (account: (typeof ACCOUNTS)[number], times: number): UsageQuestion => {
    const home = mkdtempSync(join(both.folder, 'home-'))
    mkdirSync(dirname(join(home, account.file)), { recursive: true })
    writeFileSync(join(home, account.file), JSON.stringify(account.kept))
    const { source, agent, provider } = account
    return { what: 'endpoint', source, agent, provider, home, times }
  }

  /** Has each client ask, and holds what they heard and sent to be the same. */
  const same = async (answers: ReadonlyArray<Played>, account: (typeof ACCOUNTS)[number], times = 1) => {
    const usage = question(account, times)
    const each = []
    for (const client of [both.typescript, both.rust]) {
      server.play(...answers)
      const said = await client({ usage }, server.env)
      each.push({ said: timeless(said), heard: server.heard() })
    }
    const [typescript, rust] = each
    assert.deepStrictEqual(rust, typescript)
    assert.notInclude(JSON.stringify(typescript?.said), TOKEN)
    return typescript!
  }

  for (const account of ACCOUNTS)
    it(`sends the same to ${account.source}, by the proxy, and nothing twice inside a minute`, async () => {
      const { said, heard } = await same([{ bytes: answer(200, account.body) }], account, 2)
      assert.nestedPropertyVal(said, '0.kind', 'usage')
      assert.nestedPropertyVal(said, '1.stale', true)
      const [tunnel, asked] = heard
      assert.lengthOf(heard, 2)
      assert.include(tunnel?.headers.join(), 'proxy-authorization: Basic ')
      assert.include(asked?.headers.join(), `authorization: Bearer ${TOKEN}`)
      assert.notInclude(JSON.stringify(heard), 'never-read')
    })

  const cases: Record<string, Played> = {
    'an answer split at every byte': { bytes: answer(200, LIMITS), by: 1 },
    'chunks split at every byte': { bytes: chunked([LIMITS.slice(0, 7), LIMITS.slice(7, 70), LIMITS.slice(70)]), by: 1 },
    'an answer that says a byte-order mark first': { bytes: answer(200, `\uFEFF${LIMITS}`) },
    'an answer cut off': { bytes: answer(200, LIMITS).slice(0, -20), after: 'cut' },
    'chunks cut off': { bytes: chunked([LIMITS.slice(0, 20)], { whole: false }), after: 'cut' },
    'chunks that end before the text does': { bytes: chunked([LIMITS.slice(0, 20)]) },
    'no answer but the connection cut': { bytes: '', after: 'cut' },
    'a head cut off': { bytes: 'HTTP/1.1 200 O', after: 'cut' },
    'what is not HTTP': { bytes: 'SSH-2.0-other\r\n\r\n', after: 'end' },
    'a refused sign-in': { bytes: answer(401, '{"error":"made up"}', { 'www-authenticate': 'Bearer' }) },
    'a sign-in with no right to it': { bytes: answer(403) },
    'being asked to wait a while': { bytes: answer(429, '', { 'retry-after': '3600' }) },
    'being asked to wait until a date': { bytes: answer(429, '', { 'retry-after': 'Fri, 01 Jan 2100 00:00:00 GMT' }) },
    'being asked to wait, never said how long': { bytes: answer(429) },
    'being asked to wait in words': { bytes: answer(429, '', { 'Retry-After': ' soon' }) },
    'being sent elsewhere': { bytes: answer(302, '', { location: 'https://api.anthropic.com/api/oauth/usage' }) },
    'a fault of the provider’s': { bytes: answer(500, 'oops') },
    'another shape': { bytes: answer(200, '{"odd":true}') },
    'no JSON': { bytes: answer(200, '<html>') },
    'nothing at all, which is well': { bytes: 'HTTP/1.1 204 No Content\r\n\r\n' },
  }
  for (const [name, played] of Object.entries(cases))
    it(`make the same of ${name}`, async () => {
      // Asked twice: the second is what is said while it waits.
      const { heard } = await same([played], ACCOUNTS[0], 2)
      assert.lengthOf(heard, 2)
    })

  it(
    'give up on a provider that never answers, or stops halfway, in the same words',
    async () => {
      const usage = question(ACCOUNTS[0], 1)
      const halfway: Played = { bytes: answer(200, LIMITS).slice(0, -20) }
      for (const played of [[], [halfway]]) {
        server.play(...played)
        const typescript = both.typescript({ usage }, server.env)
        // The first is heard before the second asks, so each is given its own.
        while (server.heard().every((asked) => asked.through === null)) await new Promise((resolve) => setTimeout(resolve, 20))
        server.play(...played)
        assert.deepStrictEqual(await both.rust({ usage }, server.env), await typescript)
        server.heard()
      }
    },
    budget.large,
  )

  it('send nothing where the certificate is no one’s they trust, or the proxy isn’t there', async () => {
    const usage = question(ACCOUNTS[0], 1)
    const { SSL_CERT_FILE: _, ...untrusting } = server.env
    for (const env of [untrusting, { ...server.env, HTTPS_PROXY: 'http://127.0.0.1:9' }]) {
      const typescript = await both.typescript({ usage }, env)
      assert.nestedPropertyVal(typescript, '0.message', 'No reply. Tries again soon.')
      assert.deepStrictEqual(await both.rust({ usage }, env), typescript)
    }
    assert.isTrue(server.heard().every((asked) => asked.line.startsWith('CONNECT ')))
  })

  /** A program that writes down how it was started and all it reads, and answers as `says` does. */
  const standIn = (kept: string, says: string) => `
const { appendFileSync } = require('node:fs')
const keep = (what) => appendFileSync(${JSON.stringify(kept)}, JSON.stringify(what) + '\\n')
keep({ args: process.argv.slice(2), env: Object.entries(process.env).filter(([name]) => !['PWD', 'SHLVL', '_', 'OLDPWD'].includes(name)).sort() })
const frame = (message) => {
  const text = JSON.stringify(message)
  return 'Content-Length: ' + Buffer.byteLength(text) + '\\r\\n\\r\\n' + text
}
const line = (message) => JSON.stringify(message) + '\\n'
process.stdin.on('data', (data) => keep(String(data)))
${says}`

  const agentCases: Record<string, { readonly program: string; readonly usage: UsageQuestion; readonly says: string }> = {}
  const answers = { rateLimits: { limitId: 'codex', planType: 'plus', primary: { usedPercent: 40, windowDurationMins: 300 } } }
  const codex = (says: string) => ({
    program: 'codex',
    usage: { what: 'channel', agent: 'codex', home: { CODEX_HOME: '/accounts/work' }, within: 5_000 } as const,
    says,
  })
  const each = (does: string) => `require('node:readline').createInterface({ input: process.stdin }).on('line', (said) => {
  const { id, method } = JSON.parse(said)
  ${does}
})`
  const limits = (does: string, otherwise = '') =>
    codex(
      each(
        `${otherwise}; if (method === 'initialize') process.stdout.write(line({ id, result: {} })); if (method === 'account/rateLimits/read') { ${does} }`,
      ),
    )
  agentCases['Codex’s windows'] = limits(`process.stdout.write(line({ id, result: ${JSON.stringify(answers)} }))`)
  agentCases['Codex, a byte at a time'] = limits(
    `const all = Buffer.from(line({ id, result: ${JSON.stringify(answers)} })); let at = 0; const next = () => { if (at < all.length) process.stdout.write(all.subarray(at, ++at), () => setImmediate(next)) }; next()`,
  )
  agentCases['Codex refusing'] = limits(`process.stdout.write(line({ id, error: { message: 'Not signed in – été.' } }))`)
  agentCases['Codex refusing in no words'] = limits(`process.stdout.write(line({ id, error: { code: 1, message: 7 } }))`)
  agentCases['Codex with a null error'] = limits(`process.stdout.write(line({ id, error: null, result: ${JSON.stringify(answers)} }))`)
  agentCases['Codex with nothing to say'] = limits(`process.stdout.write(line({ id }))`)
  agentCases['Codex refusing the start'] = codex(each(`process.stdout.write(line({ id, error: { message: 'Too old.' } }))`))
  agentCases['Codex saying what is no message first'] = limits(
    `process.stdout.write('Loading…\\n\\n[1]\\nnull\\n' + line({ id: String(id), result: 1 }) + line({ id: 99, result: 1 }) + line({ id, method: 'ask', params: {} }) + line({ method: 'told' }))`,
    `if (JSON.parse(said).error) process.stdout.write(line({ id, result: ${JSON.stringify(answers)} }))`,
  )
  agentCases['Codex gone without a word'] = limits('process.exit(1)')
  agentCases['Codex gone with its last words'] = limits(
    `process.stdout.write(line({ id, result: ${JSON.stringify(answers)} }), () => process.exit(0))`,
  )
  agentCases['Codex that never answers'] = { ...codex(''), usage: { what: 'channel', agent: 'codex', within: 500 } }

  const quota = { quotaSnapshots: { premium_interactions: { isUnlimitedEntitlement: false, entitlementRequests: 300, usedRequests: 120 } } }
  const copilot = (does: string) => ({
    program: 'copilot',
    usage: { what: 'channel', agent: 'copilot', home: { COPILOT_HOME: '/accounts/work' }, within: 5_000 } as const,
    says: `
let said = Buffer.alloc(0)
process.stdin.on('data', (data) => {
  said = Buffer.concat([said, data])
  for (;;) {
    const at = said.indexOf('\\r\\n\\r\\n')
    if (at < 0) return
    const length = Number(/Content-Length: (\\d+)/.exec(said.subarray(0, at).toString())[1])
    if (said.length < at + 4 + length) return
    const { id, method, error } = JSON.parse(said.subarray(at + 4, at + 4 + length).toString())
    said = said.subarray(at + 4 + length)
    ${does}
  }
})`,
  })
  const connected = `if (method === 'connect') process.stdout.write(frame({ id, result: { ok: true } }));`
  const quotaSaid = `process.stdout.write(frame({ id: 2, result: ${JSON.stringify(quota)} }))`
  agentCases['Copilot’s month'] = copilot(`${connected} if (method === 'account.getQuota') ${quotaSaid}`)
  agentCases['Copilot from before the handshake'] = copilot(
    `if (method === 'connect') process.stdout.write(frame({ id, error: { message: 'Unhandled' } })); if (method === 'account.getQuota') ${quotaSaid}`,
  )
  agentCases['Copilot waiting on what it asked'] = copilot(
    `${connected} if (method === 'account.getQuota') process.stdout.write(frame({ id: 'own', method: 'network.resolveProxy', params: {} })); if (error?.code === -32601) ${quotaSaid}`,
  )
  agentCases['Copilot split inside a letter, after a header with no length'] = copilot(
    `${connected} if (method === 'account.getQuota') { const all = Buffer.from('Other: 1\\r\\n\\r\\n' + frame({ id, error: { message: 'Not signed in – run it.' } })); const at = all.indexOf('–') + 1; process.stdout.write(all.subarray(0, at)); setTimeout(() => process.stdout.write(all.subarray(at)), 50) }`,
  )
  agentCases['Copilot saying more on stderr than a pipe holds'] = copilot(
    `${connected} if (method === 'account.getQuota') { require('node:fs').writeSync(2, 'Loading…\\n'.repeat(100_000)); ${quotaSaid} }`,
  )
  agentCases['an agent with no channel'] = { program: 'opencode', usage: { what: 'channel', agent: 'opencode', within: 500 }, says: '' }

  const home = { XDG_DATA_HOME: '/accounts/a' }
  const listing = [{ id: 'openai', connections: [{ method: 'chatgpt-browser' }, { method: 'key' }] }]
  const credentials = (says: string) => ({ program: 'opencode', usage: { what: 'credentials', agent: 'opencode', home } as const, says })
  const print = (text: string, code = 0, stream = 'stdout') =>
    `process.${stream}.write(${JSON.stringify(text)}, () => process.exit(${code}))`
  agentCases['OpenCode’s sign-ins'] = credentials(print(JSON.stringify(listing)))
  agentCases['OpenCode’s sign-ins in another shape'] = credentials(print('└  2 credentials'))
  agentCases['OpenCode refusing to list'] = credentials(print(`one\n  Unknown flag: ${'é'.repeat(200)}  \n\n`, 1, 'stderr'))
  agentCases['OpenCode whose own server is late'] = credentials(print('The server did not finish activating', 1, 'stderr'))
  agentCases['an agent with no listing'] = { ...credentials(''), usage: { what: 'credentials', agent: 'codex' } }
  const go = {
    data: { go: { rolling: { percent: 12, status: 'ok', resetsAt: 1_792_065_600_000 }, weekly: { percent: 40, limited: true } } },
  }
  const goLimits = (says: string) => ({ program: 'opencode', usage: { what: 'limits', home } as const, says })
  agentCases['OpenCode Go’s limits'] = goLimits(print(`Starting…\n${JSON.stringify(go)}\n`))
  agentCases['OpenCode Go refusing'] = goLimits(print('Error: HTTP 401\n', 1, 'stderr'))

  for (const [name, { program: named, usage, says }] of Object.entries(agentCases))
    it(`ask and hear the same: ${name}`, async () => {
      const kept = join(mkdtempSync(join(both.folder, 'kept-')), 'kept')
      const env = {
        ...pathWith(both.folder, named, standIn(kept, says)),
        ALTHAR_TEST_PROVIDER_KEY: 'not-for-an-agent',
        SSH_AUTH_SOCK: '/tmp/agent.sock',
      }
      const heard = []
      for (const client of [both.typescript, both.rust]) {
        writeFileSync(kept, '')
        const said = timeless(await client({ usage }, env))
        heard.push({ said, kept: joined(readFileSync(kept, 'utf8')) })
      }
      const [typescript, rust] = heard
      assert.deepStrictEqual(rust, typescript)
      assert.notInclude(JSON.stringify(typescript), 'not-for-an-agent')
      // One start, but where its own server was late: then twice more.
      const starts = name.startsWith('an agent with no') ? 0 : name.endsWith('is late') ? 3 : 1
      assert.lengthOf(typescript?.kept ?? [], starts + 1)
    })

  it('say why an agent that isn’t here has no usage', async () => {
    const env = { PATH: '/nowhere' }
    for (const usage of [
      { what: 'channel', agent: 'codex', within: 500 },
      { what: 'credentials', agent: 'opencode' },
      { what: 'limits' },
    ] as const)
      assert.deepStrictEqual(await both.rust({ usage }, env), await both.typescript({ usage }, env))
  })
})

/** What a stand-in kept: how it was started each time, and all it read as one text, however it came. */
const joined = (kept: string): ReadonlyArray<unknown> => {
  const all = kept
    .split('\n')
    .filter(Boolean)
    .map((line) => JSON.parse(line) as unknown)
  return [...all.filter((one) => typeof one !== 'string'), all.filter((one) => typeof one === 'string').join('')]
}
