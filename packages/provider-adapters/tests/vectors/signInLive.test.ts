import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { afterAll, assert, beforeAll, describe, it } from 'vitest'

import type { AgentId } from '../../src/registry/registry'
import { clients, joined, pathWith, type SignInQuestion, standIn } from './bothClients'
import { program } from './rustClient'

/*
 * The two clients signing an account in: a stand-in for each agent's own login says what the real one says, so no browser
 * opens and no sign-in happens, and keeps what it was given and sent. What each client says of it is the same, what it
 * opens, and what its program was given.
 */

interface Case {
  /** The agent's program, as it is found on the path. */
  readonly program: string
  readonly asks: SignInQuestion
  readonly says: string
}

const lines = (does: string) => `require('node:readline').createInterface({ input: process.stdin }).on('line', (said) => {
  const { id, method, params } = JSON.parse(said)
  const say = (message) => process.stdout.write(line(message))
  ${does}
})`

const cases: Record<string, Case> = {}

/* Whether an account is signed in, and signing it out. */

const prints = (text: string, code = 0, stream = 'stdout') =>
  `process.${stream}.write(${JSON.stringify(text)}, () => process.exit(${code}))`
const check = (agent: AgentId, named: string, says: string, home: Record<string, string> = {}): Case => ({
  program: named,
  asks: { what: 'check', agent, home },
  says,
})
cases['Codex signed in, in the account’s home'] = check('codex', 'codex', prints('Logged in using ChatGPT\n', 0, 'stderr'), {
  CODEX_HOME: '/accounts/work',
})
cases['Codex signed out'] = check('codex', 'codex', prints('Not logged in\n', 1, 'stderr'))
cases['Codex failing'] = check('codex', 'codex', prints('boom', 2))
cases['Codex killed'] = check('codex', 'codex', `process.stdout.write('Logged in', () => process.kill(process.pid, 'SIGKILL'))`)
const claudeStatus = {
  loggedIn: true,
  authMethod: 'claude.ai',
  email: 'you@example.com',
  subscriptionType: 'max',
  loginExpiresAt: '2026-01-02T03:04:05Z',
}
cases['Claude Code signed in, and until when'] = check('claude-code', 'claude', prints(JSON.stringify(claudeStatus)), {
  CLAUDE_CONFIG_DIR: '/accounts/work',
})
cases['Claude Code saying what is no answer'] = check('claude-code', 'claude', prints('oops'))
const listing = [{ id: 'opencode-go', name: 'x', connections: [{ id: 'b', method: 'key', status: { status: 'needs_auth' } }] }]
cases['OpenCode’s sign-ins'] = check('opencode', 'opencode', prints(JSON.stringify(listing)), { XDG_DATA_HOME: '/accounts/a' })
cases['OpenCode from before the flags'] = check(
  'opencode',
  'opencode',
  `if (process.argv.includes('--format')) ${prints('Unknown argument\n\nshow help', 1, 'stderr')}; else ${prints('2 credentials')}`,
)
cases['OpenCode whose own server is late'] = check('opencode', 'opencode', prints('did not finish activating', 1, 'stderr'))
cases['an agent with no status'] = check('antigravity', 'agy_acp_server.par', '')
cases['signing Codex out'] = {
  program: 'codex',
  asks: { what: 'out', agent: 'codex', home: { CODEX_HOME: '/accounts/work' } },
  says: `process.exit(process.env.CODEX_HOME === '/accounts/work' ? 0 : 1)`,
}
cases['signing out, refused'] = { ...cases['signing Codex out'], says: 'process.exit(3)' }
cases['signing out where there is no command for it'] = { program: 'opencode', asks: { what: 'out', agent: 'opencode' }, says: '' }

/* Claude Code's login. */

