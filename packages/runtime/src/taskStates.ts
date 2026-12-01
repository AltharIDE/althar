import { type TaskState, taskLifecycle } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'

import { type Move, move } from './records'

/*
 * A task's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): each move goes from where the task stands, through `move`, checked
 * against its lifecycle in `@althar/domain` (docs/architecture/05, "Task and
 * run lifecycle"). One the lifecycle forbids is said in the log, with whose
 * move it was, and made all the same, for a release before it is refused;
 * those the code makes are listed in the plan, each a decision to take. A
 * command the lifecycle refuses, as abandoning a merged task, still refuses
 * before it moves anything (`transition`).
 */

/**
 * Moves a task to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveTask = (taskId: string, task: Omit<Move<TaskState>, 'from'>) =>
  Effect.flatMap(move(taskLifecycle, 'tasks', taskId, task), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'tasks', id: taskId })) : Effect.succeed(revision),
  )
