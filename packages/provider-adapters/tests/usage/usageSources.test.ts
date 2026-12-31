import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { afterEach, describe, expect, it, vi } from 'vitest'

import { claudeKeychainItems, extractString, readClaudeKeychainField, readTokenField } from '../../src/usage/credentialStore'
import { agents } from '../../src/registry/registry'
import { buildUsageReader, MIN_INTERVAL, type UsageAccount, type UsagePolicy, usageReader } from '../../src/usage/usageRead'
import {
  allowedEndpoints,
  chatGptUsageWindows,
  claudeUsageWindows,
  type EndpointSource,
  endpointProblem,
  endpointSources,
  grokUsageWindows,
  kimiUsageWindows,
  qwenUsageWindows,
  noReadingOf,
  openCodeCannotList,
  openCodeCredentials,
  openCodeGoUsage,
  openCodeProviders,
  planPairOf,
  readOpenCodeCredentials,
  readOpenCodeGoUsage,
  resolveOpenCodeCredential,
  type UsagePair,
  usagePairs,
} from '../../src/usage/usageSources'
import { majorOf } from '../../src/programs/version'

/*
 * The contract of the usage read (ADR-062): every agent's plan says where its
 * usage comes from or why it has none, every endpoint is on the allowlist,
 * and the reader does only what the ADR lets it, against a fake home, token,
 * keychain and server.
 */

const TOKEN = 'fake-token-9f3b2c71'
const SRC = join(__dirname, '../../src')

describe('OpenCode’s displayed providers', () => {
  it('sorts connection IDs, preserves provider names and marks a provider expired only when all connections need sign-in', () => {
    const expired = { status: 'needs_auth' }
    const listing = [
      {
        id: 'opencode-go',
        name: 'Console',
        connections: [
          { id: 'b', status: expired },
          { id: 'a', status: expired },
        ],
      },
      { id: 'opencode', name: 'Console', connections: [{ id: 'zen', status: expired }, { id: 'active' }] },
      { id: 'openai', name: 'OpenAI', connections: [{ id: 'default', method: 'ChatGPT OAuth' }] },
      { id: 'unclassified', name: '', connections: [{ method: 'unknown' }] },
      { id: 'absent', connections: [] },
      { id: 'broken', connections: {} },
      { connections: [{}] },
      null,
    ]
    expect(openCodeProviders(`Preparing the account\n${JSON.stringify(listing)}\nDone`)).toEqual([
      { id: 'opencode-go', name: 'OpenCode Go', connections: 'a,b', pays: 'plan', needsSignIn: true },
      { id: 'opencode', name: 'OpenCode Zen', connections: 'active,zen', pays: 'key' },
      { id: 'openai', name: 'OpenAI', connections: 'default', pays: 'plan' },
      { id: 'unclassified', name: 'unclassified', connections: '' },
    ])
  })

  it.each(['2 connections', 'preparing [bad json]'])('does not invent provider rows from %s', (output) => {
    expect(openCodeProviders(output)).toEqual([])
  })
})

describe('every agent’s plan', () => {
  it('declares a source, or why it has none, with the way it is told from a key', () => {
    for (const agent of Object.keys(agents)) {
      expect(
        usagePairs.some((pair) => pair.agent === agent && pair.pays === 'plan'),
        `${agent} has a plan pair`,
      ).toBe(true)
    }
    for (const pair of usagePairs.filter((p) => p.pays === 'plan')) {
      expect(pair.sources.length, `${pair.agent}/${pair.provider} has a source`).toBeGreaterThan(0)
      expect(pair.classification, `${pair.agent}/${pair.provider} says how it is classified`).toBeTruthy()
    }
  })

  it('is told from a key by something the agent has: a sign-in status, OpenCode’s auth list, or the plan’s own sign-in', () => {
    for (const pair of usagePairs) {
      if (pair.classification === 'status') expect(agents[pair.agent].signIn.paidBy, `${pair.agent} reports how it is paid`).toBeDefined()
      if (pair.classification === 'token')
        expect(
          pair.sources.some((source) => source.kind === 'endpoint'),
          `${pair.agent} reads a sign-in`,
        ).toBe(true)
    }
    // OpenCode’s status is its auth list, read per provider, not the whole account as a key.
    expect(usagePairs.filter((p) => p.agent === 'opencode').every((p) => p.classification === 'auth_list')).toBe(true)
  })

  it('lists those with no reading, each saying why, so a new one cannot slip in unsaid', () => {
    const unread = usagePairs.filter((pair) => pair.pays === 'plan' && pair.sources.every((source) => source.kind === 'none'))
    expect(unread.map((pair) => `${pair.agent}/${pair.provider}`).sort()).toEqual([
      'antigravity/google',
      'junie/jetbrains',
      'opencode/github-copilot',
      'opencode/google',
      'opencode/openai',
    ])
    for (const pair of unread) expect(noReadingOf(pair), `${pair.agent}/${pair.provider}`).toMatch(/^[A-Z].+\.$/)
  })

  it('reads Claude Code live from its sessions and from its endpoint, Codex from its app-server before its endpoint, and Copilot from its SDK’s server', () => {
    const kinds = (agent: string) =>
      usagePairs.find((pair) => pair.agent === agent && pair.pays === 'plan')?.sources.map((source) => source.kind)
    expect(kinds('claude-code')).toEqual(['acp_extension', 'endpoint'])
    expect(kinds('codex')).toEqual(['agent', 'endpoint'])
    // Copilot's SDK server, not yet seen against a real account: where it can't answer, why it has no reading, as before.
    expect(kinds('copilot')).toEqual(['agent', 'none'])
    expect(noReadingOf(planPairOf('copilot')!)).toMatch(/premium requests/)
    expect(kinds('kimi')).toEqual(['endpoint'])
    expect(kinds('grok')).toEqual(['endpoint'])
    // Each says why where its source gives nothing: another sign-in, a session not yet run, an account with no allowance.
    expect(kinds('copilot-direct')).toEqual(['connection', 'none'])
    expect(kinds('mistral-vibe')).toEqual(['acp_extension', 'none'])
    expect(kinds('qwen-code')).toEqual(['endpoint', 'none'])
  })
})

describe('the allowlist', () => {
  it('holds every endpoint of the registry: https, a GET, one host, path and query', () => {
    expect(
      endpointSources()
        .map((source) => source.id)
        .sort(),
    ).toEqual(['claude-oauth', 'codex-chatgpt', 'grok-billing', 'kimi-usages', 'qwen-subscription'])
    for (const source of endpointSources()) expect(endpointProblem(source), source.id).toBeNull()
    // Anthropic's is on it: the person lifted the ban (ADR-062).
    expect(allowedEndpoints.map((entry) => entry.host)).toContain('api.anthropic.com')
  })

  const base = endpointSources().find((source) => source.id === 'codex-chatgpt')!
  const with_ = (change: Partial<EndpointSource>): EndpointSource => ({ ...base, ...change })

  it('turns away a source that is http, has a port or another query, is not a GET, or is not on the list', () => {
    expect(endpointProblem(with_({ url: 'http://chatgpt.com/backend-api/wham/usage' }))).toMatch(/https/)
    expect(endpointProblem(with_({ url: 'https://chatgpt.com:8443/backend-api/wham/usage' }))).toMatch(/more than/)
    expect(endpointProblem(with_({ url: 'https://chatgpt.com/backend-api/wham/usage?x=1' }))).toMatch(/allowlist/)
    expect(endpointProblem(with_({ url: 'https://cli-chat-proxy.grok.com/v1/billing?format=other' }))).toMatch(/allowlist/)
    expect(endpointProblem(with_({ url: 'https://u:p@chatgpt.com/backend-api/wham/usage' }))).toMatch(/more than/)
    expect(endpointProblem(with_({ url: 'https://example.com/backend-api/wham/usage' }))).toMatch(/allowlist/)
    expect(endpointProblem(with_({ url: 'https://chatgpt.com/other' }))).toMatch(/allowlist/)
    expect(endpointProblem(with_({ url: 'https://api.anthropic.com/v1/messages' }))).toMatch(/allowlist/)
    expect(endpointProblem(with_({ method: 'POST' as 'GET' }))).toMatch(/GET/)
    expect(endpointProblem(with_({ url: 'nope' }))).toMatch(/not a URL/)
  })
})

