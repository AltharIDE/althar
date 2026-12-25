import { appendFileSync } from 'node:fs'

import { type ActorId, type AggregateType, canTransition, type CommandId, type Lifecycle, now, type ProjectId } from '@althar/domain'
import { Ledger, type RevisionConflict, type RevisionedTable, RowNotFound } from '@althar/persistence-sqlite'
import { Cause, Context, Effect } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'

/*
 * The small write helpers every module shares. A changed row gets its next
 * revision; a row's state moves along its lifecycle; a fact goes to the
 * record with that revision.
 */

/**
 * Changes a row and moves its revision on, in one statement: what changed
 * and its next revision are written together, so nothing can come between
 * them, and an agent's every edit costs the store one write, not three.
 * Returns the new revision. Its failures still name a revision conflict, as
 * its callers were written against the read and move it replaces; one
 * statement never meets one.
 */
export const change: (
  table: RevisionedTable,
  id: string,
  set: Readonly<Record<string, unknown>>,
) => Effect.Effect<number, SqlError.SqlError | RowNotFound | RevisionConflict, SqlClient.SqlClient> = Effect.fn('change')(function* (
  table: RevisionedTable,
  id: string,
  set: Readonly<Record<string, unknown>>,
) {
  const sql = yield* SqlClient.SqlClient
  const moved = Object.keys(set).length === 0 ? sql`revision = revision + 1` : sql`${sql.update(set)}, revision = revision + 1`
  const [row] = yield* sql<{ revision: number }>`UPDATE ${sql(table)} SET ${moved} WHERE id = ${id} RETURNING revision`
  if (row === undefined) return yield* new RowNotFound({ table, id })
  return row.revision
})

/** A move of a row's state along its lifecycle (`move`). */
export interface Move<S extends string> {
  /** Where it may move from: a row that stands anywhere else is left as it is. Left out, from wherever it stands. */
  readonly from?: S | ReadonlyArray<S>
  readonly to: S
  /** What else changes with its state, never the state itself. */
  readonly set?: Readonly<Record<string, unknown>> & { readonly state?: never }
  /** Whose move it is, said with an edge its lifecycle forbids: the module and function that make it, as `Runs.started`. */
  readonly by: string
}

/**
 * Whether `move` refuses an edge its lifecycle forbids: under the tests, as
 * their setup says (`ALTHAR_REFUSE_FORBIDDEN_MOVES`), and the desktop app's
 * end-to-end runs, as their launch says, so a move nobody drew fails the test
 * that makes it rather than drifting from the lifecycle;
 * never in a release, which a packaged app starts its runtime as (`release`,
 * whatever the environment says), where it is said in the log and made all
 * the same, so an edge nobody foresaw never breaks the person's work.
 */
export const RefuseForbidden = Context.Reference<boolean>('@althar/runtime/records/RefuseForbidden', {
  defaultValue: () => process.env.ALTHAR_REFUSE_FORBIDDEN_MOVES === '1',
})

/** A move `move` refused under the tests: a defect no catch keeps to itself (`refusedOr`). */
export class ForbiddenMove extends Error {}

/**
 * Where the tests' setup hears each move refused, however it was caught and on whatever fiber, and fails the test that
 * made one (`@althar/testing`'s setup.ts): a list it puts on the global under this name. Nothing else keeps one.
 */
const HEARD = Symbol.for('althar.refusedMoves')

/**
 * Tells the tests' setup of a move refused, where it listens; and an app's end-to-end run, which starts its runtime
 * refusing as the tests' setup does, in the file it names (`ALTHAR_REFUSED_MOVES`), read as the app closes to fail the
 * spec that made one (apps/desktop/e2e/support.ts). A release refuses none, so writes none.
 */
const heard = (refused: ForbiddenMove) => {
  const listening = (globalThis as { [HEARD]?: Array<string> })[HEARD]
  listening?.push(refused.message)
  const file = process.env.ALTHAR_REFUSED_MOVES
  if (file === undefined || file === '') return
  try {
    appendFileSync(file, `${refused.message.replaceAll('\n', ' ')}\n`)
  } catch {
    // A workspace already taken away as its app closes: the refusal still dies where the move was made, which fails the spec.
  }
}

/** Dies again with a move refused under the tests the cause holds, so a catch lets it through; else nothing. */
export const letRefusalThrough = (cause: Cause.Cause<unknown>): Effect.Effect<void> => refusedOr(cause, Effect.void)

/**
 * `otherwise`, where a catch keeps a failure to itself, unless the cause
 * holds a move `move` refused under the tests: that dies again, so the test
 * fails where the move was made rather than with a warning and a rollback a
 * release wouldn't make. A release refuses none.
 */
