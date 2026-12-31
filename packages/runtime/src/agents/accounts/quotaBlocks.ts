import { type AgentDefinition, leftOf, stopsWork, type UsageWindow } from '@althar/provider-adapters'
import { Ids, newId } from '@althar/domain'
import { Clock, Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { timestamp } from '../../store/records/records'

/*
 * The quotas known to have run out (docs/architecture/03, Usage limits), from what the record keeps of it, so they are the
 * same for every project of the workspace and after a restart. What runs out is a quota, not an agent: a subscription's, or one
 * provider's within an account where the agent reaches several (OpenCode), or that of the models with a limit of their own
 * (Opus's week).
 *
 * Whose it is goes by the sign-in it was seen on, a principal: every account on the same subscription shares it, where their
 * agents say which one they are on, and it follows the subscription as an account signs in again. Where nothing says, it is that
 * sign-in's alone: another that took its place, or a worker's own, ran out of nothing yet, and says so at its own first limit.
 * A worker has one sign-in for an agent, whichever of its accounts here the work is under, so what runs out there is out for all.
 *
 * A quota is out from the turn that reached its limit, or a reading with nothing left, until its reset, or until it is seen to
 * work again: a turn sent on it after that completed, or a reading taken after has room, which is kept as it is seen. Nothing
 * known says neither: a reading that is missing, failed or old never clears it.
 *
 * Where no reset is known it stays out until seen to work, and what may go on it meanwhile is a try of it, not the end of it.
 * What waits for it tries it now and then, each pause longer than the last (`triedAgainAt`), as nothing else may ever show that
 * it is back. New work isn't placed on it, but for one step at a time once that has shown nothing for a week (`tryAt`).
 */

/** How long what waits for a quota with no known reset waits before each try, the last from then on. */
export const RECHECKS = [1, 2, 4, 8, 16, 24].map((hours) => Duration.hours(hours))

/** How long after a quota with no known reset was last refused one new step may be placed on it, as a try: past a five-hour or weekly window. */
export const TRY_AFTER = Duration.days(7)

/** Longer than any plan's window: what was seen of a quota that long before the last of it says nothing more of it. */
const SUPERSEDED = Duration.days(40)

/** A quota that is out. */
export interface QuotaBlock {
  /** The provider within the agent whose quota it is; null for the whole account's. */
  readonly provider: string | null
  /** The models it limits, as the plan's window names them; null for all. */
  readonly pool: string | null
  /** The worker it ran out on; null for this computer's sign-in. */
  readonly workerId: string | null
  /** When it was last seen to be out. */
  readonly since: string
  /** When it resets; null where nothing said. */
  readonly resetsAt: string | null
  /** When what waits for it goes on: its reset, or the next try where none is known. */
  readonly triedAgainAt: string
  /** When one new step may be placed on it: its reset, or `TRY_AFTER` where none is known. The quota is out still. */
  readonly tryAt: string
  /** New work is on it now, as that try: no other goes there meanwhile. */
  readonly trying: boolean
  /** A turn was refused for it, where false says only that a reading showed nothing left. */
  readonly refused: boolean
}

export interface QuotaFact {
  readonly provider: string | null
  readonly pool: string | null
  readonly workerId: string | null
  readonly resetsAt: string | null
  readonly refused: boolean
  readonly observedAt: string
  /** The reset it is kept with; absent where it is only read, not kept. */
  readonly kept?: string | null
}

/** What work would run on: a model, by its id or its id and name, and a worker. */
export interface QuotaUse {
  readonly model?: string | null
  readonly workerId?: string | null
  /** Only what a turn was refused for: what the person sends to a session goes, though a reading shows nothing left. */
  readonly refused?: true
}

export type ProviderOf = (model: string) => string | undefined

/** How an agent's quotas are told apart: the provider a model goes through, and those its usage reading is of. */
export interface AgentQuotas {
  readonly providerOf: ProviderOf
  /** Whether the account's reading is of the provider's quota: OpenCode's is OpenCode Go's, and says nothing of its others. */
  readonly reads: (provider: string) => boolean
  /** Whose quotas its reading is of; null for the whole account's. */
  readonly read: ReadonlyArray<string | null>
}

export const quotasOf = (definition: AgentDefinition | undefined): AgentQuotas => {
  const providers = definition?.signIn.providers
  return {
    providerOf: (model) => providers?.of(model),
    reads: (provider) => providers?.plans?.includes(provider) ?? true,
    read: providers?.plans ?? [null],
  }
}

export const inPool = (pool: string, model: string) => model.toLowerCase().includes(pool.toLowerCase())

const uses = (quota: Pick<QuotaBlock, 'provider' | 'pool'>, model: string, providerOf: ProviderOf) =>
  (quota.provider === null || providerOf(model) === quota.provider) && (quota.pool === null || inPool(quota.pool, model))

/** Whether the block stops work on the model there: a worker uses a sign-in of its own, so neither's counts for the other. */
export const blocksUse = (
  block: Pick<QuotaBlock, 'provider' | 'pool' | 'workerId'>,
  use: { readonly model: string; readonly workerId?: string | null },
  providerOf: ProviderOf,
) => block.workerId === (use.workerId ?? null) && uses(block, use.model, providerOf)

const after = (iso: string, pause: Duration.Duration) => new Date(Date.parse(iso) + Duration.toMillis(pause)).toISOString()

/**
 * When a quota out until it is seen to work is looked at next: its reset, or where none is known, when new work may try it, and
 * from then on each day. That time ends nothing by itself, however long ago it ran out.
 */
export const lookedAtAgain = (block: Pick<QuotaBlock, 'resetsAt' | 'tryAt'>, now: number): string => {
  if (block.resetsAt !== null) return block.resetsAt
  const since = now - Date.parse(block.tryAt)
  return since < 0 ? block.tryAt : after(block.tryAt, Duration.days(Math.floor(since / Duration.toMillis(Duration.days(1))) + 1))
}

/** One quota's block from what was seen of it, in order, since it last worked; none where there is nothing, or its reset is over. */
export const blockOf = (seen: ReadonlyArray<QuotaFact>, now: number): Omit<QuotaBlock, 'trying'> | undefined => {
  let resetsAt: string | null = null
  let tries = -1
  let due = ''
  let refused = false
  for (const one of seen) {
    // It reset meanwhile, so this is another time it ran out.
    if (resetsAt !== null && Date.parse(resetsAt) <= Date.parse(one.observedAt)) refused = false
    refused ||= one.refused
    // A refusal that names no reset takes back none that is known and still to come.
    resetsAt = one.resetsAt ?? (resetsAt !== null && Date.parse(resetsAt) > Date.parse(one.observedAt) ? resetsAt : null)
    if (resetsAt !== null) tries = -1
    // Several turns refused before the next try is due are one time it ran out, and a reading of it is no try.
    else if (tries < 0 || (one.refused && Date.parse(one.observedAt) >= Date.parse(due))) {
      tries += 1
      due = after(one.observedAt, RECHECKS[Math.min(tries, RECHECKS.length - 1)] ?? Duration.hours(24))
    }
  }
  const last = seen.at(-1)
  if (last === undefined) return undefined
  if (resetsAt !== null && Date.parse(resetsAt) <= now) return undefined
  return {
    provider: last.provider,
    pool: last.pool,
    workerId: last.workerId,
    since: last.observedAt,
    resetsAt,
    triedAgainAt: resetsAt ?? due,
    tryAt: resetsAt ?? after(last.observedAt, TRY_AFTER),
    refused,
  }
}

/** An account's reading, as PlanUsage keeps it. */
export interface QuotaReading {
  readonly windows: ReadonlyArray<UsageWindow & { readonly observedAt?: string }>
  readonly observedAt: string
}

/** The windows of a reading that limit what the quota does, of those work stops at. */
const windowsOn = (reading: QuotaReading, { provider, pool }: Pick<QuotaBlock, 'provider' | 'pool'>, read: (provider: string) => boolean) =>
  provider !== null && !read(provider)
    ? []
    : reading.windows.filter(
        (window) =>
          stopsWork(window) && (window.model === undefined || pool === null || inPool(window.model, pool) || inPool(pool, window.model)),
      )

/** When every window with nothing left that stops all of a plan's models resets; null where none says, or none is used up. */
export const resetIn = (reading: QuotaReading, since: string): string | null =>
  reading.windows
    .filter((window) => window.model === undefined && stopsWork(window) && leftOf(window) <= 0)
    .flatMap((window) => (window.resetsAt !== undefined && Date.parse(window.resetsAt) > Date.parse(since) ? [window.resetsAt] : []))
    .toSorted((a, b) => Date.parse(b) - Date.parse(a))[0] ?? null

/**
 * Whether a reading shows the quota has room again: every window that limits it (not past its reset) was read after it ran
 * out, and has some left. One still full keeps it out, and one read before says nothing of whether it still holds. Where only a
 * reading said it ran out, one of the same moment is as good.
 */
const hasRoom = (
  reading: QuotaReading,
  block: Pick<QuotaBlock, 'provider' | 'pool' | 'since' | 'refused'>,
  read: (provider: string) => boolean,
  now: number,
) => {
  const counted = windowsOn(reading, block, read).filter((window) => window.resetsAt === undefined || Date.parse(window.resetsAt) > now)
  const since = Date.parse(block.since)
  const later = (at: number) => (block.refused ? at > since : at >= since)
  return counted.length > 0 && counted.every((window) => later(Date.parse(window.observedAt ?? reading.observedAt)) && leftOf(window) > 0)
}

/** Whose quota a turn that reached its limit was on: the models with a limit of their own where the reading shows only that one used up. */
export const poolOf = (reading: QuotaReading | undefined, model: string | null, resetsAt: string | undefined, now: number) => {
  if (reading === undefined || model === null) return null
  const going = reading.windows.filter(
    (window) => stopsWork(window) && (window.resetsAt === undefined || Date.parse(window.resetsAt) > now) && leftOf(window) <= 0,
  )
  if (going.some((window) => window.model === undefined)) return null
  const own = going.find((window) => window.model !== undefined && inPool(window.model, model))
  if (own?.model === undefined) return null
  // The reset its refusal named is another window's: the plan's own ran out since the reading.
  const same = resetsAt === undefined || own.resetsAt === undefined || Math.abs(Date.parse(resetsAt) - Date.parse(own.resetsAt)) <= 60_000
  return same ? { pool: own.model, resetsAt: own.resetsAt ?? null } : null
}

/** An account's reading, as it was last kept; none where nothing is. */
export const readingOf = (accountId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ windows: string; observedAt: string }>`
      SELECT windows, observed_at FROM plan_usage_readings WHERE account_id = ${accountId}`
    return row === undefined
      ? undefined
      : ({ windows: JSON.parse(row.windows) as QuotaReading['windows'], observedAt: row.observedAt } satisfies QuotaReading)
  })

