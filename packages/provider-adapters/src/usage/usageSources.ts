import { execFile } from 'node:child_process'

import type { PathStep, TokenLocation } from './credentialStore'
import { childEnvironment } from '../processes/process'
import { ASKED_AGAIN } from '../signIn/signIn'
import type { AgentDefinition, AgentId } from '../registry/registry'
import { isoSeconds, record, Unrecognized, type UsageChannel, type UsageRead, type UsageWindow, windowKind } from './usage'

/*
 * Where each (agent, provider) pair's plan usage comes from
 * (docs/plans/plan-usage.md, ADR-062). A pair that can be a plan declares its
 * sources, best first: ACP, an adapter's extension, the agent's own channel,
 * the provider's usage endpoint read with the account's own sign-in (the
 * usage read, `usageRead.ts`). One with none says why, in words the person
 * reads calmly: a test lists them, so a new one can't slip in unsaid.
 */

/** A source the agent or its adapter gives. */
export type PlainSource =
  | { readonly kind: 'acp' }
  | { readonly kind: 'acp_extension'; readonly via: string }
  | { readonly kind: 'agent'; readonly channel: UsageChannel | 'opencode-usage-limits' }
  /** Althar's own connection to the provider, with the sign-in Althar keeps for it (GitHub Copilot): no agent's credential is read. */
  | { readonly kind: 'connection'; readonly via: string }

/** Where a usage read takes the account's token from. */
export type TokenSource =
  /** A file in the account's home, and the path to the token in its JSON. */
  | { readonly kind: 'file'; readonly location: TokenLocation }
  /** Claude Code's sign-in: on a Mac its keychain item for the home, elsewhere `.credentials.json` in it. */
  | { readonly kind: 'claude'; readonly path: ReadonlyArray<PathStep> }

/**
 * A provider's usage URL, called with an account's token under ADR-062: only
 * `https`, `GET`, one host and one path, on the allowlist. `seen` is where the
 * request and its answer were seen working.
 */
export interface EndpointSource {
  readonly kind: 'endpoint'
  readonly id: string
  readonly url: string
  readonly method: 'GET'
  readonly token: TokenSource
  /** Headers besides the token's, fixed by the registry. */
  readonly headers?: Readonly<Record<string, string>>
  /** Headers naming the account, from the token's own file (Codex's account id, Grok's user id): never a secret. */
  readonly accountHeaders?: ReadonlyArray<{ readonly header: string; readonly path: ReadonlyArray<PathStep> }>
  /** Where the endpoint wants the agent's own client named, as its CLI names itself, with its version where known. */
  readonly userAgent?: (version: string | undefined) => string
  /** The least time between two reads of an account, in ms: a minute, unless the provider limits reads harder. */
  readonly every?: number
  readonly seen: string
  readonly parse: (answer: unknown, now: Date) => ReadonlyArray<UsageWindow>
}

/** No reading, on purpose: why, as the person reads it. */
export interface NoReading {
  readonly kind: 'none'
  readonly why: string
}

export type UsageSourceSpec = PlainSource | EndpointSource | NoReading

/** How a pair is told apart as plan or key. */
export type Classification =
  /** The agent's sign-in status command (`signIn.paidBy`). */
  | 'status'
  /** `opencode auth list`'s output, one entry per provider (`openCodeCredentials`). */
  | 'auth_list'
  /** Whether the plan's sign-in the usage read takes is there: without it, the account is paid another way, as a key. */
  | 'token'
  /** Nothing the agent gives says: the account is taken for a plan, and says it has no reading. */
  | 'none'

export interface UsagePair {
  readonly agent: AgentId
  /** The provider the sign-in is for, by the agent's own id for it. */
  readonly provider: string
  /** A plan has windows to read; a key has none. */
  readonly pays: 'plan' | 'key'
  readonly classification: Classification
  readonly sources: ReadonlyArray<UsageSourceSpec>
}

/* The answers' shapes, as Orca reads them (stablyai/orca at ef950401, src/main/rate-limits/). */

/** A share given as a number, or a number in a string. */
const numberOf = (value: unknown): number | undefined => {
  const parsed = typeof value === 'string' && value.trim() !== '' ? Number(value) : value
  return typeof parsed === 'number' && Number.isFinite(parsed) ? parsed : undefined
}

/** A time given as ISO 8601, or epoch seconds, or epoch ms past 1e10; absent as undefined, anything else unrecognized. */
const isoTime = (value: unknown): string | undefined => {
  if (value === null || value === undefined || value === '') return undefined
  if (typeof value === 'number') return isoSeconds(value > 1e10 ? value / 1000 : value)
  const at = typeof value === 'string' ? Date.parse(value) : Number.NaN
  if (Number.isNaN(at)) throw new Unrecognized('a reset time that is no date')
  return new Date(at).toISOString()
}

const percent = (used: number) => Math.min(100, Math.max(0, used))

