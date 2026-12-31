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
 * What an agent answered, asked what the account of a session it has open has used (the registry's `sessionUsage`): every
 * window it has now, so one it no longer names is gone; `none` where it said the account has no allowance, so none it had
 * before counts; `unknown` where its answer doesn't say whether it has one; or that it failed, in its own words, for the log.
 */
export type SessionUsageRead =
  | { readonly kind: 'windows'; readonly windows: ReadonlyArray<UsageWindow> }
  | { readonly kind: 'none' }
  | { readonly kind: 'unknown' }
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
/** What Codex says of a limit reached that none of its windows carries: the workspace's credits, or its spend limit. */
const CODEX_REACHED: Readonly<Record<string, string>> = {
  workspace_owner_credits_depleted: 'Workspace credits',
  workspace_member_credits_depleted: 'Workspace credits',
  workspace_owner_usage_limit_reached: 'Spend limit',
  workspace_member_usage_limit_reached: 'Spend limit',
}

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
  // Codex says a limit is reached apart from its windows, which may still show room (0.180.0's schema): that one is all
  // used, with no reset it names. An ordinary `rate_limit_reached` is a window's, which says so itself.
  const reached =
    (typeof snapshot.rateLimitReachedType === 'string' ? CODEX_REACHED[snapshot.rateLimitReachedType] : undefined) ??
    (snapshot.spendControlReached === true ? 'Spend limit' : undefined)
  if (reached !== undefined && !windows.some((window) => window.label === reached && window.usedPercent >= 100)) {
    const at = windows.findIndex((window) => window.label === reached)
    const known = windows[at]
    if (known === undefined) windows.push({ kind: 'other', label: reached, usedPercent: 100 })
    else windows[at] = { ...known, usedPercent: 100 }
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

/** One allowance as its SDK gives them since 1.1 (`QuotaMeter`): its share left, its reset and how long its window is, where known. */
export interface CopilotQuotaMeter {
  readonly id: string
  /** 0 to 100, or null where it isn't known or there is no limit. */
  readonly percentRemaining: number | null
  readonly resetsAt?: string
  readonly unlimited: boolean
  readonly windowDisplayName?: string
  /** ISO 8601: `PT5H`, `P1W`, `P1M`. */
  readonly windowDuration?: string
}

/**
 * What `account.getQuota` answers (`AccountGetQuotaResult`): its allowances as `meters`, from the servers that send them,
 * and each monthly quota by its kind, `chat`, `completions` and `premium_interactions`, which they still send, deprecated.
 */
export interface CopilotQuota {
  readonly meters?: ReadonlyArray<CopilotQuotaMeter>
  readonly quotaSnapshots: Readonly<Record<string, CopilotQuotaSnapshot | undefined>>
}

/** How long an ISO 8601 duration of one unit is, in minutes, as a meter gives its window; undefined for any other. */
const durationMinutes = (duration: unknown): number | undefined => {
  const said = typeof duration === 'string' ? /^P(?:(\d+)([DWM])|T(\d+)([HM]))$/.exec(duration) : null
  if (said === null) return undefined
  const [, days, day, hours, hour] = said
  if (days !== undefined) return Number(days) * { D: 1, W: 7, M: 30 }[day as 'D' | 'W' | 'M'] * 24 * 60
  return Number(hours) * (hour === 'H' ? 60 : 1)
}

/**
 * A reset Copilot gives, where it is one still to come at `now`, when its answer came. Its SDK's server may give instead when
 * it fetched the quota, or 1970 (github/copilot-sdk#2619): it runs on this computer, by the same clock, so never later than that.
 */
const copilotReset = (raw: unknown, now: Date): string | undefined => {
  if (raw === null || raw === undefined) return undefined
  const at = typeof raw === 'string' ? Date.parse(raw) : Number.NaN
  if (Number.isNaN(at)) throw new Unrecognized('a reset date that is no date')
  // Kept, one that isn't ahead would count the window as reset the moment it was read.
  return at > now.getTime() ? new Date(at).toISOString() : undefined
}

/** The meters a turn doesn't draw on: completions are the editor's. */
const COPILOT_ELSEWHERE = new Set(['completions'])

/**
 * The windows in Copilot's meters: each allowance with a known share, by its window's length. One with no limit, or whose
 * share isn't known, is no window; a list with none says nothing of being out.
 */
const copilotMeters = (meters: ReadonlyArray<unknown>, now: Date): UsageWindow[] =>
  meters.flatMap((raw): UsageWindow[] => {
    const meter = record(raw)
    if (meter === null || typeof meter.id !== 'string') throw new Unrecognized('a meter that is none')
    if (COPILOT_ELSEWHERE.has(meter.id) || meter.unlimited === true || meter.percentRemaining === null) return []
    if (typeof meter.percentRemaining !== 'number' || !Number.isFinite(meter.percentRemaining))
      throw new Unrecognized('a meter without a share left')
    const minutes = durationMinutes(meter.windowDuration)
    // Its premium requests are a month's, though a server may not say how long.
    const kind = minutes === undefined && meter.id === 'premium_interactions' ? 'monthly' : windowKind(minutes)
    const label =
      kind === 'other' && typeof meter.windowDisplayName === 'string' ? meter.windowDisplayName : meter.id === 'chat' ? 'Chat' : undefined
    const resetsAt = copilotReset(meter.resetsAt, now)
    return [
      {
        kind,
        ...(label === undefined ? {} : { label }),
        usedPercent: Math.min(100, Math.max(0, 100 - meter.percentRemaining)),
        ...(resetsAt === undefined ? {} : { resetsAt }),
        soft: true,
      },
    ]
  })

/**
 * What `account.getQuota` answered, as the account's usage: its meters, from a server that sends any; else its premium
 * requests, which a Copilot CLI turn draws on, as the month they reset after. The share used is from the requests made of those the plan gives, or else from the share
 * left. A plan with no limit on them, or none given, has no window: `none`. An answer that isn't the shape its SDK's
 * types give is a fault that says so. Built from those types and not yet seen against a real account, and Copilot works
 * on past them, so the month is shown and never steers work (`soft`).
 */
export const copilotUsage = (result: unknown, now: Date): UsageRead => {
  try {
    const answer = record(result)
    if (Array.isArray(answer?.meters) && answer.meters.length > 0) {
      const windows = copilotMeters(answer.meters, now)
      return windows.length === 0 ? { kind: 'none' } : { kind: 'usage', usage: { windows, source: 'agent', observedAt: now.toISOString() } }
    }
    const snapshots = record(answer?.quotaSnapshots)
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
    const resetsAt = copilotReset(quota.resetDate, now)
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

/** A month of Copilot's as GitHub's own user answer gives it: the share left, of a plan with an allowance. */
const githubQuota = (raw: unknown, label: string | undefined, resetsAt: string | undefined): UsageWindow[] => {
  if (raw === null || raw === undefined) return []
  const quota = record(raw)
  if (quota === null) throw new Unrecognized('a quota that is no object')
  const number = (value: unknown) => (typeof value === 'number' && Number.isFinite(value) ? value : undefined)
  const given = number(quota.entitlement)
  const remaining = number(quota.quota_remaining) ?? number(quota.remaining)
  let left: number | undefined
  // No limit of its own, unless an organization's budget behind it has run out, which only `has_quota` says.
  if (quota.unlimited === true) {
    if (quota.has_quota !== false) return []
    left = 0
  } else {
    // Nothing given is no allowance, never one all used.
    if (given === 0) return []
    left = number(quota.percent_remaining) ?? (given !== undefined && remaining !== undefined ? (remaining / given) * 100 : undefined)
  }
  if (left === undefined) throw new Unrecognized('a quota without a use')
  return [
    {
      kind: 'monthly',
      ...(label === undefined ? {} : { label }),
      usedPercent: Math.min(100, Math.max(0, 100 - left)),
      ...(resetsAt === undefined ? {} : { resetsAt }),
      soft: true,
    },
  ]
}

/**
 * What GitHub answers of a Copilot account (`/copilot_internal/user`), as its usage: the month's premium requests, and its
 * chat where the plan limits it, as Copilot Free does (`limited_user_quotas` of its `monthly_quotas`). Shown and never
 * steering work (`soft`), as Copilot CLI's: its included models go on past them. Its shape is the SDK's own type of it
 * (`CopilotUserResponse`, 82226c0).
 */
export const copilotUserUsage = (result: unknown, now: Date): UsageRead => {
  try {
    const answer = record(result)
    if (answer === null) throw new Unrecognized('no account')
    const snapshots = record(answer.quota_snapshots)
    const free = record(answer.limited_user_quotas)
    if (snapshots === null && free === null) return { kind: 'none' }
    const windows: UsageWindow[] = []
    if (snapshots !== null) {
      const resetsAt = copilotReset(answer.quota_reset_date_utc ?? answer.quota_reset_date, now)
      windows.push(...githubQuota(snapshots.premium_interactions, undefined, resetsAt), ...githubQuota(snapshots.chat, 'Chat', resetsAt))
    } else if (free !== null) {
      const given = record(answer.monthly_quotas)?.chat
      if (typeof free.chat === 'number' && typeof given === 'number')
        windows.push(
          ...githubQuota({ entitlement: given, remaining: free.chat }, 'Chat', copilotReset(answer.limited_user_reset_date, now)),
        )
    }
    if (windows.length === 0) return { kind: 'none' }
    const plan = typeof answer.copilot_plan === 'string' && answer.copilot_plan !== '' ? answer.copilot_plan : undefined
    return {
      kind: 'usage',
      usage: { windows, source: 'endpoint', observedAt: now.toISOString(), ...(plan === undefined ? {} : { plan }) },
    }
  } catch (error) {
    if (error instanceof Unrecognized)
      return { kind: 'failed', message: `GitHub answered with something Althar does not know (${error.message}).` }
    throw error
  }
}

/* Mistral Vibe: `_account/read` over ACP, of a session it has open (vibe/acp/agent.py, 3.2.9). */

/**
 * The windows in what Vibe answers of the account a session runs on (`AccountView`): the month's Vibe Code allowance, and
 * the week inside it where Mistral has one. With pay-as-you-go on, use past them is billed, not stopped (`soft`). None
 * where it names no budget: `vibeAccountRead` says what that means. One given with no reset never steers work (`soft`): only a turn reads it again, so all used it would hold every turn for
 * good. Where it does stop work, the turn's own error says so.
 */
export const vibeAccountWindows = (result: unknown): ReadonlyArray<UsageWindow> => {
  const budget = record(record(result)?.budget)
  if (budget === null) return []
  const window = (kind: WindowKind, used: unknown, resets: unknown): UsageWindow[] => {
    if (typeof used !== 'number' || !Number.isFinite(used)) return []
    const at = typeof resets === 'string' ? Date.parse(resets) : Number.NaN
    return [
      {
        kind,
        usedPercent: Math.min(100, Math.max(0, used)),
        ...(Number.isNaN(at) ? {} : { resetsAt: new Date(at).toISOString() }),
        ...(budget.payg_enabled === true || Number.isNaN(at) ? { soft: true } : {}),
      },
    ]
  }
  const week = (Array.isArray(budget.windows) ? budget.windows : []).map(record).find((one) => one?.name === 'week')
  return [
    ...(week === undefined || week === null ? [] : window('weekly', week.usage_percentage, week.resets_at)),
    ...window('monthly', budget.usage_percentage, budget.reset_at),
  ]
}

/** The keys Vibe says have no allowance (`AccountPlanKind`): an API key, billed per use, and a Codestral one. */
const VIBE_WITHOUT_ALLOWANCE: ReadonlyArray<unknown> = ['api', 'mistral_code']

/**
 * What Vibe's answer says of the account. With no budget in it, only a `ready` account on a key without the allowance is known
 * to have none. A plan's budget is left out alike where Mistral's billing couldn't be read and where the plan has none, and
 * an `unavailable` account wasn't read at all (another provider's model, a refusal, no answer): neither says it is gone.
 */
export const vibeAccountRead = (result: unknown): SessionUsageRead => {
  const windows = vibeAccountWindows(result)
  if (windows.length > 0) return { kind: 'windows', windows }
  const account = record(result)
  if (account?.status === 'unauthorized' || account?.status === 'missing_key')
    return { kind: 'failed', message: `Vibe is not signed in to Mistral (${account.status}).` }
  const unbudgeted = account?.budget === null || account?.budget === undefined
  return account?.status === 'ready' && unbudgeted && VIBE_WITHOUT_ALLOWANCE.includes(record(account.plan)?.kind)
    ? { kind: 'none' }
    : { kind: 'unknown' }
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

const CLAUDE_WINDOWS: Readonly<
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
