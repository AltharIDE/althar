import { threadOfChange } from '@althar/persistence-sqlite'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Queries } from './queries'
import type { QueriesKit } from './kit'

/**
 * A change from the store's feed, with its place in the log it is on, its project's or the workspace's own, and the thread
 * it belongs to, when it belongs to one.
 */
export interface ThreadChange {
  readonly cursor: number
  /** The log: a project's id, or '' for the workspace's own. */
  readonly log: string
  readonly sequence: number
  readonly checkpoint: string
  readonly aggregateType: string
  readonly aggregateId: string
  readonly projectId: string | null
  readonly threadId: string | null
  /** A task's rename this change is, by its recorded event: the title, and whether an agent gave it (1) or the person (0). */
  readonly renamedTo: string | null
  readonly renamedByAgent: number | null
  /** Who made it and the command that caused it, where anyone did (0122); null for Althar's own work. */
  readonly actorId: string | null
  readonly commandId: string | null
}

/** One of the workspace's logs as it stands: its last place, the cursor of its first change, and the oldest place it keeps. */
export interface LogHead {
  /** A project's id, or '' for the workspace's own. */
  readonly log: string
  /** Its project is archived (1): no client is told to hold it. */
  readonly archived: number
  /** Its last place, and that change's cursor and checkpoint: 0 and nulls where it has none yet. */
  readonly head: number
  readonly headCursor: number | null
  readonly headCheckpoint: string | null
  readonly firstCursor: number | null
  readonly oldest: number | null
}

/** A place in one of the workspace's logs: the change there, by its cursor and checkpoint. */
export interface LogPlace {
  readonly log: string
  readonly sequence: number
  readonly checkpoint: string | null
}

/** Places in the workspace's logs as the wire says them: the workspace's once, and each log by whose it is, its own ('' in the store) by the workspace's id. */
export const wirePositions = (workspaceId: string, places: ReadonlyArray<LogPlace>) => ({
  workspaceId,
  logs: places.map((place) => ({
    log: place.log === '' ? workspaceId : place.log,
    sequence: place.sequence,
    checkpoint: place.sequence === 0 ? null : place.checkpoint,
  })),
})

/** The change feed as clients follow it: the changes after a cursor, each in its log, and where the logs stand. */
export const feedReads = ({ run, onReaders, instance, cursor }: QueriesKit) => {
  const changesSince = (after: number, limit: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      return yield* sql<ThreadChange>`
        SELECT c.cursor, p.log, p.sequence, c.checkpoint, c.aggregate_type, c.aggregate_id, c.project_id,
          -- As the ledger wrote it, or worked out where the feed's history isn't filled yet.
          ${sql.unsafe(threadOfChange)} AS thread_id,
          -- A rename is told with who made it: the task's event of that revision, by the person, an agent, or Althar itself.
          (SELECT json_extract(e.payload, '$.title') FROM record_events e WHERE c.aggregate_type = 'task' AND e.aggregate_type = 'task'
            AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision AND e.type = 'task.renamed' LIMIT 1) AS renamed_to,
          (SELECT e.actor_id NOT IN (${instance.personId}, ${instance.systemId}) FROM record_events e WHERE c.aggregate_type = 'task'
            AND e.aggregate_type = 'task' AND e.aggregate_id = c.aggregate_id AND e.aggregate_revision = c.aggregate_revision
            AND e.type = 'task.renamed' LIMIT 1) AS renamed_by_agent,
          k.actor_id, k.command_id
        FROM (SELECT * FROM change_log WHERE cursor > ${after} ORDER BY cursor LIMIT ${limit}) c
        JOIN change_log_places p ON p.cursor = c.cursor
        LEFT JOIN change_log_causes k ON k.cursor = c.cursor
        ORDER BY c.cursor`
    })

  // Every log, the workspace's and each project's, archived or not, each found by its key: as many lookups as there are projects.
  const logs = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const heads = yield* sql<LogHead>`
      SELECT l.log, l.archived, coalesce(h.sequence, 0) AS head, h.cursor AS head_cursor, c.checkpoint AS head_checkpoint,
        (SELECT f.cursor FROM change_log_places f WHERE f.log = l.log ORDER BY f.sequence LIMIT 1) AS first_cursor,
        (SELECT min(f.sequence) FROM change_log_places f WHERE f.log = l.log) AS oldest
      FROM (SELECT '' AS log, 0 AS archived UNION ALL SELECT id, archived_at IS NOT NULL FROM projects) l
      LEFT JOIN change_log_places h ON h.log = l.log AND h.sequence = (SELECT max(sequence) FROM change_log_places WHERE log = l.log)
      LEFT JOIN change_log c ON c.cursor = h.cursor`
    return heads
  })

  const place = (log: string, sequence: number) =>
    Effect.map(
      Effect.flatMap(
        SqlClient.SqlClient,
        (sql) => sql<{ cursor: number; checkpoint: string }>`
          SELECT p.cursor, c.checkpoint FROM change_log_places p JOIN change_log c ON c.cursor = p.cursor
          WHERE p.log = ${log} AND p.sequence = ${sequence}`,
      ),
      ([found]) => found,
    )

  /*
   * Where each log a client may see stood at a cursor: the workspace's own and each project's not archived, and each archived
   * by a change after the cursor, so a client that listed it hears it go; the last place of each at or before the
   * cursor, walked back from the log's last; none where the log had none then. Whether the cursor's change is there, as
   * a read's position is only as good as its change, which a history that moved since doesn't hold.
   */
  const positionsAt = (at: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const places = yield* sql<LogPlace>`
        SELECT l.log, coalesce(p.sequence, 0) AS sequence, c.checkpoint
        FROM (SELECT '' AS log UNION ALL SELECT id FROM projects WHERE archived_at IS NULL
          -- Archived after the cursor: the project itself changed since, and an archived project's last change of its own
          -- is its archive. A card or a fact on its log since doesn't count, so one archived long before isn't listed.
          OR EXISTS (SELECT 1 FROM change_log q WHERE q.project_id = projects.id AND q.cursor > ${at}
            AND q.aggregate_type = 'project' AND q.aggregate_id = projects.id)) l
        LEFT JOIN change_log_places p ON p.log = l.log AND p.sequence = (
          SELECT q.sequence FROM change_log_places q WHERE q.log = l.log AND q.cursor <= ${at} ORDER BY q.sequence DESC LIMIT 1)
        LEFT JOIN change_log c ON c.cursor = p.cursor`
      const [change] = at === 0 ? [{ found: 1 }] : yield* sql<{ found: number }>`SELECT 1 AS found FROM change_log WHERE cursor = ${at}`
      return { found: change !== undefined, places }
    })

  return {
    // On the writer: the feed has nothing new until a write commits, so waiting for the writer costs it nothing, where on
    // a reader it would wait behind the screens' reads, and every window hears of a change only once it is read.
    changesSince: (after, limit) => run(changesSince(after, limit)),
    // Where a watch starts, once, on the readers: they read what was committed, so the feed, read after, misses nothing.
    logs: run(onReaders(logs)),
    place: (log, sequence) => run(onReaders(place(log, sequence))),
    // As each answer says it, on the readers, as the answer was read.
    positionsAt: (at) => run(onReaders(positionsAt(at))),
    cursor: run(cursor),
  } satisfies Partial<Queries['Service']>
}