/** One of Claude's windows: `utilization` (or `used_percentage`), 0 to 100, and `resets_at`. Null where the plan has none. */
const claudeWindow = (raw: unknown, window: Omit<UsageWindow, 'usedPercent' | 'resetsAt'>): UsageWindow | null => {
  if (raw === null || raw === undefined) return null
  const entry = record(raw)
  const used = numberOf(entry?.utilization) ?? numberOf(entry?.used_percentage) ?? numberOf(entry?.percent)
  if (entry === null || used === undefined) throw new Unrecognized('a window without a use')
  const resetsAt = isoTime(entry.resets_at)
  return { ...window, usedPercent: percent(used), ...(resetsAt === undefined ? {} : { resetsAt }) }
}

/**
 * The windows in Claude's usage answer (`/api/oauth/usage`): five hours and
 * a week, a model's own week where its plan has one (`seven_day_opus`, or a
 * scoped entry in `limits`), and extra usage, money past the plan, where it
 * is turned on. An answer with neither the five hours nor the week is not one
 * Althar knows.
 */
export const claudeUsageWindows = (answer: unknown): ReadonlyArray<UsageWindow> => {
  const body = record(answer)
  if (body === null || (body.five_hour === undefined && body.seven_day === undefined)) throw new Unrecognized('no five hours or week')
  const windows = [
    claudeWindow(body.five_hour, { kind: 'five_hour' }),
    claudeWindow(body.seven_day, { kind: 'weekly' }),
    claudeWindow(body.seven_day_opus, { kind: 'weekly', label: 'Opus', model: 'opus' }),
    claudeWindow(body.seven_day_sonnet, { kind: 'weekly', label: 'Sonnet', model: 'sonnet' }),
  ]
  for (const limit of Array.isArray(body.limits) ? body.limits : []) {
    const entry = record(limit)
    const name = record(record(entry?.scope)?.model)?.display_name
    if (entry?.kind !== 'weekly_scoped' || entry.is_active === false || typeof name !== 'string' || name === '') continue
    const label = `${name.charAt(0).toUpperCase()}${name.slice(1)}`
    if (windows.some((window) => window?.label === label)) continue
    windows.push(claudeWindow(entry, { kind: 'weekly', label, model: name.toLowerCase() }))
  }
  const extra = record(body.extra_usage)
  const spent = numberOf(extra?.utilization)
  if (extra?.is_enabled === true && spent !== undefined)
    windows.push({ kind: 'other', label: 'Extra usage', usedPercent: percent(spent), spend: true })
  return windows.filter((window): window is UsageWindow => window !== null)
}

/* ChatGPT's usage answer (`wham/usage`), as Codex's own sign-in reads it. */
const chatGptWindow = (raw: unknown): UsageWindow | null => {
  if (raw === null || raw === undefined) return null
  const window = record(raw)
  const used = numberOf(window?.used_percent)
  if (window === null || used === undefined) throw new Unrecognized('a window without a use')
  const seconds = numberOf(window.limit_window_seconds)
  const minutes = seconds === undefined ? undefined : seconds / 60
  const resetsAt = isoSeconds(window.reset_at)
  return {
    kind: windowKind(minutes),
    ...(minutes === undefined ? {} : { minutes }),
    usedPercent: percent(used),
    ...(resetsAt === undefined ? {} : { resetsAt }),
  }
}

/** The windows in ChatGPT's usage answer. Slots are not durations: each is classified by its length. */
export const chatGptUsageWindows = (answer: unknown): ReadonlyArray<UsageWindow> => {
  const limits = record(record(answer)?.rate_limit)
  if (limits === null) throw new Unrecognized('no rate limit')
  return [chatGptWindow(limits.primary_window), chatGptWindow(limits.secondary_window)].filter((w): w is UsageWindow => w !== null)
}

/** One of Kimi Code's quotas: `limit` and `used` (or `remaining`), as numbers or strings, and its reset. */
const kimiWindow = (raw: unknown, minutes: number): UsageWindow | null => {
  const detail = record(raw)
  if (detail === null) return null
  const limit = numberOf(detail.limit)
  const used = numberOf(detail.used) ?? (limit === undefined ? undefined : limit - (numberOf(detail.remaining) ?? Number.NaN))
  if (limit === undefined || limit <= 0 || used === undefined || Number.isNaN(used)) return null
  const resetsAt = isoTime(detail.resetTime ?? detail.resetAt)
  return { kind: windowKind(minutes), minutes, usedPercent: percent((used / limit) * 100), ...(resetsAt === undefined ? {} : { resetsAt }) }
}

const KIMI_UNITS: ReadonlyArray<readonly [RegExp, number]> = [
  [/SECOND/, 1 / 60],
  [/MINUTE/, 1],
  [/HOUR/, 60],
  [/DAY/, 24 * 60],
]

