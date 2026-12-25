import {
  type CollectionAsk,
  type CollectionChanges,
  type CollectionNotFound,
  COLLECTION_PAGE,
  type CollectionKey,
  type CollectionRange,
  comparePlaces,
  type FeedObject,
  type GoneObject,
  type ItemObject,
  placeIn,
} from '@althar/contracts'
import { Cause, Context, Effect, Exit, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import type { Queries } from './queries'
import { settledDrafts } from '../../workspace/tasks/settledDrafts'
import { callsIn } from './calls'
import type { Cards } from './cards'
import { itemOf } from './items'
import { AT_ONCE, type QueriesKit, SETTLED_SHOWN, type Store } from './kit'
import { BY_RECORD, type CardRow, itemsMoved, ownCard, projectObject, taskCardAtOnce } from './objects'

/*
 * Collections read for a client (docs/plans/sync.md, "Collections", 2.2): the members of each asked, as the objects the
 * feed sends for them, made as objects.ts makes them, so a client keeps one store whichever brought one. A thread's
 * items as its page reads them, by sequence; a project's open cards as its board reads them, its own first; its settled
 * cards newest first, a page at a time; the projects as listed. Each part read says where it begins, so the client
 * knows how much it holds, and where it reaches the start, that it holds it whole. A thread or a project the workspace has
 * none of is not found, never an empty collection, which a client would draw as empty. A thread's items and a project's
 * settled cards are read a page at a time (`COLLECTION_PAGE`); its open cards and the projects whole.
 *
 * A card is read as it was last written, or from the record, never waiting on git (`Cards.atOnce`): a window opens on these
 * reads, and git takes up to a second a task's folder in a large repository. The watcher looks at each again after, and the
 * feed says what git changed.
 *
 * All read at one place in the workspace's order, taken before any row, as every read says it (`readAt`): each member is
 * as new as it and may show more.
 *
 * A thread's items kept by a client that no longer followed them catch up by what changed since (`since`): the
 * thread's own changes, found by the thread (0125), and the changes to its project's records that items stand for
 * wherever they are (a card, a call, a draft, a call answered), each looked up as the feed looks up a watch's
 * (`itemsMoved`), and each item they moved made again. Past a bound, or where what moved can't be told (its
 * conversation's version moved, the feed's history isn't filled that far back), it reads the newest page instead.
 */

/**
 * How far a thread is caught up by what moved since a place, before its newest page is read instead: the changes looked
 * through, of the thread and of its project, and the items made again. Past them, catching up costs more than reading
 * the newest page, which a client holds as it does a read.
 */
export const CatchingUp = Context.Reference<{ readonly changes: number; readonly items: number }>('@althar/runtime/Queries/CatchingUp', {
  defaultValue: () => ({ changes: 5_000, items: 200 }),
})

/** A collection's read, without where the workspace's order stood: that is the call's, once. */
type Read = CollectionRange | CollectionChanges | CollectionNotFound

/** A thread or a project the workspace has none of: not an empty collection, which a client would draw as empty. */
const NOT_FOUND = { _tag: 'NotFound' } satisfies CollectionNotFound

/** The collections a client asks for, each read as the feed makes its members. */
export const collectionReads = (
  { run, onReaders, readAt, instance, itemRows }: QueriesKit,
  cards: Cards,
  reads: Pick<Queries['Service'], 'shown' | 'projects'>,
) => {
  const cardOf = taskCardAtOnce(instance.deviceId, cards)

  /** A thread's project and the version of its conversation: what a cleared view or an undo moves. */
  const threadOf = (threadId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [thread] = yield* sql<{ projectId: string; version: number }>`
        SELECT project_id, CASE kind WHEN 'coordinator' THEN revision ELSE conversation_version END AS version
        FROM threads WHERE id = ${threadId}`
      return thread
    })

  /** A thread's item as the feed makes it: gone where the thread keeps it for Althar alone, or has it no more. */
  const itemObject = (threadId: string, id: string, at: number) =>
    Effect.gen(function* () {
      const exit = yield* Effect.exit(reads.shown(threadId, id))
      if (Exit.isSuccess(exit))
        return exit.value === null
          ? ({ kind: 'gone', of: 'item', id, at } satisfies GoneObject)
          : ({ kind: 'item', id, threadId, at, item: exit.value } satisfies ItemObject)
      const failed = Cause.findErrorOption(exit.cause)
      if (Option.isSome(failed) && failed.value instanceof NotFound) return { kind: 'gone', of: 'item', id, at } satisfies GoneObject
      return yield* Effect.failCause(exit.cause)
    })

  /** A thread's newest items, or those before a place, as its page reads them: a taken-back message takes no place. */
  const itemsRange = (threadId: string, ask: CollectionAsk, at: number, restarted?: CollectionRange['restarted']) =>
    Effect.gen(function* () {
      const thread = yield* threadOf(threadId)
      if (thread === undefined) return NOT_FOUND
      const before = ask.before?.[0]
      const read = yield* itemRows(threadId, {
        ...(typeof before === 'number' ? { before } : {}),
        limit: ask.limit ?? COLLECTION_PAGE.unsaid,
      })
      const shown = yield* Effect.forEach(
        read.items,
        (row) => (row.kind === 'task' ? cards.cardOfAtOnce(row) : Effect.succeed(itemOf(row))),
        {
          concurrency: AT_ONCE,
        },
      )
      const members = shown.flatMap((item): Array<ItemObject> =>
        item === undefined ? [] : [{ kind: 'item', id: item.id, threadId, at, item }],
      )
      return {
        _tag: 'Range',
        members,
        // Every item from the oldest read on, up to the newest or to the one asked before: the start, where none is earlier.
        from: read.earlier && read.items[0] !== undefined ? [read.items[0].sequence] : null,
        version: thread.version,
        log: thread.projectId,
        ...(restarted === undefined ? {} : { restarted }),
      } satisfies CollectionRange
    })

  /**
   * What moved in a thread after a cursor, each item as it is now: by the thread's own changes and its project's that
   * items stand for, found as the feed finds a watch's. Its newest page instead, and why, where that can't be told.
   */
  const itemsSince = (threadId: string, ask: CollectionAsk, since: NonNullable<CollectionAsk['since']>, at: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const thread = yield* threadOf(threadId)
      if (thread === undefined) return NOT_FOUND
      if (since.version !== thread.version) return yield* itemsRange(threadId, ask, at, 'version')
      if (since.cursor > at) return yield* itemsRange(threadId, ask, at, 'ahead')
      // What each change is of is kept from where the feed's history is filled back to: before it, nothing finds them by thread.
      const [history] = yield* sql<{ unfilledBefore: number }>`SELECT unfilled_before FROM change_log_history`
      if (history !== undefined && since.cursor + 1 < history.unfilledBefore) return yield* itemsRange(threadId, ask, at, 'unfilled')
      const bound = yield* CatchingUp
      const own = yield* sql<{ cursor: number; aggregateType: string; aggregateId: string; threadId: string }>`
        SELECT o.cursor, c.aggregate_type, c.aggregate_id, o.thread_id FROM change_log_of o JOIN change_log c ON c.cursor = o.cursor
        WHERE o.thread_id = ${threadId} AND o.cursor > ${since.cursor} AND o.cursor <= ${at}
        ORDER BY o.cursor LIMIT ${bound.changes + 1}`
      const [scanned] = yield* sql<{ count: number }>`
        SELECT count(*) AS count FROM (SELECT 1 FROM change_log WHERE project_id = ${thread.projectId}
          AND cursor > ${since.cursor} AND cursor <= ${at} LIMIT ${bound.changes + 1})`
      if (own.length > bound.changes || (scanned?.count ?? 0) > bound.changes) return yield* itemsRange(threadId, ask, at, 'far')
      const records = yield* sql<{ cursor: number; aggregateType: string; aggregateId: string }>`
        SELECT cursor, aggregate_type, aggregate_id FROM change_log
        WHERE project_id = ${thread.projectId} AND cursor > ${since.cursor} AND cursor <= ${at}
          AND aggregate_type IN ${sql.in([...BY_RECORD])}
        ORDER BY cursor`
      // Each record once, as it stands now: an item a turn streamed into is looked up once, however many times it moved.
      const latest = new Map<string, { readonly aggregateType: string; readonly aggregateId: string; readonly threadId: string | null }>()
      for (const change of [...own, ...records.map((record) => ({ ...record, threadId: null }))])
        latest.set(`${change.aggregateType}:${change.aggregateId}`, change)
      const changes = [...latest.values()]
      const found = yield* itemsMoved(changes)
      const ids = new Set<string>()
      for (const [index, moved] of found.entries()) {
        const change = changes[index]
        if (change === undefined) continue
        if (moved !== 'unknown') {
          for (const row of moved) if (row.threadId === threadId) ids.add(row.id)
          continue
        }
        // What isn't found cheaply for every watch is, for one thread: the items a session's model names, where their turn
        // kept none, and the messages waiting, which a session's state and a start that failed say are read or not.
        if (change.aggregateType === 'thread_item') ids.add(change.aggregateId)
        const rows = yield* sql<{ id: string }>`
          SELECT i.id FROM thread_items i
            LEFT JOIN turn_deliveries d ON d.id = i.delivery_id LEFT JOIN user_inputs u ON u.id = i.user_input_id
          WHERE i.thread_id = ${threadId} AND (u.state = 'queued'
            OR ${change.aggregateType === 'provider_session' ? sql`(i.provider_session_id = ${change.aggregateId} AND d.model IS NULL)` : sql`0`})`
        for (const row of rows) ids.add(row.id)
        if (ids.size > bound.items) break
      }
      if (ids.size > bound.items) return yield* itemsRange(threadId, ask, at, 'far')
      const members = yield* Effect.forEach([...ids], (id) => itemObject(threadId, id, at), { concurrency: AT_ONCE })
      return { _tag: 'Changes', members, version: thread.version, log: thread.projectId } satisfies CollectionChanges
    })

  /** A project's open cards as its board reads them, its own first: read whole, as a board is. */
  const openCards = (projectId: string, ask: CollectionAsk, key: CollectionKey, at: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // As the board reads its tasks (boardProjections.ts): the open ones, an artifact's chat only while open, and the
      // newest settled, which can be ready again.
      const rows = yield* sql<CardRow & { readonly view: string | null; readonly keptAt: string | null }>`
        SELECT k.id, k.project_id, k.state, k.created_at, k.settled_at, k.kept_at, v.view FROM tasks k
        LEFT JOIN board_card_views v ON v.task_id = k.id
        WHERE k.project_id = ${projectId}
          AND (k.artifact_chat = 0 OR k.state = 'open')
          AND (k.state NOT IN ('done', 'abandoned') OR k.id IN (
            SELECT id FROM tasks WHERE project_id = ${projectId} AND state IN ('done', 'abandoned') AND artifact_chat = 0
            ORDER BY settled_at DESC, id DESC LIMIT ${SETTLED_SHOWN}))
        ORDER BY k.created_at, k.id`
      const [project] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE id = ${projectId}`
      if (project === undefined) return NOT_FOUND
      const calls = yield* callsIn(projectId)
      const made = yield* Effect.forEach(rows, (row) => cardOf(row, at, calls), { concurrency: AT_ONCE })
      const members = [ownCard(instance.deviceId, projectId, at, calls, yield* settledDrafts(projectId)), ...made].filter((card) => {
        const place = placeIn(key, card)
        return place !== undefined && (ask.before === undefined || comparePlaces(place, ask.before) < 0)
      })
      return { _tag: 'Range', members, from: null, version: null, log: projectId } satisfies CollectionRange
    })

  /** A page of a project's settled cards, newest first, or those settled before a place: as the board pages them. */
  const settledCards = (projectId: string, ask: CollectionAsk, key: CollectionKey, at: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [project] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE id = ${projectId}`
      if (project === undefined) return NOT_FOUND
      const limit = ask.limit ?? COLLECTION_PAGE.unsaid
      const [time, id] = ask.before ?? []
      const rows = yield* sql<CardRow & { readonly view: string | null; readonly keptAt: string | null }>`
        SELECT id, project_id, state, created_at, settled_at, kept_at, v.view FROM tasks
        LEFT JOIN board_card_views v ON v.task_id = tasks.id
        WHERE project_id = ${projectId} AND state IN ('done', 'abandoned') AND artifact_chat = 0
          AND ${
            typeof time === 'string' && typeof id === 'string'
              ? sql`(coalesce(settled_at, created_at) < ${time} OR (coalesce(settled_at, created_at) = ${time} AND id < ${id}))`
              : sql`1 = 1`
          }
        ORDER BY coalesce(settled_at, created_at) DESC, id DESC LIMIT ${limit + 1}`
      const page = rows.slice(0, limit)
      const calls = yield* callsIn(projectId)
      const made = yield* Effect.forEach(page, (row) => cardOf(row, at, calls), { concurrency: AT_ONCE })
      const oldest = page.at(-1)
      return {
        _tag: 'Range',
        // One back at work is among the open cards, where its board shows it.
        members: made.filter((card) => placeIn(key, card) !== undefined),
        from: rows.length > limit && oldest !== undefined ? [oldest.settledAt ?? oldest.createdAt, oldest.id] : null,
        version: null,
        log: projectId,
      } satisfies CollectionRange
    })

  /** The projects as listed, each with how many tasks it settled: read whole. */
  const projectsListed = (at: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projects } = yield* reads.projects
      const counted = yield* sql<{ projectId: string; total: number }>`
        SELECT project_id, COUNT(*) AS total FROM tasks WHERE state IN ('done', 'abandoned') GROUP BY project_id`
      const totals = new Map(counted.map((row) => [row.projectId, row.total]))
      const members: Array<FeedObject> = projects.map((project) =>
        projectObject(project.id, at, { project, settledTotal: totals.get(project.id) ?? 0 }),
      )
      return { _tag: 'Range', members, from: null, version: null, log: null } satisfies CollectionRange
    })

  const readOne = (ask: CollectionAsk, at: number): Effect.Effect<Read, unknown, Store> => {
    const key = ask.key
    switch (key.of) {
      case 'items':
        return ask.since === undefined || ask.before !== undefined
          ? itemsRange(key.threadId, ask, at)
          : itemsSince(key.threadId, ask, ask.since, at)
      case 'open':
        return Effect.map(openCards(key.projectId, ask, key, at), (read) => restartedIf(ask, read))
      case 'settled':
        return Effect.map(settledCards(key.projectId, ask, key, at), (read) => restartedIf(ask, read))
      case 'projects':
        return Effect.map(projectsListed(at), (read) => restartedIf(ask, read))
    }
  }

  /** Every collection asked, in order, at one place in the workspace's order. */
  const collections = (asks: ReadonlyArray<CollectionAsk>) =>
    Effect.gen(function* () {
      const at = yield* readAt
      const read = yield* Effect.forEach(asks, (ask) => readOne(ask, at))
      return { cursor: at, collections: read }
    })

  return {
    collections: (asks) => run(onReaders(collections(asks))),
  } satisfies Partial<Queries['Service']>
}

/** A kind read whole, asked what moved since a place: read whole, and said so. */
const restartedIf = <A extends CollectionRange | CollectionNotFound>(ask: CollectionAsk, read: A): A =>
  ask.since === undefined || read._tag === 'NotFound' ? read : { ...read, restarted: 'whole' }
