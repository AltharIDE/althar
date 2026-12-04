import type { ActorId, ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../store/instance/instance'
import { leftAsides, touchTask } from '../../store/threads/cards'
import { addItem } from '../../store/threads/threads'
import { NotFound } from '../../kit/errors/errors'
import { change, fact } from '../../store/records/records'
import { personsChatIn } from './kinds'

/*
 * Asides (a task is a conversation plus parts). An aside is a chat: a task
 * with a conversation and a copy of the default branch, and nothing else: no
 * plan to wait on, no countdown, no Checked by. It sits on Scratch
 * (`tasks.shelf`), off the board's lanes, listed by its latest exchange, and
 * never waits in Needs you for being finished; its questions and permission
 * requests still do. It moves to the board as soon as it takes a worktree or
 * an output (store/threads/cards.ts), and the person can move any task either way.
 */

/** What an aside's lead is told where it asks for an install, a build or the project running. */
export const ASIDE_BUILDS =
  "This is an aside: its copy has nothing installed, and an aside never installs, upgrades dependencies, runs the project's setup or builds, so it answers fast. Answer from what you can read. Where the person's question needs an install, a build, tests run or the project running, tell them it becomes a task, which they make with Make it a task over the composer, then call wait_for_person with make_it_a_task and end your turn: once they press it, your worktree is set up and you carry on by yourself."

/** Puts a task on Scratch, or on the board with null, as the person or the coordinator says. */
export const shelve = (taskId: string, shelf: 'scratch' | null, actorId: ActorId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: ProjectId; shelf: string | null }>`SELECT project_id, shelf FROM tasks WHERE id = ${taskId}`
    if (task === undefined) return yield* new NotFound({ kind: 'task', id: taskId })
    if (task.shelf === shelf) return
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
 * Whether a task's lead may install, build or run, as it asks to. An aside the person started never does (`ASIDE_BUILDS`). One
 * the coordinator started with start_task is work: needing a build makes it a task, here and now, so its lead is never left
 * asking the person to press Make it a task.
 */
export const mayBuild = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: ProjectId; threadId: string | null; chat: number }>`
      SELECT k.project_id, (SELECT t.id FROM threads t WHERE t.task_id = k.id AND t.kind = 'task') AS thread_id,
        (k.artifact_chat = 1 OR ${sql.unsafe(personsChatIn('k'))}) AS chat
      FROM tasks k WHERE k.id = ${taskId} AND k.shelf = 'scratch'`
    if (task === undefined) return true
    if (task.chat === 1) return false
    const instance = yield* Instance
    yield* shelve(taskId, null, instance.systemId)
    if (task.threadId !== null)
      yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
        source: 'runtime',
        severity: 'info',
        title: 'On the board now: it needs the project installed.',
        role: 'aside',
      })
    return true
  })

/** An aside's lead waits only for the person to make it a task (`wait_for_person`): kept in the record, so their press carries it on. */
export const waitToBeTask = (taskId: string) =>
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
      type: 'task.waits_to_be_task',
      actorId: instance.systemId,
    })
  })

/**
 * The thread of an aside whose lead waits only to be made a task, and the call it has open for that, where a step of it is.
 * Undefined where it doesn't wait, where the person has written to it since, or where what is open asks something else.
 */
export const waitingToBeTask = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [waits] = yield* sql<{ threadId: string; at: string }>`
      SELECT t.id AS thread_id, e.occurred_at AS at FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      JOIN record_events e ON e.aggregate_type = 'task' AND e.aggregate_id = k.id AND e.type = 'task.waits_to_be_task'
      WHERE k.id = ${taskId} AND k.shelf = 'scratch' AND k.state = 'open'
        AND NOT EXISTS (SELECT 1 FROM user_inputs u WHERE u.thread_id = t.id AND u.sender_kind <> 'internal' AND u.accepted_at > e.occurred_at)
      ORDER BY e.sequence DESC LIMIT 1`
    if (waits === undefined) return
    const [call] = yield* sql<{ id: string; createdAt: string }>`
      SELECT id, created_at FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'`
    if (call !== undefined && call.createdAt < waits.at) return
    return { threadId: waits.threadId, attentionId: call?.id ?? null }
  })