export const refusedOr = <A, E, R>(cause: Cause.Cause<unknown>, otherwise: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> => {
  const refused = cause.reasons.filter(Cause.isDieReason).find((reason) => reason.defect instanceof ForbiddenMove)
  return refused === undefined ? otherwise : Effect.die(refused.defect)
}

/**
 * Moves a row's state from where `from` says to `to`, with what else `set`
 * changes and its next revision, in one statement: nothing comes between
 * where it stood and its move, so of two moves from one state only one is
 * made: every state with a lifecycle in the store moves through this, each
 * by its own module; the worker ledger's move their own way, in statements
 * it prepares (api/workerWorkspace/ledgerStates.ts).
 * Each edge is checked against the row's lifecycle, from `@althar/domain`;
 * staying where it stands is none. One the lifecycle forbids fails as a
 * defect under the tests, and nothing moves (`RefuseForbidden`); in a
 * release it is said in the log as an error, with where the row stood and
 * whose move it was, and made all the same (docs/plans/refactor.md, 2.3).
 * Only that costs a read, in a transaction with the move. Its new revision,
 * or none where the row stood elsewhere or isn't there.
 */
export const move = <S extends string>(
  lifecycle: Lifecycle<S>,
  table: RevisionedTable,
  id: string,
  edge: Move<S>,
): Effect.Effect<number | undefined, SqlError.SqlError, SqlClient.SqlClient> =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const named: ReadonlyArray<string> | undefined = typeof edge.from === 'string' ? [edge.from] : edge.from
    // A state the lifecycle doesn't know, as one a newer release wrote, has no edge it draws.
    const drawn = (from: string) =>
      from === edge.to || (Object.hasOwn(lifecycle.edges, from) && canTransition(lifecycle, from as S, edge.to))
    const write = (from: ReadonlyArray<string>) =>
      from.length === 0
        ? Effect.succeed(undefined)
        : Effect.map(
            sql<{ revision: number }>`
              UPDATE ${sql(table)} SET ${sql.update({ ...edge.set, state: edge.to })}, revision = revision + 1
              WHERE id = ${id} AND state IN ${sql.in(from)} RETURNING revision`,
            ([row]) => row?.revision,
          )
    const moved = yield* write((named ?? Object.keys(lifecycle.edges)).filter(drawn))
    if (moved !== undefined || named?.every(drawn) === true) return moved
    // It stood where no edge the lifecycle draws starts, or elsewhere than `from`, or isn't there: where it stands says which.
    return yield* sql.withTransaction(
      Effect.gen(function* () {
        const [row] = yield* sql<{ state: string }>`SELECT state FROM ${sql(table)} WHERE id = ${id}`
        if (row === undefined || (named !== undefined && !named.includes(row.state))) return undefined
        const revision = yield* write([row.state])
        // Said once it is made: a move the store refuses (a check, say) fails as it did, and says nothing of an edge.
        if (drawn(row.state)) return revision
        // Refused, the transaction takes the move back.
        yield* forbidden(
          `${an(lifecycle)} may not move from ${row.state} to ${edge.to}, which its lifecycle doesn't draw: by ${edge.by} (${id})`,
          `${an(lifecycle)} moved along an edge its lifecycle forbids`,
          { id, from: row.state, to: edge.to, by: edge.by },
        )
        return revision
      }),
    )
  }).pipe(Effect.withSpan('move'))

/** A lifecycle's name, with its article, to begin a sentence. */
const an = (lifecycle: Lifecycle<string>) => `${/^[aeiou]/.test(lifecycle.name) ? 'An' : 'A'} ${lifecycle.name}`

/**
 * What its lifecycle forbids, under the tests a defect that names it and dies, told to their setup however it is then
 * caught; in a release, said in the log as an error, with `said`, for its caller to make all the same.
 */
const forbidden = (refusal: string, logged: string, said: Readonly<Record<string, unknown>>) =>
  Effect.gen(function* () {
    if (yield* RefuseForbidden) {
      const refused = new ForbiddenMove(refusal)
      yield* Effect.sync(() => heard(refused))
      return yield* Effect.die(refused)
    }
    yield* Effect.logError(logged).pipe(Effect.annotateLogs(said))
  })

/**
 * Makes a row in `state`, one its lifecycle says its rows start in, with what else `columns` holds, at its first
 * revision. One made in a state it doesn't start in fails under the tests, as a move its lifecycle forbids does, and
 * nothing is made (`RefuseForbidden`); in a release it is said in the log as an error, with whose it was, and made all
 * the same. `by` names it for the log: the module and function that make it.
 */
export const make = <S extends string>(
  lifecycle: Lifecycle<S>,
  table: RevisionedTable,
  row: {
    readonly state: S
    readonly columns: Readonly<Record<string, unknown>> & { readonly state?: never }
    readonly by: string
  },
): Effect.Effect<void, SqlError.SqlError, SqlClient.SqlClient> =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    if (!lifecycle.starts.includes(row.state))
      yield* forbidden(
        `${an(lifecycle)} may not be made ${row.state}, where its lifecycle doesn't start: by ${row.by}`,
        `${an(lifecycle)} was made where its lifecycle doesn't start`,
        { table, state: row.state, by: row.by },
      )
    yield* sql`INSERT INTO ${sql(table)} ${sql.insert({ ...row.columns, state: row.state })}`
  }).pipe(Effect.withSpan('make'))

export interface Fact {
  readonly projectId?: ProjectId | null
  readonly aggregateType: AggregateType
  readonly aggregateId: string
  readonly revision: number
  readonly type: string
  readonly payload?: unknown
  readonly actorId: ActorId
  readonly commandId?: CommandId
}

/** Adds a fact to the record, which also tells clients the aggregate changed. */
export const fact = (input: Fact) =>
  Effect.gen(function* () {
    const ledger = yield* Ledger
    return yield* ledger.record({
      ...(input.projectId === undefined || input.projectId === null ? {} : { projectId: input.projectId }),
      aggregateType: input.aggregateType,
      aggregateId: input.aggregateId,
      aggregateRevision: input.revision,
      type: input.type,
      payload: input.payload ?? {},
      actorId: input.actorId,
      ...(input.commandId === undefined ? {} : { commandId: input.commandId }),
    })
  })

/** The current time, for a column. */
export const timestamp = now
