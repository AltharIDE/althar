import { type RunState, runLifecycle } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'

import { type Move, move } from './records'

/*
 * A run's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): each move goes from where the run stands, through `move`, checked
 * against its lifecycle in `@althar/domain` (docs/architecture/05, "Task and
 * run lifecycle"). One the lifecycle forbids is said in the log, with whose
 * move it was, and made all the same, for a release before it is refused;
 * those the code makes are listed in the plan, each a decision to take.
 */

/**
 * Moves a run to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveRun = (runId: string, run: Omit<Move<RunState>, 'from'>) =>
  Effect.flatMap(move(runLifecycle, 'runs', runId, run), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'runs', id: runId })) : Effect.succeed(revision),
  )