/* The reader, against a fake home, token and server. */

const homes: string[] = []
afterEach(() => {
  for (const home of homes.splice(0)) rmSync(home, { recursive: true, force: true })
  vi.restoreAllMocks()
})

const fakeHome = (auth: unknown = { tokens: { access_token: TOKEN, refresh_token: 'fake-refresh-0000', account_id: 'acct-1' } }) => {
  const home = mkdtempSync(join(tmpdir(), 'althar-usage-'))
  homes.push(home)
  mkdirSync(join(home, 'sessions'))
  writeFileSync(join(home, 'auth.json'), JSON.stringify(auth))
  writeFileSync(join(home, 'config.toml'), 'model = "x"\n')
  writeFileSync(join(home, 'sessions', 'a.jsonl'), '{}\n')
  return home
}

/** Every file in the home, with a digest and the time it was last changed: nothing may differ afterwards. */
const snapshot = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true })
    .flatMap((entry) => {
      const path = join(dir, entry.name)
      if (entry.isDirectory()) return snapshot(path)
      return [`${path} ${createHash('sha256').update(readFileSync(path)).digest('hex')} ${statSync(path).mtimeMs}`]
    })
    .sort()

const ANSWER = {
  rate_limit: {
    primary_window: { used_percent: 42, reset_at: 1_760_540_400, limit_window_seconds: 18_000 },
    secondary_window: { used_percent: 10, reset_at: 1_761_000_000, limit_window_seconds: 604_800 },
  },
}

interface Seen {
  url: string
  method: string
  headers: Record<string, string>
  redirect: string
}

type Reply = { status?: number; body?: unknown; throws?: boolean; retryAfter?: string }

const server = (reply: Reply | (() => Reply)) => {
  const seen: Seen[] = []
  const fetch: NonNullable<UsagePolicy['fetch']> = async (url, init) => {
    seen.push({ url, method: init.method, headers: init.headers, redirect: init.redirect })
    const r = typeof reply === 'function' ? reply() : reply
    if (r.throws === true) throw new Error(`connect failed with ${init.headers.Authorization}`)
    return {
      status: r.status ?? 200,
      headers: { get: (name: string) => (name.toLowerCase() === 'retry-after' ? (r.retryAfter ?? null) : null) },
      json: async () => r.body ?? ANSWER,
    }
  }
  return { seen, fetch }
}

const codex = (home: string) => ({ agent: 'codex' as const, provider: 'openai', home, named: true })
/** A reader of the registry's sources, patched as a test says, asked at the time `now` gives: the system's, unless a test says. */
const reader = (
  { now = () => new Date(), ...policy }: UsagePolicy & { readonly now?: () => Date } = {},
  patch: Partial<EndpointSource> = {},
) => {
  const built = buildUsageReader({
    pairs: usagePairs.map((pair) => ({
      ...pair,
      sources: pair.sources.map((source) => (source.kind === 'endpoint' ? { ...source, ...patch } : source)),
    })),
    keychain: async () => null,
    ...policy,
  })
  return {
    read: (sourceId: string, account: UsageAccount, afterLimit = false) => built.read(sourceId, account, now, afterLimit),
    forget: built.forget,
  }
}

