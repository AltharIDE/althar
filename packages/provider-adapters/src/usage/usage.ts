import { spawn } from 'node:child_process'

import { childEnvironment } from '../processes/process'
import type { AgentDefinition } from '../registry/registry'

/*
 * How much of an account's plan is left (docs/plans/plan-usage.md). A plan has
 * windows (five hours, a week, a month) that each fill up and reset. Where the
 * numbers come from differs by agent and moves toward ACP as adapters report
 * them; everything above this file reads `AccountUsage` only, so a source can
 * change without touching it.
 */

/** Where an account's numbers came from, best first. */
export type UsageSource = 'acp' | 'acp_extension' | 'agent' | 'endpoint'

/** What an agent's own usage channel speaks (its registry entry's `usage`): Codex's app-server, or the server Copilot's SDK drives. */
export type UsageChannel = 'codex-app-server' | 'copilot-sdk-server'

/** The windows plans have, told apart by their length; anything else is `other`. */
export type WindowKind = 'five_hour' | 'weekly' | 'monthly' | 'other'

export interface UsageWindow {
  readonly kind: WindowKind
  /** The agent's own name for it, where it gave one: a model's limit, or a spend limit. */
  readonly label?: string
  /** How long the window is, in minutes, when the source said. */
  readonly minutes?: number
  /** How much of it is used, 0 to 100. */
  readonly usedPercent: number
  /** When it resets, ISO 8601 in UTC. */
  readonly resetsAt?: string
  /** The models it limits, by a word of their ids or names (`opus`); none where it limits every model. */
  readonly model?: string
  /** Money spent past the plan (Claude's extra usage), not room in it: never a plan's tightest limit. */
  readonly spend?: boolean
  /**
   * Shown, but work goes on past it (Copilot's premium requests, whose agent runs its included models and bills
   * overage once they are used, and whose numbers are not yet seen against a real account): never a plan's tightest
   * limit either.
   */
  readonly soft?: boolean
}

export interface AccountUsage {
  readonly windows: ReadonlyArray<UsageWindow>
  readonly source: UsageSource
  /** When Althar saw these numbers, ISO 8601 in UTC. */
  readonly observedAt: string
  /** The plan, as the agent names it: `plus`, `pro`. */
  readonly plan?: string
}

const near = (minutes: number, of: number) => Math.abs(minutes - of) <= of * 0.1

/** A window's kind from its length: never from whether the agent calls it primary or secondary. */
export const windowKind = (minutes: number | null | undefined): WindowKind => {
  if (minutes === null || minutes === undefined || !Number.isFinite(minutes)) return 'other'
  if (near(minutes, 5 * 60)) return 'five_hour'
  if (near(minutes, 7 * 24 * 60)) return 'weekly'
  if (minutes >= 28 * 24 * 60 && minutes <= 31 * 24 * 60) return 'monthly'
  return 'other'
}

/** How much of the window is left, 0 to 100. */
export const leftOf = (window: UsageWindow) => Math.max(0, Math.min(100, 100 - window.usedPercent))

/** Whether work stops once the window runs out, so it steers work: not money spent past the plan, nor a window work goes on past. */
export const stopsWork = (window: UsageWindow) => window.spend !== true && window.soft !== true

/**
 * The window with the least left, of those that limit a model (only those
 * that limit every model, where none is named): one whose reset has passed
 * has started again, and one work doesn't stop at (`stopsWork`) is no room in
 * the plan, so neither counts. Undefined where none is left to go by.
 */
export const tightestWindow = (windows: ReadonlyArray<UsageWindow>, now: number, model?: string): UsageWindow | undefined => {
  const named = model?.toLowerCase()
  return windows
    .filter(stopsWork)
    .filter((window) => window.resetsAt === undefined || Date.parse(window.resetsAt) > now)
    .filter((window) => window.model === undefined || (named !== undefined && named.includes(window.model)))
    .reduce<UsageWindow | undefined>(
      (tightest, window) => (tightest === undefined || leftOf(window) < leftOf(tightest) ? window : tightest),
      undefined,
    )
}

/* Codex: `account/rateLimits/read` of its app-server (codex-rs/app-server-protocol, v2/account.rs). */

