import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { vectors } from '@althar/testing/vectors'
import { assert, describe, it, vi } from 'vitest'

import { extractString, type PathStep } from '../../src/usage/credentialStore'
import * as usage from '../../src/usage/usage'
import * as sources from '../../src/usage/usageSources'

/*
 * What each agent and provider answers of a plan, read, for the Rust to read the same
 * (apps/runtime/crates/agents/tests/agents/vectors/usage.rs), and where each pair's usage comes from, which the Rust has
 * as data. What these modules' own tests ask is heard as they run here too, so a case added there is one here; beside
 * them stand answers with every field missing, null or of another shape.
 */

const FILE = new URL('../../../../apps/runtime/crates/agents/tests/vectors/usage.json', import.meta.url)
const TOKENS = new URL('../../../../apps/runtime/crates/agents/tests/vectors/credentials.json', import.meta.url)
const PAIRS = fileURLToPath(new URL('../../../../apps/runtime/crates/agents/src/usage/usagePairs.json', import.meta.url))

const { asked, heardOf, CHANNELS, PROVIDERS } = vi.hoisted(() => {
  const CHANNELS = ['windowKind', 'codexUsage', 'copilotUsage', 'tightestWindow', 'leftOf', 'stopsWork', 'usageFailureOf']
  const PROVIDERS = [
    'claudeUsageWindows',
    'chatGptUsageWindows',
    'kimiUsageWindows',
    'grokUsageWindows',
    'openCodeCredentials',
    'openCodeGoUsage',
    'openCodeCannotList',
    'resolveOpenCodeCredential',
    'noReadingOf',
    'planPairOf',
  ]
  const asked: Array<{ readonly what: string; readonly args: ReadonlyArray<unknown> }> = []
  /** A module whose functions of these names say what they are asked. */
  const heardOf = <M extends object>(actual: M, names: ReadonlyArray<string>): M =>
    Object.fromEntries(
      Object.entries(actual).map(([name, own]) => [
        name,
        !names.includes(name)
          ? own
          : (...args: ReadonlyArray<unknown>) => {
              asked.push({ what: name, args: JSON.parse(JSON.stringify(args)) as ReadonlyArray<unknown> })
              return (own as (...args: ReadonlyArray<unknown>) => unknown)(...args)
            },
      ]),
    ) as M
  return { asked, heardOf, CHANNELS, PROVIDERS }
})

vi.mock('../../src/usage/usage', async (actual) => heardOf(await actual(), CHANNELS))
vi.mock('../../src/usage/usageSources', async (actual) => heardOf(await actual(), PROVIDERS))

await import('../usage/usage.test')
await import('../usage/usageSources.test')

const NOW = '2026-10-15T12:00:00.000Z'

/** What a field may be in place of what it is. */
const ODD: ReadonlyArray<unknown> = [
  undefined,
  null,
  '',
  ' ',
  'a word',
  ' 12.5 ',
  '0x1f',
  'Infinity',
  '1e400',
  '-3',
  0,
  -7.25,
  250,
  1e11,
  1e20,
  true,
  false,
  [],
  [1],
  {},
  '2026-11-01',
  '2026-11-01T00:00:00+02:00',
  'Sun, 01 Nov 2026 00:00:00 GMT',
]

/** Odd things V8 alone reads a time in, `-3` as 1 March 2001: the Rust says it is none, so no time is made one. */
const V8S = [' 12.5 ', '-3']

/** Each field of an answer, however deep, made each odd thing in turn. */
const oddly = (value: unknown): ReadonlyArray<unknown> => {
  if (typeof value !== 'object' || value === null) return ODD
  return Object.entries(value).flatMap(([key, own]) => {
    const odd = [...oddly(own), ...ODD].filter((one) => !/reset|end$/i.test(key) || !V8S.includes(one as string))
    return odd.map((one) => {
      const made: Record<string, unknown> = Array.isArray(value) ? ([...(value as Array<unknown>)] as never) : { ...value }
      made[key] = one
      return made
    })
  })
}

