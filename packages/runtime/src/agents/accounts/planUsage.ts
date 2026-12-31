import { afterOpen, startup } from '../../kit/background/startup'
import { homedir } from 'node:os'

import type { AccountUsage, PlanUsage as PlanUsageView, SignInEnding, UsageFaultKind } from '@althar/contracts'
import {
  adapterNode,
  type AgentDefinition,
  agentVersion,
  type CredentialsRead,
  type SignInCheck,
  type EndpointRead,
  type EndpointSource,
  goReadable,
  majorOf,
  noReadingOf,
  OPENCODE_GO,
  openCodeCannotList,
  planPairOf,
  readAgentUsage,
  readOpenCodeCredentials,
  readOpenCodeGoUsage,
  resolveOpenCodeCredential,
  type SessionEvent,
  type SessionUsageRead,
  type UsageAccount,
  usageFailureOf,
  usagePairs,
  usageSaid,
  usageReader,
  type UsageRead,
  type UsageSource,
  type UsageWindow,
  leftOf,
  stopsWork,
} from '@althar/provider-adapters'
import { Clock, Context, Duration, Effect, Layer, Option, Semaphore } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'
import { agentsOff } from '../models/preferences'

import { type Account, Accounts } from './accounts'
import { Copilot } from './copilot'
import { Limits, type QuotaBlock } from './limits'
import { Background } from '../../kit/background/background'
import { Agents, RuntimeConfig } from '../../store/instance/config'
import type { NotFound } from '../../kit/errors/errors'
import { Live } from '../../store/instance/live'
import { timestamp } from '../../store/records/records'
import { SignIns } from './signIns'
import { type Stage, type Warned, warnedKey, warnedOf, warning } from './signInEnding'

/*
 * What each account's plan has left (docs/plans/plan-usage.md), for
 * the window's plan gauge, the pickers and steering (Limits). Where the numbers come from differs by
 * agent and moves to ACP as the adapters speak it:
 *
 * - Claude Code: live, the adapter's `_meta` on its usage updates, each
 *   window the CLI tracks, as its use moves, heard from sessions (`heard`);
 *   and where no session has said for a while, as on an idle account,
 *   Anthropic's usage endpoint with the account's own sign-in (the usage read,
 *   ADR-062), at most every five minutes, waiting as long as it asks. What the
 *   endpoint answers never replaces what a session said since.
 * - Codex: its app-server, asked in the account's home; ChatGPT's usage
 *   endpoint where that can't answer.
 * - Copilot CLI: the server its SDK drives, asked in the account's home for
 *   its premium requests, on a timer only while the account works. Built from
 *   the SDK's types and not yet seen against a real account. An answer with no
 *   quota says calmly why it has no reading; where it can't answer, what was
 *   last read stays, as old. Copilot works on past its month, so the month is
 *   shown and never steers work (`soft`).
 * - Kimi Code and Grok Build: their providers' usage endpoints, with the
 *   account's own sign-in.
 * - Qwen Code: a Qwen subscription's credits, from its endpoint, the same way; a key says nothing until it runs out.
 * - GitHub Copilot, which Althar connects to itself: GitHub's own answer about the account, asked by that connection
 *   with the sign-in Althar keeps (`Copilot.usage`).
 * - Mistral Vibe: what it answers of its account in a session Althar has open, asked as each turn ends and heard as Claude
 *   Code's is, but for being all of its windows each time, or that it couldn't say: what was heard before stays, as old.
 *   Never a session opened to ask, which would start the person's own MCP servers.
 * - OpenCode: its own listing of the account's sign-ins tells plan from key
 *   per provider. OpenCode Go, a plan with limits, is read from OpenCode's
 *   own server in the account's home, through its OpenCode Console sign-in;
 *   without one it is shown connected, unread. No other plan's provider is
 *   read, and each says why.
 * - The others report no usage anyone can read, and say so calmly
 *   (`usageSources.ts`). Their limits are still recognised when they hit.
 * - An API key has no plan window, and says so.
 *
 * Whatever is read of it, an account a turn found out of usage says so until it is back (`Limits.blocks`, which decides
 * that; nothing of it is kept here), by the provider whose limit it was where the agent reaches several. Numbers are a
 * sign-in's: they go as it ends, or as another takes its place (`forget`), and what a session started before says is dropped.
 *
 * A window whose reset has passed is unknown until it is read again: it has started again, but how much of it is used since
 * no one has said. It is left out of the view, as steering leaves it out of an account's room (`tightestWindow`).
 */

/** The longest a reading is kept before another is taken: a window asking within a minute hears the one before. */
const KEPT = Duration.minutes(1)
/** The shortest time between two readings of an account, even when asked to read again. */
const LEAST = Duration.seconds(5)
/** How long a heard window waits before the view is told, so a turn's windows go out as one and the turn never waits on it. */
const SETTLE = Duration.millis(250)
/**
 * While a session has said its windows this lately, Claude Code's endpoint isn't asked: what was heard is fresher. The CLI
 * says them again each time one's rounded percentage moves, so a session at work says them every few minutes; one quiet
 * this long means the windows have barely moved, or no one is working. As long as the window shows numbers without their age.
 */
const HEARD_LATELY = Duration.minutes(15)

/** What the service is built with in a test: how each source is read, and how often accounts are read on their own. */
export interface PlanUsageOptions {
  /** How an agent's own channel is asked (Codex's app-server, Copilot's SDK server); as it is, unless a test says. */
  readonly readAgent?: (agent: AgentDefinition, home: Readonly<Record<string, string>>) => Promise<UsageRead>
  /** An agent's version as its CLI says it; as it is, unless a test says. OpenCode is listed only on a version known to list its sign-ins. */
  readonly readVersion?: (agent: AgentDefinition) => Promise<string | null>
  /** How a provider's usage endpoint is read with an account's sign-in (ADR-062); the package's reader, unless a test says. */
  readonly readEndpoint?: (sourceId: string, account: UsageAccount, now: () => Date, afterLimit?: boolean) => Promise<EndpointRead>
  /** How an OpenCode account's sign-ins are listed. */
  readonly readCredentials?: (agent: AgentDefinition, home: Readonly<Record<string, string>>) => Promise<CredentialsRead>
  /** How OpenCode's own server is asked for an account's OpenCode Go limits. */
  readonly readGoUsage?: (agent: AgentDefinition, home: Readonly<Record<string, string>>) => Promise<UsageRead>
  /** How often accounts are read on their own while the runtime runs: five minutes. Zero turns it off. */
  readonly every?: Duration.Duration
  /** How long a reading is kept before another is taken: a minute. */
  readonly kept?: Duration.Duration
}

/** A window as it is held: with when it was read, as an account's windows may come from a session and its endpoint at different times. */
type Dated = UsageWindow & { readonly observedAt: string }