/** The limits Kimi Code enforces now, by its own names, each with its length in minutes. `limit_month_code` is a part of the month's total. */
const KIMI_LIMITS: ReadonlyArray<readonly [string, number]> = [
  ['limit_5h', 5 * 60],
  ['limit_7d', 7 * 24 * 60],
  ['limit_month_total', 30 * 24 * 60],
]

/** One of them: `used_ratio`, 0 to 1, a number or a string, and `reset_time`. */
const kimiRatio = (raw: unknown, minutes: number): UsageWindow | null => {
  const entry = record(raw)
  const used = numberOf(entry?.used_ratio)
  if (entry === null || used === undefined || used < 0) return null
  const resetsAt = isoTime(entry.reset_time)
  return { kind: windowKind(minutes), minutes, usedPercent: percent(used * 100), ...(resetsAt === undefined ? {} : { resetsAt }) }
}

/**
 * The windows in Kimi Code's usage answer (`/coding/v1/usages`). `usages` lists the limits it enforces, each as a share
 * used, which is all its CLI reads now. An older answer has counts instead: `usage` is the week, and `limits` the shorter
 * windows, each with its length. Where both come, the counts only fill in a shorter window `usages` doesn't say, and never
 * the week, which Kimi still sends after taking that limit away.
 */
export const kimiUsageWindows = (answer: unknown): ReadonlyArray<UsageWindow> => {
  const body = record(answer)
  if (body === null) throw new Unrecognized('no usage')
  const usages = record(body.usages)
  const enforced = KIMI_LIMITS.map(([name, minutes]) => kimiRatio(usages?.[name], minutes)).filter((window) => window !== null)
  const windows: Array<UsageWindow | null> = enforced.length > 0 ? [...enforced] : [kimiWindow(body.usage, 7 * 24 * 60)]
  for (const limit of Array.isArray(body.limits) ? body.limits : []) {
    const window = record(record(limit)?.window)
    const duration = numberOf(window?.duration)
    const unit = String(window?.timeUnit ?? '').toUpperCase()
    const minutes = duration === undefined ? 5 * 60 : duration * (KIMI_UNITS.find(([named]) => named.test(unit))?.[1] ?? 1)
    const counted = kimiWindow(record(limit)?.detail, Math.round(minutes))
    if (enforced.length > 0 && (counted?.kind === 'weekly' || enforced.some((one) => one.kind === counted?.kind))) continue
    windows.push(counted)
  }
  const found = windows.filter((window): window is UsageWindow => window !== null)
  if (found.length === 0) throw new Unrecognized('no quota')
  return found
}

/** A sum of money as Grok gives it: `{ val }`, a number or a string. */
const moneyOf = (value: unknown) => numberOf(record(value)?.val)

/**
 * The windows in Grok's billing answer (`/v1/billing?format=credits`, its
 * own fields or under `config`): the week's credits used, in percent, and the
 * month's spend against its limit where it has one, each until its period
 * ends. A week with no share given is unknown, never unused: a free account's answer leaves it out while another cap of
 * its own runs down (Orca, rate-limits/providers/grok/grok-fetcher.ts).
 */
export const grokUsageWindows = (answer: unknown): ReadonlyArray<UsageWindow> => {
  const body = record(answer)
  const config = record(body?.config) ?? body
  if (config === null) throw new Unrecognized('no billing')
  const period = record(config.currentPeriod)
  const ends = isoTime(period?.end ?? config.billingPeriodEnd)
  const windows: UsageWindow[] = []
  const limit = moneyOf(config.monthlyLimit)
  const used = moneyOf(config.used)
  const monthly = limit !== undefined && limit > 0 && used !== undefined
  const weekly = numberOf(config.creditUsagePercent)
  if (weekly !== undefined)
    windows.push({ kind: 'weekly', usedPercent: percent(weekly), ...(ends === undefined ? {} : { resetsAt: ends }) })
  if (monthly)
    windows.push({ kind: 'monthly', usedPercent: percent((used / limit) * 100), ...(ends === undefined ? {} : { resetsAt: ends }) })
  if (windows.length === 0) throw new Unrecognized('no credits or monthly spend')
  return windows
}

/** The Qwen subscriptions whose credits are a week's, by `memberType` (qwen-code's subscription-quota.ts). */
const QWEN_WEEKLY = new Set(['lite', 'plus', 'pro'])

/**
 * The window in a Qwen subscription's usage answer (`/api/v1/usage`): the share of its credits left, in whole percent, and
 * when they reset, in epoch ms. A week's for a plan named so; no length is said of another's. Credits it says are gone are
 * all used, whatever share it rounds to. An answer that gives neither is not one Althar knows.
 */