/** What a session's work runs on: the model it is on now, and its worker. */
export const sessionUse = (sessionId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ model: string | null; workerId: string | null }>`
      SELECT model, worker_id FROM provider_sessions WHERE id = ${sessionId}`
    return { model: row?.model ?? null, workerId: row?.workerId ?? null } satisfies QuotaUse
  })

/**
 * Whose quota a session's last turn ran out of, and when it resets, as the record keeps it. Its model says which provider's; one
 * not known counts for the whole account. The reading of the plan says the reset its refusal left out, but of this computer's
 * sign-in only: a worker's is its own.
 */
export const quotaRanOut = (input: {
  readonly sessionId: string
  readonly accountId: string
  readonly resetsAt: string | undefined
  readonly now: number
  readonly quotas: AgentQuotas
}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [on] = yield* sql<{ model: string | null; workerId: string | null }>`
      SELECT coalesce((SELECT d.model FROM turn_deliveries d WHERE d.provider_session_id = s.id
        ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1), s.model) AS model, s.worker_id
      FROM provider_sessions s WHERE s.id = ${input.sessionId}`
    const model = on?.model ?? null
    const provider = model === null ? null : (input.quotas.providerOf(model) ?? null)
    const here = (on?.workerId ?? null) === null && (provider === null || input.quotas.reads(provider))
    const kept = here ? yield* readingOf(input.accountId) : undefined
    const own = poolOf(kept, model, input.resetsAt, input.now)
    const resetsAt = input.resetsAt ?? own?.resetsAt ?? (kept === undefined ? null : resetIn(kept, new Date(input.now).toISOString()))
    return { provider, pool: own?.pool ?? null, workerId: on?.workerId ?? null, resetsAt }
  })