interface Held {
  readonly agentId: string
  readonly source: UsageSource | null
  readonly plan: string | null
  readonly windows: ReadonlyArray<Dated>
  /** When the newest of its windows was read. */
  readonly observedAt: string | null
  readonly fault: { readonly kind: UsageFaultKind; readonly message: string } | null
  /** How the account is paid for where the agent's status can't say (OpenCode's can't, by account). */
  readonly paidBy?: 'plan' | 'key'
  /** Why it has no reading, where the agent reports none anyone can read: said calmly, not a fault. */
  readonly noReading?: string
  /** Its plan was read here, and its sign-in has ended since: the numbers went with it. */
  readonly lapsed?: true
  /** For an agent whose providers each have a sign-in (OpenCode): how each listed is paid, unknown where Althar can't tell. */
  readonly providers?: Readonly<Record<string, 'plan' | 'key' | 'unknown'>>
}

/** What a session said of its account: windows that moved, each in place of its own, or all it answered when it was asked. */
export type Said = ReadonlyArray<UsageWindow> | SessionUsageRead

/** What a session's event says of its account's usage, if anything. */
export const saidOf = (event: SessionEvent): Said | undefined =>
  event._tag === 'SessionUsage'
    ? event.read
    : event._tag === 'PlanWindows'
      ? event.windows
      : event._tag === 'ContextUsage'
        ? event.planWindows
        : undefined

const isWindows = (said: Said): said is ReadonlyArray<UsageWindow> => Array.isArray(said)

const keyOf = (window: UsageWindow) => (window.label === undefined ? window.kind : `${window.kind}:${window.label}`)

/** Windows read together, each with when they were. */
const dated = (windows: ReadonlyArray<UsageWindow>, observedAt: string): ReadonlyArray<Dated> =>
  windows.map((window) => ({ ...window, observedAt }))

/** Whether a reset time has passed: the window it belongs to has started again. */
const past = (resetsAt: string | null | undefined, now: number) =>
  resetsAt !== null && resetsAt !== undefined && Date.parse(resetsAt) <= now

/**
 * When the numbers shown were read: the oldest of their windows, as one only the endpoint says (a model's own week) may not
 * have been read again since a session said the others.
 */
const readAt = (held: Held, now: number) =>
  held.windows
    .filter((window) => !past(window.resetsAt, now))
    .reduce<string | null>(
      (oldest, window) => (oldest === null || Date.parse(window.observedAt) < Date.parse(oldest) ? window.observedAt : oldest),
      null,
    ) ?? held.observedAt

/** An account whose sign-in has ended, or was refused: the numbers read with it go, and only that its plan was read stays. */
const signedOut = (agentId: string, last: Held | undefined): Held => ({
  agentId,
  source: null,
  plan: null,
  windows: [],
  observedAt: null,
  fault: { kind: 'sign_in_again', message: usageSaid.signedOut },
  ...(last !== undefined && (last.lapsed === true || last.windows.length > 0) ? { lapsed: true as const } : {}),
})

const viewOf = (window: UsageWindow) => ({
  kind: window.kind,
  label: window.label ?? null,
  usedPercent: window.usedPercent,
  resetsAt: window.resetsAt ?? null,
})

/** The windows as the view shows them: one whose reset has passed is unknown until it is read again, so it isn't shown. */
const shown = (windows: ReadonlyArray<UsageWindow>, now: number) => windows.filter((window) => !past(window.resetsAt, now)).map(viewOf)

/** The windows that have reset since they were read, as last read: said apart, with no figure to rely on until they are read again. */
const reset = (windows: ReadonlyArray<UsageWindow>, now: number) => windows.filter((window) => past(window.resetsAt, now)).map(viewOf)

/**
 * What of an account is out: its row's own plan (the whole account, or, for an agent whose providers each have a sign-in, the
 * one that is a plan of its own, as OpenCode Go), and the other providers through it. Where each it is signed in to is out,
 * nothing on it runs, so the account is, until the first is back.
 */
const outOn = (blocks: ReadonlyArray<QuotaBlock>, definition: AgentDefinition, held: Held | undefined) => {
  const whole = blocks.find((block) => block.provider === null || definition.signIn.providers?.plans?.includes(block.provider) === true)
  const others = blocks.flatMap((block) => (block === whole || block.provider === null ? [] : [{ ...block, provider: block.provider }]))
  const signedInTo = Object.keys(held?.providers ?? {})
  if (whole !== undefined || signedInTo.length === 0 || !signedInTo.every((id) => others.some((block) => block.provider === id)))
    return { limit: whole, others }
  const [first] = others.toSorted((a, b) => Date.parse(a.triedAgainAt) - Date.parse(b.triedAgainAt))
  return { limit: first, others: others.length === 1 ? [] : others }
}

type Failure = SqlError.SqlError

/** Its settings, Copilot's own answer of an account's month, and which accounts are out. */
type ConfigAndReads = RuntimeConfig | Copilot | Limits

export class PlanUsage extends Context.Service<
  PlanUsage,
  {
    /** Every account's plan usage; `refresh` asks the sources again first. */
    readonly now: (refresh?: boolean) => Effect.Effect<PlanUsageView, Failure>
    /**
     * Asks the sources again for these accounts only and waits for the readings (at most once every few seconds each), for steering
     * that finds an account marked out of usage: the person may have reset it since. After a limit error without a reset,
     * `afterLimit` bypasses the local reading cache so a just-exhausted window is read. Provider backoff still applies.
     * Tells the view once they are read.
     */
    readonly refresh: (accountIds: ReadonlyArray<string>, afterLimit?: boolean) => Effect.Effect<void, Failure>
    /**
     * The windows an agent reported on a session of the account, from one event. `signIn` is the sign-in its session started on
     * (`signInNow`): once another has taken its place, they are someone else's, and dropped. The one now, where not given.
     */
    readonly heard: (accountId: string, agentId: string, said: Said, signIn?: number) => Effect.Effect<void, never>
    /** Which of the account's sign-ins it is on, by how many times that has changed this run. */
    readonly signInNow: (accountId: string) => Effect.Effect<number>
    /**
     * How many times this run a sign-in of the account's has ended: signed out, or another in its place. What ran out before the
     * last of them was the one before's. Unlike `signInNow`, it stays as it was where a sign-in is only opened in Terminal while
     * the account is still signed in, which may change nothing.
     */
    readonly signInsEnded: (accountId: string) => Effect.Effect<number>
    /**
     * Puts aside the warning that the account's sign-in ends at `endsAt`, for good: only another sign-in raises one again. Only
     * for an account there is: what is kept goes with the account when it is removed (`Accounts.remove`).
     */
    readonly dismiss: (accountId: string, endsAt: string, stage: Stage) => Effect.Effect<void, NotFound | Failure>
    /** Tells the view again at once, as an account signed in again: a warning its old sign-in raised goes from the window's bar with it. */
    readonly retell: Effect.Effect<void>
    /**
     * Drops what was read of the account, as it signed out or in again, here and in the store, with any read under way, and
     * tells the view: another sign-in's numbers are never shown as its, nor that the one before ran out. `signed_out` keeps
     * that its plan was read here. `signing_in`, before its sign-in is known to have changed (one that goes on in Terminal),
     * leaves one whose sign-in had ended saying so, and one still signed in out as it was.
     */
    readonly forget: (accountId: string, why?: 'signed_out' | 'signing_in') => Effect.Effect<void, NotFound | Failure>
    /**
     * How the account is paid for and its plan's name, as last read, without asking again: null where nothing was read of it
     * yet. For an agent whose providers each have a sign-in (OpenCode), how each listed is paid too, as its listing was last
     * read this run (none before it is); and why
     * a plan has no reading, where it reports none.
     */
    /**
     * Whether the account's usage was last read as needing its sign-in again (refused, or its sign-in expired), without asking
     * again: an agent's own status may still say it is signed in where its token has expired (Codex's `login status`).
     */
    readonly signInFault: (accountId: string) => Effect.Effect<boolean>
    readonly paidBy: (accountId: string) => Effect.Effect<
      {
        readonly paidBy: 'plan' | 'key'
        readonly plan: string | null
        readonly providers?: Readonly<Record<string, 'plan' | 'key' | 'unknown'>>
        readonly noReading?: string
        /**
         * Its plan was read by the month, and has no week among its windows (Copilot's premium requests): no share of a week is
         * said of it. A plan read with a shorter window alone (five hours, before its week is said) has only not been read yet.
         */
        readonly noWeek?: true
      } | null,
      Failure
    >
  }