describe('the usage reader', () => {
  it('refreshes a successful cache after a limit error, while keeping provider backoff', async () => {
    const home = fakeHome()
    let reply: Reply = {}
    const { seen, fetch } = server(() => reply)
    const r = reader({ fetch })
    await r.read('codex-chatgpt', codex(home))
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: true })
    expect(seen).toHaveLength(1)
    expect(await r.read('codex-chatgpt', codex(home), true)).toMatchObject({ kind: 'usage', stale: false })
    expect(seen).toHaveLength(2)
    reply = { status: 429, retryAfter: '3600' }
    expect(await r.read('codex-chatgpt', codex(home), true)).toMatchObject({ kind: 'fault', waiting: { retryAfter: '3600' } })
    expect(seen).toHaveLength(3)
    expect(await r.read('codex-chatgpt', codex(home), true)).toMatchObject({ kind: 'usage', stale: true })
    expect(seen).toHaveLength(3)
  })

  it('forgets a home whose account changed: asked afresh at once, with nothing of the sign-in before, though a read of it was under way', async () => {
    const home = fakeHome()
    let reply: Reply = {}
    const { seen, fetch } = server(() => reply)
    let release = () => {}
    const held = new Promise<void>((resolve) => (release = resolve))
    const slow = reader({
      fetch: async (url, init) => (seen.length === 0 ? fetch(url, init).then((r) => held.then(() => r)) : fetch(url, init)),
    })
    const before = slow.read('codex-chatgpt', codex(home))
    await vi.waitFor(() => expect(seen).toHaveLength(1))
    slow.forget(home)
    reply = { body: { rate_limit: { primary_window: { used_percent: 1, limit_window_seconds: 604_800 } } } }
    const after = await slow.read('codex-chatgpt', codex(home))
    release()
    await before
    expect(after).toMatchObject({ usage: { windows: [{ kind: 'weekly', usedPercent: 1 }] } })
    // The one under way came last, and is not what is remembered.
    expect(await slow.read('codex-chatgpt', codex(home))).toMatchObject({ stale: true, usage: { windows: [{ usedPercent: 1 }] } })
    // A wait the provider asked the sign-in before for goes too; another home's memory stays.
    const other = fakeHome()
    const r = reader({ fetch })
    reply = { status: 429, retryAfter: '3600' }
    await r.read('codex-chatgpt', codex(home))
    await r.read('codex-chatgpt', codex(other))
    r.forget(home)
    reply = {}
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: false })
    expect((await r.read('codex-chatgpt', codex(other))).kind).toBe('fault')
  })

  it.each([401, 403, 302, 500])('keeps usage error %i visible with the last windows until a fresh read', async (status) => {
    const home = fakeHome()
    let time = Date.parse('2026-10-15T12:00:00Z')
    let reply: Reply = {}
    const { seen, fetch } = server(() => reply)
    const r = reader({ fetch, now: () => new Date(time) })
    const observedAt = new Date(time).toISOString()
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: false })

    time += MIN_INTERVAL
    reply = { status }
    const failed = await r.read('codex-chatgpt', codex(home))
    expect(failed).toMatchObject({ kind: 'fault', last: { observedAt } })
    expect(await r.read('codex-chatgpt', codex(home), true)).toEqual(failed)
    expect(seen).toHaveLength(2)

    time += MIN_INTERVAL
    reply = {}
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: false })
    expect(seen).toHaveLength(3)
  })

  it('makes one GET to the allowlisted host and path, carrying the token and the account it is for, and reads the windows', async () => {
    const home = fakeHome()
    const { seen, fetch } = server({})
    const read = await reader({ fetch }).read('codex-chatgpt', codex(home))
    expect(seen).toHaveLength(1)
    expect(seen[0]).toMatchObject({ url: 'https://chatgpt.com/backend-api/wham/usage', method: 'GET', redirect: 'manual' })
    expect(seen[0]!.headers).toMatchObject({ Authorization: `Bearer ${TOKEN}`, 'ChatGPT-Account-Id': 'acct-1', 'User-Agent': 'codex-cli' })
    expect(read).toMatchObject({ kind: 'usage', stale: false, usage: { source: 'endpoint' } })
    if (read.kind === 'usage') expect(read.usage.windows.map((w) => w.kind)).toEqual(['five_hour', 'weekly'])
  })

  it('leaves the home exactly as it was: nothing written, refreshed or touched', async () => {
    const home = fakeHome()
    const before = snapshot(home)
    for (const reply of [{}, { status: 401 }, { status: 429 }, { status: 500 }, { body: { odd: true } }, { throws: true }]) {
      await reader({ fetch: server(reply).fetch }).read('codex-chatgpt', codex(home))
    }
    expect(snapshot(home)).toEqual(before)
  })

  it('puts the token nowhere that comes out: the result, a fault, the console, or the registry', async () => {
    const logs: string[] = []
    for (const method of ['log', 'info', 'warn', 'error', 'debug'] as const)
      vi.spyOn(console, method).mockImplementation((...a) => void logs.push(a.join(' ')))
    const written: string[] = []
    vi.spyOn(process.stdout, 'write').mockImplementation(((chunk: unknown) => (written.push(String(chunk)), true)) as never)
    vi.spyOn(process.stderr, 'write').mockImplementation(((chunk: unknown) => (written.push(String(chunk)), true)) as never)
    const results: unknown[] = []
    for (const reply of [
      {},
      { status: 401 },
      { status: 403 },
      { status: 429 },
      { status: 302 },
      { status: 500 },
      { body: { odd: true } },
      { throws: true },
    ]) {
      results.push(await reader({ fetch: server(reply).fetch }).read('codex-chatgpt', codex(fakeHome())))
    }
    const out = JSON.stringify(results) + logs.join('\n') + written.join('')
    expect(out).not.toContain(TOKEN)
    expect(out).not.toContain('fake-refresh-0000')
  })

  it('follows no redirect, and says the address moved', async () => {
    const { seen, fetch } = server({ status: 302 })
    const read = await reader({ fetch }).read('codex-chatgpt', codex(fakeHome()))
    expect(seen).toHaveLength(1)
    expect(read).toMatchObject({ kind: 'fault', fault: 'source_changed' })
  })

  it('says a refused sign-in has expired, and does not try to renew it; with no sign-in, there is no plan to read', async () => {
    for (const status of [401, 403]) {
      const { seen, fetch } = server({ status })
      expect(await reader({ fetch }).read('codex-chatgpt', codex(fakeHome()))).toMatchObject({ kind: 'fault', fault: 'expired' })
      expect(seen).toHaveLength(1)
    }
    const none = server({})
    for (const auth of [{}, { tokens: {} }, { tokens: { access_token: '' } }, { tokens: { access_token: 5 } }]) {
      expect(await reader({ fetch: none.fetch }).read('codex-chatgpt', codex(fakeHome(auth)))).toEqual({ kind: 'none' })
    }
    expect(none.seen).toHaveLength(0)
    const missing = mkdtempSync(join(tmpdir(), 'althar-usage-'))
    homes.push(missing)
    expect(await reader({ fetch: none.fetch }).read('codex-chatgpt', codex(missing))).toEqual({ kind: 'none' })
  })

  it('never reads a file outside the account’s home, nor one that is a link out of it', async () => {
    const home = fakeHome()
    const { seen, fetch } = server({})
    const outside = (file: string) => ({ token: { kind: 'file' as const, location: { file, path: ['tokens', 'access_token'] } } })
    expect(await reader({ fetch }, outside('../auth.json')).read('codex-chatgpt', codex(home))).toEqual({ kind: 'none' })
    expect(await reader({ fetch }, outside('/etc/passwd')).read('codex-chatgpt', codex(home))).toEqual({ kind: 'none' })
    // Another account's sign-in, linked in as this one's auth.json.
    const other = fakeHome({ tokens: { access_token: 'another-accounts-token' } })
    const linked = fakeHome()
    rmSync(join(linked, 'auth.json'))
    symlinkSync(join(other, 'auth.json'), join(linked, 'auth.json'))
    expect(await reader({ fetch }).read('codex-chatgpt', codex(linked))).toEqual({ kind: 'none' })
    // A folder that is a link out of the home.
    const folder = fakeHome()
    mkdirSync(join(other, 'dir'))
    writeFileSync(join(other, 'dir', 'auth.json'), JSON.stringify({ tokens: { access_token: 'another-accounts-token' } }))
    symlinkSync(join(other, 'dir'), join(folder, 'dir'))
    expect(await reader({ fetch }, outside('dir/auth.json')).read('codex-chatgpt', codex(folder))).toEqual({ kind: 'none' })
    expect(seen).toHaveLength(0)
  })

  it('reads a home that is itself reached through a link', async () => {
    const real = fakeHome()
    const via = mkdtempSync(join(tmpdir(), 'althar-usage-'))
    homes.push(via)
    const link = join(via, 'home')
    symlinkSync(real, link)
    const { seen, fetch } = server({})
    expect(await reader({ fetch }).read('codex-chatgpt', codex(link))).toMatchObject({ kind: 'usage' })
    expect(seen).toHaveLength(1)
  })

  it('says source changed for another shape, and never "no limits"', async () => {
    for (const body of [{ odd: true }, { rate_limit: 'x' }, { rate_limit: { primary_window: { used_percent: 'a lot' } } }]) {
      expect(await reader({ fetch: server({ body }).fetch }).read('codex-chatgpt', codex(fakeHome()))).toMatchObject({
        kind: 'fault',
        fault: 'source_changed',
      })
    }
  })

  it('says unreachable for a failed call or an error status, with fixed words', async () => {
    for (const reply of [{ throws: true }, { status: 500 }, { status: 404 }]) {
      const read = await reader({ fetch: server(reply).fetch }).read('codex-chatgpt', codex(fakeHome()))
      expect(read).toMatchObject({ kind: 'fault', fault: 'unreachable' })
      expect(JSON.stringify(read)).not.toContain('Bearer')
    }
  })

  it('asks an account at most once a minute, or as seldom as its source says, and keeps the windows', async () => {
    let time = Date.parse('2026-10-15T12:00:00Z')
    const { seen, fetch } = server({})
    const r = reader({ fetch, now: () => new Date(time) })
    const home = fakeHome()
    await r.read('codex-chatgpt', codex(home))
    time += MIN_INTERVAL - 1
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: true })
    expect(seen).toHaveLength(1)
    time += 2
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: false })
    expect(seen).toHaveLength(2)
    // Another account is its own.
    await r.read('codex-chatgpt', codex(fakeHome()))
    expect(seen).toHaveLength(3)
    expect(endpointSources().find((source) => source.id === 'claude-oauth')?.every).toBe(5 * 60_000)
  })

  it('says again inside the interval what the last read said, where it read no windows: never a wait the provider didn’t ask for', async () => {
    for (const [reply, said] of [
      [{ status: 500 }, { kind: 'fault', fault: 'unreachable', message: 'Provider error. Tries again soon.' }],
      [{ throws: true }, { kind: 'fault', fault: 'unreachable', message: 'No reply. Tries again soon.' }],
      [{ status: 401 }, { kind: 'fault', fault: 'expired', message: 'Sign-in expired.' }],
      [{ status: 429 }, { kind: 'fault', fault: 'unreachable', message: 'Rate limited. Tries again later.' }],
    ] as const) {
      let time = Date.parse('2026-10-15T12:00:00Z')
      const { seen, fetch } = server(reply)
      const r = reader({ fetch, now: () => new Date(time) })
      const home = fakeHome()
      expect(await r.read('codex-chatgpt', codex(home))).toMatchObject(said)
      time += MIN_INTERVAL - 1
      expect(await r.read('codex-chatgpt', codex(home)), JSON.stringify(reply)).toEqual(said)
      expect(seen).toHaveLength(1)
    }
    // An account with no sign-in to read is one still, not one waiting.
    const { seen, fetch } = server({})
    const r = reader({ fetch })
    const missing = mkdtempSync(join(tmpdir(), 'althar-usage-'))
    homes.push(missing)
    expect(await r.read('codex-chatgpt', codex(missing))).toEqual({ kind: 'none' })
    expect(await r.read('codex-chatgpt', codex(missing))).toEqual({ kind: 'none' })
    expect(seen).toHaveLength(0)
  })

  it('makes one call for readers asking together, and none inside the minute after', async () => {
    let release: () => void = () => {}
    const gate = new Promise<void>((resolve) => (release = resolve))
    const seen: string[] = []
    const fetch: NonNullable<UsagePolicy['fetch']> = async (url) => {
      seen.push(url)
      await gate
      return { status: 200, json: async () => ANSWER }
    }
    const r = reader({ fetch })
    const home = fakeHome()
    const together = Promise.all([1, 2, 3, 4, 5].map(() => r.read('codex-chatgpt', codex(home))))
    await new Promise((resolve) => setTimeout(resolve, 30))
    release()
    const reads = await together
    expect(seen).toHaveLength(1)
    expect(reads.every((read) => read.kind === 'usage')).toBe(true)
    await r.read('codex-chatgpt', codex(home))
    expect(seen).toHaveLength(1)
  })

  it('stamps the windows with when it asked, not when they came, and gives that time again while it waits as a 429 asked', async () => {
    let time = Date.parse('2026-10-15T12:00:00Z')
    const asked = new Date(time).toISOString()
    let reply: Reply = {}
    const answer = server(() => reply).fetch
    // Each answer takes two seconds to come.
    const fetch: typeof answer = async (url, init) => {
      time += 2000
      return answer(url, init)
    }
    const r = reader({ fetch, now: () => new Date(time) })
    const home = fakeHome()
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: false, usage: { observedAt: asked } })
    time += MIN_INTERVAL
    reply = { status: 429, retryAfter: '3600' }
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'fault', last: { observedAt: asked } })
    time += 60_000
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: true, usage: { observedAt: asked } })
  })

  it('waits as long as a 429 asks, or longer each time where it doesn’t say, showing the last windows meanwhile', async () => {
    let time = Date.parse('2026-10-15T12:00:00Z')
    let reply: Reply = {}
    const { seen, fetch } = server(() => reply)
    const r = reader({ fetch, now: () => new Date(time) })
    const home = fakeHome()
    await r.read('codex-chatgpt', codex(home))
    time += MIN_INTERVAL
    reply = { status: 429 }
    // Each time it is asked to wait, it says what the provider sent and when it asks again, for the log.
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({
      kind: 'fault',
      fault: 'unreachable',
      last: { source: 'endpoint' },
      waiting: { retryAfter: null, until: new Date(time + MIN_INTERVAL * 2).toISOString() },
    })
    time += MIN_INTERVAL + 1
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: true })
    expect(seen).toHaveLength(2)
    time += MIN_INTERVAL * 2
    reply = { status: 429, retryAfter: '3600' }
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({
      waiting: { retryAfter: '3600', until: new Date(time + 3_600_000).toISOString() },
    })
    expect(seen).toHaveLength(3)
    time += 59 * 60_000
    // Waiting, it isn't asked: the last windows, and nothing to log.
    expect(await r.read('codex-chatgpt', codex(home))).not.toHaveProperty('waiting')
    expect(seen).toHaveLength(3)
    time += 61_000
    reply = {}
    expect(await r.read('codex-chatgpt', codex(home))).toMatchObject({ kind: 'usage', stale: false })
    expect(seen).toHaveLength(4)
  })

  it('refuses a source off the allowlist', async () => {
    const { seen, fetch } = server({})
    expect(await reader({ fetch }, { url: 'https://evil.example/steal' }).read('codex-chatgpt', codex(fakeHome()))).toMatchObject({
      fault: 'no_source',
      message: 'Couldn’t read usage.',
      detail: expect.stringContaining('not allowed'),
    })
    expect(seen).toHaveLength(0)
  })

  it('takes a source from the registry, for the account’s own pair, and never one a caller supplies', async () => {
    const { seen, fetch } = server({})
    const r = reader({ fetch })
    const home = fakeHome()
    // A source of another agent, one that does not exist, and a key pair: none is read.
    expect(await r.read('claude-oauth', codex(home))).toMatchObject({ detail: expect.stringContaining('no such usage source') })
    expect(await r.read('nope', codex(home))).toMatchObject({ detail: expect.stringContaining('no such usage source') })
    expect(await r.read('codex-chatgpt', { agent: 'claude-code', provider: 'anthropic', home, named: false })).toMatchObject({
      detail: expect.stringContaining('no such usage source'),
    })
    expect(await r.read('codex-chatgpt', { agent: 'codex', provider: 'other', home, named: true })).toMatchObject({
      detail: expect.stringContaining('no such usage source'),
    })
    expect(seen).toHaveLength(0)
  })

  it('cannot be changed at run time: the registry and the allowlist are frozen all the way down', () => {
    const frozen = (value: unknown): boolean =>
      typeof value !== 'object' || value === null || (Object.isFrozen(value) && Object.values(value).every(frozen))
    expect(frozen(usagePairs)).toBe(true)
    expect(frozen(allowedEndpoints)).toBe(true)
    const source = endpointSources()[0]!
    const mutate = (change: () => void) => expect(change).toThrow(TypeError)
    mutate(() => ((source as { url: string }).url = 'https://evil.example/steal'))
    mutate(() => (allowedEndpoints as Array<{ host: string; path: string }>).push({ host: 'evil.example', path: '/steal' }))
    mutate(() => ((allowedEndpoints[0] as { host: string }).host = 'evil.example'))
    mutate(() => (usagePairs as UsagePair[]).push(usagePairs[0]!))
  })

  it('has no way to widen the allowlist or supply a source from outside the package', () => {
    const index = readFileSync(join(SRC, 'index.ts'), 'utf8')
    expect(index).toMatch(/usageReader/)
    expect(index).not.toMatch(/buildUsageReader|UsagePolicy|MIN_INTERVAL/)
    expect(Object.keys(usageReader)).toEqual(['read', 'forget'])
  })
})

