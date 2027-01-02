import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

/** How long the runtime waits for more of what the person says before an agent is given it (its inputBatches.ts). */
const INPUT_QUIET = 100

/**
 * How many threads have a turn under way, read from the runtime's own store as it runs: one with an agent, or words
 * queued for one that the clock, standing at `now`, no longer holds back, the earlier going with the last said. One that
 * waits on the person isn't, nor words whose agent ran out of usage, over a restart too: they wait for its reset, or for another session.
 * Nor those of a lead with no turn now whose step is held, as for its service, or needs the person: they go with its next try.
 * Nor what is left for a lead's helper that ended without it: no turn takes it, unless it is asked more.
 * Nor what is queued to a lead whose task was discarded as its turn ended: no turn takes it.
 */
export const turnsUnderWay = (profile: string, now: number): number => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'), { readOnly: true })
  try {
    const row = db
      .prepare(
        `SELECT count(*) AS threads FROM (
           SELECT thread_id FROM turn_deliveries WHERE ended_at IS NULL
           UNION SELECT thread_id FROM user_inputs WHERE state = 'queued' AND held_for_person = 0
             AND NOT EXISTS (SELECT 1 FROM helpers h WHERE h.thread_id = user_inputs.thread_id AND h.state <> 'working')
             AND NOT EXISTS (SELECT 1 FROM threads t JOIN tasks k ON k.id = t.task_id AND k.state = 'abandoned' WHERE t.id = thread_id)
             GROUP BY thread_id HAVING max(accepted_at) <= ?
         ) under WHERE NOT EXISTS (
           SELECT 1 FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
             AND s.id = (SELECT id FROM provider_sessions WHERE thread_id = under.thread_id ORDER BY started_at DESC, rowid DESC LIMIT 1)
           WHERE d.error_class = 'usage_limit'
             AND d.id = (SELECT id FROM turn_deliveries WHERE thread_id = under.thread_id ORDER BY requested_at DESC, rowid DESC LIMIT 1)
         ) AND NOT EXISTS (
           SELECT 1 FROM attention_requests a
           LEFT JOIN permission_requests p ON p.id = a.permission_request_id
           LEFT JOIN provider_sessions s ON s.id = p.provider_session_id
           WHERE coalesce(a.thread_id, s.thread_id) = under.thread_id AND a.answered_at IS NULL)
         AND (EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = under.thread_id AND d.state = 'delivered') OR (NOT EXISTS (
           SELECT 1 FROM threads t JOIN runs r ON r.task_id = t.task_id AND r.state = 'running'
           JOIN workflow_executions e ON e.run_id = r.id JOIN nodes n ON n.execution_id = e.id
           JOIN node_attempts a ON a.node_id = n.id AND a.state = 'held'
           WHERE t.id = under.thread_id AND t.kind = 'task')
         AND NOT EXISTS (
           SELECT 1 FROM threads t JOIN attention_requests a ON a.task_id = t.task_id AND a.kind = 'stuck' AND a.state = 'open'
           WHERE t.id = under.thread_id AND t.kind = 'task')))`,
      )
      .get(new Date(now - INPUT_QUIET).toISOString())
    return Number(row?.threads ?? 0)
  } finally {
    db.close()
  }
}