type Does = Extract<SignInQuestion, { readonly what: 'flow' }>['does']
const LINK = 'https://claude.example/oauth/authorize?code=true'
const claude = (does: Does, login: string): Case => ({
  program: 'claude',
  asks: {
    what: 'flow',
    agent: 'claude-code',
    way: 'browser',
    home: { CLAUDE_CONFIG_DIR: '/accounts/work' },
    within: 10_000,
    does: does ?? [],
  },
  says: `if (process.argv.includes('status')) ${prints(JSON.stringify(claudeStatus))}
else { ${login} }`,
})
const claudeLogin = `
process.stdout.write('Opening browser to sign in…\\n')
setTimeout(() => process.stdout.write("If the browser didn't open, visit: ${LINK}\\n"), 30)
process.stdin.on('data', (data) => {
  const code = String(data).trim()
  if (code === 'bad') return process.stderr.write('\\nInvalid code. Copy all of it.\\n\\n')
  if (code === 'stop') process.stderr.write('Login failed: network\\n', () => process.exit(1))
  else process.exit(0)
})`
cases['Claude Code, a code turned down and then taken'] = claude(
  [
    { after: 2, paste: 'bad' },
    { after: 3, paste: ' good \n' },
  ],
  claudeLogin,
)
cases['Claude Code stopping, in its words'] = claude([{ after: 2, paste: 'stop' }], claudeLogin)
cases['Claude Code stopping, by what it printed last'] = claude([], prints('Opening browser…\n\n', 1))
cases['Claude Code stopping without a word'] = claude([], 'process.exit(1)')
cases['Claude Code never done'] = { ...claude([], ''), asks: { what: 'flow', agent: 'claude-code', way: 'browser', within: 600 } }
cases['Claude Code on another device, which it hasn’t'] = {
  program: 'claude',
  asks: { what: 'flow', agent: 'claude-code', way: 'device', within: 600 },
  says: '',
}

/* Codex's app-server. */

const codex = (way: 'browser' | 'device', does: string, more: Partial<Extract<SignInQuestion, { readonly what: 'flow' }>> = {}): Case => ({
  program: 'codex',
  asks: { what: 'flow', agent: 'codex', way, home: { CODEX_HOME: '/accounts/work' }, within: 10_000, ...more },
  says: lines(does),
})
const started = `if (method === 'initialize') say({ id, result: {} })
  if (method === 'account/login/start') say({ id, result: params.type === 'chatgpt'
    ? { loginId: 'l1', authUrl: 'https://auth.example/authorize?x=1' }
    : { loginId: 'l1', verificationUrl: 'https://auth.example/device', userCode: 'MADE-UP' } })`
const ends = (params: object) => `${started}
  if (method === 'account/login/start') {
    say({ method: 'account/login/completed', params: { loginId: 'another', success: true } })
    say({ method: 'account/login/completed' })
    process.stdout.write('not json\\n')
    say({ method: 'account/login/completed', params: ${JSON.stringify(params)} })
  }`
const account = (result: object) => `${ends({ loginId: 'l1', success: true })}
  if (method === 'account/read') say({ id, result: ${JSON.stringify(result)} })`
cases['Codex in the browser'] = codex('browser', account({ account: { email: 'you@example.com', planType: 'pro' } }))
cases['Codex on another device'] = codex('device', account({ account: { email: 7, planType: '' } }))
cases['Codex as no one in particular'] = codex('browser', account({}))
cases['Codex not finished, in its words'] = codex('device', ends({ loginId: 'l1', success: false, error: 'Login was cancelled' }))
cases['Codex not finished, in none'] = codex('device', ends({ loginId: 'l1' }))
const refuses = (at: string, answer: object) =>
  codex(
    'browser',
    `if (method === ${JSON.stringify(at)}) return say({ id, ...${JSON.stringify(answer)} }); if (method === 'initialize') say({ id, result: {} })`,
  )
cases['Codex refusing at once'] = refuses('initialize', { error: { message: 'Port 127.0.0.1:1 is already in use' } })
cases['Codex refusing in no words'] = refuses('initialize', { error: { code: 1 } })
cases['Codex not starting it'] = refuses('account/login/start', {
  error: { message: 'error sending request for url (https://auth.example)' },
})
cases['Codex not starting it, with no answer'] = refuses('account/login/start', { result: null })
cases['Codex not saying how'] = refuses('account/login/start', { result: { loginId: 7 } })
cases['Codex stopping'] = codex('browser', `${started}; if (method === 'account/login/start') setTimeout(() => process.exit(0), 50)`)
// Not on Windows, as in signInFlow.test.ts: there a stand-in closing its own end of a pipe doesn't close it for Althar.
if (process.platform !== 'win32')
  cases['Codex no longer listening'] = {
    ...codex('browser', ''),
    says: `process.stdin.once('data', (data) => {
  process.stdin.once('close', () => {
    require('node:fs').closeSync(0)
    process.stdout.write(line({ id: 1, result: {} }))
    setTimeout(() => process.exit(0), 2_000)
  })
  process.stdin.destroy()
})`,
  }
cases['Codex told to stop'] = codex('device', `${started}; if (method === 'account/login/cancel') process.exit(0)`, {
  does: [{ after: 1, cancel: true }],
  listens: 300,
})

/* An ACP agent's own `authenticate`. */