export type UsageRead =
  | { readonly kind: 'usage'; readonly usage: AccountUsage }
  /** The agent answered, with no plan window: an API key, or a plan it gives none for. */
  | { readonly kind: 'none' }
  /** The agent couldn't be asked, or its answer wasn't one Althar knows: in its own words, for the log; `usageFailureOf` words it for the person. */
  | { readonly kind: 'failed'; readonly message: string }

/**
 * What a reading that failed says in Plan usage: one short line, in fixed words. Never the provider's answer, an address, a
 * status or an error's own words: those go to the log only.
 */
export const usageSaid = {
  /** The agent's own sign-in is gone or refused: the person signs in again (the peek's button beside the agent). */
  signedOut: 'Signed out. Sign in again to read usage.',
  /** The provider refused a sign-in the agent renews itself, the next time it runs. */
  expired: (agent: string) => `Sign-in expired. ${agent} renews it on its next run.`,
  rateLimited: 'Rate limited. Tries again later.',
  noReply: 'No reply. Tries again soon.',
  providerError: 'Provider error. Tries again soon.',
  /** Any other failure: an answer Althar doesn't know, a moved address, an error it can't name. */
  unknown: 'Couldn’t read usage.',
  notYet: 'Not read yet.',
  /** Claude Code's sign-in wasn't where Althar reads it: a session says its windows instead. */
  afterTurn: 'Not read yet. Shows after its next turn.',
  noSignIn: 'Couldn’t find its sign-in to read usage.',
} as const

/**
 * A failure in an agent's or a command's own words (Codex's app-server, OpenCode's CLI), as Plan usage says it: whether its
 * sign-in is what failed, and the short line for it.
 */
export const usageFailureOf = (raw: string): { readonly signedOut: boolean; readonly said: string } => {
  if (/not (logged|signed) in|sign in|log in|unauthori[sz]ed|\b40[13]\b|token_expired|auth/i.test(raw))
    return { signedOut: true, said: usageSaid.signedOut }
  if (/\b429\b|rate.?limit|too many requests/i.test(raw)) return { signedOut: false, said: usageSaid.rateLimited }
  if (/didn’t answer|timed? ?out|ETIMEDOUT|ECONNREFUSED|ECONNRESET|ENOTFOUND|EAI_AGAIN|network|stopped (before|listening)/i.test(raw))
    return { signedOut: false, said: usageSaid.noReply }
  if (/\b5\d\d\b/.test(raw)) return { signedOut: false, said: usageSaid.providerError }
  return { signedOut: false, said: usageSaid.unknown }
}

export const record = (value: unknown): Record<string, unknown> | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : null

/** An answer that isn't the shape Codex documents: a fault, not "no windows". */
export class Unrecognized extends Error {}

/** A time given in epoch seconds, absent as undefined; one that is no date at all is unrecognized. */
export const isoSeconds = (seconds: unknown) => {
  if (seconds === null || seconds === undefined) return undefined
  const date = typeof seconds === 'number' ? new Date(seconds * 1000) : null
  if (date === null || Number.isNaN(date.getTime())) throw new Unrecognized('a reset time that is no date')
  return date.toISOString()
}

const codexWindow = (raw: unknown, label: string | undefined): UsageWindow | null => {
  if (raw === null || raw === undefined) return null
  const window = record(raw)
  if (window === null || typeof window.usedPercent !== 'number' || !Number.isFinite(window.usedPercent))
    throw new Unrecognized('a window without a use')
  const minutes = typeof window.windowDurationMins === 'number' ? window.windowDurationMins : undefined
  const resetsAt = isoSeconds(window.resetsAt)
  return {
    kind: windowKind(minutes),
    ...(label === undefined ? {} : { label }),
    ...(minutes === undefined ? {} : { minutes }),
    usedPercent: window.usedPercent,
    ...(resetsAt === undefined ? {} : { resetsAt }),
    // A bucket other than the ordinary one is a model's, named by its limit: it limits that model alone.
    ...(label === undefined ? {} : { model: label.toLowerCase() }),
  }
}

/**
 * The windows in a Codex rate-limit snapshot. `primary` and `secondary` are
 * slots, not durations: a weekly window can arrive as primary, so each is
 * classified by its length. A spend limit (`individualLimit`, a team plan's
 * cap) has no stated length and is `other`.
 */
