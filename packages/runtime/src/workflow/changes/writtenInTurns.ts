import { Clock, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

/** How long after a turn ended a commit is its still, as a lead may commit just after. */
const HAND_GRACE_MS = 2 * 60_000

/**
 * Whether a commit was written in a turn of the task's agents, by when it
 * was: one written outside every turn is the person's own, by hand.
 */
export const turnsOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // One a crash left open was closed at the next launch: it ended with the last thing its thread has of it before that.
    const turns = yield* sql<{ from: string | null; to: string | null }>`
      SELECT d.delivered_at AS "from", CASE WHEN d.error_class = 'runtime_restarted' THEN coalesce((SELECT max(i.created_at)
        FROM thread_items i WHERE i.delivery_id = d.id AND i.created_at > d.delivered_at AND i.created_at < d.ended_at),
        d.delivered_at) ELSE d.ended_at END AS "to" FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
      WHERE t.task_id = ${taskId} AND d.delivered_at IS NOT NULL`
    const now = yield* Clock.currentTimeMillis
    const windows = turns.flatMap((turn) =>
      turn.from === null
        ? []
        : [{ from: Date.parse(turn.from) - 5_000, to: (turn.to === null ? now : Date.parse(turn.to)) + HAND_GRACE_MS }],
    )
    return (at: number) => windows.some((window) => at >= window.from && at <= window.to)
  })
