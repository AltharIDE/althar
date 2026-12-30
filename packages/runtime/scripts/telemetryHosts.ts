/*
 * Which hosts an agent on this computer reaches as Althar runs it, with its telemetry off and on
 * (docs/decisions/agents.md, "Agents' telemetry"). It never reaches one of them: a proxy of its own on this computer ends
 * their TLS with a certificate made for the run and answers as a stand-in model, or with nothing, and logs what was asked.
 * The agent has a home of its own, deleted after, and a made-up sign-in; nothing of the person's is read.
 *
 *   bun scripts/telemetryHosts.ts claude-code        # as Althar runs it: off
 *   bun scripts/telemetryHosts.ts claude-code on     # with the person's switch on
 *
 * It needs openssl. Run it where the network is closed (a sandbox) to be sure nothing gets past the proxy.
 */
import { execFileSync, spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

import { type AgentId, connect, locate, readAgentUsage, signInCheck, startSignInFlow, usingLocated } from '@althar/provider-adapters'
import { Duration, Effect, Stream } from 'effect'

import { Agents } from '../src/store/instance/config'

const id = process.argv[2] as AgentId
const on = process.argv[3] === 'on'
const root = mkdtempSync(join(tmpdir(), 'althar-telemetry-'))
const at = (...parts: ReadonlyArray<string>) => join(root, ...parts)
const cwd = at('work')
for (const folder of ['work', 'home', 'claude', 'codex', 'config/opencode', 'data', 'cache', 'state', 'tls'])
  mkdirSync(at(folder), { recursive: true })

/* ---- the stand-in for every host ---- */

const reached = new Map<string, number>()
const standIn = spawn('node', [join(import.meta.dirname, 'telemetryProxy.ts'), at('tls')], { stdio: ['ignore', 'pipe', 'inherit'] })
const port = await new Promise<string>((resolve) =>
  createInterface({ input: standIn.stdout }).on('line', (line) => {
    if (line.startsWith('port ')) resolve(line.slice(5))
    else reached.set(line, (reached.get(line) ?? 0) + 1)
  }),
)
const proxy = `http://127.0.0.1:${port}`

/* ---- a home of its own, and a made-up sign-in ---- */

const path = process.env.PATH
for (const name of Object.keys(process.env)) delete process.env[name]
Object.assign(process.env, {
  PATH: path,
  HOME: at('home'),
  TMPDIR: tmpdir(),
  LANG: 'C.UTF-8',
  XDG_CONFIG_HOME: at('config'),
  XDG_DATA_HOME: at('data'),
  XDG_CACHE_HOME: at('cache'),
  XDG_STATE_HOME: at('state'),
  HTTPS_PROXY: proxy,
  HTTP_PROXY: proxy,
  https_proxy: proxy,
  http_proxy: proxy,
  NO_PROXY: '127.0.0.1,localhost',
  no_proxy: '127.0.0.1,localhost',
  NODE_EXTRA_CA_CERTS: at('tls', 'ca.pem'),
  SSL_CERT_FILE: at('tls', 'ca.pem'),
  CLAUDE_CONFIG_DIR: at('claude'),
  CODEX_HOME: at('codex'),
})
const token = (claims: unknown) =>
  [{ alg: 'none' }, claims, 'x'].map((part) => Buffer.from(JSON.stringify(part)).toString('base64url')).join('.')
const later = Math.floor(Date.now() / 1000) + 86_400 * 30
const account = { chatgpt_account_id: 'made-up', chatgpt_plan_type: 'pro', chatgpt_user_id: 'made-up' }
writeFileSync(
  at('claude', '.credentials.json'),
  JSON.stringify({
    claudeAiOauth: {
      accessToken: 'sk-ant-oat01-made-up',
      refreshToken: 'sk-ant-ort01-made-up',
      expiresAt: later * 1000,
      scopes: ['user:inference', 'user:profile'],
      subscriptionType: 'max',
    },
  }),
)
const jwt = token({ exp: later, email: 'nobody@example.com', 'https://api.openai.com/auth': account })
writeFileSync(
  at('codex', 'auth.json'),
  JSON.stringify({
    auth_mode: 'chatgpt',
    OPENAI_API_KEY: null,
    tokens: { id_token: jwt, access_token: jwt, refresh_token: 'made-up', account_id: 'made-up' },
    last_refresh: new Date().toISOString(),
  }),
)
writeFileSync(
  at('config', 'opencode', 'opencode.json'),
  JSON.stringify({
    model: 'stand-in/one',
    small_model: 'stand-in/one',
    provider: {
      'stand-in': {
        npm: '@ai-sdk/openai-compatible',
        options: { baseURL: 'https://model.example/v1', apiKey: 'made-up' },
        models: { one: { name: 'One' } },
      },
    },
  }),
)
execFileSync('git', ['init', '-q', cwd])

/* ---- the agent, as Althar runs it ---- */

const located = (one: Parameters<typeof usingLocated>[0]) =>
  usingLocated(one, () =>
    locate(
      one.cli?.name ?? '',
      { bundled: one.cli?.bundled?.() ?? null, kept: null },
      one.cli?.fits === undefined ? {} : { fits: one.cli.fits },
    ),
  )
const entry = (Agents.fromRegistry as (...args: ReadonlyArray<unknown>) => ReturnType<typeof Agents.fromRegistry>)(
  located,
  undefined,
  undefined,
  undefined,
  () => on,
).list.find((one) => one.definition.id === id)
if (entry === undefined) throw new Error(`No agent ${id}.`)
const { definition } = entry

const home = { CLAUDE_CONFIG_DIR: at('claude'), CODEX_HOME: at('codex'), CLAUDE_CODE_TMPDIR: at('cache') }
const told = async (what: string, run: Promise<unknown>) => {
  const said = JSON.stringify(await run.catch((error: unknown) => String(error)))
  process.stdout.write(`${what}: ${said.length > 400 ? `…${said.slice(-400)}` : said}\n`)
}
const ACP = Effect.scoped(
  Effect.gen(function* () {
    const connection = yield* connect({
      transport: entry.transport(cwd, home),
      permissions: definition.permissions,
      onPermission: () => Effect.succeed({ decision: 'reject' as const }),
    })
    const meta = definition.sessionMeta?.()
    const session = yield* connection.newSession({
      cwd,
      mode: definition.modes.ask,
      modeOptionId: definition.options.mode,
      mcpServers: [],
      ...(meta === undefined ? {} : { meta }),
    })
    let said = ''
    yield* Stream.runForEach(session.prompt('Say done.'), (event) =>
      Effect.sync(() => {
        if (event._tag === 'AgentMessage') said += event.text
        if (event._tag === 'AgentFailure') said += ` [${JSON.stringify(event.classified)}]`
      }),
    )
    // Events go in batches, some seconds apart.
    yield* Effect.sleep(Duration.seconds(Number(process.argv[4] ?? '15')))
    return said.trim()
  }),
)
/** Its sign-in, begun and finished in a home of its own with no sign-in in it, as the person's accounts do it. */
const signsIn = new Promise((resolve) => {
  const inApp = definition.signIn.inApp
  if (inApp === undefined) return resolve('none in Althar')
  for (const folder of ['claude-new', 'codex-new']) mkdirSync(at(folder))
  const said: Array<string> = []
  const flow = startSignInFlow(
    definition,
    (event) => {
      said.push(event.kind === 'done' ? `done, ${event.plan}` : event.kind === 'failed' ? `failed: ${event.detail}` : event.kind)
      if (event.kind === 'done' || event.kind === 'failed') return resolve(said)
      // The code its page would show after the person agrees, with the state its link carries.
      if (event.kind === 'browser' && event.link !== null && event.paste)
        flow?.paste(`made-up#${new URL(event.link).searchParams.get('state')}`)
    },
    {
      way: inApp.ways.includes('device') ? 'device' : 'browser',
      node: 'node',
      home: { ...home, CLAUDE_CONFIG_DIR: at('claude-new'), CODEX_HOME: at('codex-new') },
      timeout: 25_000,
    },
  )
})
const runs = Effect.runPromise(ACP.pipe(Effect.timeout('50 seconds')))
await told('signing in', signsIn)
await told('signed in', Effect.runPromise(signInCheck(definition, 'node')))
if (definition.usage !== undefined) await told('usage', readAgentUsage(definition, { node: 'node', home, now: () => new Date() }))
await told('session', runs)
process.stdout.write(`\n${id}, telemetry ${on ? 'on' : 'off'}: what it asked for\n`)
for (const [line, count] of [...reached].toSorted(([a], [b]) => a.localeCompare(b))) process.stdout.write(`  ${count}× ${line}\n`)
standIn.kill()
rmSync(root, { recursive: true, force: true })
process.exit(0)