const CODEX = {
  rateLimits: {
    limitId: 'codex',
    planType: 'plus',
    primary: { usedPercent: 40.5, windowDurationMins: 300, resetsAt: 1_760_540_400.75 },
    individualLimit: { remainingPercent: 30, resetsAt: 1_761_000_000 },
  },
}
const BUCKETS = {
  rateLimits: { planType: 'pro' },
  rateLimitsByLimitId: { codex: { primary: null }, '7': { limitId: 'a', limitName: 'ΑΣ', secondary: { usedPercent: 3 } } },
}
const COPILOT = {
  quotaSnapshots: {
    premium_interactions: {
      isUnlimitedEntitlement: false,
      entitlementRequests: 300,
      usedRequests: 120,
      remainingPercentage: 55,
      resetDate: '2026-11-01T00:00:00.000Z',
    },
  },
}
const CLAUDE = {
  five_hour: { utilization: 12, resets_at: 1_760_540_400 },
  seven_day: { used_percentage: '40', resets_at: '2026-10-26T09:00:00Z' },
  limits: [{ kind: 'weekly_scoped', percent: 55, is_active: true, scope: { model: { display_name: 'élan' } } }],
  extra_usage: { is_enabled: true, utilization: 24.68 },
}
const CHATGPT = { rate_limit: { primary_window: { used_percent: 42, reset_at: 1_760_540_400, limit_window_seconds: 18_000 } } }
const KIMI = {
  usage: { limit: '100', used: '25', remaining: 5, resetTime: '2026-10-26T00:00:00Z' },
  limits: [{ window: { duration: 90, timeUnit: 'TIME_UNIT_SECOND' }, detail: { limit: 50, remaining: 45, resetAt: 1_761_000_000 } }],
}
const GROK = {
  config: {
    creditUsagePercent: 72,
    monthlyLimit: { val: 200 },
    used: { val: '50' },
    currentPeriod: { type: 'USAGE_PERIOD_TYPE_WEEKLY', end: '2026-10-27T00:00:00Z' },
    billingPeriodEnd: '2026-11-01T00:00:00Z',
  },
}
const GO = {
  data: { go: { rolling: { percent: 12, status: 'ok', limited: false, resetsAt: 1_761_000_000_000 }, monthly: { percent: 3 } } },
}
const LISTING = [
  { id: 'openai', connections: [{ method: 'ChatGPT-browser' }, { method: 'KEY' }, {}, null] },
  { id: 'opencode', connections: [] },
]

const more = (what: string, ...args: ReadonlyArray<unknown>) => ({ what, args })
const MORE = [
  ...[0, 269.9, 270, 330, 330.1, 9072, 11_088, 11_089, 40_320, 40_319, 44_640, 44_641, -1].map((minutes) => more('windowKind', minutes)),
  ...[...oddly(CODEX), ...oddly(BUCKETS), ...ODD].map((answer) => more('codexUsage', answer, NOW)),
  ...[...oddly(COPILOT), ...ODD].map((answer) => more('copilotUsage', answer, NOW)),
  ...[...oddly(CLAUDE), ...ODD].map((answer) => more('claudeUsageWindows', answer)),
  ...[...oddly(CHATGPT), ...ODD].map((answer) => more('chatGptUsageWindows', answer)),
  ...[...oddly(KIMI), ...ODD].map((answer) => more('kimiUsageWindows', answer)),
  ...[...oddly(GROK), ...ODD].map((answer) => more('grokUsageWindows', answer)),
  ...oddly(GO).map((answer) => more('openCodeGoUsage', `Starting…\n${JSON.stringify(answer)}`, NOW)),
  ...oddly(LISTING).map((answer) => more('openCodeCredentials', JSON.stringify(answer))),
  ...[0, 1, 2, 12].map((major) => more('openCodeCannotList', 'OpenCode', major)),
  ...['HTTP 401', 'a 4010 b', 'author', 'rate  limit', 'rate-limited', 'Timed out', 'timeout', '503', 'x500', '5000', 'NETWORK', ''].map(
    (raw) => more('usageFailureOf', raw),
  ),
]

/** What a call is answered, as the Rust says it: a refusal by its words. */
const answered = ({ what, args }: { readonly what: string; readonly args: ReadonlyArray<unknown> }): unknown => {
  const own = { ...usage, ...sources } as unknown as Record<string, (...args: ReadonlyArray<unknown>) => unknown>
  // The time, which JSON made a text of, and nothing, which it made null.
  const dated = ['codexUsage', 'copilotUsage', 'openCodeGoUsage'].includes(what)
    ? [args[0], new Date(String(args[1]))]
    : args.map((arg) => arg ?? undefined)
  try {
    const answer = own[what]?.(...dated)
    // The pair itself is the data's: named by its provider and how it is paid.
    const pair = what === 'planPairOf' ? answer : (answer as { pair?: unknown } | null | undefined)?.pair
    if (pair === undefined) return answer ?? null
    const { provider, pays } = pair as sources.UsagePair
    return { provider, pays }
  } catch (error) {
    if (error instanceof usage.Unrecognized) return { unrecognized: error.message }
    throw error
  }
}