export const qwenUsageWindows = (answer: unknown): ReadonlyArray<UsageWindow> => {
  const body = record(answer)
  const left = numberOf(body?.remainingPercent)
  const spent = record(body?.lowCredits)?.zeroCredits === true
  if (body === null || (left === undefined && !spent)) throw new Unrecognized('no credits left said')
  const weekly = typeof body.memberType === 'string' && QWEN_WEEKLY.has(body.memberType.toLowerCase())
  const resetsAt = isoTime(body.resetAt)
  return [
    {
      ...(weekly ? { kind: 'weekly' as const } : { kind: 'other' as const, label: 'Credits' }),
      usedPercent: spent ? 100 : percent(100 - (left ?? 0)),
      ...(resetsAt === undefined ? {} : { resetsAt }),
    },
  ]
}

const claudeEndpoint: EndpointSource = {
  kind: 'endpoint',
  id: 'claude-oauth',
  url: 'https://api.anthropic.com/api/oauth/usage',
  method: 'GET',
  token: { kind: 'claude', path: ['claudeAiOauth', 'accessToken'] },
  headers: { 'anthropic-beta': 'oauth-2025-04-20' },
  // It answers only Claude Code's own client, and limits how often it is asked (it may say wait an hour).
  userAgent: (version) => `claude-code/${version ?? '2.1.0'}`,
  every: 5 * 60_000,
  seen: 'Orca, rate-limits/claude-oauth-usage-request.ts; CodexBar docs/claude.md',
  parse: (answer) => claudeUsageWindows(answer),
}

const chatGptEndpoint: EndpointSource = {
  kind: 'endpoint',
  id: 'codex-chatgpt',
  url: 'https://chatgpt.com/backend-api/wham/usage',
  method: 'GET',
  token: { kind: 'file', location: { file: 'auth.json', path: ['tokens', 'access_token'] } },
  headers: { 'OpenAI-Beta': 'codex-1', originator: 'Codex Desktop' },
  accountHeaders: [{ header: 'ChatGPT-Account-Id', path: ['tokens', 'account_id'] }],
  userAgent: () => 'codex-cli',
  seen: 'Orca, rate-limits/codex-backend-usage-client.ts and codex-backend-auth.ts',
  parse: (answer) => chatGptUsageWindows(answer),
}

const kimiEndpoint: EndpointSource = {
  kind: 'endpoint',
  id: 'kimi-usages',
  url: 'https://api.kimi.com/coding/v1/usages',
  method: 'GET',
  // Its sign-in lasts a quarter of an hour and Kimi Code renews it as it runs: Althar never does, which would sign the CLI out.
  token: { kind: 'file', location: { file: 'credentials/kimi-code.json', path: ['access_token'] } },
  seen: 'kimi-code ad911e3, packages/account/src/managed-usage.ts; Orca, rate-limits/providers/kimi',
  parse: (answer) => kimiUsageWindows(answer),
}

const grokEndpoint: EndpointSource = {
  kind: 'endpoint',
  id: 'grok-billing',
  url: 'https://cli-chat-proxy.grok.com/v1/billing?format=credits',
  method: 'GET',
  // Its sign-ins are kept by issuer; xAI's own is `https://auth.x.ai`, alone or with its client after `::`.
  token: { kind: 'file', location: { file: 'auth.json', path: [{ startsWith: 'https://auth.x.ai' }, 'key'] } },
  headers: { 'X-XAI-Token-Auth': 'xai-grok-cli' },
  accountHeaders: [{ header: 'x-userid', path: [{ startsWith: 'https://auth.x.ai' }, 'user_id'] }],
  seen: 'Orca, rate-limits/grok-fetcher.ts and grok-auth.ts',
  parse: (answer) => grokUsageWindows(answer),
}

const qwenEndpoint: EndpointSource = {
  kind: 'endpoint',
  id: 'qwen-subscription',
  url: 'https://api.qwen.ai/api/v1/usage',
  method: 'GET',
  // The subscription's own sign-in, which Qwen Code renews as it runs. A key of any kind is in its settings, which Althar never reads.
  token: { kind: 'file', location: { file: 'subscription_credentials.json', path: ['tokens', 'access_token'] } },
  seen: 'qwen-code 46f44cd2, packages/core/src/qwen/subscription-session.ts',
  parse: (answer) => qwenUsageWindows(answer),
}

/**
 * Frozen all the way down. These are the policy the usage reader runs on (which
 * URL gets a token), and `readonly` is only the type: a consumer of the
 * package could otherwise change a URL or the allowlist at run time.
 */
const deepFreeze = <T>(value: T): T => {
  if (typeof value === 'object' && value !== null && !Object.isFrozen(value)) {
    Object.freeze(value)
    for (const inner of Object.values(value)) deepFreeze(inner)
  }
  return value
}

const none = (why: string): NoReading => ({ kind: 'none', why })