/** An account's agent, as its sign-in is kept. */
interface Whose {
  readonly agentId: string
  readonly agentName: string
  readonly accountId: string
}

/** The sign-in an account is on: the last one kept of it. */
const signInOf = (accountId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ id: string; subscription: string | null; signedInAt: string | null }>`
      SELECT id, subscription, signed_in_at FROM principals WHERE account_id = ${accountId} ORDER BY observed_at DESC, rowid DESC LIMIT 1`
    return last
  })

const keepSignIn = (whose: Whose, signIn: { readonly subscription: string | null; readonly signedInAt: string | null }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const id = yield* newId(Ids.principal)
    yield* sql`INSERT INTO principals (id, agent_id, account_id, device_id, subject_hint, auth_mode, observed_at, subscription, signed_in_at)
      SELECT ${id}, ${whose.agentId}, id, device_id, ${`${whose.agentName} sign-in`}, 'vendor_cli', ${yield* timestamp},
        ${signIn.subscription}, ${signIn.signedInAt}
      FROM agent_accounts WHERE id = ${whose.accountId}`
    return id
  })

const keepStatus = (
  whose: Whose,
  state: 'limited' | 'ok',
  quota: Pick<QuotaFact, 'provider' | 'pool' | 'workerId' | 'resetsAt' | 'refused'>,
  /** When it was seen, where that was before now, as a reading was. */
  seenAt?: string,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const principalId = (yield* signInOf(whose.accountId))?.id ?? (yield* keepSignIn(whose, { subscription: null, signedInAt: null }))
    const id = yield* newId(Ids.accountStatus)
    yield* sql`INSERT INTO account_statuses ${sql.insert({
      id,
      principalId,
      state,
      windows: JSON.stringify([{ kind: 'usage', ...(quota.resetsAt === null ? {} : { resetsAt: quota.resetsAt }) }]),
      source: quota.refused ? 'error' : 'side_channel',
      provider: quota.provider,
      pool: quota.pool,
      workerId: quota.workerId,
      observedAt: seenAt ?? (yield* timestamp),
    })}`
    return id
  })