>()('@althar/runtime/PlanUsage') {
  static readonly layer: Layer.Layer<PlanUsage, never, SqlClient.SqlClient | Agents | Accounts | SignIns | Live | ConfigAndReads> =
    Layer.effect(
      PlanUsage,
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const agents = yield* Agents
        const accounts = yield* Accounts
        const signIns = yield* SignIns
        const live = yield* Live
        const copilot = yield* Copilot
        const limits = yield* Limits
        const scope = yield* Effect.scope
        const options = (yield* RuntimeConfig).usage ?? {}
        // The runtime's clock, for the readers outside any effect, which read the windows' resets by it.
        const nowAsDate = yield* Clock.clockWith((clock) => Effect.succeed(() => new Date(clock.currentTimeMillisUnsafe())))
        const readAgent =
          options.readAgent ??
          ((agent: AgentDefinition, home: Readonly<Record<string, string>>) =>
            readAgentUsage(agent, { node: adapterNode(), home, now: nowAsDate }))
        const readCredentials =
          options.readCredentials ??
          ((agent: AgentDefinition, home: Readonly<Record<string, string>>) =>
            readOpenCodeCredentials(agent, { node: adapterNode(), home }))
        const readGoUsage =
          options.readGoUsage ??
          ((agent: AgentDefinition, home: Readonly<Record<string, string>>) =>
            readOpenCodeGoUsage(agent, { node: adapterNode(), home, now: nowAsDate }))
        const readVersion = options.readVersion ?? ((agent: AgentDefinition) => Effect.runPromise(agentVersion(agent, adapterNode())))
        const readEndpoint = options.readEndpoint ?? usageReader.read
        const homeOf = (definition: AgentDefinition, account: Account) =>
          accounts.env(account)[definition.home.variable] ?? definition.home.usual(process.env, homedir())
        const versions = new Map<string, string | undefined>()
        /* The agent's version as its CLI says it, asked once a launch; unknown stays unknown. */
        const versionOf = (definition: AgentDefinition) =>
          Effect.gen(function* () {
            if (versions.has(definition.id)) return versions.get(definition.id)
            const version = (yield* Effect.promise(() => readVersion(definition).catch(() => null))) ?? undefined
            versions.set(definition.id, version)
            return version
          })
        const agentMajorOf = (definition: AgentDefinition) =>
          Effect.map(versionOf(definition), (version) => (version === undefined ? null : majorOf(version)) ?? undefined)
        /* Windows heard from sessions are kept one at a time, so two heard together don't write over each other. */
        const hearing = Semaphore.makeUnsafe(1)

        const held = new Map<string, Held>()
        /** The last failure logged of each account, in its own words: logged again only once it changes, or after a reading. */
        const failures = new Map<string, string>()
        const asked = new Map<string, number>()
        /** How many times each account's sign-in has changed: what a read asked before the last of them says isn't kept. */
        const changes = new Map<string, number>()
        // A listing classifies connections; it doesn't measure usage. Retain it until the sign-in is checked again or
        // explicitly refreshed, while continuing to read Go's actual limits on the usual schedule.
        const listings = new Map<string, { readonly check: SignInCheck; readonly credentials: CredentialsRead }>()
        const openCodeReads = new Map<string, number>()
        // The last check of whose a reading is, and its write, the store's too, one at a time with `forget`: none finishes after
        // the sign-in it is of has gone, nor an older one after a newer. Taken within `hearing`, never around it.
        const writes = Semaphore.makeUnsafe(1)
        const signInNow = (accountId: string) => Effect.sync(() => changes.get(accountId) ?? 0)
        /** How many of those are known to have ended the sign-in before (`signInsEnded`). */
        const ends = new Map<string, number>()
        /* How many times sessions have said each account's windows: an endpoint's answer to a question asked before the last of them doesn't replace it. */
        const sayings = new Map<string, number>()
        /* Each account's windows, by the saying that last said each: those said since the endpoint was asked stay over its answer. */
        const saidIn = new Map<string, Map<string, number>>()
        let hydrated = false

        /* What the store kept of the accounts' last readings, once. */
        const hydrate = Effect.gen(function* () {
          if (hydrated) return
          const rows = yield* sql<{
            accountId: string
            agentId: string
            source: string
            plan: string | null
            windows: string
            observedAt: string
          }>`
          SELECT account_id, agent_id, source, plan, windows, observed_at FROM plan_usage_readings`
          for (const row of rows) {
            if (held.has(row.accountId)) continue
            held.set(row.accountId, {
              agentId: row.agentId,
              source: row.source as UsageSource,
              plan: row.plan,
              // Each with its own time, as kept; one kept before windows had their own, with the reading's.
              windows: (JSON.parse(row.windows) as ReadonlyArray<UsageWindow & { observedAt?: string }>).map((window) => ({
                ...window,
                observedAt: window.observedAt ?? row.observedAt,
              })),
              observedAt: row.observedAt,
              fault: null,
              // Emptied as its sign-in ended (`keepUsage`).
              ...(row.windows === '[]' ? { lapsed: true as const } : {}),
            })
          }
          // Only once they are in: a read that failed is tried again by the next one to ask.
          hydrated = true
        })

        /* Each account's week as last kept in plan_usage_weeks, read from the store once. */
        const weeks = new Map<
          string,
          { readonly usedPercent: number; readonly resetsAt: string | null; readonly observedAt: string; readonly repeat: boolean } | null
        >()
        /*
         * The account's week, kept as it moves (ADR-084): a task's share of it is the rise between two of these, put on the
         * turns that ran on the account then. Only the plan's own week, every model's: a reading that carries only a model's
         * week, or extra usage's (a rate-limit event near that limit), would put another window in the series. A week that hasn't
         * moved keeps where it started standing still and its latest reading, so a task that runs after a quiet stretch
         * has a reading from just before it.
         */
        const keepWeek = (accountId: string, windows: ReadonlyArray<Dated>) =>
          Effect.gen(function* () {
            const week = windows.find(
              (window) => window.kind === 'weekly' && window.spend !== true && window.label === undefined && window.model === undefined,
            )
            if (week === undefined) return
            if (!weeks.has(accountId)) {
              const [last, before] = yield* sql<{ usedPercent: number; resetsAt: string | null; observedAt: string }>`
                SELECT used_percent, resets_at, observed_at FROM plan_usage_weeks WHERE account_id = ${accountId}
                ORDER BY observed_at DESC LIMIT 2`
              weeks.set(
                accountId,
                last === undefined
                  ? null
                  : {
                      ...last,
                      repeat: before !== undefined && before.usedPercent === last.usedPercent && before.resetsAt === last.resetsAt,
                    },
              )
            }
            const last = weeks.get(accountId)
            const resetsAt = week.resetsAt ?? null
            const observed = Date.parse(week.observedAt)
            if (!Number.isFinite(observed)) return
            const observedAt = new Date(observed).toISOString()
            if (last != null && observedAt <= last.observedAt) return
            const same = last != null && last.usedPercent === week.usedPercent && last.resetsAt === resetsAt
            weeks.set(accountId, { usedPercent: week.usedPercent, resetsAt, observedAt, repeat: same })
            // Standing still since a reading that already repeats the one before: that one moves up to now.
            if (same && last.repeat)
              return yield* sql`
              UPDATE plan_usage_weeks SET observed_at = ${observedAt} WHERE account_id = ${accountId} AND observed_at = ${last.observedAt}`
            yield* sql`
            INSERT INTO plan_usage_weeks ${sql.insert({
              accountId,
              usedPercent: week.usedPercent,
              resetsAt,
              observedAt,
            })}
            ON CONFLICT (account_id, observed_at) DO UPDATE SET used_percent = excluded.used_percent, resets_at = excluded.resets_at`
          })

        const keepUsage = (accountId: string, next: Held) =>
          Effect.gen(function* () {
            held.set(accountId, next)
            // A reading, or a key, says the read works again. A plan that says calmly why it has no reading may say it over
            // a failure (Copilot's, where its SDK's server can't answer): the failure is logged once, not each round.
            if (next.fault === null && next.noReading === undefined) failures.delete(accountId)
            if (next.paidBy !== 'key') yield* keepWeek(accountId, next.windows)
            // A key has no windows, nor a plan nothing reads now (Copilot's, where its SDK's server can't answer; OpenCode Go
            // connected without the Console sign-in its usage is read through): one read before no longer steers work, nor
            // says it is on one (SignIns).
            if (next.paidBy === 'key' || (next.noReading !== undefined && next.windows.length === 0))
              return yield* sql`DELETE FROM plan_usage_readings WHERE account_id = ${accountId}`
            // Its sign-in ended: the numbers go from the store too, and that there were some stays, for after a restart.
            if (next.lapsed === true) return yield* sql`UPDATE plan_usage_readings SET windows = '[]' WHERE account_id = ${accountId}`
            if (next.source === null || next.observedAt === null || next.windows.length === 0) return
            yield* sql`
            INSERT INTO plan_usage_readings ${sql.insert({
              accountId,
              agentId: next.agentId,
              source: next.source,
              plan: next.plan,
              windows: JSON.stringify(next.windows),
              observedAt: next.observedAt,
            })}
            ON CONFLICT (account_id) DO UPDATE SET agent_id = excluded.agent_id, source = excluded.source, plan = excluded.plan,
              windows = excluded.windows, observed_at = excluded.observed_at`
          })

        /* Whether an account was last said to be out of usage (Limits): a session's error, or a reading. */
        const limited = (accountId: string) =>
          sql<{ state: string }>`SELECT s.state FROM account_statuses s JOIN principals p ON p.id = s.principal_id
            WHERE p.account_id = ${accountId} ORDER BY s.observed_at DESC LIMIT 1`.pipe(
            Effect.map(([latest]) => latest?.state === 'limited'),
            // If the store cannot say, keep polling rather than strand work waiting for a reset.
            Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not read an account limit', cause), true)),
          )

        /* What failed, in its own words, to the log only: the person is shown a short line (`usageSaid`). Once per change, as reads repeat. */
        const logFailed = (agentId: string, accountId: string, raw: string | undefined) =>
          Effect.gen(function* () {
            if (raw === undefined || raw === '' || failures.get(accountId) === raw) return
            failures.set(accountId, raw)
            yield* Effect.logWarning('A usage reading failed').pipe(Effect.annotateLogs({ agent: agentId, account: accountId, error: raw }))
          })

        /* Reads one account from its agent's source and keeps what it said; `onDemand` where steering wants it read again, whatever a session said lately. */
        const readAccount = (account: Account, onDemand = false, afterLimit = false, refreshListing = false) =>
          Effect.gen(function* () {
            const entry = agents.list.find((each) => each.definition.id === account.agentId)
            if (entry === undefined) return
            const definition = entry.definition
            // How its usage is read is its strategy's; a listing of its sign-ins (OpenCode's) is costly, so it is kept and asked
            // again only when it is no longer what the sign-in check last read.
            const way = definition.strategy.usage
            const lists = way === 'listing'
            const generation = lists ? (openCodeReads.get(account.id) ?? 0) + 1 : 0
            if (lists) openCodeReads.set(account.id, generation)
            const listing = lists && !refreshListing ? listings.get(account.id) : undefined
            const cached = listing === undefined ? undefined : yield* signIns.cached(account)
            const check = listing !== undefined && cached === listing.check ? cached : yield* signIns.account(account)
            const current = Effect.gen(function* () {
              if (!lists) return true
              const signedIn = yield* signIns.cached(account)
              return openCodeReads.get(account.id) === generation && signedIn === check
            })
            const change = yield* signInNow(account.id)
            const keep = (accountId: string, next: Held) =>
              writes.withPermits(1)(
                Effect.gen(function* () {
                  if ((yield* signInNow(accountId)) === change && (yield* current)) yield* keepUsage(accountId, next)
                }),
              )
            const before = held.get(account.id)
            const env = accounts.env(account)
            /* A fault, with the reading held when it is kept: one a session said while the source was asked stays. */
            const fault = (kind: UsageFaultKind, message: string): Held => {
              const last = held.get(account.id)
              return {
                agentId: definition.id,
                source: last?.source ?? null,
                plan: last?.plan ?? null,
                windows: last?.windows ?? [],
                observedAt: last?.observedAt ?? null,
                fault: { kind, message },
                ...(last?.lapsed === true ? { lapsed: true as const } : {}),
              }
            }
            const key: Held = {
              agentId: definition.id,
              source: null,
              plan: null,
              windows: [],
              observedAt: null,
              fault: null,
              paidBy: 'key',
            }
            // Its status says plan, but the sign-in its usage is read with isn't where its agent keeps it: what was heard stays,
            // and an agent whose sessions say their windows says them after its next turn.
            const unfound = fault('no_data_yet', way === 'sessions' ? usageSaid.afterTurn : usageSaid.noSignIn)
            const logFailure = (raw: string | undefined) => logFailed(definition.id, account.id, raw)
            /* What a source read, kept; on a plan, where that is known by the reading alone (an agent whose status can't say). */
            const read = (
              usage: {
                readonly source: UsageSource
                readonly plan?: string
                readonly windows: ReadonlyArray<UsageWindow>
                readonly observedAt: string
              },
              paidBy?: 'plan',
            ) =>
              keep(account.id, {
                agentId: definition.id,
                source: usage.source,
                plan: usage.plan ?? before?.plan ?? null,
                windows: dated(usage.windows, usage.observedAt),
                observedAt: usage.observedAt,
                fault: null,
                ...(paidBy === undefined ? {} : { paidBy }),
              })
            /*
             * A provider's usage endpoint, read with the account's own sign-in
             * (ADR-062), from the account's home. With no sign-in for it there,
             * `none` says what that is: for Kimi Code, a key; for an agent whose
             * status said plan, a sign-in Althar couldn't find.
             */
            const fromEndpoint = (sourceId: string, provider: string, none: Held) =>
              Effect.gen(function* () {
                const variable = definition.home.variable
                const named = env[variable] ?? process.env[variable]
                const version = yield* versionOf(definition)
                const said = sayings.get(account.id) ?? 0
                const got = yield* Effect.promise(() =>
                  readEndpoint(
                    sourceId,
                    {
                      agent: definition.id,
                      provider,
                      home: homeOf(definition, account),
                      named: named !== undefined && named !== '',
                      ...(version === undefined ? {} : { agentVersion: version }),
                    },
                    nowAsDate,
                    afterLimit,
                  ).catch((): EndpointRead => ({ kind: 'fault', fault: 'unreachable', message: 'The provider could not be reached.' })),
                )
                if (got.kind === 'fault' && got.waiting !== undefined)
                  yield* Effect.logInfo('A usage endpoint asked Althar to wait').pipe(
                    Effect.annotateLogs({ agent: definition.id, retryAfter: got.waiting.retryAfter ?? 'none', until: got.waiting.until }),
                  )
                // Kept one at a time with what sessions say, and against what is held by then: a session may have said its windows meanwhile.
                yield* hearing.withPermits(1)(
                  Effect.gen(function* () {
                    if (got.kind === 'usage') {
                      // Window by window, the newer stays: one a session said while the endpoint was asked, which may yet answer with a
                      // later time, or since the answer's time, as when the reader gives its own from before it was asked to wait. The
                      // answer's others replace theirs, as a model's own week a session doesn't say; and a window it no longer has goes.
                      const last = held.get(account.id)
                      const at = Date.parse(got.usage.observedAt)
                      const saying = saidIn.get(account.id)
                      const newer = (last?.windows ?? []).filter(
                        (window) => Date.parse(window.observedAt) > at || (saying?.get(keyOf(window)) ?? 0) > said,
                      )
                      if (newer.length === 0) return yield* read(got.usage)
                      const kept = new Set(newer.map(keyOf))
                      const windows = [
                        ...newer,
                        ...dated(got.usage.windows, got.usage.observedAt).filter((window) => !kept.has(keyOf(window))),
                      ]
                      return yield* keep(account.id, {
                        agentId: definition.id,
                        source: last?.source ?? got.usage.source,
                        plan: got.usage.plan ?? last?.plan ?? null,
                        windows,
                        observedAt: last?.observedAt ?? got.usage.observedAt,
                        fault: null,
                      })
                    }
                    // A session said its windows while the endpoint was asked: they are fresher than why it couldn't answer.
                    if ((sayings.get(account.id) ?? 0) !== said) return
                    if (got.kind === 'none') return yield* keep(account.id, none)
                    yield* logFailure(got.detail)
                    yield* keep(
                      account.id,
                      got.fault === 'expired' ? fault('expired', usageSaid.expired(definition.name)) : fault(got.fault, got.message),
                    )
                  }),
                )
              })
            const ended = () => signedOut(definition.id, held.get(account.id))
            if (check.status === 'signed_out') return yield* keep(account.id, ended())
            // Its plan's endpoint, as its plan lists it (`usageSources.ts`): what an agent with a way of its own asks where that
            // way can't say, and what the rest ask.
            const pair = planPairOf(definition.id)
            const endpoint = pair?.sources.find((source): source is EndpointSource => source.kind === 'endpoint')
            /* It reports no usage anyone can read: it says why, calmly. */
            const unreadable: Held = {
              ...key,
              paidBy: 'plan',
              noReading: (pair === undefined ? null : noReadingOf(pair)) ?? `${definition.name} doesn’t report its usage to other apps.`,
            }
            if (way === 'channel') {
              if (check.paidBy === 'key') return yield* keep(account.id, key)
              const asked = yield* Effect.promise(() => readAgent(definition, env))
              // Its own channel read the plan's windows: it is on that plan, whether or not its status can say (Copilot's can't).
              if (asked.kind === 'usage') return yield* read(asked.usage, 'plan')
              if (asked.kind === 'failed') yield* logFailure(asked.message)
              // Answered with no quota, where its plan says why it may have none (Copilot's): that, calmly. One that couldn't
              // answer says nothing of the plan, so what was last read stays, as old.
              const why = pair === undefined ? null : noReadingOf(pair)
              if (asked.kind === 'none' && why !== null) return yield* keep(account.id, { ...key, paidBy: 'plan', noReading: why })
              if (asked.kind === 'none')
                return yield* keep(account.id, fault('no_data_yet', `${definition.name} reported no plan window for this account.`))
              const failure = usageFailureOf(asked.message)
              const failed = failure.signedOut ? ended() : fault('unreachable', failure.said)
              // Its own channel couldn't answer, for another reason than its sign-in: its plan's endpoint instead (for Codex,
              // ChatGPT's own usage endpoint).
              return yield* failure.signedOut || pair === undefined || endpoint === undefined
                ? keep(account.id, failed)
                : fromEndpoint(endpoint.id, pair.provider, failed)
            }
            if (way === 'connection') {
              const asked = yield* copilot.usage(account.id)
              if (asked.kind === 'usage') return yield* read(asked.usage, 'plan')
              if (asked.kind === 'none') return yield* keep(account.id, unreadable)
              yield* logFailure(asked.message)
              const failure = usageFailureOf(asked.message)
              return yield* keep(account.id, failure.signedOut ? ended() : fault('unreachable', failure.said))
            }
            if (way === 'sessions') {
              if (check.paidBy === 'key') return yield* keep(account.id, key)
              // A session said its windows lately: fresher than the endpoint, which limits how often it is asked. Unless it holds
              // a window no session has said as lately, or one whose reset has passed, as a model's own week only the endpoint
              // says: that is read again, no more often than the reader asks, and waiting as long as the endpoint says.
              const now = yield* Clock.currentTimeMillis
              const lately = now - Duration.toMillis(HEARD_LATELY)
              const windows = before?.windows ?? []
              // Out of usage, no session of it works to say otherwise: only the endpoint says the person reset their usage, topped up
              // or changed plan, and what waits for the reset goes on as soon as it does.
              if (
                !onDemand &&
                before?.source === 'acp_extension' &&
                windows.length > 0 &&
                windows.every((window) => !past(window.resetsAt, now) && Date.parse(window.observedAt) > lately) &&
                !windows.some((window) => stopsWork(window) && leftOf(window) <= 0) &&
                !(yield* limited(account.id))
              )
                return
              // With no endpoint, what its sessions said is all there is, that one couldn't say included; until one has, why
              // there is nothing.
              if (pair === undefined || endpoint === undefined)
                return windows.length > 0 || before?.fault?.kind === 'unreachable' || pair === undefined
                  ? undefined
                  : yield* keep(account.id, unreadable)
              return yield* fromEndpoint(endpoint.id, pair.provider, unfound)
            }
            if (lists) {
              // Its listing is OpenCode 2's: on 1.x the command fails with its help, and what it can list says no plan from a key.
              const cannotList = openCodeCannotList(definition.name, yield* agentMajorOf(definition))
              if (cannotList !== null) return yield* keep(account.id, fault('cannot_classify', cannotList))
              let listed: CredentialsRead
              if (listing !== undefined && cached === listing.check) listed = listing.credentials
              else {
                if (!(yield* current)) return
                listings.delete(account.id)
                listed = yield* Effect.promise(() => readCredentials(definition, env))
                // A newer refresh or a forgotten connection owns its own result, even if this one finishes later.
                if (!(yield* current)) return
                if (listed.kind === 'credentials') listings.set(account.id, { check, credentials: listed })
              }
              if (listed.kind === 'failed') {
                yield* logFailure(listed.detail)
                return yield* keep(account.id, fault('cannot_classify', listed.message))
              }
              // How each provider is paid, for what a task used of it (Spending): a turn is priced by the provider it ran on.
              // A provider with sign-ins paid two ways, or one Althar can't classify, is unknown: never taken for a key.
              const providers: Record<string, 'plan' | 'key' | 'unknown'> = {}
              for (const { provider, pays } of listed.credentials)
                providers[provider] = providers[provider] === undefined || providers[provider] === pays ? pays : 'unknown'
              // OpenCode Go is the account's plan where it has Go's key, or its OpenCode Console sign-in reads Go's limits.
              const go = listed.credentials.some((credential) => credential.provider === 'opencode-go')
              const asked = goReadable(listed.credentials)
                ? yield* Effect.promise(() => readGoUsage(definition, env))
                : ({ kind: 'none' } as const)
              // Go refused its key lately, or OpenCode says it needs signing in, and nothing has put it right since: its models
              // need it signed in again first, though its key may be gone from the listing.
              const refused = ((yield* signIns.providers(account, check)) ?? []).some(
                (row) => row.id === 'opencode-go' && row.refusedAt !== null,
              )
              if (go || refused || asked.kind === 'usage') {
                const again = refused ? { kind: 'sign_in_again' as const, message: `${OPENCODE_GO} needs signing in again.` } : null
                const onGo = { agentId: definition.id, plan: OPENCODE_GO, paidBy: 'plan' as const, providers }
                if (asked.kind === 'usage')
                  return yield* keep(account.id, {
                    ...onGo,
                    source: asked.usage.source,
                    windows: dated(asked.usage.windows, asked.usage.observedAt),
                    observedAt: asked.usage.observedAt,
                    fault: again,
                  })
                if (asked.kind === 'failed') {
                  yield* logFailure(asked.message)
                  // Its sign-in refused is told apart above (`refused`), with its button: here only that the read failed.
                  const failure = usageFailureOf(asked.message)
                  const failed = fault('unreachable', failure.signedOut ? usageSaid.unknown : failure.said)
                  // Never read before: why is all there is to show, as for one connected and unread.
                  const why = failed.windows.length === 0 ? { noReading: failed.fault?.message ?? usageSaid.unknown } : {}
                  return yield* keep(account.id, { ...failed, ...onGo, ...why, fault: again ?? failed.fault })
                }
                // Connected, its usage unread: OpenCode reads it only through a Console sign-in.
                const goPair = usagePairs.find((one) => one.agent === definition.id && one.provider === 'opencode-go')
                return yield* keep(account.id, {
                  ...key,
                  ...onGo,
                  fault: again,
                  noReading: (goPair === undefined ? null : noReadingOf(goPair)) ?? `${OPENCODE_GO}’s usage can’t be read.`,
                })
              }
              // A key needs nothing. A plan says why it has no reading, or that its sign-in isn't one Althar knows.
              let unknown: string | undefined
              let unread: string | undefined
              for (const credential of listed.credentials) {
                const resolved = resolveOpenCodeCredential(credential)
                if (resolved.kind !== 'covered')
                  unknown ??= `OpenCode has a ${credential.provider} sign-in whose usage Althar cannot read yet.`
                else if (credential.pays === 'plan') unread ??= noReadingOf(resolved.pair) ?? undefined
              }
              if (unknown !== undefined) return yield* keep(account.id, { ...fault('cannot_classify', unknown), paidBy: 'plan', providers })
              return yield* keep(
                account.id,
                unread === undefined ? { ...key, providers } : { ...key, paidBy: 'plan', noReading: unread, providers },
              )
            }
            if (check.paidBy === 'key') return yield* keep(account.id, key)
            if (pair !== undefined && endpoint !== undefined)
              // Without that sign-in it is paid another way: a key, or, where its plan says so, one nothing reads (Qwen Code's).
              return yield* fromEndpoint(
                endpoint.id,
                pair.provider,
                pair.classification !== 'token' ? unfound : noReadingOf(pair) === null ? key : unreadable,
              )
            yield* keep(account.id, unreadable)
          })

        /* The agents turned off as a whole; none where the store can't say. */
        const turnedOff = agentsOff.pipe(
          Effect.provideService(SqlClient.SqlClient, sql),
          Effect.orElseSucceed((): ReadonlyArray<string> => []),
        )

        const readAll = (force: boolean, only?: ReadonlyArray<string>, afterLimit = false, background = false) =>
          Effect.gen(function* () {
            yield* hydrate
            const now = yield* Clock.currentTimeMillis
            let read = 0
            const off = yield* turnedOff
            for (const entry of agents.list) {
              // Turned off, it is neither shown nor asked: no server of its own started, no sign-in of its read.
              if (off.includes(entry.definition.id)) continue
              // Each account at once: one agent slow to answer (up to its timeout) holds up none of the others.
              const due = (yield* accounts.of(entry.definition.id)).filter((account) => {
                if (only !== undefined && !only.includes(account.id)) return false
                const last = asked.get(account.id)
                if (!afterLimit && last !== undefined && now - last < Duration.toMillis(options.kept ?? (force ? LEAST : KEPT)))
                  return false
                return true
              })
              yield* Effect.forEach(
                due,
                (account) =>
                  Effect.gen(function* () {
                    // A listing of its sign-ins is costly (OpenCode's starts its own server), as is a channel that starts a server of
                    // its own (Copilot's): not read on a timer while nothing works on it.
                    const { usage, usageWhileWorking } = entry.definition.strategy
                    if (background && (usage === 'listing' || usageWhileWorking === true)) {
                      const windows = held.get(account.id)?.windows ?? []
                      const [working] = yield* sql<{ one: number }>`
                        SELECT 1 AS one FROM provider_sessions s JOIN turn_deliveries d ON d.provider_session_id = s.id
                        WHERE s.account_id = ${account.id} AND d.state IN ('pending', 'delivered') LIMIT 1`
                      // An idle account cannot consume usage in Althar, including before its first classification. A full
                      // window or a reported limit still needs polling so work waiting for a reset can resume on its own.
                      if (
                        working === undefined &&
                        !windows.some((window) => stopsWork(window) && leftOf(window) <= 0) &&
                        !(yield* limited(account.id))
                      )
                        return
                    }
                    // A skipped timer must not throttle an explicit read or a turn that starts just after it. Recheck here
                    // because another read may have started while the idle and limit checks were in flight.
                    const last = asked.get(account.id)
                    if (!afterLimit && last !== undefined && now - last < Duration.toMillis(options.kept ?? (force ? LEAST : KEPT))) return
                    // Asked again here: an agent may have been turned off while those before it were still being read.
                    if ((yield* turnedOff).includes(account.agentId)) return
                    asked.set(account.id, now)
                    yield* readAccount(account, only !== undefined, afterLimit, force && !afterLimit)
                  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not read plan usage', cause))),
                { concurrency: 'unbounded', discard: true },
              )
              read += due.length
            }
            return read
          })

        /* Each account's warning put aside, by the end it was about: read from the store each time the view is. */
        const warnedAll = Effect.map(
          sql<{ key: string; value: string }>`SELECT key, value FROM settings WHERE key LIKE ${`${warnedKey('')}%`}`.pipe(
            Effect.orElseSucceed(() => []),
          ),
          (rows) => new Map(rows.map((row) => [row.key, warnedOf(row.value)])),
        )

        const view = Effect.gen(function* () {
          yield* hydrate
          const now = yield* Clock.currentTimeMillis
          const list: AccountUsage[] = []
          const endings: SignInEnding[] = []
          const warned = yield* warnedAll
          const off = yield* turnedOff
          for (const entry of agents.list) {
            // An agent the person turned off has no plan to show, and is never one to sign in to again.
            if (off.includes(entry.definition.id)) continue
            const all = yield* accounts.of(entry.definition.id)
            for (const account of all) {
              // Rendering a timer's result must not itself start OpenCode's expensive sign-in listing. A read or an
              // explicit sign-in check fills this cache; until then the account's sign-in is simply unknown.
              const check: SignInCheck =
                entry.definition.strategy.usage === 'listing'
                  ? ((yield* signIns.cached(account)) ?? { status: 'unknown', paidBy: 'unknown' })
                  : yield* signIns.account(account)
              // A sign-in that ends within its last days, read with its account, warns once at each stage (signInEnding.ts); one
              // whose check already says signed out has ended, so the bar never says "ends by" beside a signed-out row.
              const stage = warning(check.endsAt, warned.get(warnedKey(account.id)), now, check.status === 'signed_out')
              if (check.endsAt !== undefined && stage !== undefined)
                endings.push({
                  agentId: entry.definition.id,
                  agentName: entry.definition.name,
                  accountId: account.id,
                  accountName: account.name,
                  several: all.length > 1,
                  endsAt: check.endsAt,
                  stage,
                })
              const last = held.get(account.id)
              // Signed out since it was last read: its numbers are no one's to show, before a read has dropped them.
              const mine = check.status === 'signed_out' ? signedOut(entry.definition.id, last) : last
              // Out, as a turn on it said, and until when: Limits' to decide, for an account that could run.
              const blocks =
                mine?.fault?.kind === 'sign_in_again'
                  ? []
                  : yield* limits.blocks(account.id).pipe(Effect.orElseSucceed((): ReadonlyArray<QuotaBlock> => []))
              const { limit, others } = outOn(blocks, entry.definition, mine)
              const providerName = (id: string) =>
                check.providers?.find((each) => each.id === id)?.name ?? entry.definition.signIn.providers?.name?.(id) ?? id
              const paidBy = mine?.paidBy ?? check.paidBy
              const key = paidBy === 'key'
              const noReading = mine?.noReading ?? null
              const windows = shown(key ? [] : (mine?.windows ?? []), now)
              const resetWindows = reset(key ? [] : (mine?.windows ?? []), now)
              // No window and no fault yet, where there is a reading to have, is a fault too: the agent has not been read yet.
              const fault =
                mine?.fault ??
                (key || noReading !== null || (mine?.windows.length ?? 0) > 0
                  ? null
                  : { kind: 'no_data_yet' as const, message: usageSaid.notYet })
              list.push({
                agentId: entry.definition.id,
                agentName: entry.definition.name,
                accountId: account.id,
                accountName: account.name,
                paidBy,
                source: mine?.source ?? null,
                observedAt: mine === undefined ? null : readAt(mine, now),
                plan: mine?.plan ?? null,
                windows,
                resetWindows,
                fault,
                noReading,
                // Read with windows, every one of which has reset since: said so, as no window shown isn't the same as none read.
                resetSince: !key && (mine?.windows.length ?? 0) > 0 && windows.length === 0,
                ...(limit === undefined ? {} : { limit: { resetsAt: limit.resetsAt, checksAt: limit.triedAgainAt } }),
                ...(others.length === 0
                  ? {}
                  : {
                      otherLimits: others.map((block) => ({
                        provider: providerName(block.provider),
                        resetsAt: block.resetsAt,
                        checksAt: block.triedAgainAt,
                      })),
                    }),
                ...(check.status === 'signed_in' ? { signedIn: true } : {}),
                ...(mine?.lapsed === true && mine.fault?.kind === 'sign_in_again' ? { lapsed: true } : {}),
              })
            }
          }
          // The soonest first: the one card says it, and the rest wait behind it.
          endings.sort((a, b) => Date.parse(a.endsAt) - Date.parse(b.endsAt))
          return { accounts: list, ...(endings.length === 0 ? {} : { endings }) } satisfies PlanUsageView
        })

        const told = view.pipe(
          Effect.flatMap((usage) => live.publish({ _tag: 'PlanUsage', usage })),
          Effect.catchCause((cause) => Effect.logWarning('Could not tell plan usage', cause)),
        )

        /* Tells the view a moment from now, in a fiber of its own: windows heard meanwhile go out with it, and what heard them goes on at once. */
        let telling = false
        const tellSoon = Effect.suspend(() => {
          if (telling) return Effect.void
          telling = true
          return Effect.asVoid(
            Effect.forkIn(Effect.sleep(SETTLE).pipe(Effect.andThen(Effect.sync(() => (telling = false))), Effect.andThen(told)), scope),
          )
        })

        const every = options.every ?? Duration.minutes(5)
        // Not at launch: the window reads as it opens, and accounts are read on their own after each wait.
        if (Duration.toMillis(every) > 0)
          yield* (yield* Background).run('PlanUsage.read', (loop) =>
            Effect.forever(
              Effect.andThen(loop.sleep(every), loop.round(Effect.andThen(readAll(false, undefined, false, true), told))).pipe(
                Effect.catchCause((cause) => Effect.logWarning('Could not read plan usage', cause)),
              ),
            ),
          )

        return PlanUsage.of({
          retell: told,
          signInNow,
          signInsEnded: (accountId) => Effect.sync(() => ends.get(accountId) ?? 0),
          forget: (accountId, why) =>
            Effect.gen(function* () {
              yield* hydrate
              const account = yield* accounts.get(accountId)
              const definition = agents.list.find((each) => each.definition.id === account.agentId)?.definition
              yield* writes.withPermits(1)(
                Effect.gen(function* () {
                  changes.set(accountId, (changes.get(accountId) ?? 0) + 1)
                  if (options.readEndpoint === undefined && definition !== undefined) usageReader.forget(homeOf(definition, account))
                  for (const each of [listings, sayings, saidIn, failures, asked]) each.delete(accountId)
                  const last = held.get(accountId)
                  const ended = why === 'signed_out' ? signedOut(account.agentId, last) : undefined
                  if (ended?.lapsed === true) return yield* keepUsage(accountId, ended)
                  if (why === 'signing_in' && last?.lapsed === true) return
                  held.delete(accountId)
                  yield* sql`DELETE FROM plan_usage_readings WHERE account_id = ${accountId}`
                }),
              )
              // What ran out was the sign-in's before. In Terminal nothing says that it changed: where its agent says it is still
              // signed in it stays out; one signed out, or whose agent can't tell (Junie's), is tried on the person's word.
              if (why !== 'signing_in' || (yield* signIns.cached(account))?.status !== 'signed_in') {
                // Counted first: a limit of the one before being recorded meanwhile is either let go below, or sees this and isn't.
                ends.set(accountId, (ends.get(accountId) ?? 0) + 1)
                yield* limits.signedInAgain(accountId)
              }
              yield* told
            }),
          dismiss: (accountId, endsAt, stage) =>
            Effect.gen(function* () {
              yield* accounts.get(accountId)
              const value = JSON.stringify({ endsAt, dismissed: stage } satisfies Warned)
              yield* sql`INSERT INTO settings ${sql.insert({ key: warnedKey(accountId), value, updatedAt: yield* timestamp })}
                ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at`
              yield* told
            }),
          signInFault: (accountId) =>
            Effect.map(
              Effect.orElseSucceed(hydrate, () => undefined),
              () => {
                const kind = held.get(accountId)?.fault?.kind
                return kind === 'sign_in_again' || kind === 'expired'
              },
            ),
          paidBy: (accountId) =>
            Effect.map(hydrate, () => {
              const one = held.get(accountId)
              const paidBy = one?.paidBy ?? (one?.source != null ? 'plan' : null)
              if (one === undefined || paidBy === null) return null
              const noWeek =
                paidBy === 'plan' &&
                one.windows.some((window) => window.kind === 'monthly' && window.spend !== true) &&
                !one.windows.some((window) => window.kind === 'weekly')
              return {
                paidBy,
                plan: paidBy === 'plan' ? one.plan : null,
                ...(one.providers === undefined ? {} : { providers: one.providers }),
                ...(one.noReading === undefined ? {} : { noReading: one.noReading }),
                ...(noWeek ? { noWeek: true as const } : {}),
              }
            }),
          // Asked again, it waits for the reading, and tells it, as what waits for an account's reset reads it (workflow/runs/runs.ts); opened, it
          // answers with what it has, and tells the view again once the accounts are read.
          now: (refresh = false) =>
            refresh
              ? afterOpen(
                  startup(
                    'plan-usage-read',
                    Effect.andThen(
                      readAll(true),
                      Effect.tap(view, (usage) =>
                        live
                          .publish({ _tag: 'PlanUsage', usage })
                          .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not tell plan usage', cause))),
                      ),
                    ),
                  ),
                )
              : Effect.andThen(
                  Effect.forkIn(
                    afterOpen(
                      startup(
                        'plan-usage-read',
                        Effect.flatMap(readAll(false), (read) => (read > 0 ? told : Effect.void)),
                      ),
                    ),
                    scope,
                  ),
                  view,
                ),
          refresh: (accountIds, afterLimit = false) =>
            accountIds.length === 0
              ? Effect.void
              : afterOpen(startup('plan-usage-read', Effect.andThen(readAll(true, accountIds, afterLimit), told))),
          // One event at a time, so two heard together don't write over each other; the session forks it, and never waits on it.
          heard: (accountId, agentId, said, from) =>
            hearing
              .withPermits(1)(
                Effect.gen(function* () {
                  yield* hydrate
                  const signIn = from ?? (yield* signInNow(accountId))
                  if ((yield* signInNow(accountId)) !== signIn) return
                  const before = held.get(accountId)
                  const at = yield* timestamp
                  const keep = (next: Held) =>
                    writes.withPermits(1)(
                      Effect.gen(function* () {
                        if ((yield* signInNow(accountId)) === signIn) yield* keepUsage(accountId, next)
                      }),
                    )
                  if (!isWindows(said) && said.kind === 'none') {
                    // It has no allowance now: one heard before is gone, from the store too, and holds no work.
                    const pair = planPairOf(agentId)
                    yield* keep({
                      agentId,
                      source: null,
                      plan: null,
                      windows: [],
                      observedAt: null,
                      fault: null,
                      paidBy: 'plan',
                      noReading: (pair === undefined ? null : noReadingOf(pair)) ?? usageSaid.afterTurn,
                    })
                    return yield* tellSoon
                  }
                  if (!isWindows(said) && said.kind !== 'windows') {
                    // It didn't say whether it has an allowance, and none was heard before: nothing to call old.
                    if (said.kind === 'unknown' && (before?.windows.length ?? 0) === 0) return
                    if (said.kind === 'failed') yield* logFailed(agentId, accountId, said.message)
                    const failure = said.kind === 'failed' ? usageFailureOf(said.message) : { signedOut: false, said: usageSaid.unknown }
                    yield* keep(
                      failure.signedOut
                        ? signedOut(agentId, before)
                        : {
                            agentId,
                            source: before?.source ?? null,
                            plan: before?.plan ?? null,
                            windows: before?.windows ?? [],
                            observedAt: before?.observedAt ?? null,
                            fault: { kind: 'unreachable', message: failure.said },
                            ...(before?.lapsed === true ? { lapsed: true as const } : {}),
                          },
                    )
                    return yield* tellSoon
                  }
                  const windows = isWindows(said) ? said : said.windows
                  const saying = (sayings.get(accountId) ?? 0) + 1
                  sayings.set(accountId, saying)
                  const byWindow = saidIn.get(accountId) ?? new Map<string, number>()
                  for (const window of windows) byWindow.set(keyOf(window), saying)
                  saidIn.set(accountId, byWindow)
                  // Each window said replaces its own, and the others stay as last said, each with when it was; asked for all
                  // of them, one it no longer names is gone.
                  const named = new Set(windows.map(keyOf))
                  const others = isWindows(said) ? (before?.windows ?? []).filter((each) => !named.has(keyOf(each))) : []
                  yield* keep({
                    agentId,
                    source: 'acp_extension',
                    plan: before?.plan ?? null,
                    windows: [...others, ...dated(windows, at)],
                    observedAt: at,
                    fault: null,
                  })
                  yield* tellSoon
                }),
              )
              .pipe(Effect.catchCause((cause) => Effect.logWarning('Could not keep a plan window', cause))),
        })
      }),
    )
}