const codexSnapshotWindows = (snapshot: Record<string, unknown>, extra: boolean): UsageWindow[] => {
  const name =
    typeof snapshot.limitName === 'string' ? snapshot.limitName : typeof snapshot.limitId === 'string' ? snapshot.limitId : undefined
  // The ordinary limit has no label; another bucket (a model's) is named by it.
  const label = extra ? name : undefined
  const windows = [codexWindow(snapshot.primary, label), codexWindow(snapshot.secondary, label)].filter((w): w is UsageWindow => w !== null)
  const spend = record(snapshot.individualLimit)
  if (snapshot.individualLimit !== null && snapshot.individualLimit !== undefined && spend === null)
    throw new Unrecognized('a spend limit that is no object')
  if (spend !== null) {
    if (typeof spend.remainingPercent !== 'number') throw new Unrecognized('a spend limit without a remaining share')
    const resetsAt = isoSeconds(spend.resetsAt)
    windows.push({
      kind: 'other',
      label: 'Spend limit',
      usedPercent: 100 - spend.remainingPercent,
      ...(resetsAt === undefined ? {} : { resetsAt }),
    })
  }
  return windows
}

/**
 * What `account/rateLimits/read` answered, as the account's usage. No window
 * is `none` (a key, or a plan Codex gives no limits for); an answer that is
 * not the documented shape, or has a window that does not read, is a fault
 * that says so, so a change on Codex's side shows rather than looking like a
 * plan with no limits.
 */
export const codexUsage = (result: unknown, now: Date): UsageRead => {
  try {
    const answer = record(result)
    const main = record(answer?.rateLimits)
    if (answer === null || main === null) throw new Unrecognized('no rate limits')
    const raw = answer.rateLimitsByLimitId
    if (raw !== null && raw !== undefined && record(raw) === null) throw new Unrecognized('buckets that are no object')
    const buckets = Object.entries(record(raw) ?? {})
    const windows: UsageWindow[] = []
    // The multi-bucket view when there is one ("codex" is the ordinary bucket); else the single historical one.
    if (buckets.length > 0) {
      for (const [id, bucket] of buckets) {
        const snapshot = record(bucket)
        if (snapshot === null) throw new Unrecognized('a bucket that is no object')
        windows.push(...codexSnapshotWindows(snapshot, id !== 'codex'))
      }
    } else windows.push(...codexSnapshotWindows(main, false))
    if (windows.length === 0) return { kind: 'none' }
    const plan = typeof main.planType === 'string' ? main.planType : undefined
    return {
      kind: 'usage',
      usage: { windows, source: 'agent', observedAt: now.toISOString(), ...(plan === undefined ? {} : { plan }) },
    }
  } catch (error) {
    if (error instanceof Unrecognized)
      return { kind: 'failed', message: `Codex answered with something Althar does not know (${error.message}).` }
    throw error
  }
}

/* Copilot: `account.getQuota` of the server its SDK drives (`@github/copilot-sdk` 1.0.34, `generated/rpc.d.ts`). */

/** One of Copilot's quotas, as its SDK's types give it (`AccountQuotaSnapshot`). */
export interface CopilotQuotaSnapshot {
  readonly isUnlimitedEntitlement: boolean
  /** The requests the plan gives each period, or -1 where it gives no limit. */
  readonly entitlementRequests: number
  /** The requests made so far this period. */
  readonly usedRequests: number
  readonly usageAllowedWithExhaustedQuota: boolean
  /** How much of it is left, 0 to 100. */
  readonly remainingPercentage: number
  /** The requests made past it this period. */
  readonly overage: number
  readonly overageAllowedWithExhaustedQuota: boolean
  /** When it resets, ISO 8601. */
  readonly resetDate?: string
}

/** What `account.getQuota` answers (`AccountGetQuotaResult`): each quota by its kind, `chat`, `completions` and `premium_interactions`. */
export interface CopilotQuota {
  readonly quotaSnapshots: Readonly<Record<string, CopilotQuotaSnapshot | undefined>>
}

/** How far ahead of its reading Copilot's reset date must be to be one. */
const COPILOT_RESET_AHEAD = 60 * 60_000