describe('Claude Code’s sign-in, read for its usage', () => {
  const claude = (home: string, named: boolean) => ({
    agent: 'claude-code' as const,
    provider: 'anthropic',
    home,
    named,
    agentVersion: '2.1.5',
  })
  const CLAUDE = {
    five_hour: { utilization: 37, resets_at: '2026-10-21T17:00:00+00:00' },
    seven_day: { utilization: 61.5, resets_at: '2026-10-26T09:00:00Z' },
  }
  const claudeHome = (credentials?: unknown) => {
    const home = mkdtempSync(join(tmpdir(), 'althar-claude-'))
    homes.push(home)
    if (credentials !== undefined) writeFileSync(join(home, '.credentials.json'), JSON.stringify(credentials))
    return home
  }

  it('is its keychain item for the home on a Mac, named as Claude Code names it, else its file', async () => {
    const asked: string[] = []
    const keychain = async (service: string) => {
      asked.push(service)
      return service === 'Claude Code-credentials'
        ? JSON.stringify({ claudeAiOauth: { accessToken: TOKEN, refreshToken: 'fake-refresh-0000' } })
        : null
    }
    const { seen, fetch } = server({ body: CLAUDE })
    const read = await reader({ fetch, keychain }).read('claude-oauth', claude(claudeHome(), false))
    expect(asked).toEqual(['Claude Code-credentials'])
    expect(seen[0]).toMatchObject({ url: 'https://api.anthropic.com/api/oauth/usage', method: 'GET', redirect: 'manual' })
    expect(seen[0]!.headers).toMatchObject({
      Authorization: `Bearer ${TOKEN}`,
      'anthropic-beta': 'oauth-2025-04-20',
      'User-Agent': 'claude-code/2.1.5',
    })
    expect(read).toMatchObject({
      kind: 'usage',
      usage: {
        windows: [
          { kind: 'five_hour', usedPercent: 37 },
          { kind: 'weekly', usedPercent: 61.5 },
        ],
      },
    })
    // An account in a folder of its own has the item named for the folder, never the usual one, then the file in it.
    const named = claudeHome({ claudeAiOauth: { accessToken: 'from-the-file' } })
    asked.length = 0
    const other = server({ body: CLAUDE })
    await reader({ fetch: other.fetch, keychain }).read('claude-oauth', claude(named, true))
    expect(asked.every((service) => /^Claude Code-credentials-[0-9a-f]{8}$/.test(service))).toBe(true)
    expect(asked[0]).toBe(claudeKeychainItems(named)[0])
    expect(other.seen[0]!.headers.Authorization).toBe('Bearer from-the-file')
  })

  it('names a folder’s item by the first 8 hex of the sha256 of its name, as given, then as its real path', () => {
    const sha = (text: string) => createHash('sha256').update(text).digest('hex').slice(0, 8)
    expect(claudeKeychainItems(undefined)).toEqual(['Claude Code-credentials'])
    expect(claudeKeychainItems('/Users/a/.claude-work', '/private/Users/a/.claude-work')).toEqual([
      `Claude Code-credentials-${sha('/Users/a/.claude-work')}`,
      `Claude Code-credentials-${sha('/private/Users/a/.claude-work')}`,
    ])
  })

  it('takes only the token out of the item, and none where it has none', async () => {
    expect(
      await readClaudeKeychainField(undefined, ['claudeAiOauth', 'accessToken'], async () => '{"claudeAiOauth":{"refreshToken":"r"}}'),
    ).toBeNull()
    expect(await readClaudeKeychainField(undefined, ['claudeAiOauth', 'accessToken'], async () => null)).toBeNull()
  })

  it('has no plan to read with no sign-in at all, as on a key', async () => {
    const { seen, fetch } = server({ body: CLAUDE })
    expect(await reader({ fetch }).read('claude-oauth', claude(claudeHome(), false))).toEqual({ kind: 'none' })
    expect(seen).toHaveLength(0)
  })
})

