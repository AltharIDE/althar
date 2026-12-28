import { leftOf, stopsWork, type UsageWindow } from '@althar/provider-adapters'
import { Ids, newId } from '@althar/domain'
import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { timestamp } from '../../store/records/records'

/*
 * The quotas known to have run out (docs/architecture/03, Usage limits), from what the record keeps of it, so they are the
 * same for every project of the workspace and after a restart. What runs out is a quota, not an agent: an account's, or one
 * provider's within it where the agent reaches several (OpenCode), or that of the models with a limit of their own (Opus's
 * week), and on a worker, that worker's, which uses its own sign-in.
 *
 * A quota is out from the turn that reached its limit until its reset, or until it is seen to work again: a turn sent on it
 * after that completed, or a reading taken after has room. Nothing known says neither: a reading that is missing, failed or
 * old never clears it. Two agents signed in to one subscription are two quotas here, as Althar can't tell they are one
 * without reading whose sign-in each is; the second is found out at its own first limit.
 *
 * Where no reset is known, two things differ. What waits for the quota tries it again now and then, each pause longer than
 * the last (`triedAgainAt`), as nothing else may ever show that it is back. New work isn't placed on it meanwhile
 * (`endsAt`), so a team is never gathered on a quota that only may be back.
 */

/** How long what waits for a quota with no known reset waits before each try, the last from then on. */
export const RECHECKS = [1, 2, 4, 8, 16, 24].map((hours) => Duration.hours(hours))

/**
 * How long no new work goes to a quota whose reset isn't known and that nothing showed to work: past a five-hour or weekly
 * window. A monthly one costs a turn that fails at once each week, which marks it out again.
 */
export const UNKNOWN_ENDS = Duration.days(7)

/** Statuses from before this say nothing now: longer than any plan's window. */
const KEPT = Duration.days(40)

/** A quota that is out. */
export interface QuotaBlock {
  /** The provider within the agent whose quota it is; null for the whole account's. */
  readonly provider: string | null
  /** The models it limits, as the plan's window names them; null for all. */
  readonly pool: string | null
  /** The worker it ran out on; null for this computer's sign-in. */
  readonly workerId: string | null
  /** When its limit was last reached. */
  readonly since: string
  /** When it resets; null where nothing said. */
  readonly resetsAt: string | null
  /** When what waits for it goes on: its reset, or the next try where none is known. */
  readonly triedAgainAt: string
  /** Until when no new work is placed on it: its reset, or `UNKNOWN_ENDS` where none is known. */
  readonly endsAt: string
  /** A turn was refused for it, where false says only that a reading showed nothing left: what waits isn't held for that. */
  readonly refused: boolean
}

export interface QuotaFact {
  readonly provider: string | null
  readonly pool: string | null
  readonly workerId: string | null
  readonly resetsAt: string | null
  readonly refused: boolean
  readonly observedAt: string
}

/** What work would run on: a model, by its id or its id and name, and a worker. */
export interface QuotaUse {
  readonly model?: string | null
  readonly workerId?: string | null
}

export type ProviderOf = (model: string) => string | undefined

export const inPool = (pool: string, model: string) => model.toLowerCase().includes(pool.toLowerCase())

const uses = (quota: Pick<QuotaBlock, 'provider' | 'pool'>, model: string, providerOf: ProviderOf) =>
  (quota.provider === null || providerOf(model) === quota.provider) && (quota.pool === null || inPool(quota.pool, model))

/**
 * Whether the block stops work on the model there. One on this computer's sign-in counts on a worker too, as the same
 * subscription is most often signed in there; one on a worker counts only on it.
 */
export const blocksUse = (
  block: Pick<QuotaBlock, 'provider' | 'pool' | 'workerId'>,
  use: { readonly model: string; readonly workerId?: string | null },
  providerOf: ProviderOf,
) => (block.workerId === null || block.workerId === (use.workerId ?? null)) && uses(block, use.model, providerOf)

const after = (iso: string, pause: Duration.Duration) => new Date(Date.parse(iso) + Duration.toMillis(pause)).toISOString()