/**
 * What `account.getQuota` answered, as the account's usage: its premium requests, which a Copilot CLI turn draws on, as
 * the month they reset after. The share used is from the requests made of those the plan gives, or else from the share
 * left. A plan with no limit on them, or none given, has no window: `none`. An answer that isn't the shape its SDK's
 * types give is a fault that says so. Built from those types and not yet seen against a real account, and Copilot works
 * on past them, so the month is shown and never steers work (`soft`).
 */
export const copilotUsage = (result: unknown, now: Date): UsageRead => {
  try {
    const snapshots = record(record(result)?.quotaSnapshots)
    if (snapshots === null) throw new Unrecognized('no quota snapshots')
    const raw = snapshots.premium_interactions
    if (raw === null || raw === undefined) return { kind: 'none' }
    const quota = record(raw)
    if (quota === null) throw new Unrecognized('a quota that is no object')
    const given = typeof quota.entitlementRequests === 'number' ? quota.entitlementRequests : undefined
    if (quota.isUnlimitedEntitlement === true || (given !== undefined && given < 0)) return { kind: 'none' }
    const made = typeof quota.usedRequests === 'number' ? quota.usedRequests : undefined
    const left = typeof quota.remainingPercentage === 'number' ? quota.remainingPercentage : undefined
    const share =
      given !== undefined && given > 0 && made !== undefined && Number.isFinite(made)
        ? (made / given) * 100
        : left !== undefined && Number.isFinite(left)
          ? 100 - left
          : undefined
    if (share === undefined) throw new Unrecognized('a quota without a use')
    let resetsAt: string | undefined
    if (quota.resetDate !== null && quota.resetDate !== undefined) {
      const at = typeof quota.resetDate === 'string' ? Date.parse(quota.resetDate) : Number.NaN
      if (Number.isNaN(at)) throw new Unrecognized('a reset date that is no date')
      // Copilot's server gives when it fetched the quota here, not when it resets (github/copilot-sdk#2619), or 1970: kept,
      // the month would count as reset the moment it was read. Only a date still well ahead is a reset.
      if (at > now.getTime() + COPILOT_RESET_AHEAD) resetsAt = new Date(at).toISOString()
    }
    return {
      kind: 'usage',
      usage: {
        windows: [
          { kind: 'monthly', usedPercent: Math.min(100, Math.max(0, share)), ...(resetsAt === undefined ? {} : { resetsAt }), soft: true },
        ],
        source: 'agent',
        observedAt: now.toISOString(),
      },
    }
  } catch (error) {
    if (error instanceof Unrecognized)
      return { kind: 'failed', message: `Copilot answered with something Althar does not know (${error.message}).` }
    throw error
  }
}

export interface ReadUsageOptions {
  readonly node?: string
  /** The account's home, as the agent's environment points at it; none for its usual folder. */
  readonly home?: Readonly<Record<string, string>>
  /** How long it waits, in ms. */
  readonly timeout?: number
  /** The time it is, which the windows' resets are read from: the caller's clock (Effect's, in the runtime). */
  readonly now: () => Date
}

const FIFTEEN_SECONDS = 15_000

/**
 * The next message on a channel, taken off the front of what it has said so far: Codex's app-server says one a line;
 * the server Copilot's SDK drives says each after a header with its length in bytes, as LSP does (the SDK's
 * vscode-jsonrpc). Null until the whole of the next one has come.
 */
const nextMessage = (said: Buffer, framed: boolean): { readonly text: string; readonly rest: Buffer } | null => {
  if (!framed) {
    const at = said.indexOf(10)
    return at < 0 ? null : { text: said.subarray(0, at).toString(), rest: said.subarray(at + 1) }
  }
  const at = said.indexOf('\r\n\r\n')
  if (at < 0) return null
  const length = Number(/content-length: *(\d+)/i.exec(said.subarray(0, at).toString())?.[1] ?? Number.NaN)
  // A header without its length can't say where its message ends: it is passed over.
  if (Number.isNaN(length)) return { text: '', rest: said.subarray(at + 4) }
  if (said.length < at + 4 + length) return null
  return { text: said.subarray(at + 4, at + 4 + length).toString(), rest: said.subarray(at + 4 + length) }
}