export const usagePairs: ReadonlyArray<UsagePair> = deepFreeze([
  {
    agent: 'claude-code',
    provider: 'anthropic',
    pays: 'plan',
    classification: 'status',
    // While a session runs, each window as it changes; for any account, the endpoint, at most every five minutes.
    sources: [{ kind: 'acp_extension', via: '_meta["_claude/rateLimit"]' }, claudeEndpoint],
  },
  { agent: 'claude-code', provider: 'anthropic', pays: 'key', classification: 'status', sources: [] },
  {
    agent: 'codex',
    provider: 'openai',
    pays: 'plan',
    classification: 'status',
    // Its app-server first; the endpoint only where that can't answer.
    sources: [{ kind: 'agent', channel: 'codex-app-server' }, chatGptEndpoint],
  },
  { agent: 'codex', provider: 'openai', pays: 'key', classification: 'status', sources: [] },
  {
    agent: 'opencode',
    provider: 'openai',
    pays: 'plan',
    classification: 'auth_list',
    sources: [
      none('OpenCode keeps its ChatGPT sign-in in its own database, which Althar doesn’t open. Codex shows the same plan’s usage.'),
    ],
  },
  {
    agent: 'opencode',
    provider: 'opencode-go',
    pays: 'plan',
    classification: 'auth_list',
    // OpenCode's own server reads Go's limits through the account's OpenCode Console sign-in; without one, Go is connected but unread.
    sources: [
      { kind: 'agent', channel: 'opencode-usage-limits' },
      none('OpenCode reads Go’s usage only through an OpenCode Console sign-in, and this account has none.'),
    ],
  },
  {
    agent: 'opencode',
    provider: 'github-copilot',
    pays: 'plan',
    classification: 'auth_list',
    sources: [none('OpenCode keeps its GitHub Copilot sign-in in its own database, which Althar doesn’t open.')],
  },
  {
    agent: 'opencode',
    provider: 'google',
    pays: 'plan',
    classification: 'auth_list',
    sources: [none('Google doesn’t report a Gemini plan’s usage to other apps’ sign-ins.')],
  },
  { agent: 'opencode', provider: 'api-key', pays: 'key', classification: 'auth_list', sources: [] },
  { agent: 'grok', provider: 'xai', pays: 'plan', classification: 'status', sources: [grokEndpoint] },
  { agent: 'kimi', provider: 'moonshot', pays: 'plan', classification: 'token', sources: [kimiEndpoint] },
  {
    agent: 'copilot-direct',
    provider: 'github',
    pays: 'plan',
    classification: 'status',
    // GitHub's own answer about the account, asked with the sign-in Althar keeps for it; where it gives no month, why.
    sources: [
      { kind: 'connection', via: 'GET /copilot_internal/user' },
      none('GitHub gave no monthly allowance for this Copilot account. Check your GitHub settings.'),
    ],
  },
  {
    agent: 'copilot',
    provider: 'github',
    pays: 'plan',
    classification: 'none',
    // The server its SDK drives, for its premium requests; where that can't answer, why it has no reading, as before it was asked.
    sources: [
      { kind: 'agent', channel: 'copilot-sdk-server' },
      none('Copilot shows its premium requests in its own window and in your GitHub settings, not to other apps.'),
    ],
  },
  {
    agent: 'junie',
    provider: 'jetbrains',
    pays: 'plan',
    classification: 'none',
    sources: [none('Junie shows its JetBrains AI credits only in its own /stats, not to other apps.')],
  },
  {
    agent: 'mistral-vibe',
    provider: 'mistral',
    pays: 'plan',
    classification: 'none',
    // Vibe answers only about the account of a session it has open, so it is asked as a turn of Althar's ends.
    sources: [
      { kind: 'acp_extension', via: '_account/read' },
      none('Vibe reports its usage only while it works. It shows here after its next turn.'),
    ],
  },
  {
    agent: 'qwen-code',
    provider: 'qwen',
    pays: 'plan',
    // Whether a Qwen subscription is signed in; without one, its Coding Plan or another key says nothing until it runs out.
    classification: 'token',
    sources: [qwenEndpoint, none('Qwen Code reports usage only for a Qwen subscription sign-in. A key’s quota shows once it runs out.')],
  },
  {
    agent: 'antigravity',
    provider: 'google',
    pays: 'plan',
    classification: 'none',
    sources: [none('Althar runs Antigravity’s ACP server, which doesn’t report usage. Antigravity’s own agy app shows it under /usage.')],
  },
])

export const endpointSources = (): ReadonlyArray<EndpointSource> =>
  usagePairs.flatMap((pair) => pair.sources.filter((source): source is EndpointSource => source.kind === 'endpoint'))

/** Why a pair has no reading, where it has none: the first `none` among its sources. */
export const noReadingOf = (pair: UsagePair): string | null =>
  pair.sources.find((source): source is NoReading => source.kind === 'none')?.why ?? null

/** An agent's plan pair: the first it declares (OpenCode's are per provider, read from its own listing). */
export const planPairOf = (agent: string): UsagePair | undefined => usagePairs.find((pair) => pair.agent === agent && pair.pays === 'plan')