/** Keeps that a quota ran out, on the account's sign-in: answers its status's id. */
export const keepRanOut = (input: Whose & { readonly quota: Pick<QuotaFact, 'provider' | 'pool' | 'workerId' | 'resetsAt' | 'refused'> }) =>
  keepStatus(input, 'limited', input.quota)

/** What a reading shows used up, each pool of models with the last reset of its windows, null where one of them gives none. */
export const usedUp = (
  reading: QuotaReading,
  now: number,
): ReadonlyArray<{ readonly pool: string | null; readonly resetsAt: string | null; readonly observedAt: string }> => {
  const found = new Map<string | null, { resetsAt: string | null; observedAt: string }>()
  for (const window of reading.windows) {
    if (!stopsWork(window) || leftOf(window) > 0 || (window.resetsAt !== undefined && Date.parse(window.resetsAt) <= now)) continue
    const pool = window.model ?? null
    const last = found.get(pool)
    const resetsAt = window.resetsAt ?? null
    const observedAt = window.observedAt ?? reading.observedAt
    if (last === undefined) found.set(pool, { resetsAt, observedAt })
    else
      found.set(pool, {
        resetsAt:
          last.resetsAt === null || resetsAt === null ? null : Date.parse(last.resetsAt) < Date.parse(resetsAt) ? resetsAt : last.resetsAt,
        observedAt: last.observedAt < observedAt ? observedAt : last.observedAt,
      })
  }
  return [...found].map(([pool, one]) => ({ pool, ...one }))
}

interface Asked {
  readonly accountId: string
  readonly now: number
  readonly quotas: AgentQuotas
}

const keyOf = (quota: Pick<QuotaFact, 'provider' | 'pool' | 'workerId'>) => JSON.stringify([quota.provider, quota.pool, quota.workerId])

