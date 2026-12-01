import { threadOfChange } from '@althar/persistence-sqlite'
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
          -- As the ledger wrote it, or worked out where the feed's history isn't filled yet.
          ${sql.unsafe(threadOfChange)} AS thread_id,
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
