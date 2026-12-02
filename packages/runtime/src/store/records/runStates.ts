import { type RunState, runLifecycle } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'

import { make, type Move, move } from './records'

/*
 * A run's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): it is made where its lifecycle starts, and each move goes from where
 * the run stands, through `move`, checked against its lifecycle in
 * `@althar/domain` (docs/architecture/05, "Task and run lifecycle"). One the
 * lifecycle forbids fails under the tests, and in a release is said in the
 * log, with whose move it was, and made all the same.
 */

/**
 * A run, made in `state`, running or admitted, as its lifecycle starts, with what else `columns` holds. `by` names it
 * for the log: the module and function that make it.
 */
export const newRun = (state: RunState, columns: Readonly<Record<string, unknown>> & { readonly state?: never }, by: string) =>
  make(runLifecycle, 'runs', { state, columns, by })

/**
 * Moves a run to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveRun = (runId: string, run: Omit<Move<RunState>, 'from'>) =>
  Effect.flatMap(move(runLifecycle, 'runs', runId, run), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'runs', id: runId })) : Effect.succeed(revision),
  )