/** What the record keeps of the account's quotas since each was last seen to be back, and since a turn on it last completed. */
const factsOf = ({ accountId, now, quotas }: Asked) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const signIn = yield* signInOf(accountId)
    const [began] = yield* sql<{ at: string; row: number }>`
      SELECT signed_in_at AS at, rowid AS row FROM principals WHERE account_id = ${accountId} AND signed_in_at IS NOT NULL
      ORDER BY rowid DESC LIMIT 1`
    const from = began?.at ?? ''
    const subscription = signIn?.subscription ?? null
    const reading = yield* readingOf(accountId)
    // Of this sign-in, or of any on the same subscription; a worker's own whichever account it was under. Another agent's
    // provider within it says nothing here, as each agent names its own. The last of each quota is read however old it is, as
    // only a reset or being seen to work ends it, with what was seen shortly before: older history is over with it.
    const rows = yield* sql<Omit<QuotaFact, 'resetsAt' | 'refused'> & { state: string; windows: string; source: string }>`
      SELECT state, provider, pool, worker_id, windows, source, observed_at FROM (
        SELECT s.state, s.provider, s.pool, s.worker_id, s.windows, s.source, s.observed_at, s.rowid AS row,
          max(s.observed_at) OVER (PARTITION BY s.provider, s.pool, s.worker_id) AS last
        FROM account_statuses s JOIN principals p ON p.id = s.principal_id
        WHERE s.state IN ('limited', 'ok') AND (
          (s.worker_id IS NOT NULL AND p.agent_id = (SELECT agent_id FROM agent_accounts WHERE id = ${accountId}))
          OR (p.account_id = ${accountId} AND s.worker_id IS NULL AND (p.rowid >= ${began?.row ?? 0} OR p.subscription = ${subscription}))
          OR (p.subscription = ${subscription} AND s.worker_id IS NULL AND s.provider IS NULL)))
      WHERE observed_at > strftime('%Y-%m-%dT%H:%M:%fZ', last, ${`-${Duration.toDays(SUPERSEDED)} days`})
      ORDER BY observed_at, row`
    const seen = new Map<string, Array<QuotaFact>>()
    for (const row of rows) {
      const key = keyOf(row)
      if (row.state === 'ok') {
        seen.delete(key)
        continue
      }
      const said = (JSON.parse(row.windows) as ReadonlyArray<{ readonly resetsAt?: string }>).find((one) => one.resetsAt !== undefined)
      // One kept before its reset was looked up as it was written, or whose reading came only later.
      const looked =
        said === undefined &&
        reading !== undefined &&
        row.pool === null &&
        row.workerId === null &&
        (row.provider === null || quotas.reads(row.provider))
          ? resetIn(reading, row.observedAt)
          : null
      const { provider, pool, workerId, observedAt } = row
      const kept = said?.resetsAt ?? null
      const fact = { provider, pool, workerId, observedAt, refused: row.source === 'error', resetsAt: kept ?? looked, kept }
      const before = seen.get(key)
      if (before === undefined) seen.set(key, [fact])
      else before.push(fact)
    }
    // A reading with nothing left says it as a refusal does, whether or not it was kept as it was read.
    if (reading !== undefined)
      for (const { pool, resetsAt, observedAt } of usedUp(reading, now))
        for (const provider of quotas.read) {
          const fact = { provider, pool, workerId: null, observedAt, refused: false, resetsAt }
          const key = keyOf(fact)
          // A turn refused since named its own reset, which goes before one read earlier for as long as it lasts.
          const named = (one: QuotaFact) => one.refused && one.resetsAt !== null && Date.parse(one.resetsAt) > now
          if (seen.get(key)?.some((one) => named(one) && one.observedAt >= observedAt)) continue
          seen.set(
            key,
            [...(seen.get(key) ?? []), fact].toSorted((a, b) => a.observedAt.localeCompare(b.observedAt)),
          )
        }
    // One whose last reset has passed is over, whatever worked since: no turn is read for it.
    for (const [key, facts] of seen) {
      const reset = facts.at(-1)?.resetsAt ?? null
      if (reset !== null && Date.parse(reset) <= now) seen.delete(key)
    }
    if (seen.size === 0) return { reading, seen, accounts: [accountId] }
    // The accounts on the same subscription now, whose turns show that it works too.
    const others =
      subscription === null
        ? []
        : yield* sql<{ accountId: string; from: string | null }>`
          SELECT p.account_id, p.signed_in_at AS "from" FROM principals p
          WHERE p.subscription = ${subscription} AND p.account_id IS NOT NULL AND p.account_id <> ${accountId}
            AND p.id = (SELECT l.id FROM principals l WHERE l.account_id = p.account_id ORDER BY l.observed_at DESC, l.rowid DESC LIMIT 1)`
    const since = new Map([[accountId, from], ...others.map((one) => [one.accountId, one.from ?? ''] as const)])
    // On this sign-in, or on another account's on the same subscription; a worker's own goes through every one here.
    const letGoWorked = (from: string) =>
      Effect.gen(function* () {
        // Sent after it ran out, not only ended after: a turn under way as it did says nothing of it.
        const worked = yield* sql<{ accountId: string; model: string | null; workerId: string | null; deliveredAt: string }>`
          SELECT s.account_id, coalesce(d.model, s.model) AS model, s.worker_id, max(d.delivered_at) AS delivered_at
          FROM provider_sessions s JOIN turn_deliveries d ON d.provider_session_id = s.id
          WHERE (${sql.in('s.account_id', [...since.keys()])}
              OR (s.worker_id IS NOT NULL AND s.agent_id = (SELECT agent_id FROM agent_accounts WHERE id = ${accountId})))
            AND d.state = 'completed' AND d.delivered_at > ${from}
          GROUP BY s.account_id, coalesce(d.model, s.model), s.worker_id`
        const here = (turn: (typeof worked)[number]) => turn.workerId !== null || turn.deliveredAt >= (since.get(turn.accountId) ?? '')
        for (const [key, facts] of seen) {
          const left = facts.filter(
            (one) =>
              !worked.some(
                (turn) =>
                  turn.deliveredAt > one.observedAt &&
                  turn.workerId === one.workerId &&
                  here(turn) &&
                  (turn.model === null ? one.provider === null && one.pool === null : uses(one, turn.model, quotas.providerOf)),
              ),
          )
          if (left.length === 0) seen.delete(key)
          else seen.set(key, left)
        }
      })
    const first = () => [...seen.values()].flat().reduce((least, one) => (one.observedAt < least ? one.observedAt : least), '~')
    // The latest turns settle nearly all of them: every turn since one ran out long ago is read only where those don't.
    const lately = new Date(now - Duration.toMillis(SUPERSEDED)).toISOString()
    const oldest = first()
    yield* letGoWorked(oldest < lately ? lately : oldest)
    if (oldest < lately && first() < lately) yield* letGoWorked(first())
    return { reading, seen, accounts: [...since.keys()] }
  })

