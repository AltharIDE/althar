import { Ids, newId, type ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { FollowUps } from '../../store/records/followUps'
import type { StuckInfo } from './runRecords'

/*
 * A lead's call that asks the person only to make its aside a task (docs/decisions/tasks.md, "Asides"). Once the task is off
 * Scratch, by the button, an agent's change_part or its own work, there is nothing left to answer: its lead carries on.
 */

/** What its lead is told then, whoever made it a task. */
export const MADE =
  'This is a task now, which is all you waited for. Carry on with what needed it: your worktree is set up, and you may install, build and run. If you have done it already, finish your step.'

/**
 * Whether a call asks only that. Each is kept saying so or not; one from before that was (4 Dec 2026) is told by naming the button
 * in the one question it asks.
 */
export const asksToBeTask = (info: Pick<StuckInfo, 'why' | 'detail' | 'toBeTask'>) =>
  info.why === 'waiting_on_person' &&
  (info.toBeTask ?? (/\bmake (it|this) a task\b/i.test(info.detail ?? '') && (info.detail ?? '').split('?').length <= 2))

/** The open calls that ask only that, of tasks on Scratch or off it: every task's, or one's. */
export const callsToBeTask = (on: 'scratch' | 'board', taskId?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const open = yield* sql<{ id: string; projectId: ProjectId; threadId: string; payload: string }>`
      SELECT q.id, q.project_id, t.id AS thread_id, q.payload FROM attention_requests q JOIN tasks k ON k.id = q.task_id
      JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE q.kind = 'stuck' AND q.state = 'open' AND k.state = 'open' AND (k.shelf IS 'scratch') = ${on === 'scratch' ? 1 : 0}
        AND (${taskId ?? null} IS NULL OR k.id = ${taskId ?? null})`
    return open.filter((call) => asksToBeTask(JSON.parse(call.payload) as StuckInfo))
  })

/** A lead whose call asked only that, of a task that is one already, carries on: owed, so a restart doesn't lose it (Shelves). */
export const oweMade = (
  followUps: FollowUps['Service'],
  call: { readonly id: string; readonly projectId: ProjectId; readonly threadId: string },
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const commandId = yield* newId(Ids.command)
    const owed = yield* sql.withTransaction(
      followUps.owe(call.projectId, { _tag: 'AsideMade', threadId: call.threadId, commandId, attentionId: call.id }),
    )
    yield* Effect.uninterruptible(followUps.release(owed))
  })