const FOUND: ReadonlyArray<string> = [
  '{"tokens":{"access_token":"made-up","x":1}}',
  '{"other":{"tokens":{"access_token":"x"}},"tokens":{"id":"a","refresh":"b","access_token":"right","arr":[1,{"access_token":"in"}]}}',
  '{"tokens":[{"access_token":"x"}]}',
  '[{"tokens":{"access_token":"x"}}]',
  ...['5', 'null', 'true', '""', '{}', '[]', '{"access_token":"deeper"}'].map((value) => `{"tokens":{"access_token":${value}}}`),
  '{"tokens":{"access_token":{},"access_token":"second"}}',
  '{"tokens":{"access_token":"first","access_token":"second"}}',
  '{"tokens":{"access_token":"cut',
  '{"tokens":{"access_token":',
  'not json',
  '',
  ' \t\r\n{ "tokens" : { "access_token" : "spaced" } }',
  '{"tokens":{"access_token":"a\\"b\\u00e9\\\\"}}',
  '{"tokens":{"access_token":"a\\qb"}}',
  '{"tokens":{"access_token":"a\nb"}}',
  '{"tok\\u0065ns":{"access_token":"x"}}',
  '{"a\\"b":"c\\"}","tokens":{"access_token":"after"}}',
  `{"${'k'.repeat(500)}":{"access_token":"x"},"tokens":{"access_token":"ok"}}`,
  '{"tokens":"access_token","access_token":"out"}',
  '{"tokens":{"a":["access_token"],"access_token":"é𝒳"}}',
  '}{"tokens":{"access_token":"late"}}',
]
const GROKS: ReadonlyArray<PathStep> = [{ startsWith: 'https://auth.x.ai' }, 'key']

describe('a plan’s usage, read the same by the Rust', () => {
  it('has its cases', () => {
    const { vector, kept } = vectors(FILE)
    const seen = new Set<string>()
    for (const call of [...asked.splice(0), ...MORE]) {
      const input = JSON.parse(JSON.stringify(call)) as typeof call
      const named = JSON.stringify(input)
      if (seen.has(named)) continue
      seen.add(named)
      vector(`${call.what} ${seen.size}`, input, answered(input))
    }
    asked.splice(0)
    for (const [name, said] of Object.entries(usage.usageSaid))
      vector(`said ${name}`, { what: 'usageSaid', args: [name] }, typeof said === 'string' ? said : said('Codex'))
    kept()
  })

  it('has a token taken out of what holds others', () => {
    const { vector, kept } = vectors(TOKENS)
    for (const [at, text] of FOUND.entries()) {
      const path = ['tokens', 'access_token']
      vector(`text ${at}`, { text, path }, extractString([text], path))
    }
    for (const length of [126, 127, 128, 129]) {
      const key = 'k'.repeat(length)
      const text = `{"${key}":"made-up"}`
      vector(`a key of ${length}`, { text, path: [key] }, extractString([text], [key]))
    }
    for (const text of [
      '{"https://a.example":{"key":"no"},"https://auth.x.ai::c":{"key":"yes"}}',
      '{"https://a.example":{"key":"no"}}',
      '{"https://auth.x.ai":{"other":1},"https://auth.x.ai::c":{"key":"second"}}',
    ])
      vector(`Grok’s ${text.length}`, { text, path: GROKS }, extractString([text], GROKS))
    kept()
  })

  it('has where each pair’s usage comes from, and the only addresses a token is sent to, as the Rust reads them', () => {
    const pairs = sources.usagePairs.map((pair) => ({
      ...pair,
      sources: pair.sources.map((source) => {
        if (source.kind !== 'endpoint') return source
        const { parse: _, userAgent, ...rest } = source
        return {
          ...rest,
          ...(userAgent === undefined ? {} : { userAgent: { known: userAgent('<version>'), unknown: userAgent(undefined) } }),
        }
      }),
    }))
    const now = `${JSON.stringify({ pairs, allowed: sources.allowedEndpoints }, null, 2)}\n`
    if (process.env.ALTHAR_WRITE_VECTORS === '1') writeFileSync(PAIRS, now)
    assert.strictEqual(readFileSync(PAIRS, 'utf8'), now, 'usagePairs.json isn’t what the TypeScript has: ALTHAR_WRITE_VECTORS=1')
  })
})