const PAGE = 'Open the following link to authenticate the ACP server: https://accounts.example/auth?state=s1'
const acp = (does: string, more: Partial<Extract<SignInQuestion, { readonly what: 'flow' }>> = {}): Case => ({
  program: 'agy_acp_server.par',
  asks: { what: 'flow', agent: 'antigravity', way: 'browser', home: { GEMINI_HOME: '/accounts/work' }, within: 10_000, ...more },
  says: `const { writeSync, closeSync, existsSync } = require('node:fs')
keep({ temp: process.env.TMPDIR !== undefined && existsSync(process.env.TMPDIR), own: /althar-agent-/.test(process.env.TMPDIR) })
${lines(`if (method === 'initialize') say({ id, result: { protocolVersion: 1 } }); if (method === 'authenticate') { ${does} }`)}
// Longer than any case, and no longer: a client that ends within its grace leaves one that was told to stop.
setTimeout(() => {}, 15_000)`,
})
const answered = `setTimeout(() => say({ id, result: {} }), 60)`
cases['Antigravity, its page on stderr'] = acp(`writeSync(2, ${JSON.stringify(`${PAGE}\n${PAGE}2\n`)}); ${answered}`)
cases['Antigravity, its page on its output'] = acp(`writeSync(1, ${JSON.stringify(`${PAGE}\n`)}); ${answered}`)
cases['Antigravity, its page in two halves'] = acp(
  `writeSync(2, ${JSON.stringify(PAGE.slice(0, 80))}); setTimeout(() => { writeSync(2, ${JSON.stringify(`${PAGE.slice(80)}\n`)}); ${answered} }, 30)`,
)
cases['Antigravity, its page on a line never ended'] = acp(`writeSync(2, ${JSON.stringify(PAGE)}); closeSync(2); ${answered}`)
cases['Antigravity, a page that isn’t one of the web’s'] = acp(
  `writeSync(2, ${JSON.stringify(`${PAGE.replace('https', 'file')}\n`)}); ${answered}`,
)
for (const message of [
  'Internal error: SUBSCRIPTION_REQUIRED',
  'Internal error: account ineligible',
  'OAuth error: access_denied',
  'Internal error\nThe listener on port 8085 closed',
])
  cases[`Antigravity turning it down: ${message}`] = acp(`say({ id, error: ${JSON.stringify({ code: -32603, message })} })`)
cases['Antigravity turning it down in no words'] = acp(`say({ id, error: { code: -32603 } })`)
cases['Antigravity stopping'] = acp('process.exit(1)')
cases['Antigravity stopped, its page printed after'] = acp(
  `writeSync(2, ${JSON.stringify(`${PAGE}\n`)}); setTimeout(() => writeSync(2, ${JSON.stringify(`${PAGE}3\n`)}), 100)`,
  { does: [{ after: 1, cancel: true }], listens: 300 },
)

describe.skipIf(program === undefined)('the Rust client and the TypeScript one, signing an account in', () => {
  let both: ReturnType<typeof clients>
  beforeAll(() => void (both = clients()))
  afterAll(() => rmSync(both.folder, { recursive: true, force: true }))

  /** What each client says, and what its program kept. */
  const each = async ({ program: named, asks, says }: Case) => {
    const kept = join(mkdtempSync(join(both.folder, 'kept-')), 'kept')
    const env = { ...pathWith(both.folder, named, standIn(kept, says)), ALTHAR_TEST_PROVIDER_KEY: 'the-person’s-own' }
    const heard = []
    for (const client of [both.typescript, both.rust]) {
      writeFileSync(kept, '')
      const said = await client({ signIn: asks }, env)
      // A temporary folder of its own is another each time.
      heard.push({ said, kept: joined(readFileSync(kept, 'utf8').replaceAll(/althar-agent-\w+/g, 'althar-agent-X')) })
    }
    const [typescript, rust] = heard
    return { typescript, rust }
  }

  for (const [name, one] of Object.entries(cases))
    it(`say, open and send the same: ${name}`, async () => {
      const { typescript, rust } = await each(one)
      assert.deepStrictEqual(rust, typescript)
    })

  it('say the same of an agent that isn’t here', async () => {
    for (const asks of [
      { what: 'check', agent: 'codex' },
      { what: 'out', agent: 'codex' },
      { what: 'flow', agent: 'codex', way: 'browser', within: 1_000 },
      { what: 'flow', agent: 'claude-code', way: 'browser', within: 1_000 },
    ] as const)
      assert.deepStrictEqual(
        await both.rust({ signIn: asks }, { PATH: '/nowhere' }),
        await both.typescript({ signIn: asks }, { PATH: '/nowhere' }),
      )
  })
})
