import { afterOpen } from '../../kit/background/startup'
import { type AgentDefinition, adapterNode, planPairOf, type SignInCheck, signInCheck, type SignInStatus } from '@althar/provider-adapters'
import { Clock, Context, Duration, Effect, Layer, Option, type Queue, type Scope, Semaphore } from 'effect'
import { SecureRandom } from 'effect/crypto'
import { SqlClient, type SqlError } from 'effect/sql'

import { type Account, Accounts } from './accounts'
import { type AgentEntry, Agents } from '../../store/instance/config'
import { Copilot } from './copilot'
import { makeKeyedLock } from '../../kit/background/keyedLock'
import { listeners } from '../../kit/background/listeners'
import { askedOf, signedInAgain, signInSeen } from './quotaBlocks'

/*
 * Whether each account is signed in, and how that is paid for, from its
 * agent's own status command run in the account's home, which the runtime
 * never reads around (docs/architecture/03, ADR-012). An agent whose status
 * can't say how it is paid, and whose plan is told by its sign-in for it
 * being there (`token`, as Kimi Code's), is on a plan once its usage read
 * found that sign-in and read the plan's windows (PlanUsage keeps them). A
 * check starts that command, so an answer is taken as it was for a minute
 * unless someone asks again. An agent is signed in when any of its accounts
 * is. As checks come in, it says when an agent is signed in, for usage data
 * (read/usage/usageData.ts): found so the first time this launch, or an account signed
 * in that was signed out.
 */

/** How long an account's sign-in is taken as it was last checked. */
const TTL = Duration.minutes(1)

const UNKNOWN: SignInCheck = { status: 'unknown', paidBy: 'unknown' }

interface AgentChecks {
  readonly entry: AgentEntry
  readonly lock: ReturnType<typeof makeKeyedLock>
  readonly known: Map<string, { readonly check: SignInCheck; readonly at: number }>
}

/** An agent signed in: found so the first time this launch, or an account of its that was signed out signed in. */
export interface SignedIn {
  readonly agentId: string
  /** The account found or signed in. */
  readonly accountId?: string
  readonly how: 'found' | 'signed_in'
}

/** One status for several: signed in where any is, else unknown where any can't tell, else signed out. */
export const anyOf = (statuses: ReadonlyArray<SignInStatus>): SignInStatus =>
  statuses.includes('signed_in') ? 'signed_in' : statuses.includes('unknown') || statuses.length === 0 ? 'unknown' : 'signed_out'

/**
 * For each provider a model goes through, when its latest turn that said whether its sign-in works was refused, or null where it went
 * through. `turns` are newest first; one cancelled or failed another way says nothing, and isn't among them.
 */
export const latestRefusals = (
  turns: ReadonlyArray<{ readonly model: string; readonly endedAt: string; readonly errorClass: string | null }>,
  providerOf: (model: string) => string | undefined,
): ReadonlyMap<string, string | null> => {
  const latest = new Map<string, string | null>()
  for (const turn of turns) {
    const id = providerOf(turn.model)
    if (id !== undefined && !latest.has(id)) latest.set(id, turn.errorClass === 'auth_required' ? turn.endedAt : null)
  }
  return latest
}

type Random = SecureRandom.SecureRandom

/** The providers within the agent whose sign-in is another now than at the check before: signed in to anew, or out of. */
const changedProviders = (was: SignInCheck, now: SignInCheck): ReadonlyArray<string> => {
  const by = (check: SignInCheck) => new Map((check.providers ?? []).map((one) => [one.id, one.connections]))
  const [before, after] = [by(was), by(now)]
  return [...new Set([...before.keys(), ...after.keys()])].filter((id) => before.get(id) !== after.get(id))
}

export class SignIns extends Context.Service<
  SignIns,
  {
    /** The agent's sign-in, over its accounts; checked again if older than a minute, or when `recheck`. */
    of(agentId: string, recheck?: boolean): Effect.Effect<SignInStatus>
    /** An account's sign-in, and how it is paid for. */
    account(account: Account, recheck?: boolean): Effect.Effect<SignInCheck>
    /** The last check without starting a CLI, even if it is old; absent after the connection is forgotten. */
    cached(account: Account): Effect.Effect<SignInCheck | undefined>
    /** Drop the cached readings and let new checks proceed independently of the old connection. */
    forget(agentId: string): Effect.Effect<void>
    /**
     * For an agent whose providers each have a sign-in (OpenCode): the ones its listing has as signed in, and any whose last turn
     * was refused, when. A refusal is let go when a later turn on the provider went through, or its sign-in changed since.
     */
    providers(
      account: Account,
      check: SignInCheck,
    ): Effect.Effect<
      | ReadonlyArray<{ readonly id: string; readonly name: string; readonly refusedAt: string | null; readonly pays?: 'plan' | 'key' }>
      | undefined
    >
    /**
     * Each agent as it is found signed in, or signed in, from the moment this returns until the scope closes, in a queue of
     * the listener's own, offered as it is said: a loop takes it through the registry (`loop.stream`).
     */
    readonly signedIn: Effect.Effect<Queue.Dequeue<SignedIn>, never, Scope.Scope>
  }
