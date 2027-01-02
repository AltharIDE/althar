import type { BoardSnapshot, ChangeSummary, HomeSnapshot, IssueSummary, ScreenshotsOnChange, WorkPlaces } from '@althar/contracts'
import { Cause, Context, Deferred, Effect, Semaphore } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'
import { Database, type Ledger, taskOfChange } from '@althar/persistence-sqlite'

import type { Limits } from '../../agents/accounts/limits'
import { whenGreenOf } from '../../connections/codeHosts/whenGreen'
import { boardProjections } from './boardProjections'
import { there } from '../../kit/git/standsOn'
import { Busy, type Line } from '../../workflow/busy/busy'
import { openItem } from '../../store/threads/chatView'
import type { ModelFacts } from '../../agents/models/modelFacts'
import type { PlanUsage } from '../../agents/accounts/planUsage'
import { type Agents, RuntimeConfig } from '../../store/instance/config'
import { Changes } from '../../workflow/changes/changes'
import type { Coordinator } from '../../coordinator/coordinator'
import { PullRequestScreenshots } from '../../workflow/pullRequests/pullRequestScreenshots'
import type { PullRequestFacts } from '../../connections/codeHosts/pullRequestStanding'
import { changeOf, field, parse, PRODUCTS, text } from '../../connections/codeHosts/changeSnapshot'
import { withPushed } from '../../connections/codeHosts/mergeNeeds'
import type { Artifacts } from '../../store/artifacts/artifacts'
import { Instance } from '../../store/instance/instance'
import { Launches } from '../../workspace/launches/launches'
import type { WorkerFetches } from '../../workspace/workers/workerFetch'
import type { Sessions } from '../../sessions/sessions'
import type { ItemRow } from './items'
import { worktreeFacts } from './worktrees'

/*
 * What every screen's reads share, built once as Queries is made (read/queries/queries.ts puts the screens together on it): how a
 * read is run, where the change feed stands as it reads, what git says of each worktree, a task's links and its place
 * in its project's line, and what the card watcher keeps for the screens. Each screen's reads are a module of this
 * folder; what more than one of them reads goes here.
 */

/** A decision `d`'s client and device `v`, as JSON, where the person gave it over a client of theirs; else null. */
const ANSWERED_FROM = `CASE WHEN d.sender_kind IN ('window', 'paired_device', 'socket', 'command_line') AND v.id IS NOT NULL
  THEN json_object('kind', d.sender_kind, 'deviceId', v.id, 'device', v.name) END`

export type Store =
  | SqlClient.SqlClient
  | Database.ReadLane
  | Ledger
  | Instance
  | Agents
  | ModelFacts
  | Limits
  | PlanUsage
  | Sessions
  | Coordinator
  | Changes
  | PullRequestScreenshots
  | RuntimeConfig
  | Artifacts
  | Launches
  | Busy
  | WorkerFetches

/** Session states in which a session is working on its thread. */
const LIVE = ['starting', 'active', 'waiting_approval', 'cancelling']

/** A task's branch as its screens show it, from its first worktree `w`: none for a plain task's that has no branch yet (DEV-96). */
export const SHOWN_BRANCH = 'CASE WHEN w.branched_at IS NULL THEN NULL ELSE w.branch END AS branch'

/** How many tasks, or cards, a screen reads at once: each may start git. */
export const AT_ONCE = 8

/** How many changes are read at once as the cards they moved are found. */
const CARD_CHANGES = 1000
/** How many changed tasks are looked up at once for the tasks they wait for, or that wait for them. */
const WAITS_BATCH = 500

/** How many settled tasks the board shows: the most recent. */
export const SETTLED_SHOWN = 30

/** The lines of what waits one read has read, by project: a board of queued cards reads its line once, not once a card. */
export const LinesRead = Context.Reference<Map<string, Deferred.Deferred<Line>> | null>('@althar/runtime/Queries/LinesRead', {
  defaultValue: () => null,
})

export const WorktreeDetails = Context.Reference<boolean>('@althar/runtime/Queries/WorktreeDetails', { defaultValue: () => true })

