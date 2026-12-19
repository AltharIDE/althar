import { type NodeAttemptState, nodeAttemptLifecycle, type ProjectId } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { change, make, type Move, move } from './records'

/*
 * A node attempt's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): each move goes from where the attempt stands, through `move`, checked
 * against its lifecycle in `@althar/domain` (docs/architecture/05, "Node attempt
 * lifecycle"). One the lifecycle forbids fails under the tests, and in a release
 * is said in the log, with whose move it was, and made all the same.
 */

/** A new attempt at a node, admitted, as every attempt starts: never `ready`, which the lifecycle draws for none yet. */
export const admitAttempt = (attempt: {
  readonly id: string
  readonly projectId: ProjectId
  readonly nodeId: string
  readonly attemptNumber: number
  readonly runAttemptId: string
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
      controllerGeneration: 1,
      input: attempt.input,
      admittedAt: attempt.admittedAt,
    },
    by: 'admitAttempt',
  })

/** Each move of an attempt's state, from where it stands or where `from` says, along its lifecycle. */
const moved = (attemptId: string, attempt: Move<NodeAttemptState>) => move(nodeAttemptLifecycle, 'node_attempts', attemptId, attempt)

/**
 * Moves an attempt to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveAttempt = (attemptId: string, attempt: Omit<Move<NodeAttemptState>, 'from'>) =>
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
  attempt: Move<NodeAttemptState> & { readonly from: NodeAttemptState | ReadonlyArray<NodeAttemptState> },
) => moved(attemptId, attempt)

/**
 * An attempt a hand-over ended `failed` waits on the person again, as the
 * hand-over failed to carry on: its end is taken back, and its node, failed
 * with it, runs again, unless another attempt of its node took its place or
 * its node moved on meanwhile, as a review skipped. Its new revision, or none
 * where it stands elsewhere or was taken over. Inside the caller's
 * transaction, which read it failed.
 */
export const reopenAttempt = (attemptId: string, by: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [attempt] = yield* sql<{ nodeId: string; state: string; node: string | null }>`
      SELECT a.node_id, a.state, (SELECT state FROM nodes WHERE id = a.node_id) AS node FROM node_attempts a WHERE a.id = ${attemptId}`
    if (attempt?.state !== 'failed' || attempt.node !== 'failed') return undefined
    const [other] = yield* sql<{ id: string }>`
      SELECT id FROM node_attempts WHERE node_id = ${attempt.nodeId} AND id != ${attemptId}
        AND state NOT IN ('failed', 'cancelled', 'succeeded') LIMIT 1`
    if (other !== undefined) return undefined
    const revision = yield* moveAttempt(attemptId, { to: 'waiting_attention', set: { holdReason: null, endedAt: null }, by })
    yield* change('nodes', attempt.nodeId, { state: 'running' })
    return revision
  })