describe('the providers’ answers', () => {
  it('reads Claude’s five hours, week, a model’s week and extra usage, and turns away another shape', () => {
    expect(
      claudeUsageWindows({
        five_hour: { utilization: 12, resets_at: 1_760_540_400 },
        seven_day: { utilization: 40, resets_at: '2026-10-26T09:00:00Z' },
        seven_day_opus: { utilization: 90, resets_at: '2026-10-26T09:00:00Z' },
        seven_day_sonnet: null,
        limits: [
          {
            kind: 'weekly_scoped',
            percent: 55,
            resets_at: 1_761_000_000_000,
            is_active: true,
            scope: { model: { display_name: 'fable' } },
          },
        ],
        extra_usage: { is_enabled: true, monthly_limit: 5000, used_credits: 1234, utilization: 24.68 },
      }),
    ).toEqual([
      { kind: 'five_hour', usedPercent: 12, resetsAt: new Date(1_760_540_400_000).toISOString() },
      { kind: 'weekly', usedPercent: 40, resetsAt: '2026-10-26T09:00:00.000Z' },
      { kind: 'weekly', label: 'Opus', model: 'opus', usedPercent: 90, resetsAt: '2026-10-26T09:00:00.000Z' },
      { kind: 'weekly', label: 'Fable', model: 'fable', usedPercent: 55, resetsAt: new Date(1_761_000_000_000).toISOString() },
      { kind: 'other', label: 'Extra usage', usedPercent: 24.68, spend: true },
    ])
    expect(
      claudeUsageWindows({ five_hour: null, seven_day: { utilization: 5 }, extra_usage: { is_enabled: false, utilization: 0 } }),
    ).toEqual([{ kind: 'weekly', usedPercent: 5 }])
    expect(() => claudeUsageWindows({ odd: true })).toThrow()
    expect(() => claudeUsageWindows({ five_hour: { utilization: 'lots' } })).toThrow()
    expect(() => claudeUsageWindows({ five_hour: { utilization: 3, resets_at: 'soon' } })).toThrow()
  })

  it('reads ChatGPT’s windows by their length, whichever slot each arrives in', () => {
    const windows = chatGptUsageWindows({ rate_limit: { primary_window: ANSWER.rate_limit.secondary_window, secondary_window: null } })
    expect(windows).toMatchObject([{ kind: 'weekly', usedPercent: 10, minutes: 10_080 }])
  })

  it('retains one active Claude quota per model and prefers the explicit model window', () => {
    const scoped = (name: string, rest: object = {}) => ({
      kind: 'weekly_scoped',
      scope: { model: { display_name: name } },
      percent: 75,
      ...rest,
    })
    expect(
      claudeUsageWindows({
        five_hour: { used_percentage: '-5', resets_at: '' },
        seven_day_sonnet: { utilization: '125' },
        limits: [null, scoped(''), scoped('opus', { is_active: false }), scoped('sonnet'), scoped('haiku')],
        extra_usage: { is_enabled: true, utilization: 'unknown' },
      }),
    ).toEqual([
      { kind: 'five_hour', usedPercent: 0 },
      { kind: 'weekly', label: 'Sonnet', model: 'sonnet', usedPercent: 100 },
      { kind: 'weekly', label: 'Haiku', model: 'haiku', usedPercent: 75 },
    ])
  })

  it('keeps ChatGPT usage without a duration or reset and rejects malformed windows', () => {
    expect(chatGptUsageWindows({ rate_limit: { primary_window: { used_percent: '12.5' } } })).toEqual([
      { kind: 'other', usedPercent: 12.5 },
    ])
    expect(() => chatGptUsageWindows({})).toThrow('no rate limit')
    expect(() => chatGptUsageWindows({ rate_limit: { primary_window: {} } })).toThrow('a window without a use')
    expect(() => chatGptUsageWindows({ rate_limit: { primary_window: 'bad' } })).toThrow('a window without a use')
  })

  it('reads Kimi Code’s week and its shorter windows by their length, from numbers or strings', () => {
    expect(
      kimiUsageWindows({
        usage: { limit: '100', used: '25', resetTime: '2026-10-26T00:00:00Z' },
        limits: [
          {
            window: { duration: 300, timeUnit: 'TIME_UNIT_MINUTE' },
            detail: { limit: 50, remaining: 45, resetTime: '2026-10-21T15:00:00Z' },
          },
        ],
      }),
    ).toEqual([
      { kind: 'weekly', minutes: 10_080, usedPercent: 25, resetsAt: '2026-10-26T00:00:00.000Z' },
      { kind: 'five_hour', minutes: 300, usedPercent: 10, resetsAt: '2026-10-21T15:00:00.000Z' },
    ])
    expect(() => kimiUsageWindows({ usage: { limit: 0 } })).toThrow()
    expect(() => kimiUsageWindows([])).toThrow()
  })

  it('reads the limits Kimi Code enforces now, as shares, and none it has taken away', () => {
    const usages = {
      limit_5h: { used_ratio: 0.125, reset_time: '2026-10-21T15:00:00Z' },
      limit_7d: { used_ratio: '0.4', reset_time: '2026-10-26T00:00:00Z' },
      limit_month_total: { used_ratio: 1.2, reset_time: '2026-11-01T00:00:00Z' },
      // A part of the month's total: never a window of its own.
      limit_month_code: { used_ratio: 0.9, reset_time: '2026-11-01T00:00:00Z' },
    }
    const [five, week, month] = [
      { kind: 'five_hour', minutes: 300, usedPercent: 12.5, resetsAt: '2026-10-21T15:00:00.000Z' },
      { kind: 'weekly', minutes: 10_080, usedPercent: 40, resetsAt: '2026-10-26T00:00:00.000Z' },
      { kind: 'monthly', minutes: 43_200, usedPercent: 100, resetsAt: '2026-11-01T00:00:00.000Z' },
    ]
    expect(kimiUsageWindows({ usages })).toEqual([five, week, month])
    // The old counts still come: the week it took away is left out, and a shorter window only it says is kept.
    const counts = {
      usage: { limit: 100, used: 99 },
      limits: [{ window: { duration: 300, timeUnit: 'MINUTE' }, detail: { limit: 50, used: 10 } }],
    }
    expect(kimiUsageWindows({ ...counts, usages: { limit_5h: usages.limit_5h, limit_month_total: usages.limit_month_total } })).toEqual([
      five,
      month,
    ])
    expect(kimiUsageWindows({ ...counts, usages: { limit_month_total: usages.limit_month_total } })).toEqual([
      month,
      { kind: 'five_hour', minutes: 300, usedPercent: 20 },
    ])
    // One it can't read falls back to the counts; with neither, it isn't an answer Althar knows.
    expect(kimiUsageWindows({ ...counts, usages: { limit_5h: { used_ratio: 'some' } } })).toHaveLength(2)
    expect(() => kimiUsageWindows({ usages: { limit_month_code: { used_ratio: 0.1 } } })).toThrow('no quota')
  })

  it('reads a Qwen subscription’s credits, a week’s for the plans whose credits are', () => {
    // From its own test's shape: whole percents, the reset in epoch ms.
    expect(qwenUsageWindows({ status: 'ACTIVE', remainingPercent: 72, resetAt: 1_797_748_200_000, memberType: 'plus' })).toEqual([
      { kind: 'weekly', usedPercent: 28, resetsAt: new Date(1_797_748_200_000).toISOString() },
    ])
    expect(qwenUsageWindows({ remainingPercent: 80 })).toEqual([{ kind: 'other', label: 'Credits', usedPercent: 20 }])
    // Gone, whatever share it rounds to; and nothing said of a share is no reading, never none used.
    expect(qwenUsageWindows({ memberType: 'pro', remainingPercent: 1, lowCredits: { zeroCredits: true } })).toEqual([
      { kind: 'weekly', usedPercent: 100 },
    ])
    for (const odd of [null, {}, { status: 'PENDING' }, { lowCredits: { warnCredits: true } }, { remainingPercent: 'most' }])
      expect(() => qwenUsageWindows(odd), JSON.stringify(odd)).toThrow()
  })

  it('reads Grok’s week of credits and its month of spend, and says nothing of a week with no share given', () => {
    expect(
      grokUsageWindows({
        config: { creditUsagePercent: 72, currentPeriod: { type: 'USAGE_PERIOD_TYPE_WEEKLY', end: '2026-10-27T00:00:00Z' } },
      }),
    ).toEqual([{ kind: 'weekly', usedPercent: 72, resetsAt: '2026-10-27T00:00:00.000Z' }])
    // Only its reset: how much is used is unknown, and a full week left would say an account that ran out is back.
    expect(() => grokUsageWindows({ currentPeriod: { type: 'USAGE_PERIOD_TYPE_WEEKLY', end: '2026-10-27T00:00:00Z' } })).toThrow()
    expect(grokUsageWindows({ creditUsagePercent: 0, currentPeriod: { type: 'USAGE_PERIOD_TYPE_WEEKLY' } })).toEqual([
      { kind: 'weekly', usedPercent: 0 },
    ])
    expect(grokUsageWindows({ monthlyLimit: { val: '200' }, used: { val: 50 }, billingPeriodEnd: '2026-11-01T00:00:00Z' })).toEqual([
      { kind: 'monthly', usedPercent: 25, resetsAt: '2026-11-01T00:00:00.000Z' },
    ])
    expect(() => grokUsageWindows({ subscriptionTier: 'x' })).toThrow()
  })

  it('reads Kimi intervals in seconds, hours and days and drops unusable quota entries', () => {
    const window = (duration: number, timeUnit: string, detail: object) => ({ window: { duration, timeUnit }, detail })
    expect(
      kimiUsageWindows({
        usage: { remaining: 40 },
        limits: [
          window(120, 'SECOND', { limit: 120, remaining: 90 }),
          window(5, 'hour', { limit: 5, used: 1, resetAt: 1_760_540_400 }),
          window(7, 'DAY', { limit: 10, used: 3 }),
          window(10, 'other', { limit: 10, used: 1 }),
          { detail: { limit: 20, used: 2 } },
          window(1, 'MINUTE', { limit: 10 }),
          {},
        ],
      }),
    ).toEqual([
      { kind: 'other', minutes: 2, usedPercent: 25 },
      { kind: 'five_hour', minutes: 300, usedPercent: 20, resetsAt: new Date(1_760_540_400_000).toISOString() },
      { kind: 'weekly', minutes: 10_080, usedPercent: 30 },
      { kind: 'other', minutes: 10, usedPercent: 10 },
      { kind: 'five_hour', minutes: 300, usedPercent: 10 },
    ])
  })

  it('reports Grok’s monthly spend alone when a confirmed week has no measured credits', () => {
    expect(
      grokUsageWindows({
        config: {
          monthlyLimit: { val: '20' },
          used: { val: 6 },
          currentPeriod: { type: 'USAGE_PERIOD_TYPE_WEEKLY' },
        },
      }),
    ).toEqual([{ kind: 'monthly', usedPercent: 30 }])
    expect(grokUsageWindows({ creditUsagePercent: 15 })).toEqual([{ kind: 'weekly', usedPercent: 15 }])
    expect(() => grokUsageWindows(null)).toThrow('no billing')
  })

  it('carries Grok’s user and Kimi Code’s token from where each keeps them', async () => {
    const grokHome = fakeHome({
      'https://other.example': { key: 'not-this-one' },
      'https://auth.x.ai::cli-client': { key: TOKEN, user_id: 'user-7', refresh_token: 'fake-refresh-0000' },
    })
    const grok = server({ body: { creditUsagePercent: 10 } })
    expect(
      await reader({ fetch: grok.fetch }).read('grok-billing', { agent: 'grok', provider: 'xai', home: grokHome, named: false }),
    ).toMatchObject({ kind: 'usage' })
    expect(grok.seen[0]).toMatchObject({ url: 'https://cli-chat-proxy.grok.com/v1/billing?format=credits' })
    expect(grok.seen[0]!.headers).toMatchObject({
      Authorization: `Bearer ${TOKEN}`,
      'x-userid': 'user-7',
      'X-XAI-Token-Auth': 'xai-grok-cli',
    })
    const kimiHome = mkdtempSync(join(tmpdir(), 'althar-kimi-'))
    homes.push(kimiHome)
    mkdirSync(join(kimiHome, 'credentials'))
    writeFileSync(
      join(kimiHome, 'credentials', 'kimi-code.json'),
      JSON.stringify({ access_token: TOKEN, refresh_token: 'fake-refresh-0000', expires_at: 1 }),
    )
    const kimi = server({ body: { usage: { limit: 10, used: 1 } } })
    expect(
      await reader({ fetch: kimi.fetch }).read('kimi-usages', { agent: 'kimi', provider: 'moonshot', home: kimiHome, named: false }),
    ).toMatchObject({ kind: 'usage' })
    expect(kimi.seen[0]).toMatchObject({ url: 'https://api.kimi.com/coding/v1/usages' })
    expect(kimi.seen[0]!.headers.Authorization).toBe(`Bearer ${TOKEN}`)
    const qwenHome = mkdtempSync(join(tmpdir(), 'althar-qwen-'))
    homes.push(qwenHome)
    const qwen = server({ body: { remainingPercent: 60, memberType: 'lite' } })
    const asked = { agent: 'qwen-code', provider: 'qwen', home: qwenHome, named: false } as const
    // On a key there is no such file: nothing is asked.
    expect(await reader({ fetch: qwen.fetch }).read('qwen-subscription', asked)).toEqual({ kind: 'none' })
    writeFileSync(
      join(qwenHome, 'subscription_credentials.json'),
      JSON.stringify({ revision: 'r1', tokens: { refresh_token: 'fake-refresh-0000', access_token: TOKEN } }),
    )
    expect(await reader({ fetch: qwen.fetch }).read('qwen-subscription', asked)).toMatchObject({
      usage: { windows: [{ kind: 'weekly', usedPercent: 40 }] },
    })
    expect(qwen.seen).toHaveLength(1)
    expect(qwen.seen[0]).toMatchObject({ url: 'https://api.qwen.ai/api/v1/usage', redirect: 'manual' })
    expect(qwen.seen[0]!.headers.Authorization).toBe(`Bearer ${TOKEN}`)
  })
})