/**
 * Asks an agent's own control channel for an account's windows, in the
 * account's home, and stops it: a short-lived child, started only for this.
 * It reads no credential: the agent answers about its own sign-in. Both speak
 * JSON-RPC on stdio: Codex's app-server a message a line, after `initialize`;
 * the server Copilot's SDK drives each after its length, after the SDK's own
 * `connect`, which a server from before it refuses and answers all the same.
 */
export const readAgentUsage = (agent: AgentDefinition, options: ReadUsageOptions): Promise<UsageRead> =>
  new Promise((resolve) => {
    const usage = agent.usage
    if (usage === undefined) return resolve({ kind: 'failed', message: `${agent.name} has no usage channel.` })
    const node = options.node ?? process.execPath
    const spec = usage.run(node)
    // Only what an agent may inherit (processes/process.ts), and the account's home: never the whole environment.
    const inherited = { ...childEnvironment(spec), ...options.home }
    // A command that lives out on the device (a Flatpak's host) is run there, with what this assembled; the wrapper
    // may inherit more of Althar's environment, as reaching the device needs (`spawnOwned` does the same).
    const launched = spec.onDevice === undefined ? spec : spec.onDevice({ env: inherited })
    const env = launched === spec ? inherited : { ...childEnvironment(launched), ...options.home }
    // What it says on stderr is never read: left in a pipe, enough of it would stop it before it answers.
    const child = spawn(launched.command, [...launched.args], { env, stdio: ['pipe', 'pipe', 'ignore'] })
    let over = false
    const end = (read: UsageRead) => {
      if (over) return
      over = true
      clearTimeout(timer)
      if (child.exitCode === null) child.kill()
      resolve(read)
    }
    // Node's own timer, outside any effect: the child's time to answer, which only the process it runs in can keep.
    // oxlint-disable-next-line althar/one-clock
    const timer = setTimeout(
      () => end({ kind: 'failed', message: `${agent.name} didn’t answer in time.` }),
      options.timeout ?? FIFTEEN_SECONDS,
    )
    child.on('error', (error) => end({ kind: 'failed', message: error.message }))
    child.on('exit', () => end({ kind: 'failed', message: `${agent.name} stopped before it answered.` }))
    child.stdin.on('error', () => end({ kind: 'failed', message: `${agent.name} stopped listening.` }))

    const framed = usage.kind === 'copilot-sdk-server'
    let next = 0
    const waiting = new Map<number, (result: unknown, error: string | null) => void>()
    const write = (message: unknown) => {
      if (!child.stdin.writable) return
      const text = JSON.stringify(message)
      child.stdin.write(framed ? `Content-Length: ${Buffer.byteLength(text)}\r\n\r\n${text}` : `${text}\n`)
    }
    const send = (method: string, params: unknown, then: (result: unknown, error: string | null) => void) => {
      const id = ++next
      waiting.set(id, then)
      write({ jsonrpc: '2.0', id, method, params })
    }
    let said: Buffer = Buffer.alloc(0)
    child.stdout.on('data', (chunk: Buffer) => {
      said = Buffer.concat([said, chunk])
      for (let taken = nextMessage(said, framed); taken !== null; taken = nextMessage(said, framed)) {
        said = taken.rest
        let message: Record<string, unknown> | null = null
        try {
          message = record(JSON.parse(taken.text))
        } catch {
          continue
        }
        if (message === null) continue
        // A request of the agent's own (a method and an id) is refused at once, as Copilot's SDK (its vscode-jsonrpc)
        // refuses one it has no handler for, so a server that waits on the answer goes on; a notice has no id to answer.
        if ('method' in message && (typeof message.id === 'number' || typeof message.id === 'string'))
          write({ jsonrpc: '2.0', id: message.id, error: { code: -32601, message: `Unhandled method ${String(message.method)}` } })
        // Only an answer to what was asked: a request or a notice of the agent's own carries a method, and may reuse an id.
        if (typeof message.id !== 'number' || 'method' in message) continue
        const then = waiting.get(message.id)
        if (then === undefined) continue
        waiting.delete(message.id)
        const error = record(message.error)
        then(message.result, error === null ? null : typeof error.message === 'string' ? error.message : 'The agent refused.')
      }
    })
    if (framed)
      return send('connect', {}, () =>
        send('account.getQuota', {}, (result, failed) => {
          if (failed !== null) return end({ kind: 'failed', message: failed })
          end(copilotUsage(result, options.now()))
        }),
      )
    send('initialize', { clientInfo: { name: 'althar', title: 'Althar', version: '0' } }, (_result, error) => {
      if (error !== null) return end({ kind: 'failed', message: error })
      write({ jsonrpc: '2.0', method: 'initialized', params: {} })
      send('account/rateLimits/read', undefined, (result, failed) => {
        if (failed !== null) return end({ kind: 'failed', message: failed })
        end(codexUsage(result, options.now()))
      })
    })
  })