/** Whether the reading shows it is back: only of this computer's sign-in, as what that has left says nothing of a worker's. */
const backBy = (reading: QuotaReading | undefined, block: Omit<QuotaBlock, 'trying'>, { now, quotas }: Asked) =>
  block.workerId === null && reading !== undefined && hasRoom(reading, block, quotas.reads, now)

/** The account's quotas that are out now. */
export const quotaBlocks = (asked: Asked) =>
  Effect.gen(function* () {
    const { reading, seen, accounts } = yield* factsOf(asked)
    const blocks = [...seen.values()].flatMap((facts) => {
      const block = blockOf(facts, asked.now)
      return block === undefined || backBy(reading, block, asked) ? [] : [block]
    })
    if (!blocks.some((block) => Date.parse(block.tryAt) <= asked.now))
      return blocks.map((block): QuotaBlock => ({ ...block, trying: false }))
    const sql = yield* SqlClient.SqlClient
    const live = yield* sql<{ model: string | null; workerId: string | null; startedAt: string }>`
      SELECT model, worker_id, started_at FROM provider_sessions
      WHERE state IN ('starting', 'active', 'waiting_approval') AND (${sql.in('account_id', accounts)}
        OR (worker_id IS NOT NULL AND agent_id = (SELECT agent_id FROM agent_accounts WHERE id = ${asked.accountId})))`
    return blocks.map((block): QuotaBlock => ({
      ...block,
      trying: live.some(
        (session) =>
          session.startedAt > block.since &&
          session.workerId === block.workerId &&
          (session.model === null || uses(block, session.model, asked.quotas.providerOf)),
      ),
    }))
  })

/**
 * Keeps what the account's reading shows of its quotas, as it is read: one that has room again, so that it stays back once the
 * reading is gone; and one with nothing left, so that it stays out.
 */