/** One quota's block from what was seen of it, in order, since it last worked; none where there is nothing, or its reset is over. */
export const blockOf = (seen: ReadonlyArray<QuotaFact>, now: number): QuotaBlock | undefined => {
  let resetsAt: string | null = null
  let tries = -1
  let due = ''
  for (const one of seen) {
    // A refusal that names no reset takes back none that is known and still to come.
    resetsAt = one.resetsAt ?? (resetsAt !== null && Date.parse(resetsAt) > Date.parse(one.observedAt) ? resetsAt : null)
    if (resetsAt !== null) tries = -1
    // Several turns refused before the next try is due are one time it ran out.
    else if (tries < 0 || Date.parse(one.observedAt) >= Date.parse(due)) {
      tries += 1
      due = after(one.observedAt, RECHECKS[Math.min(tries, RECHECKS.length - 1)] ?? Duration.hours(24))
    }
  }
  const last = seen.at(-1)
  if (last === undefined) return undefined
  const endsAt = resetsAt ?? after(last.observedAt, UNKNOWN_ENDS)
  if (Date.parse(endsAt) <= now) return undefined
  return {
    provider: last.provider,
    pool: last.pool,
    workerId: last.workerId,
    since: last.observedAt,
    resetsAt,
    triedAgainAt: resetsAt ?? due,
    endsAt,
    refused: seen.some((one) => one.refused),
  }
}

/** An account's reading, as PlanUsage keeps it. */
export interface QuotaReading {
  readonly windows: ReadonlyArray<UsageWindow & { readonly observedAt?: string }>
  readonly observedAt: string
}

/** The windows of a reading that limit what the quota does, of those work stops at. */
const windowsOn = (reading: QuotaReading, quota: Pick<QuotaBlock, 'provider' | 'pool'>, read: (provider: string) => boolean) =>
  quota.provider !== null && !read(quota.provider)
    ? []
    : reading.windows.filter(
        (window) =>
          stopsWork(window) &&
          (window.model === undefined || quota.pool === null || inPool(window.model, quota.pool) || inPool(quota.pool, window.model)),
      )

/** When every window with nothing left that stops all of a plan's models resets; null where none says, or none is used up. */
export const resetIn = (reading: QuotaReading, since: string): string | null =>
  reading.windows
    .filter((window) => window.model === undefined && stopsWork(window) && leftOf(window) <= 0)
    .flatMap((window) => (window.resetsAt !== undefined && Date.parse(window.resetsAt) > Date.parse(since) ? [window.resetsAt] : []))
    .toSorted((a, b) => Date.parse(b) - Date.parse(a))[0] ?? null

/**
 * Whether a reading shows the quota has room again: every window that limits it (not past its reset) was read after it ran
 * out, and has some left. One still full keeps it out, and one read before says nothing of whether it still holds.
 */
const hasRoom = (reading: QuotaReading, block: QuotaBlock, read: (provider: string) => boolean, now: number) => {
  const counted = windowsOn(reading, block, read).filter((window) => window.resetsAt === undefined || Date.parse(window.resetsAt) > now)
  return (
    counted.length > 0 &&
    counted.every((window) => Date.parse(window.observedAt ?? reading.observedAt) > Date.parse(block.since) && leftOf(window) > 0)
  )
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
 * not known counts for the whole account. The reading of the plan says the reset its refusal left out. On a worker, whose
 * sign-in is its own, a reading of this computer's says a reset only where it is used up as well, as one subscription is.
 */
export const quotaRanOut = (input: {
  readonly sessionId: string
  readonly accountId: string
  readonly resetsAt: string | undefined
  readonly now: number
  readonly providerOf: ProviderOf
  readonly reads: (provider: string) => boolean
}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [on] = yield* sql<{ model: string | null; workerId: string | null }>`
      SELECT coalesce((SELECT d.model FROM turn_deliveries d WHERE d.provider_session_id = s.id
        ORDER BY d.requested_at DESC, d.rowid DESC LIMIT 1), s.model) AS model, s.worker_id
      FROM provider_sessions s WHERE s.id = ${input.sessionId}`
    const model = on?.model ?? null
    const provider = model === null ? null : (input.providerOf(model) ?? null)
    const kept = provider === null || input.reads(provider) ? yield* readingOf(input.accountId) : undefined
    const own = poolOf(kept, model, input.resetsAt, input.now)
    const resetsAt = input.resetsAt ?? own?.resetsAt ?? (kept === undefined ? null : resetIn(kept, new Date(input.now).toISOString()))
    return { provider, pool: own?.pool ?? null, workerId: on?.workerId ?? null, resetsAt }
  })

/** Keeps that a quota ran out, on the account's sign-in: answers its status's id. */
export const keepRanOut = (input: {
  readonly agentId: string
  readonly agentName: string
  readonly accountId: string
  readonly quota: Pick<QuotaFact, 'provider' | 'pool' | 'workerId' | 'resetsAt' | 'refused'>
}) =>
  Effect.gen(function* () {
    const { accountId, quota } = input
    const sql = yield* SqlClient.SqlClient
    const observedAt = yield* timestamp
    const [known] = yield* sql<{ id: string }>`SELECT id FROM principals WHERE account_id = ${accountId} ORDER BY observed_at DESC LIMIT 1`
    const principalId = known?.id ?? (yield* newId(Ids.principal))
    if (known === undefined)
      yield* sql`INSERT INTO principals (id, agent_id, account_id, device_id, subject_hint, auth_mode, observed_at)
        SELECT ${principalId}, ${input.agentId}, id, device_id, ${`${input.agentName} sign-in`}, 'vendor_cli', ${observedAt}
        FROM agent_accounts WHERE id = ${accountId}`
    const id = yield* newId(Ids.accountStatus)
    yield* sql`INSERT INTO account_statuses ${sql.insert({
      id,
      principalId,
      state: 'limited',
      windows: JSON.stringify([{ kind: 'usage', ...(quota.resetsAt === null ? {} : { resetsAt: quota.resetsAt }) }]),
      source: quota.refused ? 'error' : 'side_channel',
      provider: quota.provider,
      pool: quota.pool,
      workerId: quota.workerId,
      observedAt,
    })}`
    return id
  })