/** The hosts and paths a usage read may call, and no others (ADR-062), each with the one query it may carry. */
export const allowedEndpoints: ReadonlyArray<{ readonly host: string; readonly path: string; readonly search?: string }> = deepFreeze([
  { host: 'api.anthropic.com', path: '/api/oauth/usage' },
  { host: 'chatgpt.com', path: '/backend-api/wham/usage' },
  { host: 'api.kimi.com', path: '/coding/v1/usages' },
  { host: 'cli-chat-proxy.grok.com', path: '/v1/billing', search: '?format=credits' },
  { host: 'api.qwen.ai', path: '/api/v1/usage' },
])

/** Why a source may not be called, or null where it may. */
export const endpointProblem = (
  source: EndpointSource,
  allowed: ReadonlyArray<{ readonly host: string; readonly path: string; readonly search?: string }> = allowedEndpoints,
): string | null => {
  let url: URL
  try {
    url = new URL(source.url)
  } catch {
    return 'its URL is not a URL'
  }
  if (url.protocol !== 'https:') return 'its URL is not https'
  if (url.username !== '' || url.password !== '' || url.port !== '' || url.hash !== '')
    return 'its URL carries more than a host, a path and a query'
  if (source.method !== 'GET') return 'it is not a GET'
  if (!allowed.some((entry) => entry.host === url.hostname && entry.path === url.pathname && (entry.search ?? '') === url.search))
    return 'its host, path and query are not on the allowlist'
  return null
}

/* OpenCode: plan or key per provider, from `opencode auth list --standalone --format json` (2.x). */

export interface OpenCodeCredential {
  readonly provider: string
  /** `unknown` where the method is not one the research has seen: a fault, never taken for a key. */
  readonly pays: 'plan' | 'key' | 'unknown'
}

/**
 * How an OpenCode sign-in is paid for, by its provider and method. OpenCode Go
 * is a subscription with limits, though its sign-in is a key; OpenCode Zen
 * (`opencode`, listed as OpenCode Console) is credit spent per use, by key or
 * by Console sign-in. Elsewhere a `key` method is a key and a `chatgpt…` one
 * is ChatGPT's plan; any other method is unknown until it has been seen.
 */
const openCodePays = (provider: string, method: string): OpenCodeCredential['pays'] =>
  provider === 'opencode-go'
    ? 'plan'
    : provider === 'opencode'
      ? 'key'
      : method === 'key'
        ? 'key'
        : method.startsWith('chatgpt')
          ? 'plan'
          : 'unknown'

/**
 * The sign-ins in `opencode auth list --format json`: `[{id, name,
 * connections: [{type, method, label, status?}]}]` (OpenCode 2.0.29, 15
 * October 2026; 2.2.5, 3 November 2026), each paid as `openCodePays` says.
 * null where the output is not that shape: on 1.x it is a count only, which
 * cannot say which provider.
 */
export const openCodeCredentials = (output: string): ReadonlyArray<OpenCodeCredential> | null => {
  let parsed: unknown
  try {
    parsed = JSON.parse(output)
  } catch {
    return null
  }
  if (!Array.isArray(parsed)) return null
  const found: OpenCodeCredential[] = []
  for (const entry of parsed) {
    const provider = record(entry)
    if (provider === null || typeof provider.id !== 'string' || !Array.isArray(provider.connections)) return null
    for (const connection of provider.connections) {
      const method = typeof record(connection)?.method === 'string' ? String(record(connection)?.method).toLowerCase() : ''
      found.push({ provider: provider.id, pays: openCodePays(provider.id, method) })
    }
  }
  return found
}

/** OpenCode's providers the person knows by another name than its listing's: Zen, which 2.x lists as OpenCode Console. */
const OPENCODE_NAMES: Readonly<Record<string, string>> = { opencode: 'OpenCode Zen', 'opencode-go': 'OpenCode Go' }

/** A provider of OpenCode's as the person knows it, where Althar names it: one no longer listed keeps its name. */
export const openCodeProviderName = (id: string): string | undefined => OPENCODE_NAMES[id]

/**
 * The providers `opencode auth list --format json` lists with a connection, as the person knows them (`OpenCode Go`,
 * `OpenCode Zen`), and how each is paid where that is known; none for another shape. One every connection of which
 * OpenCode says needs signing in again (2.2.5's `status: { status: 'needs_auth' }`) says so.
 */
