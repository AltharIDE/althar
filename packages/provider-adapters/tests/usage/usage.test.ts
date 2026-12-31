import { readFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { type AgentDefinition, agents } from '../../src/registry/registry'
import { normalize } from '../../src/connection/events'
import {
  claudeRateLimitWindows,
  codexUsage,
  type CopilotQuota,
  type CopilotQuotaSnapshot,
  copilotUsage,
  copilotUserUsage,
  leftOf,
  readAgentUsage,
  stopsWork,
  tightestWindow,
  usageFailureOf,
  usageSaid,
  vibeAccountRead,
  vibeAccountWindows,
  windowKind,
} from '../../src/usage/usage'

const NOW = new Date('2026-10-15T12:00:00.000Z')

/** What Codex's `account/rateLimits/read` answers: the ordinary bucket, and another for a model. */
const SNAPSHOT = {
  rateLimits: { limitId: 'codex', planType: 'plus', primary: { usedPercent: 40, windowDurationMins: 300, resetsAt: 1_760_540_400 } },
  rateLimitsByLimitId: {
    codex: {
      limitId: 'codex',
      limitName: null,
      planType: 'plus',
      primary: { usedPercent: 40, windowDurationMins: 300, resetsAt: 1_760_540_400 },
      secondary: { usedPercent: 12, windowDurationMins: 10_080, resetsAt: 1_761_000_000 },
    },
    codex_spark: {
      limitId: 'codex_spark',
      limitName: 'Spark',
      primary: { usedPercent: 3, windowDurationMins: 300, resetsAt: 1_760_540_400 },
    },
  },
}

describe('the length of a plan window', () => {
  it('tells five hours, a week and a month apart by their length', () => {
    expect(windowKind(300)).toBe('five_hour')
    expect(windowKind(10_080)).toBe('weekly')
    expect(windowKind(43_200)).toBe('monthly')
    expect(windowKind(31 * 24 * 60)).toBe('monthly')
  })

  it('calls anything else, or no length, other', () => {
    expect(windowKind(60)).toBe('other')
    expect(windowKind(null)).toBe('other')
    expect(windowKind(undefined)).toBe('other')
    expect(windowKind(Number.NaN)).toBe('other')
  })
})

describe('Codex’s rate limits as an account’s usage', () => {
  const windowsOf = (result: unknown) => {
    const read = codexUsage(result, NOW)
    return read.kind === 'usage' ? read.usage.windows : read
  }

  it('reads each bucket’s windows by length, naming the ones that are not the ordinary limit', () => {
    expect(codexUsage(SNAPSHOT, NOW)).toEqual({
      kind: 'usage',
      usage: {
        source: 'agent',
        observedAt: '2026-10-15T12:00:00.000Z',
        plan: 'plus',
        windows: [
          { kind: 'five_hour', minutes: 300, usedPercent: 40, resetsAt: new Date(1_760_540_400_000).toISOString() },
          { kind: 'weekly', minutes: 10_080, usedPercent: 12, resetsAt: new Date(1_761_000_000_000).toISOString() },
          {
            kind: 'five_hour',
            label: 'Spark',
            minutes: 300,
            usedPercent: 3,
            resetsAt: new Date(1_760_540_400_000).toISOString(),
            model: 'spark',
          },
        ],
      },
    })
  })

  it('classifies a weekly window that arrives as primary', () => {
    const windows = windowsOf({ rateLimits: { primary: { usedPercent: 80, windowDurationMins: 10_080, resetsAt: 1_761_000_000 } } })
    expect(windows).toMatchObject([{ kind: 'weekly' }])
  })

  it('keeps a window without a length or a reset, as other', () => {
    expect(windowsOf({ rateLimits: { primary: { usedPercent: 10, windowDurationMins: null, resetsAt: null } } })).toEqual([
      { kind: 'other', usedPercent: 10 },
    ])
  })

  it('reads a spend limit as a window of no stated length', () => {
    expect(
      windowsOf({ rateLimits: { individualLimit: { limit: '100', used: '70', remainingPercent: 30, resetsAt: 1_761_000_000 } } }),
    ).toEqual([{ kind: 'other', label: 'Spend limit', usedPercent: 70, resetsAt: new Date(1_761_000_000_000).toISOString() }])
  })

  it('takes a limit Codex says is reached, which no window of it shows, for all used', () => {
    const week = { usedPercent: 20, windowDurationMins: 10_080, resetsAt: 1_761_000_000 }
    const windowsOf = (more: object) => {
      const read = codexUsage({ rateLimits: { primary: week, ...more } }, NOW)
      return read.kind === 'usage' ? read.usage.windows.slice(1) : read
    }
    expect(windowsOf({ rateLimitReachedType: 'workspace_member_credits_depleted' })).toEqual([
      { kind: 'other', label: 'Workspace credits', usedPercent: 100 },
    ])
    expect(windowsOf({ spendControlReached: true })).toEqual([{ kind: 'other', label: 'Spend limit', usedPercent: 100 }])
    // Its own spend limit, with its reset, is the one that is reached: said once.
    expect(windowsOf({ spendControlReached: true, individualLimit: { remainingPercent: 3, resetsAt: 1_761_000_000 } })).toEqual([
      { kind: 'other', label: 'Spend limit', usedPercent: 100, resetsAt: new Date(1_761_000_000_000).toISOString() },
    ])
    for (const none of [
      { rateLimitReachedType: 'rate_limit_reached' },
      { rateLimitReachedType: null, spendControlReached: false },
      { rateLimitReachedType: 'new_one' },
    ])
      expect(windowsOf(none), JSON.stringify(none)).toEqual([])
  })

  it('has no window for a plan or key that gives none, which is not a fault', () => {
    expect(codexUsage({ rateLimits: { credits: { hasCredits: true, unlimited: false, balance: '5' } } }, NOW)).toEqual({ kind: 'none' })
    expect(codexUsage({ rateLimits: { primary: null, secondary: null } }, NOW)).toEqual({ kind: 'none' })
  })

  it('makes a fault of an answer that is not the shape Codex documents', () => {
    for (const answer of [
      null,
      'nope',
      {},
      { rateLimits: 'x' },
      { rateLimits: {}, rateLimitsByLimitId: 'x' },
      { rateLimits: {}, rateLimitsByLimitId: { codex: 5 } },
      { rateLimits: { primary: { usedPercent: 'a lot' } } },
      { rateLimits: { primary: 'x' } },
      { rateLimits: { individualLimit: 'x' } },
      { rateLimits: { individualLimit: { limit: '1' } } },
    ]) {
      const read = codexUsage(answer, NOW)
      expect(read.kind, JSON.stringify(answer)).toBe('failed')
    }
  })

  it('makes a fault of a reset time that is no date, instead of throwing', () => {
    const read = codexUsage({ rateLimits: { primary: { usedPercent: 10, windowDurationMins: 300, resetsAt: 1e20 } } }, NOW)
    expect(read).toEqual({ kind: 'failed', message: expect.stringContaining('a reset time that is no date') })
    expect(codexUsage({ rateLimits: { primary: { usedPercent: 10, resetsAt: 'soon' } } }, NOW).kind).toBe('failed')
  })
})

/** A stand-in for Codex’s app-server: initialize, then rate limits (or a refusal, or nothing). */
const SERVER = (mode: 'answer' | 'refuse' | 'silent' | 'exit') => `
let buffer = ''
const say = (message) => process.stdout.write(JSON.stringify(message) + '\\n')
process.stdin.on('data', (data) => {
  buffer += data
  for (let at = buffer.indexOf('\\n'); at >= 0; at = buffer.indexOf('\\n')) {
    const message = JSON.parse(buffer.slice(0, at))
    buffer = buffer.slice(at + 1)
    if (message.method === 'initialize') say({ id: message.id, result: {} })
    if (message.method === 'account/rateLimits/read') {
      if (${JSON.stringify(mode)} === 'answer') say({ id: message.id, result: ${JSON.stringify(SNAPSHOT)} })
      if (${JSON.stringify(mode)} === 'refuse') say({ id: message.id, error: { message: 'Not signed in with ChatGPT.' } })
      if (${JSON.stringify(mode)} === 'exit') process.exit(1)
    }
  }
})`

const codex = (mode: 'answer' | 'refuse' | 'silent' | 'exit'): AgentDefinition => ({
  ...agents.codex,
  usage: { kind: 'codex-app-server', run: () => ({ command: 'bun', args: ['-e', SERVER(mode)] }) },
})

describe('asking Codex’s app-server', () => {
  it('reads the account’s windows', async () => {
    const read = await readAgentUsage(codex('answer'), { now: () => NOW })
    expect(read.kind).toBe('usage')
    if (read.kind === 'usage') {
      expect(read.usage.windows).toHaveLength(3)
      expect(read.usage.source).toBe('agent')
    }
  })

  it('says why when the agent refuses', async () => {
    expect(await readAgentUsage(codex('refuse'), { now: () => NOW })).toEqual({ kind: 'failed', message: 'Not signed in with ChatGPT.' })
  })

  it('says so when the agent stops before it answers', async () => {
    const read = await readAgentUsage(codex('exit'), { now: () => NOW })
    expect(read.kind).toBe('failed')
  })

  it('gives up on an agent that never answers', async () => {
    const read = await readAgentUsage(codex('silent'), { timeout: 300, now: () => NOW })
    expect(read).toEqual({ kind: 'failed', message: 'Codex didn’t answer in time.' })
  })

  it('points the agent at the account’s home', async () => {
    const agent: AgentDefinition = {
      ...agents.codex,
      usage: {
        kind: 'codex-app-server',
        run: () => ({
          command: 'bun',
          args: [
            '-e',
            `process.stdin.on('data', (d) => { const m = JSON.parse(String(d).split('\\n')[0]); process.stdout.write(JSON.stringify({ id: m.id, error: { message: process.env.CODEX_HOME } }) + '\\n') })`,
          ],
        }),
      },
    }
    expect(await readAgentUsage(agent, { home: { CODEX_HOME: '/accounts/work' }, now: () => NOW })).toEqual({
      kind: 'failed',
      message: '/accounts/work',
    })
  })

  it('says a fault, not "no limits", when the answer is not the documented shape', async () => {
    const odd: AgentDefinition = {
      ...agents.codex,
      usage: {
        kind: 'codex-app-server',
        run: () => ({
          command: 'bun',
          args: [
            '-e',
            `process.stdin.on('data', (d) => { for (const l of String(d).split('\\n').filter(Boolean)) { const m = JSON.parse(l); if (m.id) process.stdout.write(JSON.stringify({ id: m.id, result: m.method === 'initialize' ? {} : { rateLimits: { primary: { usedPercent: 5, resetsAt: 1e20 } } } }) + '\\n') } })`,
          ],
        }),
      },
    }
    expect((await readAgentUsage(odd, { now: () => NOW })).kind).toBe('failed')
  })

  it('starts the agent with the allowed environment and the account’s home, not the whole one', async () => {
    process.env.ALTHAR_TEST_PROVIDER_KEY = 'sk-secret'
    process.env.SSH_AUTH_SOCK = '/tmp/agent.sock'
    try {
      const agent: AgentDefinition = {
        ...agents.codex,
        usage: {
          kind: 'codex-app-server',
          run: () => ({
            command: 'bun',
            args: [
              '-e',
              `process.stdin.on('data', (d) => { const m = JSON.parse(String(d).split('\\n')[0]); process.stdout.write(JSON.stringify({ id: m.id, error: { message: [process.env.ALTHAR_TEST_PROVIDER_KEY, process.env.SSH_AUTH_SOCK, process.env.CODEX_HOME, typeof process.env.PATH].join('|') } }) + '\\n') })`,
            ],
          }),
        },
      }
      expect(await readAgentUsage(agent, { home: { CODEX_HOME: '/accounts/work' }, now: () => NOW })).toEqual({
        kind: 'failed',
        // The SSH agent is inherited (ADR-097); the provider key and the rest of the environment are not.
        message: '|/tmp/agent.sock|/accounts/work|string',
      })
    } finally {
      delete process.env.ALTHAR_TEST_PROVIDER_KEY
      delete process.env.SSH_AUTH_SOCK
    }
  })

  it('starts a copy out on the device with what its wrapper asks to inherit', async () => {
    process.env.DBUS_SESSION_BUS_ADDRESS = 'unix:path=/run/user/1000/bus'
    try {
      const probe = `process.stdin.on('data', (d) => { const m = JSON.parse(String(d).split('\\n')[0]); process.stdout.write(JSON.stringify({ id: m.id, error: { message: [process.env.DBUS_SESSION_BUS_ADDRESS, process.env.CODEX_HOME].join('|') } }) + '\\n') })`
      const agent: AgentDefinition = {
        ...agents.codex,
        usage: {
          kind: 'codex-app-server',
          run: () => ({
            command: 'codex',
            args: ['app-server'],
            // The Flatpak's wrapper: runs on the host, and asks for the session bus.
            onDevice: () => ({ command: 'bun', args: ['-e', probe], inheritEnv: ['DBUS_SESSION_BUS_ADDRESS'] }),
          }),
        },
      }
      expect(await readAgentUsage(agent, { home: { CODEX_HOME: '/accounts/work' }, now: () => NOW })).toEqual({
        kind: 'failed',
        message: 'unix:path=/run/user/1000/bus|/accounts/work',
      })
    } finally {
      delete process.env.DBUS_SESSION_BUS_ADDRESS
    }
  })

  it('is not asked of an agent with no usage channel', async () => {
    const read = await readAgentUsage(agents.opencode, { now: () => NOW })
    expect(read).toEqual({ kind: 'failed', message: 'OpenCode has no usage channel.' })
  })
})

/** A quota Copilot's plan gives no limit on, as its SDK's types say one. */
const UNLIMITED: CopilotQuotaSnapshot = {
  isUnlimitedEntitlement: true,
  entitlementRequests: -1,
  usedRequests: 0,
  usageAllowedWithExhaustedQuota: true,
  remainingPercentage: 100,
  overage: 0,
  overageAllowedWithExhaustedQuota: false,
  resetDate: '2026-11-01T00:00:00.000Z',
}

/** Premium requests on a Pro plan, 120 of its 300 made this month. */
const PREMIUM: CopilotQuotaSnapshot = {
  isUnlimitedEntitlement: false,
  entitlementRequests: 300,
  usedRequests: 120,
  usageAllowedWithExhaustedQuota: false,
  remainingPercentage: 60,
  overage: 0,
  overageAllowedWithExhaustedQuota: false,
  resetDate: '2026-11-01T00:00:00.000Z',
}

/**
 * What `account.getQuota` answers, shaped by Copilot's SDK's types (`AccountGetQuotaResult`, `@github/copilot-sdk` 1.0.34):
 * no real account's answer has been seen yet.
 */
const QUOTA = { quotaSnapshots: { chat: UNLIMITED, completions: UNLIMITED, premium_interactions: PREMIUM } } satisfies CopilotQuota

// Shown, never steering work: Copilot works on past it, and its numbers are not yet seen against a real account.
const MONTH = { kind: 'monthly', usedPercent: 40, resetsAt: '2026-11-01T00:00:00.000Z', soft: true }

/** What GitHub answers of a Copilot account, shaped by its SDK's type of it (`CopilotUserResponse`): made up, no real account's. */
describe('a Copilot account’s usage as GitHub says it', () => {
  const answer = (snapshots: object, more: object = {}) => ({
    login: 'octocat',
    copilot_plan: 'individual_pro',
    quota_reset_date_utc: '2026-11-01T00:00:00.000Z',
    quota_snapshots: snapshots,
    ...more,
  })
  const windowsOf = (raw: unknown) => {
    const read = copilotUserUsage(raw, NOW)
    return read.kind === 'usage' ? read.usage.windows : read
  }
  const unlimited = { entitlement: 0, percent_remaining: 100, unlimited: true, has_quota: true }

  it('is the month’s premium requests, with their reset, and never steers work', () => {
    const premium = { entitlement: 300, remaining: 180, percent_remaining: 60, unlimited: false, overage_permitted: false }
    expect(copilotUserUsage(answer({ premium_interactions: premium, chat: unlimited, completions: unlimited }), NOW)).toEqual({
      kind: 'usage',
      usage: { windows: [MONTH], source: 'endpoint', plan: 'individual_pro', observedAt: NOW.toISOString() },
    })
    // Without a share, from what is left of what was given; the day it resets is its start, in UTC.
    expect(
      windowsOf(
        answer(
          { premium_interactions: { entitlement: 300, quota_remaining: 75 } },
          { quota_reset_date_utc: undefined, quota_reset_date: '2026-11-01' },
        ),
      ),
    ).toEqual([{ ...MONTH, usedPercent: 75 }])
  })

  it('takes a plan’s missing allowance for none, never for all used, and an organization’s spent budget for out', () => {
    expect(windowsOf(answer({ premium_interactions: { entitlement: 0, percent_remaining: 0, unlimited: false } }))).toEqual({
      kind: 'none',
    })
    expect(windowsOf(answer({ premium_interactions: unlimited, chat: unlimited }))).toEqual({ kind: 'none' })
    expect(windowsOf(answer({ premium_interactions: { ...unlimited, has_quota: false } }))).toEqual([{ ...MONTH, usedPercent: 100 }])
  })

  it('reads the chat Copilot Free limits', () => {
    expect(
      windowsOf({
        limited_user_quotas: { chat: 35, completions: 1900 },
        monthly_quotas: { chat: 50, completions: 2000 },
        limited_user_reset_date: '2026-11-04',
      }),
    ).toEqual([{ kind: 'monthly', label: 'Chat', usedPercent: 30, resetsAt: '2026-11-04T00:00:00.000Z', soft: true }])
  })

  it('keeps a month’s reset however near it is, and takes none that has passed', () => {
    const premium = { premium_interactions: { entitlement: 300, percent_remaining: 60 } }
    const near = new Date(NOW.getTime() + 60_000).toISOString()
    expect(windowsOf(answer(premium, { quota_reset_date_utc: near }))).toEqual([{ ...MONTH, resetsAt: near }])
    for (const passed of [NOW.toISOString(), '1970-01-01T00:00:00Z'])
      expect(windowsOf(answer(premium, { quota_reset_date_utc: passed })), passed).toEqual([
        { kind: 'monthly', usedPercent: 40, soft: true },
      ])
  })

  it('has none for an account GitHub says nothing of, and a fault for another shape', () => {
    expect(copilotUserUsage({ login: 'octocat' }, NOW)).toEqual({ kind: 'none' })
    for (const odd of [null, 'x', answer({ premium_interactions: 'some' }), answer({ premium_interactions: {} })])
      expect(copilotUserUsage(odd, NOW).kind, JSON.stringify(odd)).toBe('failed')
    expect(
      copilotUserUsage(answer({ premium_interactions: { entitlement: 3, remaining: 1 } }, { quota_reset_date_utc: 'soon' }), NOW).kind,
    ).toBe('failed')
  })
})

/** What Vibe answers `_account/read` with (`AccountView`, 3.2.9), made up. */
describe('Mistral Vibe’s account as an account’s usage', () => {
  const budget = {
    usage_percentage: 42.5,
    reset_at: '2026-11-01T00:00:00Z',
    payg_enabled: false,
    windows: [{ name: 'week', usage_percentage: 80, resets_at: '2026-10-19T00:00:00Z' }],
  }

  it('is its week and its month, each with its reset', () => {
    expect(vibeAccountWindows({ status: 'ready', budget })).toEqual([
      { kind: 'weekly', usedPercent: 80, resetsAt: '2026-10-19T00:00:00.000Z' },
      { kind: 'monthly', usedPercent: 42.5, resetsAt: '2026-11-01T00:00:00.000Z' },
    ])
    // A week that starts with the next request has no reset yet.
    expect(vibeAccountWindows({ budget: { ...budget, windows: [{ name: 'week', usage_percentage: 0, resets_at: null }] } })[0]).toEqual({
      kind: 'weekly',
      usedPercent: 0,
      soft: true,
    })
  })

  it('never holds work by one with no reset, which only a turn would read again', () => {
    expect(vibeAccountWindows({ budget: { ...budget, usage_percentage: 100, reset_at: null, windows: [] } })).toEqual([
      { kind: 'monthly', usedPercent: 100, soft: true },
    ])
  })

  it('goes on past them where the account pays as it goes', () => {
    expect(vibeAccountWindows({ budget: { ...budget, usage_percentage: 130, payg_enabled: true } })).toMatchObject([
      { kind: 'weekly', soft: true },
      { kind: 'monthly', usedPercent: 100, soft: true },
    ])
  })

  it('is nothing where it has no budget to say', () => {
    for (const none of [null, {}, { status: 'unavailable', budget: null }, { budget: { usage_percentage: 'some' } }])
      expect(vibeAccountWindows(none), JSON.stringify(none)).toEqual([])
  })

  it('says the allowance is gone only where the answer does', () => {
    const plan = (kind: string) => ({ kind, name: 'made up' })
    const kindOf = (answer: unknown) => vibeAccountRead(answer).kind
    expect(vibeAccountRead({ status: 'ready', plan: plan('chat'), budget })).toEqual({
      kind: 'windows',
      windows: vibeAccountWindows({ budget }),
    })
    // A key without the allowance has none.
    for (const kind of ['api', 'mistral_code']) expect(kindOf({ status: 'ready', plan: plan(kind), budget: null }), kind).toBe('none')
    // A plan's billing that couldn't be read, another provider's model, a refusal, and an answer Althar doesn't know.
    for (const unsaid of [
      { status: 'ready', plan: plan('chat'), budget: null },
      { status: 'unavailable', plan: plan('chat'), budget: null },
      { status: 'unavailable', plan: plan('api'), budget: null },
      { status: 'unavailable', budget: null },
      { status: 'ready', plan: plan('api'), budget: { usage_percentage: 'some' } },
      { status: 'ready', plan: plan('new'), budget: null },
      {},
      null,
    ])
      expect(kindOf(unsaid), JSON.stringify(unsaid)).toBe('unknown')
  })

  it('is a sign-in that ended where Mistral refuses its key, or it has none', () => {
    for (const status of ['unauthorized', 'missing_key']) {
      const read = vibeAccountRead({ status, budget: null })
      expect(read.kind === 'failed' && usageFailureOf(read.message).signedOut, status).toBe(true)
    }
  })
})

describe('Copilot’s quota as an account’s usage', () => {
  const with_ = (premium: unknown) => copilotUsage({ quotaSnapshots: { chat: UNLIMITED, premium_interactions: premium } }, NOW)

  it('reads its premium requests as the month they reset after', () => {
    expect(copilotUsage(QUOTA, NOW)).toEqual({ kind: 'usage', usage: { windows: [MONTH], source: 'agent', observedAt: NOW.toISOString() } })
  })

  it('takes the share used from the requests made, else from the share left, and use past the plan as all of it', () => {
    const windowOf = (premium: unknown) => {
      const read = with_(premium)
      return read.kind === 'usage' ? read.usage.windows[0] : read
    }
    expect(windowOf({ ...PREMIUM, usedRequests: undefined })).toEqual(MONTH)
    expect(windowOf({ ...PREMIUM, entitlementRequests: 0, remainingPercentage: 25 })).toMatchObject({ usedPercent: 75 })
    expect(windowOf({ ...PREMIUM, usedRequests: 330, remainingPercentage: 0, overage: 30 })).toMatchObject({ usedPercent: 100 })
    // A reset given as a day is its start, in UTC; none given, none said.
    expect(windowOf({ ...PREMIUM, resetDate: '2026-11-01' })).toEqual(MONTH)
    expect(windowOf({ ...PREMIUM, resetDate: undefined })).toEqual({ kind: 'monthly', usedPercent: 40, soft: true })
  })

  it('takes no reset from a date that isn’t ahead: its server gives when it fetched the quota, or 1970', () => {
    for (const resetDate of [NOW.toISOString(), new Date(NOW.getTime() - 40_000).toISOString(), '1970-01-01T00:00:00.000Z'])
      expect(with_({ ...PREMIUM, resetDate }), resetDate).toMatchObject({
        usage: { windows: [{ kind: 'monthly', usedPercent: 40, soft: true }] },
      })
    const read = with_({ ...PREMIUM, resetDate: NOW.toISOString() })
    expect(read.kind === 'usage' && read.usage.windows[0]).not.toHaveProperty('resetsAt')
  })

  it('has no window for a plan with no limit on premium requests, or none given', () => {
    expect(with_(UNLIMITED)).toEqual({ kind: 'none' })
    expect(with_({ ...PREMIUM, entitlementRequests: -1 })).toEqual({ kind: 'none' })
    expect(with_(undefined)).toEqual({ kind: 'none' })
    expect(with_(null)).toEqual({ kind: 'none' })
  })

  it('reads its meters where its server sends them, each by its window’s length, and leaves out what has no share', () => {
    const meter = (id: string, more: object) => ({ id, percentRemaining: 60, unlimited: false, ...more })
    const read = copilotUsage(
      {
        meters: [
          meter('session', {
            percentRemaining: 12,
            windowDuration: 'PT5H',
            windowDisplayName: 'Session',
            resetsAt: '2026-10-15T17:00:00Z',
          }),
          meter('weekly', { windowDuration: 'P1W', windowDisplayName: 'Weekly' }),
          meter('premium_interactions', { percentRemaining: 0, windowDuration: 'P1M', resetsAt: '2026-11-01T00:00:00Z' }),
          meter('burst', { windowDuration: 'P3D', windowDisplayName: 'Three days' }),
          // Unlimited, not known, or the editor's: no window of a turn's.
          meter('chat', { unlimited: true, percentRemaining: null }),
          meter('other', { percentRemaining: null }),
          meter('completions', { percentRemaining: 3, windowDuration: 'P1M' }),
        ],
        // Deprecated beside them, and not read again.
        quotaSnapshots: { premium_interactions: PREMIUM },
      },
      NOW,
    )
    expect(read.kind === 'usage' && read.usage.windows).toEqual([
      { kind: 'five_hour', usedPercent: 88, resetsAt: '2026-10-15T17:00:00.000Z', soft: true },
      { kind: 'weekly', usedPercent: 40, soft: true },
      { kind: 'monthly', usedPercent: 100, resetsAt: '2026-11-01T00:00:00.000Z', soft: true },
      { kind: 'other', label: 'Three days', usedPercent: 40, soft: true },
    ])
  })

  it('keeps a reset of its SDK’s server however near it is, and not the time its server read it', () => {
    const windowsAt = (resetsAt: Date) => {
      const read = copilotUsage(
        { meters: [{ id: 'session', percentRemaining: 12, unlimited: false, windowDuration: 'PT5H', resetsAt: resetsAt.toISOString() }] },
        NOW,
      )
      return read.kind === 'usage' && read.usage.windows
    }
    const five = { kind: 'five_hour', usedPercent: 88, soft: true }
    for (const ahead of [1000, 60_000, 10 * 60_000]) {
      const soon = new Date(NOW.getTime() + ahead)
      expect(windowsAt(soon)).toEqual([{ ...five, resetsAt: soon.toISOString() }])
      expect(copilotUsage({ quotaSnapshots: { premium_interactions: { ...PREMIUM, resetDate: soon.toISOString() } } }, NOW)).toMatchObject({
        usage: { windows: [{ kind: 'monthly', resetsAt: soon.toISOString() }] },
      })
    }
    // Fetched just before its answer came, or kept from an earlier one.
    for (const ago of [0, 1, 40_000]) expect(windowsAt(new Date(NOW.getTime() - ago))).toEqual([five])
  })

  it('takes no meters, or none with a share, for nothing said: never for out', () => {
    expect(copilotUsage({ meters: [], quotaSnapshots: { premium_interactions: PREMIUM } }, NOW)).toMatchObject({
      usage: { windows: [MONTH] },
    })
    expect(copilotUsage({ meters: [], quotaSnapshots: {} }, NOW)).toEqual({ kind: 'none' })
    expect(copilotUsage({ meters: [{ id: 'chat', percentRemaining: null, unlimited: true }], quotaSnapshots: {} }, NOW)).toEqual({
      kind: 'none',
    })
    expect(copilotUsage({ meters: [{ id: 'chat', unlimited: false }], quotaSnapshots: {} }, NOW).kind).toBe('failed')
  })

  it('says a fault, not "no limits", for an answer that isn’t the shape its SDK’s types give', () => {
    for (const answer of [null, [], 'quota', {}, { quotaSnapshots: [] }, { quotaSnapshots: { premium_interactions: 'some' } }]) {
      const read = copilotUsage(answer, NOW)
      expect(read.kind, JSON.stringify(answer)).toBe('failed')
    }
    expect(with_({ isUnlimitedEntitlement: false })).toEqual({
      kind: 'failed',
      message: 'Copilot answered with something Althar does not know (a quota without a use).',
    })
    expect(with_({ ...PREMIUM, resetDate: 'soon' }).kind).toBe('failed')
    expect(with_({ ...PREMIUM, resetDate: 1_793_491_200 }).kind).toBe('failed')
  })
})

/**
 * A stand-in for the server Copilot's SDK drives: JSON-RPC, each message after a header with its length in bytes. It
 * answers the SDK's handshake, then the quota (or refuses, or stops, or says nothing, or what it was asked, or the home,
 * or more on stderr than a pipe holds first, or only once its own question is answered).
 */
const COPILOT_SERVER = (mode: 'answer' | 'legacy' | 'refuse' | 'exit' | 'silent' | 'asked' | 'home' | 'chatty' | 'waits') => `
const mode = ${JSON.stringify(mode)}
const asked = []
let quota
let said = Buffer.alloc(0)
const say = (message, split) => {
  const text = JSON.stringify({ jsonrpc: '2.0', ...message })
  const frame = Buffer.from('Content-Length: ' + Buffer.byteLength(text) + '\\r\\n\\r\\n' + text)
  // Split, where asked, inside a character of more than one byte: it is told only once the rest comes.
  const at = split === undefined ? frame.length : frame.indexOf(split) + 1
  process.stdout.write(frame.subarray(0, at))
  if (at < frame.length) setTimeout(() => process.stdout.write(frame.subarray(at)), 50)
}
process.stdin.on('data', (chunk) => {
  said = Buffer.concat([said, chunk])
  for (let at = said.indexOf('\\r\\n\\r\\n'); at >= 0; at = said.indexOf('\\r\\n\\r\\n')) {
    const length = Number(/Content-Length: (\\d+)/.exec(said.subarray(0, at).toString())[1])
    if (said.length < at + 4 + length) return
    const message = JSON.parse(said.subarray(at + 4, at + 4 + length).toString())
    said = said.subarray(at + 4 + length)
    // The answer to its own question, refused as the SDK refuses one it has no handler for: only then the quota.
    if (message.id === 'proxy') {
      if (message.error?.code === -32601) say({ id: quota, result: ${JSON.stringify(QUOTA)} })
      continue
    }
    asked.push(message.method + ' ' + JSON.stringify(message.params))
    if (message.method === 'connect')
      say(mode === 'legacy' ? { id: message.id, error: { code: -32601, message: 'Unhandled method connect' } } : { id: message.id, result: { ok: true, protocolVersion: 3 } })
    if (message.method !== 'account.getQuota' || mode === 'silent') continue
    if (mode === 'exit') process.exit(1)
    if (mode === 'chatty') require('fs').writeSync(2, 'Loading…\\n'.repeat(100_000))
    if (mode === 'refuse') say({ id: message.id, error: { code: -32603, message: 'Not signed in – run “copilot login”.' } }, '–')
    else if (mode === 'asked') say({ id: message.id, error: { message: asked.join(' | ') } })
    else if (mode === 'home') say({ id: message.id, error: { message: process.env.COPILOT_HOME } })
    else if (mode === 'waits') {
      quota = message.id
      say({ id: 'proxy', method: 'network.resolveProxy', params: { url: 'https://api.github.com/copilot_internal/user' } })
    }
    else {
      // A request of its own first, with the same id as the question: never taken for its answer.
      say({ id: message.id, method: 'host.ready', params: {} })
      say({ id: message.id, result: ${JSON.stringify(QUOTA)} })
    }
  }
})`

const copilot = (mode: Parameters<typeof COPILOT_SERVER>[0]): AgentDefinition => ({
  ...agents.copilot,
  usage: { kind: 'copilot-sdk-server', run: () => ({ command: 'bun', args: ['-e', COPILOT_SERVER(mode)] }) },
})

describe('asking the server Copilot’s SDK drives', () => {
  it('reads the account’s month after the SDK’s handshake', async () => {
    expect(await readAgentUsage(copilot('answer'), { now: () => NOW })).toEqual({
      kind: 'usage',
      usage: { windows: [MONTH], source: 'agent', observedAt: NOW.toISOString() },
    })
  })

  it('asks as the SDK does: its handshake, then the quota of the account it is signed in as', async () => {
    expect(await readAgentUsage(copilot('asked'), { now: () => NOW })).toEqual({
      kind: 'failed',
      message: 'connect {} | account.getQuota {}',
    })
  })

  it('is answered by a server that says more on stderr than a pipe holds, which nothing reads', async () => {
    expect((await readAgentUsage(copilot('chatty'), { timeout: 5_000, now: () => NOW })).kind).toBe('usage')
  })

  it('refuses a question of the server’s own, as the SDK does, so a server that waits on its answer goes on', async () => {
    expect((await readAgentUsage(copilot('waits'), { now: () => NOW })).kind).toBe('usage')
  })

  it('asks a server from before the handshake all the same', async () => {
    expect((await readAgentUsage(copilot('legacy'), { now: () => NOW })).kind).toBe('usage')
  })

  it('says why when it refuses, in its own words, however its answer arrives', async () => {
    expect(await readAgentUsage(copilot('refuse'), { now: () => NOW })).toEqual({
      kind: 'failed',
      message: 'Not signed in – run “copilot login”.',
    })
  })

  it('says so when it stops before it answers, or never answers', async () => {
    expect(await readAgentUsage(copilot('exit'), { now: () => NOW })).toEqual({
      kind: 'failed',
      message: 'GitHub Copilot CLI stopped before it answered.',
    })
    expect(await readAgentUsage(copilot('silent'), { timeout: 300, now: () => NOW })).toEqual({
      kind: 'failed',
      message: 'GitHub Copilot CLI didn’t answer in time.',
    })
  })

  it('points it at the account’s home', async () => {
    expect(await readAgentUsage(copilot('home'), { home: { COPILOT_HOME: '/accounts/work' }, now: () => NOW })).toEqual({
      kind: 'failed',
      message: '/accounts/work',
    })
  })
})

describe('Claude Code’s rate-limit event', () => {
  const at = (seconds: number) => new Date(seconds * 1000).toISOString()
  /** As the CLI sent it on a Max plan with room, 30 October 2026 (SDK 0.3.312): no use of its own, each window it tracks in `unifiedWindows`. */
  const seen = {
    status: 'allowed',
    resetsAt: 1_793_402_400,
    rateLimitType: 'five_hour',
    overageStatus: 'rejected',
    overageDisabledReason: 'org_level_disabled',
    isUsingOverage: false,
    unifiedWindows: {
      five_hour: { utilization: 0.3, resetsAt: 1_793_402_400, status: 'allowed' },
      seven_day: { utilization: 0.62, resetsAt: 1_793_617_200, status: 'allowed' },
    },
  }
  /** One that names its own window's use, as the CLI does once it nears its limit, and as older CLIs did alone. */
  const warning = (extra: Record<string, unknown>) => ({
    status: 'allowed_warning',
    rateLimitType: 'five_hour',
    utilization: 0.42,
    resetsAt: 1_760_540_400,
    ...extra,
  })

  it('is every window the CLI tracks, though the event names no use of its own', () => {
    expect(claudeRateLimitWindows(seen)).toEqual([
      { kind: 'five_hour', usedPercent: 30, resetsAt: at(1_793_402_400) },
      { kind: 'weekly', usedPercent: 62, resetsAt: at(1_793_617_200) },
    ])
  })

  it('is the event’s own window where it names its use, a fraction of 1, with its reset in epoch seconds', () => {
    expect(claudeRateLimitWindows(warning({}))).toEqual([{ kind: 'five_hour', usedPercent: 42, resetsAt: at(1_760_540_400) }])
    expect(claudeRateLimitWindows(warning({ rateLimitType: 'seven_day', utilization: 0.071 }))).toMatchObject([
      { kind: 'weekly', usedPercent: 7.1 },
    ])
  })

  it('adds the event’s own window where the tracked ones don’t carry it, and keeps theirs where they do', () => {
    const opus = { ...seen, status: 'allowed_warning', rateLimitType: 'seven_day_opus', utilization: 0.91, resetsAt: 1_793_617_200 }
    expect(claudeRateLimitWindows(opus).map((window) => [window.kind, window.label, window.usedPercent])).toEqual([
      ['five_hour', undefined, 30],
      ['weekly', undefined, 62],
      ['weekly', 'Opus', 91],
    ])
    expect(claudeRateLimitWindows({ ...seen, utilization: 0.31 }).map((window) => window.usedPercent)).toEqual([30, 62])
  })

  it('names a window of one model, and extra usage, by what it is', () => {
    expect(claudeRateLimitWindows(warning({ rateLimitType: 'seven_day_opus' }))).toMatchObject([
      { kind: 'weekly', label: 'Opus', model: 'opus' },
    ])
    expect(claudeRateLimitWindows(warning({ rateLimitType: 'seven_day_sonnet' }))).toMatchObject([{ kind: 'weekly', label: 'Sonnet' }])
    expect(claudeRateLimitWindows(warning({ rateLimitType: 'overage' }))).toMatchObject([
      { kind: 'other', label: 'Extra usage', spend: true },
    ])
    expect(claudeRateLimitWindows({ unifiedWindows: { seven_day_overage_included: { utilization: 0.5 } } })).toEqual([
      { kind: 'weekly', label: 'With extra usage', usedPercent: 50 },
    ])
  })

  it('keeps a use to the plan, and leaves out what it doesn’t know', () => {
    expect(claudeRateLimitWindows(warning({ utilization: 1.4 }))).toMatchObject([{ usedPercent: 100 }])
    expect(claudeRateLimitWindows(warning({ utilization: -1 }))).toMatchObject([{ usedPercent: 0 }])
    expect(claudeRateLimitWindows(warning({ resetsAt: undefined }))).toEqual([{ kind: 'five_hour', usedPercent: 42 }])
    const odd = {
      new_kind: { utilization: 0.5 },
      five_hour: { utilization: 'a lot' },
      seven_day: 'x',
      seven_day_opus: { utilization: 0.2, resetsAt: 1e20 },
    }
    for (const none of [
      null,
      'x',
      {},
      { ...seen, unifiedWindows: odd },
      { ...seen, unifiedWindows: 'x' },
      warning({ rateLimitType: undefined }),
      warning({ rateLimitType: 'new_kind' }),
      warning({ utilization: undefined }),
      warning({ utilization: 'a lot' }),
      warning({ resetsAt: 1e20 }),
    ])
      expect(claudeRateLimitWindows(none), JSON.stringify(none)).toEqual([])
  })

  it('rides on the context usage the adapter streams, where its _meta carries any', () => {
    const update = { sessionUpdate: 'usage_update', used: 10, size: 100, _meta: { '_claude/rateLimit': seen } } as never
    expect(normalize(update)).toMatchObject({
      _tag: 'ContextUsage',
      used: 10,
      size: 100,
      planWindows: [
        { kind: 'five_hour', usedPercent: 30 },
        { kind: 'weekly', usedPercent: 62 },
      ],
    })
    for (const meta of [{ other: 1 }, { '_claude/rateLimit': { status: 'allowed', rateLimitType: 'five_hour' } }])
      expect(normalize({ sessionUpdate: 'usage_update', used: 10, size: 100, _meta: meta } as never)).toEqual({
        _tag: 'ContextUsage',
        used: 10,
        size: 100,
      })
  })

  it('comes alone, with no context figure, where the adapter has none yet and says 0', () => {
    const update = { sessionUpdate: 'usage_update', used: 0, size: 200_000, _meta: { '_claude/rateLimit': seen } } as never
    expect(normalize(update)).toEqual({ _tag: 'PlanWindows', windows: claudeRateLimitWindows(seen) })
    expect(normalize({ sessionUpdate: 'usage_update', used: 0, size: 100 } as never)).toMatchObject({ _tag: 'ContextUsage', used: 0 })
  })
})

describe('the patch to Claude Code’s adapter', () => {
  const dist = join(dirname(createRequire(import.meta.url).resolve('@agentclientprotocol/claude-agent-acp/package.json')), 'dist')

  it('is applied: a refusal says why in the refused call’s own result', () => {
    const code = readFileSync(join(dist, 'permissions', 'response.js'), 'utf8')
    expect(code).toContain('althar/refusal')
  })

  it('needs no patch for a rate-limit event before the turn’s first usage figure: the adapter holds it for the next one (claude-agent-acp #1127)', () => {
    const code = readFileSync(join(dist, 'v1', 'acp-agent.js'), 'utf8')
    const at = code.indexOf('case "rate_limit_event"')
    expect(at, 'the adapter handles the event').toBeGreaterThan(0)
    expect(code.slice(at, code.indexOf('case "conversation_reset"', at))).toContain('pendingRateLimit = message.rate_limit_info')
  })
})

describe('the tightest window', () => {
  const now = Date.parse('2026-10-21T12:00:00Z')
  const soon = '2026-10-21T14:00:00Z'
  const windows = [
    { kind: 'five_hour', usedPercent: 60, resetsAt: soon },
    { kind: 'weekly', usedPercent: 70, resetsAt: '2026-10-26T09:00:00Z' },
    { kind: 'weekly', label: 'Opus', model: 'opus', usedPercent: 98, resetsAt: '2026-10-26T09:00:00Z' },
    { kind: 'other', label: 'Extra usage', usedPercent: 100, spend: true },
  ] as const

  it('is the one with the least left, of those that limit the model, never money past the plan', () => {
    expect(tightestWindow(windows, now)).toMatchObject({ kind: 'weekly', usedPercent: 70 })
    expect(tightestWindow(windows, now, 'claude-opus-5 Claude Opus 5')).toMatchObject({ label: 'Opus' })
    expect(tightestWindow(windows, now, 'sonnet')).toMatchObject({ kind: 'weekly', usedPercent: 70 })
    expect(leftOf(windows[2])).toBe(2)
  })

  it('leaves out a window whose reset has passed, which has started again', () => {
    expect(tightestWindow(windows, Date.parse('2026-10-27T00:00:00Z'))).toBeUndefined()
    expect(
      tightestWindow([{ kind: 'five_hour', usedPercent: 99, resetsAt: soon }, windows[1]], Date.parse('2026-10-21T15:00:00Z')),
    ).toMatchObject({
      kind: 'weekly',
    })
    expect(tightestWindow([], now)).toBeUndefined()
  })

  it('never is one work goes on past, as Copilot’s premium requests, used up or not', () => {
    const month = { kind: 'monthly', usedPercent: 100, resetsAt: '2026-11-01T00:00:00Z', soft: true } as const
    expect(stopsWork(month)).toBe(false)
    expect(stopsWork(windows[3])).toBe(false)
    expect(stopsWork(windows[1])).toBe(true)
    expect(tightestWindow([month], now)).toBeUndefined()
    expect(tightestWindow([month, windows[1]], now)).toMatchObject({ kind: 'weekly', usedPercent: 70 })
  })
})

describe('a failed reading, as Plan usage says it', () => {
  it('is one short line, never the address, status or body an agent answered with', () => {
    const expired =
      'failed to fetch codex rate limits: GET https://chatgpt.com/backend-api/wham/usage failed: 401 Unauthorized; content-type=text/plain; body={ "error": { "code": "token_expired" } }'
    expect(usageFailureOf(expired)).toEqual({ signedOut: true, said: usageSaid.signedOut })
    expect(usageFailureOf('Not signed in with ChatGPT.').signedOut).toBe(true)
    expect(usageFailureOf('GET https://chatgpt.com/x failed: 429 Too Many Requests').said).toBe(usageSaid.rateLimited)
    expect(usageFailureOf('Codex didn’t answer in time.').said).toBe(usageSaid.noReply)
    expect(usageFailureOf('connect ECONNREFUSED 127.0.0.1:443').said).toBe(usageSaid.noReply)
    expect(usageFailureOf('GET https://chatgpt.com/x failed: 502 Bad Gateway').said).toBe(usageSaid.providerError)
    expect(usageFailureOf('Codex answered with something Althar does not know (a bucket that is no object).')).toEqual({
      signedOut: false,
      said: usageSaid.unknown,
    })
    for (const said of Object.values(usageSaid).map((one) => (typeof one === 'string' ? one : one('Codex'))))
      expect(said).not.toMatch(/https?:|\{|\b\d{3}\b/)
  })
})