/**
 * What a reading that is about to be forgotten showed used up, each pool of models with the last reset of its windows: kept
 * as quotas that ran out, so that a plan nothing reads any more isn't taken for one with room.
 */
export const usedUp = (reading: QuotaReading, now: number): ReadonlyArray<{ readonly pool: string | null; readonly resetsAt: string }> => {
  const found = new Map<string | null, string>()
  for (const window of reading.windows) {
    if (!stopsWork(window) || leftOf(window) > 0 || window.resetsAt === undefined || Date.parse(window.resetsAt) <= now) continue
    const pool = window.model ?? null
    const last = found.get(pool)
    if (last === undefined || Date.parse(last) < Date.parse(window.resetsAt)) found.set(pool, window.resetsAt)
  }
  return [...found].map(([pool, resetsAt]) => ({ pool, resetsAt }))
}

/** The account's quotas that are out now. */
export const quotaBlocks = (input: {
  readonly accountId: string
  readonly now: number
  readonly providerOf: ProviderOf
  /** Whether the account's reading is of the provider's quota. */
  readonly reads: (provider: string) => boolean
}) =>
  Effect.gen(function* () {
    const { accountId, now, providerOf } = input
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<Omit<QuotaFact, 'resetsAt' | 'refused'> & { windows: string; source: string }>`
      SELECT s.provider, s.pool, s.worker_id, s.windows, s.source, s.observed_at
      FROM account_statuses s JOIN principals p ON p.id = s.principal_id
      WHERE p.account_id = ${accountId} AND s.state = 'limited'
        AND s.observed_at > ${new Date(now - Duration.toMillis(KEPT)).toISOString()}
      ORDER BY s.observed_at, s.rowid`
    if (rows.length === 0) return []
    const reading = yield* readingOf(accountId)
    const facts = rows.map((row): QuotaFact => {
      const said = (JSON.parse(row.windows) as ReadonlyArray<{ readonly resetsAt?: string }>).find((one) => one.resetsAt !== undefined)
      // One kept before its reset was looked up as it was written, or whose reading came only later.
      const looked =
        said === undefined &&
        reading !== undefined &&
        row.pool === null &&
        row.workerId === null &&
        (row.provider === null || input.reads(row.provider))
          ? resetIn(reading, row.observedAt)
          : null
      const { provider, pool, workerId, observedAt } = row
      return { provider, pool, workerId, observedAt, refused: row.source === 'error', resetsAt: said?.resetsAt ?? looked }
    })
    // Sent after the first of them, not only ended after: a turn under way as the quota ran out says nothing of it.
    const worked = yield* sql<{ model: string | null; workerId: string | null; deliveredAt: string }>`
      SELECT coalesce(d.model, s.model) AS model, s.worker_id, max(d.delivered_at) AS delivered_at
      FROM provider_sessions s JOIN turn_deliveries d ON d.provider_session_id = s.id
      WHERE s.account_id = ${accountId} AND d.state = 'completed' AND d.delivered_at > ${facts[0]?.observedAt ?? ''}
      GROUP BY coalesce(d.model, s.model), s.worker_id`
    const quotas = new Map<string, Array<QuotaFact>>()
    for (const one of facts) {
      const showed = worked.some(
        (turn) =>
          turn.deliveredAt > one.observedAt &&
          turn.workerId === one.workerId &&
          (turn.model === null ? one.provider === null && one.pool === null : uses(one, turn.model, providerOf)),
      )
      if (showed) continue
      const key = JSON.stringify([one.provider, one.pool, one.workerId])
      const kept = quotas.get(key)
      if (kept === undefined) quotas.set(key, [one])
      else kept.push(one)
    }
    return [...quotas.values()].flatMap((seen) => {
      const block = blockOf(seen, now)
      if (block === undefined) return []
      // What this computer's sign-in has left says nothing of a worker's own.
      if (block.workerId === null && reading !== undefined && hasRoom(reading, block, input.reads, now)) return []
      return [block]
    })
  })
