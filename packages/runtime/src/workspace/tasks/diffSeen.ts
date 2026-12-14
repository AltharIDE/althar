import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import { timestamp } from '../../store/records/records'

/**
 * The person opened a task's diff (decisions: desktop-app § A diff since you looked): kept with the turn of its lead
 * that had ended by then, the latest not taken back, whose end Since you looked is measured from next time. None
 * ended yet, the look is kept with none, and offers nothing. Each look replaces the one before.
 */
export const seeTaskDiff = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
    if (task === undefined) return yield* new NotFound({ kind: 'task', id: taskId })
    const [turn] = yield* sql<{ id: string }>`
      SELECT d.id FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
      WHERE t.task_id = ${taskId} AND t.kind = 'task' AND d.undone_at IS NULL AND d.ended_at IS NOT NULL
      ORDER BY d.ended_at DESC, d.rowid DESC LIMIT 1`
    const at = yield* timestamp
    yield* sql`INSERT INTO task_diff_seen (task_id, project_id, seen_at, turn_id) VALUES (${taskId}, ${task.projectId}, ${at}, ${turn?.id ?? null})
      ON CONFLICT (task_id) DO UPDATE SET seen_at = excluded.seen_at, turn_id = excluded.turn_id`
  })