/** A task as its board shows it, and as JSON: what the watcher compares with what it last said. */
export interface Shown {
  readonly read: ReadonlyArray<BoardSnapshot['tasks'][number]>
  readonly json: string
  /**
   * When the clock alone moves the card next, as this one was worked out (kit/git/standsOn.ts): with the card, as what is kept
   * of it may be another's by when it is asked, or no one's. Null where nothing it read turns on the time, or it isn't kept.
   */
  readonly turnsAt: number | null
}

/** The places as cards read them, with the workspace's worker each holder runs on, by its place in `holders`; none for here. */
export type PlacesRead = WorkPlaces & { readonly away: ReadonlyArray<string | undefined> }

/**
 * Where the read under way stands in the change feed, as it first asked: the cards it gives out are as of then, at least.
 * And what its kept cards' looks said (kit/git/standsOn.ts), each looked at once however many cards stood on it.
 */
export const ReadAt = Context.Reference<{
  at?: number
  places?: Deferred.Deferred<PlacesRead, SqlError.SqlError>
  readonly looked: Map<string, Promise<string>>
} | null>('@althar/runtime/Queries/ReadAt', {
  defaultValue: () => null,
})

/** A project's line, read once in a read: the cards that read it at once share it. */
const lineIn = (projectId: string) =>
  Effect.gen(function* () {
    const busy = yield* Busy
    const read = yield* LinesRead
    if (read === null) return yield* busy.line(projectId)
    const known = read.get(projectId)
    if (known !== undefined) return yield* Deferred.await(known)
    const line = Deferred.makeUnsafe<Line>()
    read.set(projectId, line)
    return yield* busy.line(projectId).pipe(Effect.onExit((exit) => Deferred.done(line, exit)))
  })

/**
 * A waiting task's place in its project's Up next (ADR-065), in the order it gets one (1 first): its tasks under way,
 * none of whose agents is at work, which continue, and its line, the tasks no agent has worked on yet, in one order;
 * whether it continues, whether it stands behind another, and whether the person put them in an order of their own.
 * Null where it is in neither: an agent of its is at work.
 */
export const placeOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
    if (task === undefined) return null
    const line = yield* lineIn(task.projectId)
    const at = line.order.indexOf(taskId)
    if (at < 0) return null
    return { place: at + 1, continues: !line.tasks.includes(taskId), behind: at > 0, reordered: line.reordered }
  })

