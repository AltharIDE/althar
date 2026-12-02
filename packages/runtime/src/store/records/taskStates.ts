import { type TaskState, taskLifecycle } from '@althar/domain'
import { RowNotFound } from '@althar/persistence-sqlite'
import { Effect } from 'effect'

import { make, type Move, move } from './records'

/*
 * A task's state is written here and nowhere else (docs/plans/refactor.md,
 * 2.3): it is made where its lifecycle starts, and each move goes through
 * `move`, checked against its lifecycle in `@althar/domain`
 * (docs/architecture/05, "Task and run lifecycle"). One the lifecycle forbids
 * fails under the tests, and in a release is said in the log, with whose move
 * it was, and made all the same. A command the lifecycle refuses, as
 * abandoning a merged task, still refuses before it moves anything
 * (`transition`).
 */

/**
 * A task, made in `state`, a draft or open, as its lifecycle starts, with what else `columns` holds. `by` names it for
 * the log: the module and function that make it.
 */
export const newTask = (state: TaskState, columns: Readonly<Record<string, unknown>> & { readonly state?: never }, by: string) =>
  make(taskLifecycle, 'tasks', { state, columns, by })

const moved = (taskId: string, task: Move<TaskState>) => move(taskLifecycle, 'tasks', taskId, task)

/**
 * Moves a task to `to` from wherever it stands, with what else `set`
 * changes, and returns its new revision, as `change` did. `by` names the
 * move for the log: the module and function that make it.
 */
export const moveTask = (taskId: string, task: Omit<Move<TaskState>, 'from'>) =>
  Effect.flatMap(moved(taskId, task), (revision) =>
    revision === undefined ? Effect.fail(new RowNotFound({ table: 'tasks', id: taskId })) : Effect.succeed(revision),
  )

/**
 * Moves a task to `to` only from where `from` says it may stand, as a move
 * decided on what was read before work that takes a while: one that moved
 * meanwhile anywhere else is left where it is now. Its new revision, or
 * none where it stands elsewhere or isn't there.
 */
export const moveTaskFrom = (taskId: string, task: Move<TaskState> & { readonly from: TaskState | ReadonlyArray<TaskState> }) =>
  moved(taskId, task)
