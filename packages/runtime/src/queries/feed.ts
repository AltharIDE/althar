import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Queries } from '../Queries'
import type { QueriesKit } from './kit'

/** A change from the store's feed, with the thread it belongs to, when it belongs to one. */
export interface ThreadChange {
  readonly cursor: number
  readonly checkpoint: string
  readonly aggregateType: string
  readonly aggregateId: string
  readonly projectId: string | null
  readonly threadId: string | null
  /** A task's rename this change is, by its recorded event: the title, and whether an agent gave it (1) or the person (0). */
  readonly renamedTo: string | null
  readonly renamedByAgent: number | null
}

/** The change feed as clients follow it: the changes after a cursor, each with its thread, and where it stands now. */
export const feedReads = ({ run, instance, cursor }: QueriesKit) => {
  const changesSince = (after: number, limit: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<ThreadChange>`
        SELECT c.cursor, c.checkpoint, c.aggregate_type, c.aggregate_id, c.project_id,
          CASE c.aggregate_type
            WHEN 'thread' THEN c.aggregate_id
            WHEN 'thread_item' THEN (SELECT thread_id FROM thread_items WHERE id = c.aggregate_id)
            WHEN 'turn_delivery' THEN (SELECT thread_id FROM turn_deliveries WHERE id = c.aggregate_id)
            WHEN 'provider_session' THEN (SELECT thread_id FROM provider_sessions WHERE id = c.aggregate_id)
            WHEN 'user_input' THEN (SELECT thread_id FROM user_inputs WHERE id = c.aggregate_id)
            WHEN 'permission_request' THEN (SELECT s.thread_id FROM permission_requests r
              JOIN provider_sessions s ON s.id = r.provider_session_id WHERE r.id = c.aggregate_id)
            WHEN 'attention_request' THEN (SELECT t.id FROM attention_requests a
              JOIN threads t ON t.task_id = a.task_id AND t.kind = 'task' WHERE a.id = c.aggregate_id)
            WHEN 'workspace' THEN (SELECT t.id FROM workspaces w
              JOIN threads t ON t.task_id = w.task_id AND t.kind = 'task' WHERE w.id = c.aggregate_id)
            WHEN 'task' THEN (SELECT id FROM threads WHERE task_id = c.aggregate_id AND kind = 'task')
            -- A task's card came out different: its thread's head says where it stands, as the card does.
            WHEN 'card' THEN (SELECT id FROM threads WHERE task_id = c.aggregate_id AND kind = 'task')
            WHEN 'external_link' THEN (SELECT t.id FROM external_links x
              JOIN threads t ON t.task_id = x.task_id AND t.kind = 'task' WHERE x.id = c.aggregate_id)
            WHEN 'issue_draft' THEN (SELECT thread_id FROM issue_drafts WHERE id = c.aggregate_id)
            WHEN 'issue_change' THEN (SELECT thread_id FROM issue_changes WHERE id = c.aggregate_id)
            WHEN 'review_draft' THEN (SELECT thread_id FROM review_drafts WHERE id = c.aggregate_id)
            -- A run and a try at one of its steps belong to their task's thread, whose graph they change.
            WHEN 'run' THEN (SELECT t.id FROM runs r
              JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task' WHERE r.id = c.aggregate_id)
            WHEN 'node_attempt' THEN (SELECT t.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
              JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
              JOIN threads t ON t.task_id = r.task_id AND t.kind = 'task' WHERE a.id = c.aggregate_id)
          END AS thread_id,
          -- A rename is told with who made it: the task's event of that revision, by the person, an agent, or Althar itself.
          (SELECT json_extract(e.payload, '$.title') FROM record_events e WHERE c.aggregate_type = 'task' AND e.aggregate_type = 'task'
            AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision AND e.type = 'task.renamed' LIMIT 1) AS renamed_to,
          (SELECT e.actor_id NOT IN (${instance.personId}, ${instance.systemId}) FROM record_events e WHERE c.aggregate_type = 'task'
            AND e.aggregate_type = 'task' AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision
            AND e.type = 'task.renamed' LIMIT 1) AS renamed_by_agent
        FROM change_log c WHERE c.cursor > ${after} ORDER BY c.cursor LIMIT ${limit}`
    })

  return {
    // On the writer: the feed has nothing new until a write commits, so waiting for the writer costs it nothing, where on
    // a reader it would wait behind the screens' reads, and every window hears of a change only once it is read.
    changesSince: (after, limit) => run(changesSince(after, limit)),
    cursor: run(cursor),
  } satisfies Partial<Queries['Service']>
}