export const queriesKit = Effect.gen(function* () {
  const context = yield* Effect.context<Store>()
  const instance = yield* Instance
  const config = yield* RuntimeConfig
  const reader = yield* Database.ReadLane
  const launches = yield* Launches
  // Each read reads a project's line once, however many of its cards wait in it, and where the feed stands once.
  const run = <A, E>(effect: Effect.Effect<A, E, Store>) =>
    Effect.provideContext(
      Effect.suspend(() => effect.pipe(Effect.provideService(LinesRead, new Map()), Effect.provideService(ReadAt, { looked: new Map() }))),
      context,
    )

  /*
   * A read a screen waits on, on the store's readers (persistence-sqlite's readLane.ts), inside `run`: each statement it
   * makes outside a transaction reads what was committed, on a worker, so it never waits for the writer nor holds up the
   * thread that answers the person. What it does in a transaction, as a thread keeps its gallery as it reads, is the
   * writer's; so is what it reads through another service, which reads with its own client, and that waits for a write
   * under way. A read after a command reads what the command did, as the command answers once it is committed.
   */
  const onReaders = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideService(effect, SqlClient.SqlClient, reader.client)

  /*
   * A read asked again while the same one is under way, with nothing committed to the store since that one began, waits
   * for it: several windows, and the edge, read the board and the home again on the same change. Where the store stood
   * as each began says so (`Database.ReadLane.version`): SQLite's count of what was committed, which every commit moves,
   * whether a change was recorded for it or not, read on the reader the read goes to, so a write under way holds neither.
   * Alike, nothing was committed between, so the one under way reads all this one would. A read is shared only with one
   * on its own lane, which counts on its own connection: one the person waits on never waits behind one that isn't.
   */
  const sharing = <A, E>() => {
    const going = new Map<string, { readonly version: string; readonly answer: Deferred.Deferred<A, E> }>()
    return (key: string, read: Effect.Effect<A, E, Store>) =>
      Effect.gen(function* () {
        const on = `${yield* Database.ReadPriority} ${key}`
        const now = yield* reader.version
        const under = going.get(on)
        // Where the one under way was stopped before it answered, this read is its own.
        if (under !== undefined && under.version === now)
          return yield* Deferred.await(under.answer).pipe(
            Effect.catchCause((cause) => (Cause.hasInterruptsOnly(cause) ? read : Effect.failCause(cause))),
          )
        const answer = Deferred.makeUnsafe<A, E>()
        going.set(on, { version: now, answer })
        return yield* read.pipe(
          Effect.onExit((exit) =>
            Effect.andThen(
              Effect.sync(() => {
                if (going.get(on)?.answer === answer) going.delete(on)
              }),
              Deferred.done(answer, exit),
            ),
          ),
        )
      })
  }
  const live = LIVE.map((state) => `'${state}'`).join(', ')

  const cursor = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [latest] = yield* sql<{ cursor: number }>`SELECT coalesce(max(cursor), 0) AS cursor FROM change_log`
    return latest?.cursor ?? 0
  })

  /*
   * The latest change of each task, of each project where it was of no task, and of no project at all: what tells a kept
   * card (cards.ts) that its task moved since it was worked out. Read from the feed as far as a read has seen, once, by
   * whichever read gets there first: the card watcher's, or a window's read ahead of it. What the watcher says of a card
   * it worked out is no change of anything, and is left out.
   */
  const movedAt = new Map<string, { readonly cursor: number; readonly projectId: string }>()
  const projectMovedAt = new Map<string, number>()
  /**
   * The commands that moved each task, or a project's own calls, by the task's or the project's id, in the order they
   * did, with who sent each (0124): what the watcher's `card` names as its cause, so a client holding the press lets go
   * on the card it moved. Each is kept until a round of the watcher that read the feed past it has said its card.
   */
  const causedBy = new Map<string, Array<{ readonly cursor: number; readonly actorId: string; readonly commandId: string }>>()
  /**
   * How far the feed is read for what it moved (`readUpTo`), its latest change of no project, and how far the watcher has
   * worked out, and written, the cards it moved.
   */
  const feed = { readTo: 0, anyMovedAt: 0, shownTo: 0 }
  const reading = yield* Semaphore.make(1)
  const readUpTo = (to: number) =>
    to <= feed.readTo
      ? Effect.void
      : reading.withPermit(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            while (feed.readTo < to) {
              // Each change with its task, as the ledger wrote it, or worked out where the feed's history isn't filled yet.
              const rows = yield* sql<{
                cursor: number
                projectId: string | null
                taskId: string | null
                actorId: string | null
                commandId: string | null
              }>`
                SELECT c.cursor, c.project_id, ${sql.unsafe(taskOfChange)} AS task_id, k.actor_id, k.command_id
                FROM change_log c LEFT JOIN change_log_causes k ON k.cursor = c.cursor
                WHERE c.cursor > ${feed.readTo} AND c.cursor <= ${to} AND c.aggregate_type <> 'card' ORDER BY c.cursor LIMIT ${CARD_CHANGES}`
              const moved = new Map<string, number>()
              for (const row of rows) {
                if (row.projectId === null) feed.anyMovedAt = row.cursor
                else if (row.taskId !== null) {
                  movedAt.set(row.taskId, { cursor: row.cursor, projectId: row.projectId })
                  moved.set(row.taskId, row.cursor)
                } else projectMovedAt.set(row.projectId, row.cursor)
                const of = row.taskId ?? row.projectId
                if (of !== null && row.actorId !== null && row.commandId !== null) {
                  const caused = causedBy.get(of)
                  const cause = { cursor: row.cursor, actorId: row.actorId, commandId: row.commandId }
                  if (caused === undefined) causedBy.set(of, [cause])
                  else caused.push(cause)
                }
              }
              // A task's card says how the tasks it waits for stand, and which wait for it (workspace/tasks/waits.ts): as one moves, so do
              // the cards of those it is linked with, kept or not.
              const changed = [...moved.keys()]
              for (let from = 0; from < changed.length; from += WAITS_BATCH) {
                const some = changed.slice(from, from + WAITS_BATCH)
                const linked = yield* sql<{ id: string; projectId: string; by: string }>`
                  SELECT w.task_id AS id, k.project_id, w.on_task_id AS by FROM task_waits w JOIN tasks k ON k.id = w.task_id
                    WHERE ${sql.in('w.on_task_id', some)}
                  UNION SELECT w.on_task_id AS id, k.project_id, w.task_id AS by FROM task_waits w JOIN tasks k ON k.id = w.on_task_id
                    WHERE ${sql.in('w.task_id', some)}`
                for (const one of linked) {
                  const at = moved.get(one.by) ?? 0
                  if ((movedAt.get(one.id)?.cursor ?? 0) < at) movedAt.set(one.id, { cursor: at, projectId: one.projectId })
                }
              }
              feed.readTo = rows.length < CARD_CHANGES ? to : (rows.at(-1)?.cursor ?? to)
            }
          }),
        )

  /**
   * Where the read under way stands in the feed, read once, with every change up to there read for what it moved. Far
   * behind, as the watcher works through a burst or a store's first launch reads its history, a read doesn't wait to
   * read it all: it gives out no kept card (`stillHolds`).
   */
  const readAt = Effect.gen(function* () {
    const held = yield* ReadAt
    if (held?.at !== undefined) return held.at
    const at = yield* cursor
    if (at - feed.readTo <= CARD_CHANGES) yield* readUpTo(at)
    if (held !== null) held.at ??= at
    return held?.at ?? at
  })

  const { forget, worktreesOf, gitOf, againstPullRequest, removedDiff, forkOf } = worktreeFacts(instance)

  const itemRows = (
    threadId: string,
    where: {
      readonly before?: number
      /** The first sequence read, where the page starts at a given item. */
      readonly from?: number
      /** Only items that are still open: what a cleared view carries into the thread (`openItem`). */
      readonly open?: boolean
      readonly itemId?: string
      readonly limit: number
      readonly reports?: boolean
    },
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const rows = yield* sql<ItemRow>`
        SELECT i.id, i.sequence, i.kind, i.content, s.agent_id, i.delivery_id,
          -- The model the item's turn ran on, as its delivery recorded it; a session's own is what it is on now,
          -- so an earlier round would take the name of the model it moved to. Else the session's, as before.
          COALESCE(d.model, s.model) AS model,
          u.state AS input_state, u.held_for_person AS input_held, u.disposition, u.dictated, i.created_at,
          EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries td ON td.id = di.delivery_id
            WHERE di.user_input_id = u.id AND td.state IN ('pending', 'delivered')) AS input_claimed,
          -- Queued, and the thread's last start since it was written failed, with no session since, live or not, and
          -- no wait for its worker said since: nothing reads it now.
          CASE WHEN u.state = 'queued' THEN EXISTS (SELECT 1 FROM thread_items f
            WHERE f.thread_id = i.thread_id AND f.kind = 'notice' AND json_extract(f.content, '$.startFailed') IS NOT NULL
              AND f.created_at >= u.accepted_at
              AND NOT EXISTS (SELECT 1 FROM thread_items w WHERE w.thread_id = f.thread_id AND w.kind = 'notice'
                AND w.sequence > f.sequence AND json_extract(w.content, '$.waitsForWorker') IS NOT NULL)
              AND NOT EXISTS (SELECT 1 FROM provider_sessions ps WHERE ps.thread_id = f.thread_id
                AND (ps.started_at > f.created_at OR ps.state IN ('starting', 'active', 'waiting_approval', 'cancelling'))))
            -- Or, as before starts that failed said so: the thread's last session failed to start after it was written. Not one
            -- whose worker was taken, which waits for it again; nor one a wait for its worker was said after.
            OR EXISTS (SELECT 1 FROM provider_sessions ps WHERE ps.id = (SELECT id FROM provider_sessions
                WHERE thread_id = i.thread_id ORDER BY started_at DESC, rowid DESC LIMIT 1)
              AND ps.state = 'failed' AND ps.ended_at >= u.accepted_at
              AND NOT EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'provider_session' AND e.aggregate_id = ps.id
                AND e.type = 'provider_session.failed' AND json_extract(e.payload, '$.workerTaken') = 1)
              AND NOT EXISTS (SELECT 1 FROM thread_items w WHERE w.thread_id = i.thread_id AND w.kind = 'notice'
                AND w.created_at >= ps.ended_at AND json_extract(w.content, '$.waitsForWorker') IS NOT NULL)) END
            AS input_unsent,
          (SELECT d.outcome FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS decision,
          (SELECT d.rule FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS rule,
          (SELECT d.reason FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS reason,
          (SELECT CASE d.decided_by_actor_id WHEN ${instance.systemId} THEN 'rules' WHEN ${instance.coordinatorId} THEN 'coordinator' ELSE 'person' END
            FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
            WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
            ORDER BY d.decided_at DESC, d.id DESC LIMIT 1) AS decided_by,
          -- Where the person answered a call that asked, or a question: the client it came over, and its device. None for
          -- what Althar decided, or for an answer from before decisions kept where they came from.
          CASE i.kind WHEN 'tool_call' THEN
            (SELECT ${sql.unsafe(ANSWERED_FROM)} FROM permission_requests r JOIN decisions d ON d.permission_request_id = r.id
              LEFT JOIN devices v ON v.id = d.sender_device_id
              WHERE r.provider_session_id = i.provider_session_id AND r.tool_call_id = i.tool_call_id
              ORDER BY d.decided_at DESC, d.id DESC LIMIT 1)
          WHEN 'question' THEN
            (SELECT ${sql.unsafe(ANSWERED_FROM)} FROM decisions d LEFT JOIN devices v ON v.id = d.sender_device_id
              WHERE d.attention_request_id = q.id ORDER BY d.decided_at DESC, d.id DESC LIMIT 1)
          END AS answered_from,
          q.state AS question_state, q.payload AS question_payload,
          -- A draft's revision, as its row has it, whatever wrote it: what Post and File send, read here rather than from the card.
          coalesce(idr.revision, rdr.revision) AS draft_revision,
          -- An agent's tool call that asks the person is the question it asks, which stands in its place.
          (x.tool_call_id IS NOT NULL) AS asks
        FROM thread_items i
        LEFT JOIN (SELECT provider_session_id, json_extract(content, '$.toolCallId') AS tool_call_id FROM thread_items
          WHERE thread_id = ${threadId} AND kind = 'question') x
          ON i.kind = 'tool_call' AND x.provider_session_id = i.provider_session_id AND x.tool_call_id = i.tool_call_id
        LEFT JOIN attention_requests q ON i.kind = 'question' AND q.id = i.subject_id
        LEFT JOIN issue_drafts idr ON i.kind = 'issue_draft' AND idr.id = i.subject_id
        LEFT JOIN review_drafts rdr ON i.kind = 'review_draft' AND rdr.id = i.subject_id
        LEFT JOIN turn_deliveries d ON d.id = i.delivery_id
        LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
        LEFT JOIN user_inputs u ON u.id = i.user_input_id
        WHERE i.thread_id = ${threadId}
          AND i.undone_at IS NULL
          -- A message taken back takes no place on a page; read by id, it says it was taken back.
          AND ${where.itemId === undefined ? sql`(u.state IS NULL OR u.state <> 'withdrawn')` : sql`i.id = ${where.itemId}`}
          AND ${where.before === undefined ? sql`1 = 1` : sql`i.sequence < ${where.before}`}
          AND ${where.from === undefined ? sql`1 = 1` : sql`i.sequence >= ${where.from}`}
          AND ${where.open === true ? sql.unsafe(openItem) : sql`1 = 1`}
          AND ${where.reports === true ? sql`i.kind = 'step_result'` : sql`1 = 1`}
        ORDER BY i.sequence DESC LIMIT ${where.limit + 1}`
      // One more than asked for says whether there are earlier ones.
      return { items: rows.slice(0, where.limit).toReversed(), earlier: rows.length > where.limit }
    })

  /** A task's issue and pull requests, as their external links last saw them, and the connection its issue is read through. */
  const linksOf = (taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const links = yield* sql<{
        id: string
        kind: string
        product: string
        ref: string
        key: string
        url: string
        snapshot: string
        listening: number
        connectionId: string | null
        partOf: number
      }>`
        SELECT id, kind, product, ref, key, url, snapshot, listening, connection_id, part_of FROM external_links WHERE task_id = ${taskId}
        ORDER BY created_at, rowid`
      const issueRows = links.filter((link) => link.kind === 'issue')
      const issueRow = issueRows[0]
      const summaryOf = (issueRow: (typeof links)[number]): IssueSummary | null => {
        const kept = parse(issueRow.snapshot)
        const product = PRODUCTS.find((candidate) => candidate === issueRow.product)
        if (product === undefined) return null
        const status = field(kept, 'status')
        const category = text(status, 'category')
        const priority = field(kept, 'priority')
        return {
          product,
          ref: issueRow.ref,
          key: issueRow.key,
          title: text(kept, 'title') || issueRow.key,
          url: issueRow.url,
          status: {
            name: text(status, 'name') || 'Todo',
            category:
              category === 'triage' || category === 'backlog' || category === 'started' || category === 'done' || category === 'cancelled'
                ? category
                : 'todo',
          },
          priority: priority === null || priority === undefined ? null : { level: text(priority, 'level'), name: text(priority, 'name') },
          container: text(kept, 'container') || null,
        }
      }
      // Each issue it came from, on any trackers, in the order they were tied to it: the first is the one a task always had.
      const issues = issueRows.flatMap((row) => {
        const summary = summaryOf(row)
        return summary === null
          ? []
          : [{ ...summary, ...(row.partOf === 1 ? { partOf: true } : {}), link: row.id, connectionId: row.connectionId }]
      })
      const issue = issueRow === undefined ? null : summaryOf(issueRow)
      // Where the project's rules push its leads' commits on their own, whether those here wait for the person, and why (ADR-072).
      const pushing = links.some((link) => link.kind === 'change') ? yield* Effect.flatMap(Changes, (all) => all.pushing(taskId)) : null
      // How its screenshots stand on each open pull request whose host takes them (ADR-077).
      const screenshots = links.some((link) => link.kind === 'change')
        ? yield* Effect.flatMap(PullRequestScreenshots, (all) => all.onChanges(taskId))
        : new Map<string, ScreenshotsOnChange>()
      const changes = yield* Effect.forEach(
        links.flatMap((link) => {
          const found = link.kind === 'change' ? changeOf(parse(link.snapshot), link.product, link.listening === 1) : null
          return found === null ? [] : [found]
        }),
        // Each knows its repository's folder here, as the record of its push says; an open one, how far that branch is ahead
        // of it: commits the person hasn't pushed yet.
        (found) =>
          Effect.gen(function* () {
            const [binding] = yield* sql<{
              slug: string
              folderId: string | null
              name: string | null
              below: string | null
              waitsFor: string | null
            }>`
              SELECT b.slug, c.folder_id, w.name,
                (SELECT coalesce(o.name, o.branch) FROM folders o WHERE o.id = w.waits_for) AS waits_for,
                (SELECT json_extract(l.snapshot, '$.words.short') || ' ' || json_extract(l.snapshot, '$.words.prefix') ||
                    json_extract(l.snapshot, '$.number')
                  FROM folders o JOIN repository_changes oc ON oc.folder_id = o.id
                  JOIN external_links l ON l.url = oc.pull_request_url AND l.kind = 'change' AND l.task_id = w.task_id
                  -- Its change below in the same repository, as Merge finds it: a branch of that name elsewhere isn't.
                  WHERE o.task_id = w.task_id AND o.binding_id = w.binding_id AND o.branch = w.toward AND o.id <> w.id
                    AND l.state = 'open'
                  ORDER BY l.created_at DESC LIMIT 1) AS below
              FROM repository_changes c JOIN repository_bindings b ON b.id = c.binding_id
              LEFT JOIN folders w ON w.id = c.folder_id
              WHERE c.pull_request_url = ${found.url} ORDER BY c.updated_at DESC LIMIT 1`
            return {
              ...found,
              slug: binding?.slug ?? null,
              // The change it belongs to: everything hangs on the change, never on a folder.
              ...(binding?.folderId == null
                ? {}
                : {
                    change: {
                      id: binding.folderId,
                      name: binding.name,
                      ...(binding.below === null || found.state !== 'open' ? {} : { below: binding.below }),
                      ...(binding.waitsFor === null || found.state !== 'open' ? {} : { waitsFor: binding.waitsFor }),
                    },
                  }),
            }
          }).pipe(
            Effect.flatMap((change) =>
              change.state !== 'open'
                ? Effect.succeed(change)
                : Effect.gen(function* () {
                    // Its repository's worktree, as the record of the push says; the task's first, where it doesn't.
                    const [here] = yield* sql<{
                      path: string
                      taskId: string
                      projectId: string
                      headCommit: string | null
                      base: string | null
                    }>`
                  SELECT w.path, w.task_id, w.project_id, (SELECT c.head_commit FROM repository_changes c WHERE c.pull_request_url = ${change.url}
                      ORDER BY c.updated_at DESC LIMIT 1) AS head_commit, coalesce(w.toward, b.default_base_ref, w.base_ref) AS base
                  FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
                  WHERE w.task_id = ${taskId} AND w.device_id = ${instance.deviceId} AND w.state = 'ready'
                    -- Switched to another change's branch, its folder says nothing of this one.
                    AND NOT EXISTS (SELECT 1 FROM folders a WHERE a.state = 'away'
                      AND a.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ${change.url} LIMIT 1))
                  ORDER BY w.id = (SELECT c.folder_id FROM repository_changes c WHERE c.pull_request_url = ${change.url} LIMIT 1) DESC,
                    b.created_at, b.rowid
                  LIMIT 1`
                    const held = pushing?.get(change.url)
                    const pictures = screenshots.get(change.url)
                    const green = yield* whenGreenOf(change.url, taskId, `${change.prefix}${change.number}`)
                    const shown = {
                      ...change,
                      ...(held === undefined ? {} : { pushing: held }),
                      ...(pictures === undefined ? {} : { screenshots: pictures }),
                      ...(green === undefined ? {} : { whenGreen: green }),
                    }
                    if (here === undefined || !(yield* there(here.path))) return withPushed(shown)
                    return withPushed({ ...shown, ...(yield* againstPullRequest(here, change.head, here.headCommit, here.base)) })
                  }),
            ),
          ),
        { concurrency: 'unbounded' },
      )
      return {
        issue,
        issueConnection: issueRow?.connectionId ?? null,
        // It does only part of its issue: its merge comments rather than closing it.
        ...(issueRow?.partOf === 1 ? { issuePartOf: true } : {}),
        fromIssues: issues,
        changes,
      }
    })

  /** A task's pull requests as its card reads them, and the repositories it merged here: what the coordinator is told of them. */
  const pullRequestsOf = (taskId: string): Effect.Effect<PullRequestFacts, SqlError.SqlError, Store> =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [task] = yield* sql<{ projectId: string }>`SELECT project_id FROM tasks WHERE id = ${taskId}`
      if (task === undefined) return { changes: [], merged: [], unmerged: 0 }
      const [links, said, host, seen] = yield* Effect.all(
        [
          linksOf(taskId),
          gitOf(taskId, { changed: false, here: true }),
          Effect.flatMap(Changes, (changes) => changes.hostsFor(task.projectId, taskId)),
          sql<{
            url: string
            updatedAt: string
          }>`SELECT url, updated_at FROM external_links WHERE task_id = ${taskId} AND kind = 'change'`,
        ],
        { concurrency: 'unbounded' },
      )
      const known = host.flatMap((one) => (one === null ? [] : [one]))
      // Each pull request's own host: the one whose address it is at, else the only one of its product; none where that can't be told.
      const hostOfChange = (change: ChangeSummary) => {
        const there = known.find((one) => change.url.startsWith(one.webUrl.replace(/\/$/, '') + '/'))
        if (there !== undefined) return there
        const same = known.filter((one) => one.product === change.product)
        return same.length === 1 ? same[0] : undefined
      }
      return {
        changes: links.changes.map((change) => {
          const one = hostOfChange(change)
          return {
            change,
            seenAt: seen.find((link) => link.url === change.url)?.updatedAt ?? null,
            host: one === undefined ? null : { name: one.name, connected: one.connected },
          }
        }),
        merged: said.merged.map(({ name, branch, remote, ahead }) => ({ name, branch, remote, ahead })),
        unmerged: said.here.length,
        // Commits after its last pull request merged or closed, in none yet (ADR-034).
        unshipped:
          links.changes.length === 0
            ? 0
            : (yield* Effect.flatMap(Changes, (changes) => changes.unshipped(taskId, { kept: true })).pipe(
                Effect.orElseSucceed(() => []),
              )).reduce((sum, one) => sum + one.commits.length, 0),
        // A Ship under way: what waits for it goes up as it ends.
        shipping:
          (yield* sql<{ one: number }>`
            SELECT 1 AS one FROM runs WHERE task_id = ${taskId} AND state IN ('running', 'suspended')
              AND json_extract(parameters, '$.ships') IS NOT NULL LIMIT 1`).length > 0,
      }
    })

  /*
   * Settled work doesn't change, so its card is worked out once, by when it settled: but for its pull requests, which its host
   * may close or merge after (an abandoned task's left open), and its worktrees, where the person may commit after it merged
   * with no agent on it (workflow/tasks/leftBehind.ts), so it is worked out again once what was seen of them moves on.
   */
  const settledCards = new Map<string, { readonly seen: string; readonly shown: Shown }>()

  /*
   * What the card watcher last worked out of each task's card (cardWatcher.ts), its card and its calls, and of its card alone. A read
   * can give out a card the watcher never saw: from what moves with no change recorded, as a commit made in a task's
   * worktree by hand, or the time. Where one does, the watcher's is dropped, so the task's next change is said whatever
   * its card comes to: back to what the watcher saw, a window holding the other would otherwise never hear of it.
   */
  const shownCards = new Map<string, { readonly whole: string; readonly card: string }>()
  /** The board's cards as the watcher last wrote them, which a cached read gives out, and those a read asked it to look at. */
  const projections = yield* boardProjections
  /*
   * Where each task the home shows stands, as the watcher last worked its card out, kept as each is worked out again:
   * what counts what waits on the person (the Dock's badge, the notifications, the projects' counts) reads these, and
   * never works a card out of its own. Read whole once, as the watcher starts.
   */
  const standing = new Map<string, HomeSnapshot['tasks'][number]>()
  /** Done once `standing` is read whole: what reads it waits for that. */
  const primed = yield* Deferred.make<void>()

  return {
    instance,
    config,
    reader,
    launches,
    run,
    onReaders,
    sharing,
    live,
    cursor,
    movedAt,
    projectMovedAt,
    causedBy,
    feed,
    readUpTo,
    readAt,
    forget,
    worktreesOf,
    gitOf,
    removedDiff,
    forkOf,
    itemRows,
    linksOf,
    pullRequestsOf,
    settledCards,
    shownCards,
    projections,
    standing,
    primed,
  }
})

export type QueriesKit = Effect.Success<typeof queriesKit>