export const openCodeProviders = (
  output: string,
): ReadonlyArray<{
  readonly id: string
  readonly name: string
  readonly connections: string
  readonly pays?: 'plan' | 'key'
  readonly needsSignIn?: true
}> => {
  const first = output.indexOf('[')
  const last = output.lastIndexOf(']')
  if (first < 0 || last <= first) return []
  let parsed: unknown
  try {
    parsed = JSON.parse(output.slice(first, last + 1))
  } catch {
    return []
  }
  if (!Array.isArray(parsed)) return []
  return parsed.flatMap((entry) => {
    const provider = record(entry)
    if (provider === null || typeof provider.id !== 'string' || !Array.isArray(provider.connections) || provider.connections.length === 0)
      return []
    const connections = provider.connections
      .map((one) => {
        const id = record(one)?.id
        return typeof id === 'string' ? id : ''
      })
      .sort()
    const method = record(provider.connections[0])?.method
    const pays = openCodePays(provider.id, typeof method === 'string' ? method.toLowerCase() : '')
    const needsSignIn = provider.connections.every((one) => record(record(one)?.status)?.status === 'needs_auth')
    return [
      {
        id: provider.id,
        name: OPENCODE_NAMES[provider.id] ?? (typeof provider.name === 'string' && provider.name !== '' ? provider.name : provider.id),
        connections: connections.join(','),
        ...(pays === 'unknown' ? {} : { pays }),
        ...(needsSignIn ? { needsSignIn: true as const } : {}),
      },
    ]
  })
}

/** What an OpenCode credential comes to: the pair that covers it, or why none does. A gap is a fault, never quiet. */
export type CredentialResolution =
  | { readonly kind: 'covered'; readonly pair: UsagePair }
  | { readonly kind: 'cannot_classify' }
  | { readonly kind: 'no_pair'; readonly provider: string }

/** The pair a sign-in belongs to. A key is the key pair; a plan needs a declared plan pair for its provider. */
export const resolveOpenCodeCredential = (credential: OpenCodeCredential): CredentialResolution => {
  if (credential.pays === 'unknown') return { kind: 'cannot_classify' }
  const pair = usagePairs.find(
    (candidate) =>
      candidate.agent === 'opencode' &&
      candidate.pays === credential.pays &&
      (credential.pays === 'key' ? candidate.provider === 'api-key' : candidate.provider === credential.provider),
  )
  return pair === undefined ? { kind: 'no_pair', provider: credential.provider } : { kind: 'covered', pair }
}

/* OpenCode: which of an account's sign-ins are plans and which are keys, from its own listing. */

/** The first major version of OpenCode whose `auth list` takes `--standalone --format json`: 1.x has neither, and exits 1. */
export const OPENCODE_LISTS_SIGN_INS_FROM = 2

/**
 * Why an OpenCode at this major version can't say which sign-ins are plans,
 * so its listing isn't run; null where it can. Unknown is not taken for 2.
 */
export const openCodeCannotList = (name: string, major: number | undefined): string | null =>
  major === undefined
    ? `Althar couldn’t tell which version of ${name} this is, so it can’t tell its plans from its API keys. Check that its --version answers.`
    : major < OPENCODE_LISTS_SIGN_INS_FROM
      ? `${name} ${major} can’t tell plans from API keys: it doesn’t list which of its sign-ins are which, so Althar can’t show a plan’s usage.`
      : null

export type CredentialsRead =
  | { readonly kind: 'credentials'; readonly credentials: ReadonlyArray<OpenCodeCredential> }
  /** It could not be listed, or the listing is not the shape known (OpenCode 1.x prints a count only): a fault, never "no sign-ins". */
  | { readonly kind: 'failed'; readonly message: string; readonly detail?: string }

/**
 * Runs the agent's own listing of sign-ins in an account's home and reads it.
 * It lists; it opens no credential file. A command that fails, or
 * prints another shape, is a fault to show.
 */
export const readOpenCodeCredentials = (
  agent: AgentDefinition,
  options: { readonly node?: string; readonly home?: Readonly<Record<string, string>>; readonly timeout?: number } = {},
): Promise<CredentialsRead> =>
  new Promise((resolve) => {
    const credentials = agent.signIn.credentials
    if (credentials === undefined) return resolve({ kind: 'failed', message: `${agent.name} cannot list its sign-ins.` })
    const spec = credentials(options.node ?? process.execPath)
    const inherited = { ...childEnvironment(spec), ...options.home }
    const launched = spec.onDevice === undefined ? spec : spec.onDevice({ env: inherited })
    const env = launched === spec ? inherited : { ...childEnvironment(launched), ...options.home }
    const ask = (tries: number) =>
      execFile(launched.command, [...launched.args], { timeout: options.timeout ?? 15_000, env }, (error, stdout, stderr) => {
        if (error !== null && tries > 0 && agent.notStarted?.(`${stdout}\n${stderr}`) === true) return ask(tries - 1)
        if (error !== null) {
          // Its own last words go to the log (`detail`), not on screen: a missing command, an unknown flag, a timeout.
          const why = (String(stderr).trim().split('\n').pop() || error.message.split('\n')[0] || '').slice(0, 160)
          return resolve({
            kind: 'failed',
            message: `${agent.name} would not list its sign-ins.`,
            ...(why === '' ? {} : { detail: why }),
          })
        }
        const found = openCodeCredentials(stdout)
        resolve(
          found === null
            ? { kind: 'failed', message: `${agent.name} listed its sign-ins in a form Althar does not know.` }
            : { kind: 'credentials', credentials: found },
        )
      })
    ask(ASKED_AGAIN)
  })