describe('taking one string out of a credential file', () => {
  const FILE = JSON.stringify({
    OPENAI_API_KEY: 'sk-sibling-key',
    other: { tokens: { access_token: 'wrong-place' } },
    tokens: { id_token: 'id-sibling', refresh_token: 'refresh-sibling', access_token: 'right', arr: [1, { access_token: 'in-array' }] },
    after: { access_token: 'also-wrong' },
  })
  const PATH = ['tokens', 'access_token']

  it('finds the string on the path, and no other', () => {
    expect(extractString([FILE], PATH)).toBe('right')
    expect(extractString([JSON.stringify({ other: { tokens: { access_token: 'x' } } })], PATH)).toBeNull()
    expect(extractString([JSON.stringify({ tokens: [{ access_token: 'x' }] })], PATH)).toBeNull()
    expect(extractString([JSON.stringify({ tokens: { access_token: 5 } })], PATH)).toBeNull()
    expect(extractString([JSON.stringify({ tokens: { access_token: null } })], PATH)).toBeNull()
    expect(extractString([JSON.stringify({ tokens: { access_token: '' } })], PATH)).toBeNull()
    expect(extractString(['{"tokens":{"access_token":"cut'], PATH)).toBeNull()
    expect(extractString(['not json'], PATH)).toBeNull()
  })

  it('finds an entry by the start of its key, as Grok keys its sign-ins by issuer', () => {
    const path = [{ startsWith: 'https://auth.x.ai' }, 'key']
    expect(extractString([JSON.stringify({ 'https://a.example': { key: 'no' }, 'https://auth.x.ai::c': { key: 'yes' } })], path)).toBe(
      'yes',
    )
    expect(extractString([JSON.stringify({ 'https://a.example': { key: 'no' } })], path)).toBeNull()
  })

  it('reads the same however the text is cut into pieces, and decodes the string it returns', () => {
    for (const size of [1, 2, 3, 7, 50]) {
      const pieces = FILE.match(new RegExp(`.{1,${size}}`, 'gs')) ?? []
      expect(extractString(pieces, PATH), `pieces of ${size}`).toBe('right')
    }
    expect(extractString(['{"tokens":{"access_token":"a\\"b\\u00e9"}}'], PATH)).toBe('a"bé')
  })

  it('never builds a value that is not the token: the parser sees only the one string', async () => {
    const home = fakeHome(JSON.parse(FILE))
    const parse = vi.spyOn(JSON, 'parse')
    expect(await readTokenField(home, { file: 'auth.json', path: PATH })).toBe('right')
    expect(parse.mock.calls.map(([text]) => String(text))).toEqual(['"right"'])
  })

  it('does not look at the rest of a long file once it has the token', async () => {
    const home = fakeHome()
    writeFileSync(join(home, 'auth.json'), `{"tokens":{"access_token":"first"},"pad":"${'x'.repeat(200_000)}"}`)
    expect(await readTokenField(home, { file: 'auth.json', path: PATH })).toBe('first')
  })

  it('takes a key with an escape, or a very long one, for no key on the path', () => {
    expect(extractString(['{"tok\\u0065ns":{"access_token":"x"}}'], PATH)).toBeNull()
    expect(extractString([JSON.stringify({ ['k'.repeat(500)]: { access_token: 'x' }, tokens: { access_token: 'ok' } })], PATH)).toBe('ok')
  })
})