export const keepRead = (whose: Whose, asked: Asked) =>
  Effect.gen(function* () {
    const { reading, seen } = yield* factsOf(asked)
    if (reading === undefined) return
    for (const facts of seen.values()) {
      const block = blockOf(facts, asked.now)
      if (block !== undefined && backBy(reading, block, asked)) yield* keepStatus(whose, 'ok', { ...block, resetsAt: null, refused: false })
    }
    for (const { pool, resetsAt, observedAt } of usedUp(reading, asked.now))
      for (const provider of asked.quotas.read) {
        const last = seen.get(keyOf({ provider, pool, workerId: null }))?.findLast((one) => one.kept !== undefined)?.kept
        // Kept already, to the same reset, or to one still to come as this was read: each reading of it needn't be kept again.
        const stands = (kept: string | null) =>
          resetsAt === null
            ? kept === null || Date.parse(kept) > Date.parse(observedAt)
            : kept !== null && Math.abs(Date.parse(kept) - Date.parse(resetsAt)) <= 60_000
        if (last !== undefined && stands(last)) continue
        yield* keepStatus(whose, 'limited', { provider, pool, workerId: null, resetsAt, refused: false }, observedAt)
      }
  })

/** The quotas last kept as out on the account's sign-in, not since as back. */
const keptOpen = (accountId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ state: string; provider: string | null; pool: string | null; workerId: string | null }>`
      SELECT state, provider, pool, worker_id FROM account_statuses
      WHERE principal_id = ${(yield* signInOf(accountId))?.id ?? ''} ORDER BY observed_at, rowid`
    const open = new Map<string, Pick<QuotaFact, 'provider' | 'pool' | 'workerId'>>()
    for (const { state, ...quota } of rows) {
      if (state === 'limited') open.set(keyOf(quota), quota)
      else open.delete(keyOf(quota))
    }
    return open
  })

/** Another sign-in takes the account: what the last one's reading showed, and was seen to have back, is kept with it, and its reading goes. */
const nextSignIn = (whose: Whose, asked: Asked, subscription: string | null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* keepRead(whose, asked)
    const open = new Set((yield* quotaBlocks(asked)).map(keyOf))
    for (const [key, quota] of yield* keptOpen(asked.accountId))
      if (!open.has(key)) yield* keepStatus(whose, 'ok', { ...quota, resetsAt: null, refused: false })
    yield* sql`DELETE FROM plan_usage_readings WHERE account_id = ${asked.accountId}`
    yield* keepSignIn(whose, { subscription, signedInAt: yield* timestamp })
  })

/**
 * The account signed out, or in again: another sign-in takes the place of the one before, unless both are known to be on the same
 * subscription, which is out still if it was.
 */
export const signedInAgain = (whose: Whose, asked: Asked, subscription: string | undefined) =>
  Effect.gen(function* () {
    const last = yield* signInOf(asked.accountId)
    if (subscription !== undefined && last?.subscription === subscription) return
    yield* nextSignIn(whose, asked, subscription ?? null)
  })

/**
 * What a check of the account's sign-in said of whose it is: the subscription it is on, where its agent says, which is another
 * sign-in if it isn't the one before's; and the providers within the agent signed in to anew, whose quotas alone are another's.
 */
export const signInSeen = (
  whose: Whose,
  asked: Asked,
  said: { readonly subscription: string | undefined; readonly providers: ReadonlyArray<string> },
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { subscription } = said
    if (subscription !== undefined) {
      const last = yield* signInOf(asked.accountId)
      if (last === undefined) yield* keepSignIn(whose, { subscription, signedInAt: null })
      else if (last.subscription === null) yield* sql`UPDATE principals SET subscription = ${subscription} WHERE id = ${last.id}`
      else if (last.subscription !== subscription) yield* nextSignIn(whose, asked, subscription)
    }
    const { providers } = said
    if (providers.length === 0) return
    if (providers.some((provider) => asked.quotas.read.includes(provider)))
      yield* sql`DELETE FROM plan_usage_readings WHERE account_id = ${asked.accountId}`
    for (const quota of (yield* keptOpen(asked.accountId)).values())
      if (quota.workerId === null && quota.provider !== null && providers.includes(quota.provider))
        yield* keepStatus(whose, 'ok', { ...quota, resetsAt: null, refused: false })
  })

/** The account and its agent now, as the ledger is asked of them. */
export const askedOf = (accountId: string, definition: AgentDefinition | undefined): Effect.Effect<Asked> =>
  Effect.map(Clock.currentTimeMillis, (now) => ({ accountId, now, quotas: quotasOf(definition) }))
