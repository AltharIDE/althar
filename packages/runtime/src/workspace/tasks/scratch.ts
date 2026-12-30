import type { ActorId, ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../store/instance/instance'
import { leftAsides, touchTask } from '../../store/threads/cards'
import { addItem } from '../../store/threads/threads'
import { NotFound, TaskRefused } from '../../kit/errors/errors'
import { change, fact } from '../../store/records/records'
import { startedAtOnceIn } from './kinds'

/*
 * Asides (a task is a conversation plus parts). An aside is a chat: a task
 * with a conversation and a copy of the default branch, and nothing else: no
 * plan to wait on, no countdown, no Checked by. It sits on Scratch
 * (`tasks.shelf`), off the board's lanes, listed by its latest exchange, and
 * never waits in Needs you for being finished; its questions and permission
 * requests still do. It moves to the board as soon as it takes a worktree or
 * an output (store/threads/cards.ts), and the person can move any task either way.
 * A chat in this computer's place, with no project, is only ever that: it has
 * no board to go to, by itself or by anyone's asking.
 */

/** What an aside's lead is told where it asks for an install, a build or the project running. */
export const ASIDE_BUILDS =
  "This is an aside: its copy has nothing installed, and an aside never installs, upgrades dependencies, runs the project's setup or builds, so it answers fast. Answer from what you can read. Where the person's question needs an install, a build, tests run or the project running, tell them it becomes a task, which they make with Make it a task over the composer, then call wait_for_person with that as your question and make_it_a_task true, and end your turn: once they press it, your worktree is set up and you carry on by yourself."

/**
 * Puts a task on Scratch, or on the board with null, as the person or the coordinator says. A chat with no project, in this
 * computer's place, is refused the board: there is none.
 */
export const shelve = (taskId: string, shelf: 'scratch' | null, actorId: ActorId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: ProjectId; shelf: string | null; kind: string }>`
      SELECT k.project_id, k.shelf, p.kind FROM tasks k JOIN projects p ON p.id = k.project_id WHERE k.id = ${taskId}`
    if (task === undefined) return yield* new NotFound({ kind: 'task', id: taskId })
    if (task.shelf === shelf) return
    if (task.kind === 'computer' && shelf === null) return yield* new TaskRefused({ taskId, why: 'no_board' })
    yield* sql.withTransaction(
      Effect.gen(function* () {
        const revision = yield* change('tasks', taskId, { shelf })
        yield* fact({
          projectId: task.projectId,
          aggregateType: 'task',
          aggregateId: taskId,
          revision,
          type: 'task.shelved',
          payload: { shelf },
          actorId,
        })
      }),
    )
    // Off Scratch, the coordinator's conversation says so where its asides sat.
    if (task.shelf === 'scratch' && shelf === null) yield* leftAsides(task.projectId, taskId)
    yield* touchTask(taskId)
  })

/**
 * Where an install, a build or a run stands for a task: `task` on the board, as any; `becomes` for an aside the coordinator
 * started with start_task, which such work makes a task (`becomeTask`); `never` for any other on Scratch (`ASIDE_BUILDS`),
 * and for a chat with no project, which has no board to become a task on.
 */
export const buildsAs = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ becomes: number }>`
      SELECT p.kind = 'repository' AND ${sql.unsafe(startedAtOnceIn('k'))} AS becomes FROM tasks k JOIN projects p ON p.id = k.project_id
      WHERE k.id = ${taskId} AND k.shelf = 'scratch'`
    return task === undefined ? ('task' as const) : task.becomes === 1 ? ('becomes' as const) : ('never' as const)
  })

/** An aside started with start_task whose own copy is about to be installed or run: a task from here, said in its thread. */
export const becomeTask = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* sql.withTransaction(
      Effect.gen(function* () {
        if ((yield* buildsAs(taskId)) !== 'becomes') return
        yield* shelve(taskId, null, instance.systemId)
        const [thread] = yield* sql<{ id: string; projectId: ProjectId }>`
          SELECT id, project_id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
        if (thread === undefined) return
        yield* addItem({ projectId: thread.projectId, threadId: thread.id }, 'notice', {
          source: 'runtime',
          severity: 'info',
          title: 'On the board now: it needs the project installed.',
          role: 'aside',
        })
      }),
    )
  })

/** Whether start_task put the task aside and marked it so, wherever it was moved since. */
export const wasPutAside = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const marked = yield* sql`
      SELECT 1 FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ${taskId} AND type = 'task.started_at_once' LIMIT 1`
    return marked.length > 0
  })

/** A fact of where an aside stands: started at once by start_task, or waiting, between steps, to be made a task. */
export const asideFact = (taskId: string, type: 'task.started_at_once' | 'task.waits_to_be_task') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const [task] = yield* sql<{ projectId: ProjectId; revision: number }>`SELECT project_id, revision FROM tasks WHERE id = ${taskId}`
    if (task === undefined) return
    yield* fact({
      projectId: task.projectId,
      aggregateType: 'task',
      aggregateId: taskId,
      revision: task.revision,
      type,
      actorId: instance.systemId,
    })
  })
