import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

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
    const open = yield* sql<{ id: string; taskId: string; payload: string }>`
      SELECT q.id, q.task_id, q.payload FROM attention_requests q JOIN tasks k ON k.id = q.task_id
      WHERE q.kind = 'stuck' AND q.state = 'open' AND k.state = 'open' AND (k.shelf IS 'scratch') = ${on === 'scratch' ? 1 : 0}
        AND (${taskId ?? null} IS NULL OR k.id = ${taskId ?? null})`
    return open.filter((call) => asksToBeTask(JSON.parse(call.payload) as StuckInfo))
  })
