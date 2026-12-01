import { type NodeAttemptState, nodeAttemptLifecycle, type ProjectId } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { type Move, move } from './records'

/*
 * A node attempt's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): each move goes from where the attempt stands, through `move`, checked
 * against its lifecycle in `@althar/domain` (docs/architecture/05, "Node attempt
 * lifecycle"). One the lifecycle forbids is said in the log, with whose move it
 * was, and made all the same, for a release before it is refused; those the code
 * makes are listed in the plan, each a decision to take.
 */

/** A new attempt at a node, admitted, as every attempt starts: never `ready`. */
export const admitAttempt = (attempt: {
  readonly id: string
  readonly projectId: ProjectId
  readonly nodeId: string
  readonly attemptNumber: number
  readonly runAttemptId: string
  readonly input: string
  readonly admittedAt: string
}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO node_attempts ${sql.insert({
      id: attempt.id,
      projectId: attempt.projectId,
      nodeId: attempt.nodeId,
      attemptNumber: attempt.attemptNumber,
      runAttemptId: attempt.runAttemptId,
      controllerGeneration: 1,
      state: 'admitted',
      input: attempt.input,
      admittedAt: attempt.admittedAt,
    })}`
  })

/**
 * Moves an attempt to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveAttempt = (attemptId: string, attempt: Omit<Move<NodeAttemptState>, 'from'>) =>
  Effect.flatMap(move(nodeAttemptLifecycle, 'node_attempts', attemptId, attempt), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'node_attempts', id: attemptId })) : Effect.succeed(revision),
  )