/* Claude Code: the Agent SDK's `rate_limit_event`, which claude-agent-acp puts in `usage_update` `_meta["_claude/rateLimit"]`. */

export const CLAUDE_WINDOWS: Readonly<
  Record<string, { readonly kind: WindowKind; readonly label?: string; readonly model?: string; readonly spend?: boolean }>
> = {
  five_hour: { kind: 'five_hour' },
  seven_day: { kind: 'weekly' },
  seven_day_opus: { kind: 'weekly', label: 'Opus', model: 'opus' },
  seven_day_sonnet: { kind: 'weekly', label: 'Sonnet', model: 'sonnet' },
  seven_day_overage_included: { kind: 'weekly', label: 'With extra usage' },
  overage: { kind: 'other', label: 'Extra usage', spend: true },
}

/** One of Claude's windows as an event gives it: its use a fraction of 1, its reset in epoch seconds; null where it isn't one Althar knows. */
const claudeEventWindow = (type: string, utilization: unknown, resetsAt: unknown): UsageWindow | null => {
  const named = CLAUDE_WINDOWS[type]
  if (named === undefined || typeof utilization !== 'number' || !Number.isFinite(utilization)) return null
  let reset: string | undefined
  try {
    reset = isoSeconds(resetsAt)
  } catch {
    return null
  }
  return {
    kind: named.kind,
    ...(named.label === undefined ? {} : { label: named.label }),
    usedPercent: Math.min(100, Math.max(0, Math.round(utilization * 1000) / 10)),
    ...(reset === undefined ? {} : { resetsAt: reset }),
    ...(named.model === undefined ? {} : { model: named.model }),
    ...(named.spend === true ? { spend: true } : {}),
  }
}

/**
 * The windows one `rate_limit_event` describes (SDK 0.3.312, `SDKRateLimitInfo`).
 * Its own `rateLimitType` names the window nearest its limit, with a
 * `utilization` only once that is past a warning threshold: an event on a plan
 * with room, as most are, has none. The CLI also sends each window it tracks in
 * `unifiedWindows`, an internal field read from every response's
 * `anthropic-ratelimit-unified-*` headers, whenever one's rounded percentage,
 * reset or status moves: those are the windows, and the event's own adds one
 * they don't carry, such as a model's week. `utilization` is a fraction of 1,
 * past 1 where use runs over, and `resetsAt` epoch seconds. A Max plan's, seen
 * on 30 October 2026: `{status: 'allowed', rateLimitType: 'five_hour', resetsAt,
 * unifiedWindows: {five_hour: {utilization: 0.3, resetsAt, status},
 * seven_day: {utilization: 0.62, resetsAt, status}}}`. None where it names none.
 */
export const claudeRateLimitWindows = (info: unknown): ReadonlyArray<UsageWindow> => {
  const event = record(info)
  if (event === null) return []
  const windows: UsageWindow[] = []
  for (const [type, raw] of Object.entries(record(event.unifiedWindows) ?? {})) {
    const window = record(raw)
    const found = window === null ? null : claudeEventWindow(type, window.utilization, window.resetsAt)
    if (found !== null) windows.push(found)
  }
  const own = typeof event.rateLimitType === 'string' ? claudeEventWindow(event.rateLimitType, event.utilization, event.resetsAt) : null
  if (own !== null && !windows.some((window) => window.kind === own.kind && window.label === own.label)) windows.push(own)
  return windows
}