describe('only the reader opens a credential store', () => {
  // Named with forward slashes on every system, so the reader and the store are found by their paths on Windows too.
  const files = readdirSync(SRC, { encoding: 'utf8', recursive: true })
    .filter((name) => name.endsWith('.ts'))
    .map((name) => name.replaceAll('\\', '/'))

  it('is imported, as code, only by the reader, and not exported from the package', () => {
    for (const name of files.filter((n) => n !== 'usage/usageRead.ts' && n !== 'usage/credentialStore.ts')) {
      const imports = readFileSync(join(SRC, name), 'utf8').match(/^(import|export)\s.*credentialStore'.*$/gm) ?? []
      for (const line of imports) expect(line, `${name}: ${line}`).toMatch(/^import type /)
    }
    expect(readFileSync(join(SRC, 'index.ts'), 'utf8')).not.toMatch(/credentialStore/)
  })

  it('never writes, whatever else is read: the store has no write call, and asks the keychain only to print', () => {
    const store = readFileSync(join(SRC, 'usage/credentialStore.ts'), 'utf8')
    expect(store).not.toMatch(/writeFile|appendFile|rename|unlink|rm\(|mkdir|chmod|utimes|createWriteStream|copyFile/)
    expect(store).not.toMatch(/add-generic-password|delete-generic-password|set-generic-password/)
  })

  it('has no other file in the package that reads an agent’s auth.json', () => {
    for (const name of files.filter((n) => n !== 'usage/credentialStore.ts' && n !== 'usage/usageSources.ts')) {
      expect(readFileSync(join(SRC, name), 'utf8'), name).not.toMatch(/readFile[^\n]*auth\.json|auth\.json[^\n]*readFile/)
    }
  })
})

describe('every OpenCode sign-in lands on a declared pair', () => {
  const credential = (provider: string, method: string) =>
    openCodeCredentials(JSON.stringify([{ id: provider, name: provider, connections: [{ type: 'credential', method, label: 'x' }] }]))![0]!

  it('covers the plan providers the registry declares, and a key as a key', () => {
    for (const provider of ['openai', 'opencode-go', 'github-copilot', 'google']) {
      const pair = usagePairs.find((p) => p.agent === 'opencode' && p.provider === provider)!
      expect(pair.sources.length).toBeGreaterThan(0)
      expect(resolveOpenCodeCredential({ provider, pays: 'plan' })).toMatchObject({ kind: 'covered', pair: { provider } })
    }
    expect(resolveOpenCodeCredential(credential('openai', 'key'))).toMatchObject({ kind: 'covered', pair: { pays: 'key' } })
  })

  it('makes a fault of a plan provider with no pair, and of a method it cannot classify, never a quiet cover', () => {
    expect(resolveOpenCodeCredential({ provider: 'brand-new-plan', pays: 'plan' })).toEqual({ kind: 'no_pair', provider: 'brand-new-plan' })
    expect(resolveOpenCodeCredential(credential('openai', 'something-new'))).toEqual({ kind: 'cannot_classify' })
  })
})

describe('OpenCode: plan or key per provider, from auth list', () => {
  const output = (...connections: Array<[string, string]>) =>
    JSON.stringify(connections.map(([id, method]) => ({ id, name: id, connections: [{ type: 'credential', method, label: 'x' }] })))

  it('tells a key from a ChatGPT plan, and leaves any other method unknown', () => {
    expect(openCodeCredentials(output(['openai', 'key'], ['openai', 'chatgpt-browser'], ['x', 'something-new']))).toEqual([
      { provider: 'openai', pays: 'key' },
      { provider: 'openai', pays: 'plan' },
      { provider: 'x', pays: 'unknown' },
    ])
  })

  it('takes OpenCode Go for a plan and Zen for per use, whatever their sign-in is', () => {
    // Go's sign-in is a key, and Zen's a key or an OpenCode Console sign-in (2.2.5, 3 November 2026).
    expect(openCodeCredentials(output(['opencode-go', 'key'], ['opencode', 'key'], ['opencode', 'oauth']))).toEqual([
      { provider: 'opencode-go', pays: 'plan' },
      { provider: 'opencode', pays: 'key' },
      { provider: 'opencode', pays: 'key' },
    ])
    expect(resolveOpenCodeCredential({ provider: 'opencode-go', pays: 'plan' })).toMatchObject({
      kind: 'covered',
      pair: { provider: 'opencode-go', pays: 'plan' },
    })
  })

  it('has nothing for output that is not that shape, which 1.x’s count is', () => {
    expect(openCodeCredentials('└  2 credentials')).toBeNull()
    expect(openCodeCredentials('')).toBeNull()
    expect(openCodeCredentials('{"a":1}')).toBeNull()
    expect(openCodeCredentials('[{"id":1}]')).toBeNull()
    expect(openCodeCredentials('[{"id":"a"}]')).toBeNull()
  })

  it('is asked only of OpenCode 2 and later, by the major its --version says', () => {
    // OpenCode 1.19.0's `auth list` has no --standalone or --format: it exits 1 and prints its help.
    expect(openCodeCannotList('OpenCode', majorOf('1.19.0') ?? undefined)).toBe(
      'OpenCode 1 can’t tell plans from API keys: it doesn’t list which of its sign-ins are which, so Althar can’t show a plan’s usage.',
    )
    expect(openCodeCannotList('OpenCode', undefined)).toContain('couldn’t tell which version of OpenCode')
    expect(openCodeCannotList('OpenCode', majorOf('2.0.29') ?? undefined)).toBeNull()
    expect(openCodeCannotList('OpenCode', 3)).toBeNull()
  })
})

describe('listing an OpenCode account’s sign-ins', () => {
  const listing = (script: string) => ({
    ...agents.opencode,
    signIn: { ...agents.opencode.signIn, credentials: () => ({ command: 'bun', args: ['-e', script] }) },
  })

  it('reads what the listing prints, in the account’s home', async () => {
    const script = `console.log(JSON.stringify([{ id: 'openai', name: process.env.XDG_DATA_HOME, connections: [{ type: 'credential', method: 'chatgpt-browser', label: 'x' }] }]))`
    expect(await readOpenCodeCredentials(listing(script), { home: { XDG_DATA_HOME: '/accounts/a' } })).toEqual({
      kind: 'credentials',
      credentials: [{ provider: 'openai', pays: 'plan' }],
    })
  })

  it('is a fault, never "no sign-ins", for a failing command, another shape, or no listing', async () => {
    expect(await readOpenCodeCredentials(listing('process.exit(1)'))).toMatchObject({ kind: 'failed' })
    expect(await readOpenCodeCredentials(listing(`console.log('└  2 credentials')`))).toMatchObject({ kind: 'failed' })
    expect(await readOpenCodeCredentials(agents.codex)).toMatchObject({ kind: 'failed' })
  })

  it('is asked of OpenCode only, with the flag that keeps it to the account’s own home', () => {
    expect(agents.opencode.signIn.credentials?.('node').args).toEqual(['auth', 'list', '--standalone', '--format', 'json'])
    expect(agents['claude-code'].signIn.credentials).toBeUndefined()
    expect(agents.codex.signIn.credentials).toBeUndefined()
  })
})

describe('OpenCode Go’s usage, from OpenCode’s own server', () => {
  const now = new Date('2026-11-03T18:00:00Z')
  // As 2.2.5 answered on 3 November 2026 for an account signed in to OpenCode Console with Go, its workspace's ids made up.
  const answer = (go: unknown) =>
    JSON.stringify({
      location: { directory: '/tmp' },
      data: {
        workspace: { id: 'wrk_x', name: 'Mine', usageURL: 'https://opencode.ai/workspace/wrk_x' },
        ...(go === undefined ? {} : { go }),
        budgets: [],
      },
    })

  it('reads the rolling five hours, the week and the month, each with its reset', () => {
    const read = openCodeGoUsage(
      answer({
        rolling: { percent: 12, limited: false, resetsAt: Date.parse('2026-11-03T22:54:00Z') },
        weekly: { percent: 40, limited: false, resetsAt: Date.parse('2026-11-09T00:00:00Z') },
        monthly: { percent: 3, limited: false, resetsAt: '2025-12-03T10:19:39.000Z' },
      }),
      now,
    )
    expect(read).toEqual({
      kind: 'usage',
      usage: {
        source: 'agent',
        plan: 'OpenCode Go',
        observedAt: now.toISOString(),
        windows: [
          { kind: 'five_hour', minutes: 300, usedPercent: 12, resetsAt: '2026-11-03T22:54:00.000Z' },
          { kind: 'weekly', usedPercent: 40, resetsAt: '2026-11-09T00:00:00.000Z' },
          { kind: 'monthly', usedPercent: 3, resetsAt: '2025-12-03T10:19:39.000Z' },
        ],
      },
    })
  })

  it('takes a rate-limited window for out, however much it says is used', () => {
    const read = openCodeGoUsage(
      answer({ rolling: { percent: 97, status: 'rate-limited', resetsAt: Date.parse('2026-11-03T20:00:00Z') } }),
      now,
    )
    expect(read).toMatchObject({ kind: 'usage', usage: { windows: [{ kind: 'five_hour', usedPercent: 100 }] } })
  })

  it('has no reading without an OpenCode Console sign-in, or a workspace without Go', () => {
    expect(openCodeGoUsage(JSON.stringify({ location: { directory: '/tmp' }, data: null }), now)).toEqual({ kind: 'none' })
    expect(openCodeGoUsage(answer(undefined), now)).toEqual({ kind: 'none' })
  })

  it('is a fault for an answer of another shape, never a quiet zero', () => {
    expect(openCodeGoUsage('Error: not found', now)).toMatchObject({ kind: 'failed' })
    expect(openCodeGoUsage('{"other":1}', now)).toMatchObject({ kind: 'failed' })
    expect(openCodeGoUsage(answer({ weekly: { status: 'ok' } }), now)).toMatchObject({ kind: 'failed' })
  })

  const limits = (script: string) => ({ ...agents.opencode, usageLimits: () => ({ command: 'bun', args: ['-e', script] }) })

  it('asks again where OpenCode’s server didn’t start in time, as its listing of sign-ins does', async () => {
    const tries = join(mkdtempSync(join(tmpdir(), 'althar-started-')), 'tries')
    const once = (answer: string) =>
      `const fs = require('fs'); if (!fs.existsSync(${JSON.stringify(tries)})) { fs.writeFileSync(${JSON.stringify(tries)}, 'x'); console.error('Location plugins did not finish activating'); process.exit(1) } console.log(${JSON.stringify(answer)})`
    expect(await readOpenCodeGoUsage(limits(once('{"data":null}')), { now: () => now })).toEqual({ kind: 'none' })
    rmSync(tries)
    const listing = {
      ...agents.opencode,
      signIn: { ...agents.opencode.signIn, credentials: () => ({ command: 'bun', args: ['-e', once('[]')] }) },
    }
    expect(await readOpenCodeCredentials(listing)).toEqual({ kind: 'credentials', credentials: [] })
  })

  it('asks OpenCode in the account’s home, and says why where it couldn’t', async () => {
    const script = `console.log(JSON.stringify({ data: process.env.XDG_DATA_HOME === '/accounts/a' ? { go: { weekly: { percent: 5, resetsAt: 1794182400000 } } } : null }))`
    expect(await readOpenCodeGoUsage(limits(script), { home: { XDG_DATA_HOME: '/accounts/a' }, now: () => now })).toMatchObject({
      kind: 'usage',
      usage: { windows: [{ kind: 'weekly', usedPercent: 5 }] },
    })
    expect(await readOpenCodeGoUsage(limits(script), { now: () => now })).toEqual({ kind: 'none' })
    expect(await readOpenCodeGoUsage(limits(`console.error('Error: no server'); process.exit(1)`), { now: () => now })).toEqual({
      kind: 'failed',
      message: 'Error: no server',
    })
    expect(await readOpenCodeGoUsage(agents.codex, { now: () => now })).toEqual({ kind: 'none' })
    expect(agents.opencode.usageLimits?.('node').args).toEqual(['api', '--standalone', 'experimental.usage.limits'])
  })
})
