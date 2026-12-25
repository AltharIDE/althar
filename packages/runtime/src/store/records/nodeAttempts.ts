import { type NodeAttemptState, nodeAttemptLifecycle, type ProjectId } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { type By, Refusals, WORKSPACE } from './generations'
import { change, make, type Move, move, timestamp } from './records'

/*
 * A node attempt's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): each move goes from where the attempt stands, through `move`, checked
 * against its lifecycle in `@althar/domain` (docs/architecture/05, "Node attempt
 * lifecycle"). One the lifecycle forbids fails under the tests, and in a release
 * is said in the log, with whose move it was, and made all the same.
 *
 * It is the fence too (docs/architecture/02, "Controller generation and
 * fencing"): every move says under which controller generation of its run it
 * is made (`under`), and one from a generation older than the run's is
 * refused here, for every caller, and kept as an observation (`moved`).
 */

/** A new attempt at a node, admitted, as every attempt starts: never `ready`, which the lifecycle draws for none yet. */
export const admitAttempt = (attempt: {
  readonly id: string
  readonly projectId: ProjectId
  readonly nodeId: string
  readonly attemptNumber: number
  readonly runAttemptId: string
  /** The controller generation of the run attempt that admits it (`RunRow.generation`). */
  readonly generation: number
  readonly input: string
  readonly admittedAt: string
}) =>
  make(nodeAttemptLifecycle, 'node_attempts', {
    state: 'admitted',
    columns: {
      id: attempt.id,
      projectId: attempt.projectId,
      nodeId: attempt.nodeId,
      attemptNumber: attempt.attemptNumber,
      runAttemptId: attempt.runAttemptId,
      controllerGeneration: attempt.generation,
      input: attempt.input,
      admittedAt: attempt.admittedAt,
    },
    by: 'admitAttempt',
  })

/** A move of an attempt's state, and under whose authority it is made. */
export type AttemptMove = Move<NodeAttemptState> & {
  /**
   * Under which controller generation of the attempt's run the move is made: the generation its controller read the
   * run at (`RunRow.generation`), refused once the run has a later one; or `WORKSPACE`, for what the workspace does
   * itself on the person's word or its own rules, a stop, a removal, a plan's change, which no generation controls.
   */
  readonly under: By
}

/** A move refused for its generation: its attempt is no longer its controller's to move, so it fails as one that isn't there. */
export class StaleGeneration extends RowNotFound {
  readonly generation: number
  readonly current: number
  constructor(attemptId: string, generation: number, current: number) {
    super({ table: 'node_attempts', id: attemptId })
    this.generation = generation
    this.current = current
  }
}

/**
 * Each move of an attempt's state, from where it stands or where `from` says, along its lifecycle: the one place a
 * move's generation is checked. The run's generation is the highest any of its run attempts holds, as a take-over
 * raises it (`generations.ts`); a move under an older one changes nothing and fails `StaleGeneration`, which takes its
 * caller's transaction back with it, and what it would have written is told to `Refusals`, which keeps it as an
 * observation once that transaction is over. A move that is made leaves its generation on the attempt. An attempt
 * whose run attempt the store doesn't hold, as some tests make, has no generation to be older than.
 */
const moved = (attemptId: string, { under, ...attempt }: AttemptMove) => {
  if (under === WORKSPACE) return made(attemptId, attempt)
  // The read of the run's generation and the move it allows, as one: nothing takes the run over between them.
  return Effect.flatMap(SqlClient.SqlClient, (sql) =>
    sql.withTransaction(
      Effect.gen(function* () {
        const [run] = yield* sql<{ current: number | null; projectId: ProjectId | null }>`
          SELECT max(r.controller_generation) AS current, max(a.project_id) AS project_id
          FROM node_attempts a JOIN run_attempts own ON own.id = a.run_attempt_id JOIN run_attempts r ON r.run_id = own.run_id
          WHERE a.id = ${attemptId}`
        const current = run?.current ?? null
        if (current === null || under >= current)
          return yield* made(attemptId, { ...attempt, set: { ...attempt.set, controllerGeneration: under } })
        yield* Effect.logWarning('A move of a node attempt from an older controller generation was refused').pipe(
          Effect.annotateLogs({ id: attemptId, to: attempt.to, by: attempt.by, generation: under, current }),
        )
        yield* (yield* Refusals).tell({
          projectId: run?.projectId ?? null,
          subjectType: 'node_attempt',
          subjectId: attemptId,
          payload: { to: attempt.to, by: attempt.by, generation: under, current, set: attempt.set ?? {} },
          observedAt: yield* timestamp,
        })
        return yield* new StaleGeneration(attemptId, under, current)
      }),
    ),
  )
}

/** The move itself, once it may be made. */
const made = (attemptId: string, attempt: Move<NodeAttemptState>) => move(nodeAttemptLifecycle, 'node_attempts', attemptId, attempt)

/**
 * Moves an attempt to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveAttempt = (attemptId: string, attempt: Omit<AttemptMove, 'from'>) =>
  Effect.flatMap(moved(attemptId, attempt), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'node_attempts', id: attemptId })) : Effect.succeed(revision),
  )

/**
 * Moves an attempt to `to` only from where `from` says it may stand, as a
 * move decided on what was read before work that takes a while: one that
 * moved meanwhile anywhere else, as one whose report was kept, is left where
 * it is now. Its new revision, or none where it stands elsewhere or isn't there.
 */
export const moveAttemptFrom = (
  attemptId: string,
  attempt: AttemptMove & { readonly from: NodeAttemptState | ReadonlyArray<NodeAttemptState> },
) => moved(attemptId, attempt)

/**
 * An attempt a hand-over ended `failed` waits on the person again, as the
 * hand-over failed to carry on: its end is taken back, and its node, failed
 * with it, runs again, unless another attempt of its node took its place or
 * its node moved on meanwhile, as a review skipped. Its new revision, or none
 * where it stands elsewhere or was taken over. Inside the caller's
 * transaction, which read it failed; `under` as a move's (`AttemptMove`).
 */
export const reopenAttempt = (attemptId: string, by: string, under: By) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [attempt] = yield* sql<{ nodeId: string; state: string; node: string | null }>`
      SELECT a.node_id, a.state, (SELECT state FROM nodes WHERE id = a.node_id) AS node FROM node_attempts a WHERE a.id = ${attemptId}`
    if (attempt?.state !== 'failed' || attempt.node !== 'failed') return undefined
    const [other] = yield* sql<{ id: string }>`
      SELECT id FROM node_attempts WHERE node_id = ${attempt.nodeId} AND id != ${attemptId}
        AND state NOT IN ('failed', 'cancelled', 'succeeded') LIMIT 1`
    if (other !== undefined) return undefined
    const revision = yield* moveAttempt(attemptId, { to: 'waiting_attention', set: { holdReason: null, endedAt: null }, by, under })
    yield* change('nodes', attempt.nodeId, { state: 'running' })
    return revision
  })