/* OpenCode Go: its limits, as OpenCode's own server reads them (`opencode api --standalone experimental.usage.limits`). */

/** OpenCode Go's plan, as Plan usage names it. */
export const OPENCODE_GO = 'OpenCode Go'

/** Whether OpenCode's own server can read Go's limits for an account with these sign-ins: Go's key, or an OpenCode Console sign-in. */
export const goReadable = (credentials: ReadonlyArray<{ readonly provider: string }>): boolean =>
  credentials.some((credential) => credential.provider === 'opencode-go' || credential.provider === 'opencode')

/** One of Go's windows: `{status: 'ok' | 'rate-limited', percent, resetsAt}`, the reset in epoch ms (or ISO). Rate-limited is out. */
const goWindow = (raw: unknown, kind: UsageWindow['kind'], minutes?: number): UsageWindow | null => {
  if (raw === null || raw === undefined) return null
  const window = record(raw)
  const used = numberOf(window?.percent)
  if (window === null || used === undefined) throw new Unrecognized('a window without a use')
  const limited = window.status === 'rate-limited' || window.limited === true
  const resetsAt = isoTime(window.resetsAt)
  return {
    kind,
    ...(minutes === undefined ? {} : { minutes }),
    usedPercent: limited ? 100 : percent(used),
    ...(resetsAt === undefined ? {} : { resetsAt }),
  }
}

/**
 * OpenCode Go's windows from its server's usage limits: `{data: {go?: {rolling, weekly, monthly}}}` (2.2.5, 3 November
 * 2026), the rolling one five hours, as OpenCode's docs for Go name it (opencode.ai/docs/go). `data: null` is no OpenCode Console sign-in, and no `go` a workspace without Go: no
 * reading either way, said `none`. Anything else is not an answer Althar knows.
 */
export const openCodeGoUsage = (output: string, now: Date): UsageRead => {
  let parsed: unknown
  try {
    const first = output.indexOf('{')
    parsed = JSON.parse(first < 0 ? output : output.slice(first))
  } catch {
    return { kind: 'failed', message: 'OpenCode answered its usage limits in a form Althar does not know.' }
  }
  const body = record(parsed)
  if (body === null || !('data' in body))
    return { kind: 'failed', message: 'OpenCode answered its usage limits in a form Althar does not know.' }
  const go = record(record(body.data)?.go)
  if (go === null) return { kind: 'none' }
  try {
    const windows = [goWindow(go.rolling, 'five_hour', 5 * 60), goWindow(go.weekly, 'weekly'), goWindow(go.monthly, 'monthly')].filter(
      (window): window is UsageWindow => window !== null,
    )
    if (windows.length === 0) return { kind: 'none' }
    return { kind: 'usage', usage: { source: 'agent', plan: OPENCODE_GO, windows, observedAt: now.toISOString() } }
  } catch (error) {
    if (error instanceof Unrecognized) return { kind: 'failed', message: 'OpenCode answered Go’s usage in a form Althar does not know.' }
    throw error
  }
}

/**
 * Asks OpenCode's own server for an account's OpenCode Go limits, in the account's home. It reads the answer; the
 * sign-in it is read with stays OpenCode's. A command that fails is a fault, in its own last words, which the runtime words for the person (`usageFailureOf`).
 */
export const readOpenCodeGoUsage = (
  agent: AgentDefinition,
  options: {
    readonly node?: string
    readonly home?: Readonly<Record<string, string>>
    readonly timeout?: number
    /** The runtime's clock, which the reading is dated by. */
    readonly now: () => Date
  },
): Promise<UsageRead> =>
  new Promise((resolve) => {
    const limits = agent.usageLimits
    if (limits === undefined) return resolve({ kind: 'none' })
    const spec = limits(options.node ?? process.execPath)
    const inherited = { ...childEnvironment(spec), ...options.home }
    const launched = spec.onDevice === undefined ? spec : spec.onDevice({ env: inherited })
    const env = launched === spec ? inherited : { ...childEnvironment(launched), ...options.home }
    const ask = (tries: number) =>
      execFile(launched.command, [...launched.args], { timeout: options.timeout ?? 20_000, env }, (error, stdout, stderr) => {
        if (error !== null && tries > 0 && agent.notStarted?.(`${stdout}\n${stderr}`) === true) return ask(tries - 1)
        if (error !== null) {
          const why = (String(stderr).trim().split('\n').pop() || error.message.split('\n')[0] || '').slice(0, 160)
          return resolve({ kind: 'failed', message: why === '' ? 'OpenCode couldn’t read Go’s usage.' : why })
        }
        resolve(openCodeGoUsage(String(stdout), options.now()))
      })
    ask(ASKED_AGAIN)
  })