>()('@althar/runtime/SignIns') {
  static readonly layer: Layer.Layer<SignIns, never, Agents | Accounts | SqlClient.SqlClient | Copilot | Random> = Layer.effect(
    SignIns,
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const agents = yield* Agents
      const accounts = yield* Accounts
      const copilot = yield* Copilot
      const random = yield* SecureRandom.SecureRandom
      const checking = new Map<string, AgentChecks>()
      // Cold CLI checks can each start a full agent process tree. Share a budget across all callers.
      const probes = Semaphore.makeUnsafe(2)
      /* Agents found signed in this launch, and what is said as they are. */
      const found = new Set<string>()
      const arrived = listeners<SignedIn>()
      /** Paid by a plan where its status can't say, its plan is told by its sign-in, and a usage read found it and read the plan. */
      const paid = (of: Account, check: SignInCheck) =>
        Effect.gen(function* () {
          if (check.paidBy !== 'unknown' || check.status === 'signed_out' || planPairOf(of.agentId)?.classification !== 'token')
            return check
          const [read] = yield* sql<{ accountId: string }>`SELECT account_id FROM plan_usage_readings WHERE account_id = ${of.id}`.pipe(
            Effect.orElseSucceed(() => []),
          )
          return read === undefined ? check : { ...check, paidBy: 'plan' as const }
        })
      /** Keeps which sign-in the account is on, where the check says: what ran out before it was another's (quotaBlocks.ts). */
      const keepWhose = (of: Account, definition: AgentDefinition, was: SignInCheck | undefined, now: SignInCheck) =>
        Effect.gen(function* () {
          if (now.status !== 'signed_in') return
          const whose = { agentId: of.agentId, agentName: definition.name, accountId: of.id }
          const asked = yield* askedOf(of.id, definition)
          if (was?.status === 'signed_out') return yield* signedInAgain(whose, asked, now.subscription)
          yield* signInSeen(whose, asked, {
            subscription: now.subscription,
            providers: was === undefined ? [] : changedProviders(was, now),
          })
        }).pipe(
          sql.withTransaction,
          Effect.provideService(SqlClient.SqlClient, sql),
          Effect.provideService(SecureRandom.SecureRandom, random),
          Effect.catchCause((cause) => Effect.logWarning('Could not keep whose sign-in an account is on', cause)),
        )
      const checkAccount = (of: Account, recheck: boolean, state: AgentChecks) =>
        Effect.gen(function* () {
          if (checking.get(of.agentId) !== state) return UNKNOWN
          const { known, entry } = state
          const last = known.get(of.id)
          if (!recheck && last !== undefined && (yield* Clock.currentTimeMillis) - last.at < Duration.toMillis(TTL))
            return yield* paid(of, last.check)
          yield* accounts.prepare(of)
          const checked = yield* entry.definition.native !== undefined
            ? copilot.status(of.id)
            : afterOpen(probes.withPermits(1)(signInCheck(entry.definition, adapterNode(), accounts.env(of))))
          const at = yield* Clock.currentTimeMillis
          // A replaced connection cannot update the current reading or announce a sign-in.
          if (checking.get(of.agentId) !== state || !agents.list.includes(entry)) return UNKNOWN
          const was = known.get(of.id)?.check
          const before = was?.status
          known.set(of.id, { check: checked, at })
          yield* keepWhose(of, entry.definition, was, checked)
          if (checked.status === 'signed_in') {
            const how: SignedIn['how'] | null = before === 'signed_out' ? 'signed_in' : found.has(of.agentId) ? null : 'found'
            found.add(of.agentId)
            if (how !== null) yield* arrived.tell({ agentId: of.agentId, accountId: of.id, how })
          }
          return yield* paid(of, checked)
        })
      const account = (of: Account, recheck = false) =>
        Effect.suspend(() => {
          const entry = agents.list.find((candidate) => candidate.definition.id === of.agentId)
          if (entry === undefined) return Effect.succeed(UNKNOWN)
          const existing = checking.get(of.agentId)
          const state: AgentChecks = existing?.entry === entry ? existing : { entry, lock: makeKeyedLock(), known: new Map() }
          checking.set(of.agentId, state)
          return state.lock.withLock(of.id, checkAccount(of, recheck, state))
        })
      /** What an account's sign-in looked like when a refusal was first seen in Settings: another since means it was put right. */
      const refusals = new Map<string, { readonly at: string; readonly connections: string }>()
      /** Since when the agent itself has said a provider's sign-in must be done again (OpenCode's `needs_auth`). */
      const needing = new Map<string, string>()
      const providers = (of: Account, check: SignInCheck) =>
        Effect.gen(function* () {
          const spec = agents.list.find((candidate) => candidate.definition.id === of.agentId)?.definition.signIn.providers
          if (spec === undefined) return undefined
          // The latest turn of each provider that said whether its sign-in works; a cancelled or failed-otherwise one says nothing.
          const turns = yield* sql<{ model: string; endedAt: string; errorClass: string | null }>`
            SELECT t.model, t.ended_at, t.error_class FROM turn_deliveries t
            JOIN provider_sessions s ON s.id = t.provider_session_id
            WHERE s.account_id = ${of.id} AND t.model IS NOT NULL AND t.ended_at IS NOT NULL
              AND (t.error_class = 'auth_required' OR (t.error_class IS NULL AND t.state = 'completed'))
            ORDER BY t.ended_at DESC LIMIT 300`.pipe(Effect.orElseSucceed(() => []))
          const latest = latestRefusals(turns, spec.of)
          const listed = check.providers ?? []
          const refusedAt = (id: string): string | null => {
            const at = latest.get(id) ?? null
            const key = `${of.id}\u0000${id}`
            if (at === null) {
              refusals.delete(key)
              return null
            }
            const connections = listed.find((each) => each.id === id)?.connections ?? ''
            const seen = refusals.get(key)
            if (seen === undefined || seen.at !== at) {
              refusals.set(key, { at, connections })
              return at
            }
            return seen.connections === connections ? at : null
          }
          // One the agent itself says needs signing in again counts as refused, from when it first said so, until it doesn't.
          const now = new Date(yield* Clock.currentTimeMillis).toISOString()
          const needs = (id: string, says: boolean): string | null => {
            const key = `${of.id}\u0000${id}`
            if (!says) {
              needing.delete(key)
              return null
            }
            const since = needing.get(key) ?? now
            needing.set(key, since)
            return since
          }
          const rows = listed.map((each) => {
            const needed = needs(each.id, each.needsSignIn === true)
            return {
              id: each.id,
              name: each.name,
              refusedAt: refusedAt(each.id) ?? needed,
              ...(each.pays === undefined ? {} : { pays: each.pays }),
            }
          })
          // One refused whose sign-in is gone from the listing is still one to sign in to, by the name the person knows.
          const gone = [...latest.keys()].filter((id) => !listed.some((each) => each.id === id))
          return [
            ...rows,
            ...gone.flatMap((id) =>
              refusedAt(id) === null ? [] : [{ id, name: spec.name?.(id) ?? id, refusedAt: latest.get(id) ?? null }],
            ),
          ]
        })
      /** Each of the agent's accounts, checked; none where its accounts can't be read. */
      const checks = (agentId: string, recheck = false) =>
        accounts.of(agentId).pipe(
          Effect.flatMap((list) => Effect.forEach(list, (each) => account(each, recheck), { concurrency: 'unbounded' })),
          Effect.catch((_: SqlError.SqlError) => Effect.succeed<ReadonlyArray<SignInCheck>>([])),
        )
      return SignIns.of({
        // An agent left with no account, as when the person removed its last, is signed out: nothing of it can run. One whose
        // accounts can't be read says nothing more than that it isn't known.
        of: (agentId, recheck = false) =>
          Effect.gen(function* () {
            const list = yield* Effect.option(accounts.of(agentId))
            if (Option.isSome(list) && list.value.length === 0) return 'signed_out' as const
            return anyOf((yield* checks(agentId, recheck)).map((check) => check.status))
          }),
        account,
        cached: (of) =>
          Effect.sync(() => {
            const state = checking.get(of.agentId)
            return state !== undefined && agents.list.includes(state.entry) ? state.known.get(of.id)?.check : undefined
          }),
        forget: (agentId) => Effect.sync(() => void checking.delete(agentId)),
        providers,
        signedIn: arrived.listen,
      })
    }),
  )
}
