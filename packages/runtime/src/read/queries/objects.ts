import {
  type BoardCall,
  type DraftLeft,
  type BoardSnapshot,
  type CardObject,
  type FeedObject,
  type GoneObject,
  type ItemObject,
  OBJECT_KINDS,
  type ObjectKind,
  type ObjectsWanted,
  type ProjectObject,
  type ProjectSummary,
  touchesAny,
} from '@althar/contracts'
import { Cause, Deferred, Effect, Exit, Option, type Scope, Semaphore } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import { contentOf } from '../../store/threads/itemContent'
import type { ThreadChange } from './feed'
import { settledDrafts } from '../../workspace/tasks/settledDrafts'
import { callsIn } from './calls'
import { type Cards, onHome } from './cards'
import type { QueriesKit, Store } from './kit'
import type { Queries } from './queries'

/*
 * Objects on the feed (docs/plans/sync.md, Phase 1): what a change moved of what screens are made of, made once on the
 * store's readers and kept, however many watch, and sent with the change to each watch that asked for its kind. A
 * task's card as the watcher works it out (cardWatcher.ts), a thread's item as a window reads it one by one
 * (`shown`), a project as the projects list it.
 *
 * Each says where the feed stood as it was made (`at`), read before its rows: it shows every change up to there, and
 * may show some after. Of an object and a read of the same thing a client holds, it keeps whichever is newer by `at`,
 * a read being as new as the feed was when it was made. A card the watcher worked out is the one exception to how an
 * object is found again: it is read at where its round read the feed to, and said by a change after that, so it is
 * handed over for that change (`keep`), and sent with it though its `at` is lower. Any other change after an object's
 * `at` makes it again.
 *
 * Kept in memory, the newest used within `KEPT_BYTES` of their encoding, not in a table: an object is what reads give
 * out now, and one not kept is made again from the record as a read would make it, as after Althar starts. A table
 * would write each on the writer, as the watcher writes the board's cards, for every watch's sake: what the thread that
 * answers the person pays for is the reads it saves. Nothing of a kind no watch asks for is kept.
 */

/** About how much of their encoding the objects kept take: more than every screen of a few clients holds. */
const KEPT_BYTES = 32 * 1024 * 1024

/** How many objects the workspace makes at once, for every watch together: each may read a card's worktrees. */
const MADE_AT_ONCE = 8

/** How many changes' items, found through the records they show, are kept, by change: a few batches' worth. */
const FOUND_KEPT = 4_096

/**
 * The number each kind is worked out by, as `ConnectionInfo` says it: raised where the workspace changes what an object of it
 * says rather than its shape, so a client drops what it kept of that kind and reads it again.
 */
export const PROJECTIONS: Readonly<Record<ObjectKind, number>> = { card: 1, item: 1, project: 1 }

/** An object a change moved, by kind and id, and the thread an item is in. */
interface Moved {
  readonly kind: ObjectKind
  readonly id: string
  readonly threadId?: string
}

/** An object kept: about how long its encoding is, and the change it was handed over for, where it was. */
interface Kept {
  readonly object: FeedObject
  readonly size: number
  readonly for?: number
}

/**
 * The items a change moved, found through what they show, in whichever thread they are; or `unknown`, where it moves
 * items that can't be found cheaply (a session's model, which every item of its turns shows), and the change goes
 * without objects, so the client reads again what it touched.
 */
export type Found = ReadonlyArray<Row> | 'unknown'

/** An item, by id, and the thread it is in. */
export type Row = { readonly id: string; readonly threadId: string }

const keyOf = (kind: string, id: string) => `${kind}:${id}`
const kindOf = (object: FeedObject) => (object.kind === 'gone' ? object.of : object.kind)
/** The latest change a kept object holds for: where it was made, or the change it was handed over for. */
const holdsFor = (kept: Kept) => Math.max(kept.object.at, kept.for ?? 0)

/** What a change moves of items in the thread it is in, found by its own record. */
export const IN_THREAD = new Set(['thread_item', 'user_input', 'turn_delivery', 'provider_session'])
/** What moves items that stand for its record wherever they are: a card in the coordinator's thread, a call, a draft. */
export const BY_RECORD = new Set(['card', 'decision', 'attention_request', 'issue_draft', 'review_draft'])

/**
 * A task's card as an object: its board's card and the calls it waits on, where it shows, when the clock alone moves it
 * next, and, apart, what is so only on this computer (who works Local here). Another task it names as it waits for a
 * place or a checkout is named by id alone, as the card of a project a client may not see would otherwise say what it
 * is; the client fills it in from that task's own card. Gone where the task has no card and waits on no call; a
 * project's own calls (`own`) are its card whatever they are.
 */
export const cardObject = (input: {
  readonly id: string
  readonly projectId: string
  readonly at: number
  readonly task: BoardSnapshot['tasks'][number] | undefined
  readonly calls: ReadonlyArray<BoardCall>
  readonly turnsAt: number | null
  readonly deviceId: string
  readonly own?: boolean
  /** A project's own card: the issue drafts its settled tasks left, which wait at the end of its coordinator's conversation. */
  readonly drafts?: ReadonlyArray<DraftLeft>
}): CardObject | GoneObject => {
  const { task, calls } = input
  if (task === undefined && calls.length === 0 && input.own !== true) return { kind: 'gone', of: 'card', id: input.id, at: input.at }
  const plan = task?.plan
  const local = plan != null && 'localTaken' in plan ? { localTaken: plan.localTaken ?? null } : undefined
  const shared =
    task === undefined
      ? null
      : {
          ...task,
          ...(plan == null || local === undefined
            ? {}
            : { plan: Object.fromEntries(Object.entries(plan).filter(([key]) => key !== 'localTaken')) as typeof plan }),
          queued:
            task.queued === null || task.queued.holders === undefined
              ? task.queued
              : {
                  ...task.queued,
                  holders: task.queued.holders.map((holder) =>
                    holder.taskId === input.id
                      ? holder
                      : { taskId: holder.taskId, title: '', threadId: null, kept: holder.kept, running: [] },
                  ),
                },
          ...(task.waitsForCheckout?.why === 'taken'
            ? { waitsForCheckout: { ...task.waitsForCheckout, by: { taskId: task.waitsForCheckout.by.taskId, title: '' } } }
            : {}),
        }
  return {
    kind: 'card',
    id: input.id,
    projectId: input.projectId,
    at: input.at,
    task: shared,
    calls,
    onHome: task !== undefined && onHome(task),
    settled: task?.phase === 'settled',
    turnsAt: input.turnsAt === null || !Number.isFinite(input.turnsAt) ? null : new Date(input.turnsAt).toISOString(),
    ...(input.drafts === undefined || input.drafts.length === 0 ? {} : { drafts: input.drafts }),
    ...(local === undefined
      ? {}
      : {
          here: {
            deviceId: input.deviceId,
            localTaken: local.localTaken === null ? null : { taskId: local.localTaken.taskId },
          },
        }),
  }
}

/** A project as an object: as the projects list it, and how many tasks it settled; gone where it is archived or removed. */
export const projectObject = (
  id: string,
  at: number,
  listed: { readonly project: ProjectSummary; readonly settledTotal: number } | undefined,
): ProjectObject | GoneObject =>
  listed === undefined
    ? { kind: 'gone', of: 'project', id, at }
    : { kind: 'project', id, at, project: listed.project, settledTotal: listed.settledTotal }

/** What a change is of, and the thread it is in: what finds the items it moved. */
type Moving = Pick<ThreadChange, 'aggregateType' | 'aggregateId' | 'threadId'>

/** The items a change moved through the records they show, found for it alone (`itemsMoved` finds a batch's at once). */
const lookUp = (change: Moving, itemsOf: ReadonlyMap<string, Found>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { aggregateType: type, aggregateId: id, threadId } = change
    switch (type) {
      case 'thread_item':
        return itemsOf.get(id) ?? [{ id, threadId: threadId ?? '' }]
      // A session's model is what each item of its turns names, where the turn kept none, and its state says whether a
      // message waiting in its thread is read: more than is found cheaply.
      case 'provider_session':
        return 'unknown'
      // A message delivered changes its input, not its item, and so does the turn that took it: what shows it moves.
      case 'user_input':
        return yield* sql<Row>`SELECT id, thread_id FROM thread_items WHERE thread_id = ${threadId} AND user_input_id = ${id}`
      case 'turn_delivery':
        return yield* sql<Row>`
          SELECT i.id, i.thread_id FROM turn_delivery_inputs di JOIN thread_items i ON i.user_input_id = di.user_input_id
          WHERE di.delivery_id = ${id} AND i.thread_id = ${threadId}`
      // A task's card in a coordinator's thread is its card.
      case 'card':
        return yield* sql<Row>`SELECT id, thread_id FROM thread_items WHERE subject_id = ${id} AND kind = 'task'`
      case 'attention_request':
        return yield* sql<Row>`SELECT id, thread_id FROM thread_items WHERE subject_id = ${id} AND kind = 'question'`
      case 'issue_draft':
      case 'review_draft':
        return yield* sql<Row>`SELECT id, thread_id FROM thread_items WHERE subject_id = ${id} AND kind = ${type}`
      // A call answered: the tool call whose permission it decides, or the question it answers.
      case 'decision':
        return yield* sql<Row>`
          SELECT i.id, i.thread_id FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
            JOIN thread_items i ON i.provider_session_id = r.provider_session_id AND i.tool_call_id = r.tool_call_id
            WHERE d.id = ${id} AND i.kind = 'tool_call'
          UNION SELECT i.id, i.thread_id FROM decisions d JOIN thread_items i ON i.subject_id = d.attention_request_id
            WHERE d.id = ${id} AND i.kind = 'question'`
      default:
        return []
    }
  })

/**
 * The items each of a batch's changes moved through the records they show, in order: what the feed sends with a
 * watch's changes (`objectsFor`) and what a collection caught up since a place reads (collections.ts) alike. An item
 * changed moves itself, and as a question, the tool call it asks for, which it stands in place of; a notice that a
 * thread's start failed moves whether each message waiting there is read, which isn't found cheaply.
 */
export const itemsMoved = (changes: ReadonlyArray<Moving>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    // The batch's items changed, read once: a question's tool call, and a notice that a start failed.
    const ids = changes.flatMap((change) => (change.aggregateType === 'thread_item' ? [change.aggregateId] : []))
    const itemsOf = new Map<string, Found>()
    if (ids.length > 0) {
      const rows = yield* sql<{
        id: string
        threadId: string
        kind: 'question' | 'notice'
        providerSessionId: string | null
        content: string
      }>`
        SELECT id, thread_id, kind, provider_session_id, content FROM thread_items
        WHERE id IN ${sql.in(ids)} AND kind IN ('question', 'notice')`
      for (const row of rows) {
        if (row.kind === 'notice') {
          const notice = contentOf('notice', row.content)
          if (notice?.startFailed !== undefined || notice?.waitsForWorker !== undefined) itemsOf.set(row.id, 'unknown')
          continue
        }
        // Its tool call shows whether it asks, by the call's own columns.
        const toolCallId = contentOf('question', row.content)?.toolCallId
        const [call] =
          toolCallId === undefined || row.providerSessionId === null
            ? []
            : yield* sql<Row>`
                SELECT id, thread_id FROM thread_items
                WHERE provider_session_id = ${row.providerSessionId} AND tool_call_id = ${toolCallId}`
        itemsOf.set(row.id, [{ id: row.id, threadId: row.threadId }, ...(call === undefined ? [] : [call])])
      }
    }
    return yield* Effect.forEach(changes, (change) => lookUp(change, itemsOf))
  })

/** A task's row, as a card is made from it. */
export interface CardRow {
  readonly id: string
  readonly projectId: string
  readonly state: string
  readonly createdAt: string
  readonly settledAt: string | null
}

/**
 * A task's card as an object, from its row and its project's calls, as the feed and a collection's read make it alike:
 * as a board reads it, so one that came out other than the watcher last said, moved by what no change says, is said again.
 */
export const taskCard =
  (deviceId: string, { cardSeen, turnsAt }: Pick<Cards, 'cardSeen' | 'turnsAt'>) =>
  (row: CardRow, at: number, calls: ReadonlyArray<{ readonly call: BoardCall }>) =>
    Effect.map(cardSeen(row), (shown) => cardOfRow(deviceId, turnsAt, row, at, calls, shown.read[0]))

/** The same, for a read a screen opens on: its card at once, as last written, with no word from git (`Cards.atOnce`). */
export const taskCardAtOnce =
  (deviceId: string, { atOnce, turnsAt }: Pick<Cards, 'atOnce' | 'turnsAt'>) =>
  (
    row: CardRow & { readonly view: string | null; readonly keptAt: string | null },
    at: number,
    calls: ReadonlyArray<{ readonly call: BoardCall }>,
  ) =>
    Effect.map(atOnce(row), ([task]) => cardOfRow(deviceId, turnsAt, row, at, calls, task))

const cardOfRow = (
  deviceId: string,
  turnsAt: Cards['turnsAt'],
  row: CardRow,
  at: number,
  calls: ReadonlyArray<{ readonly call: BoardCall }>,
  task: BoardSnapshot['tasks'][number] | undefined,
) =>
  cardObject({
    id: row.id,
    projectId: row.projectId,
    at,
    task,
    calls: calls.filter((one) => one.call.taskId === row.id).map((one) => one.call),
    turnsAt: turnsAt(row.id),
    deviceId,
  })

/**
 * A project's own card: the calls of no task, which wait in its coordinator's conversation, and the issue drafts its
 * settled tasks left, which wait at the end of it (`settledDrafts`).
 */
export const ownCard = (
  deviceId: string,
  projectId: string,
  at: number,
  calls: ReadonlyArray<{ readonly call: BoardCall }>,
  drafts: ReadonlyArray<DraftLeft>,
) =>
  cardObject({
    id: projectId,
    projectId,
    at,
    task: undefined,
    calls: calls.filter((one) => one.call.taskId === null).map((one) => one.call),
    turnsAt: null,
    deviceId,
    own: true,
    drafts,
  })

/**
 * The objects the feed sends, kept as made: `keep`, for the cards the watcher worked out as it said so, `asking`, which
 * says while a watch asks for which kinds, and `objectsFor`, the objects a batch of a watch's changes moved, each made
 * once whoever asks.
 */
export const objectReads = (
  { run, onReaders, cursor, instance }: QueriesKit,
  cards: Cards,
  reads: Pick<Queries['Service'], 'shown' | 'projectListed'>,
) => {
  const made = new Map<string, Kept>()
  let bytes = 0
  /** How many watches ask for each kind now: what none asks for isn't kept. */
  const asked: Record<ObjectKind, number> = { card: 0, item: 0, project: 0 }
  /** The objects being made now, by key: one asked for meanwhile waits for it rather than making it again. */
  const making = new Map<string, Deferred.Deferred<FeedObject | undefined>>()
  /** What the workspace makes at once, for every watch. */
  const makingNow = Semaphore.makeUnsafe(MADE_AT_ONCE)
  /** The items each change moved through the records they show, by its cursor: found once for every watch. */
  const found = new Map<number, Deferred.Deferred<Found>>()

  const forget = (key: string) => {
    const kept = made.get(key)
    if (kept === undefined) return
    made.delete(key)
    bytes -= kept.size
  }

  /**
   * Keeps an object where it holds for a later change than the one kept, as the newest used: those used longest ago go
   * once the kept take more than `KEPT_BYTES`. One handed over for a change (`forChange`) holds for that change.
   */
  const keep = (object: FeedObject, forChange?: number): FeedObject => {
    const kind = kindOf(object)
    const key = keyOf(kind, object.id)
    const kept = made.get(key)
    const next: Kept = { object, size: JSON.stringify(object).length, ...(forChange === undefined ? {} : { for: forChange }) }
    if (kept !== undefined && holdsFor(kept) > holdsFor(next)) return kept.object
    forget(key)
    if (!(kind in asked) || asked[kind as ObjectKind] === 0) return object
    made.set(key, next)
    bytes += next.size
    for (const [oldest] of made) {
      if (bytes <= KEPT_BYTES) break
      forget(oldest)
    }
    return object
  }

  /** While the scope is open, a watch asks for these kinds; once none does, what was kept of one goes. */
  const asking = (wanted: ObjectsWanted): Effect.Effect<void, never, Scope.Scope> => {
    const kinds = OBJECT_KINDS.filter((kind) => wanted.kinds.includes(kind))
    return Effect.acquireRelease(
      Effect.sync(() => kinds.forEach((kind) => (asked[kind] += 1))),
      () =>
        Effect.sync(() => {
          for (const kind of kinds) asked[kind] -= 1
          for (const [key, kept] of made) if (asked[kindOf(kept.object) as ObjectKind] === 0) forget(key)
        }),
    ).pipe(Effect.asVoid)
  }

  const cardOf = taskCard(instance.deviceId, cards)

  /** A task's card, or a project's own calls, made as the watcher works it out: where the feed stood first, then its rows. */
  const makeCard = (id: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* cursor
      const [row] = yield* sql<CardRow>`SELECT id, project_id, state, created_at, settled_at FROM tasks WHERE id = ${id}`
      if (row === undefined) {
        const [project] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE id = ${id}`
        if (project === undefined) return { kind: 'gone', of: 'card', id, at } satisfies GoneObject
        return ownCard(instance.deviceId, id, at, yield* callsIn(id), yield* settledDrafts(id))
      }
      return yield* cardOf(row, at, yield* callsIn(row.projectId))
    })

  /** A thread's item as a window reads it: gone where the thread keeps it for Althar alone, or has it no more. */
  const makeItem = (threadId: string, id: string) =>
    Effect.gen(function* () {
      const at = yield* cursor
      const exit = yield* Effect.exit(reads.shown(threadId, id))
      if (Exit.isSuccess(exit))
        return exit.value === null
          ? ({ kind: 'gone', of: 'item', id, at } satisfies GoneObject)
          : ({ kind: 'item', id, threadId, at, item: exit.value } satisfies ItemObject)
      const failed = Cause.findErrorOption(exit.cause)
      if (Option.isSome(failed) && failed.value instanceof NotFound) return { kind: 'gone', of: 'item', id, at } satisfies GoneObject
      return yield* Effect.failCause(exit.cause)
    })

  const makeProject = (id: string) =>
    Effect.gen(function* () {
      const at = yield* cursor
      return projectObject(id, at, yield* reads.projectListed(id))
    })

  /**
   * An object that holds for the change at `at`: the one kept, else made once, whoever asks meanwhile. Undefined where it
   * couldn't be made: the change it goes with is sent without objects, and the client reads again what it touched.
   */
  const objectAt = (moved: Moved, at: number): Effect.Effect<FeedObject | undefined> =>
    Effect.gen(function* () {
      const key = keyOf(moved.kind, moved.id)
      const kept = made.get(key)
      if (kept !== undefined && holdsFor(kept) >= at) {
        // The newest used is the last let go.
        made.delete(key)
        made.set(key, kept)
        return kept.object
      }
      const under = making.get(key)
      if (under !== undefined) {
        const found = yield* Deferred.await(under)
        if (found !== undefined && found.at >= at) return found
      }
      const done = Deferred.makeUnsafe<FeedObject | undefined>()
      making.set(key, done)
      const make: Effect.Effect<FeedObject, unknown, Store> =
        moved.kind === 'card'
          ? makeCard(moved.id)
          : moved.kind === 'item'
            ? makeItem(moved.threadId ?? '', moved.id)
            : makeProject(moved.id)
      return yield* makingNow
        .withPermits(1)(run(onReaders(make)))
        .pipe(
          Effect.map((one): FeedObject => keep(one)),
          Effect.catchCause((cause) =>
            Effect.as(
              Effect.logWarning('Could not make an object for the feed: its change goes without one', cause).pipe(
                Effect.annotateLogs({ kind: moved.kind, id: moved.id }),
              ),
              undefined,
            ),
          ),
          Effect.onExit((exit) =>
            Effect.andThen(
              Effect.sync(() => {
                if (making.get(key) === done) making.delete(key)
              }),
              Deferred.done(done, Exit.isSuccess(exit) ? exit : Exit.succeed(undefined)),
            ),
          ),
        )
    })

  /**
   * The items each of a batch's changes moved through the records they show, by cursor, found once for every watch: of
   * a change in a thread a watch follows, by its own record, and of one that moves an item wherever it is (a card, a
   * call answered, a draft), by the record it stands for. An item changed moves itself, and as a question, the tool
   * call it asks for, which it stands in place of; a notice that a thread's start failed moves whether each message
   * waiting there is read, which isn't found cheaply.
   */
  const foundFor = (changes: ReadonlyArray<ThreadChange>, threads: ReadonlySet<string>) =>
    Effect.gen(function* () {
      const each = new Map<number, Found>()
      const mine: Array<{ readonly change: ThreadChange; readonly done: Deferred.Deferred<Found> }> = []
      for (const change of changes) {
        const wanted = BY_RECORD.has(change.aggregateType)
          ? threads.size > 0
          : IN_THREAD.has(change.aggregateType) && change.threadId !== null && threads.has(change.threadId)
        if (!wanted) continue
        const under = found.get(change.cursor)
        if (under !== undefined) {
          each.set(change.cursor, yield* Deferred.await(under))
          continue
        }
        const done = Deferred.makeUnsafe<Found>()
        found.set(change.cursor, done)
        mine.push({ change, done })
      }
      for (const [oldest] of found) {
        if (found.size <= FOUND_KEPT) break
        found.delete(oldest)
      }
      if (mine.length === 0) return each
      const looked = yield* run(onReaders(itemsMoved(mine.map(({ change }) => change)))).pipe(
        Effect.orElseSucceed(() => mine.map((): Found => 'unknown')),
        // Interrupted, what waits on it is let go as not found, and the next to ask finds it again.
        Effect.onExit((exit) =>
          Exit.isSuccess(exit)
            ? Effect.void
            : Effect.forEach(
                mine,
                ({ change, done }) =>
                  Effect.andThen(
                    Effect.sync(() => found.delete(change.cursor)),
                    Deferred.succeed(done, 'unknown'),
                  ),
                { discard: true },
              ),
        ),
      )
      for (const [index, { change, done }] of mine.entries()) {
        const one = looked[index] ?? 'unknown'
        each.set(change.cursor, one)
        yield* Deferred.succeed(done, one)
      }
      return each
    })

  /** What a change moved of what a watch asks: its card, its project as listed, items of a thread followed; or `unknown`. */
  const movedBy = (change: ThreadChange, kinds: ReadonlySet<string>, threads: ReadonlySet<string>, items: ReadonlyMap<number, Found>) => {
    const moved: Array<Moved> = []
    if (kinds.has('card') && change.aggregateType === 'card') moved.push({ kind: 'card', id: change.aggregateId })
    if (kinds.has('project') && change.projectId !== null && touchesAny(change, 'projects'))
      moved.push({ kind: 'project', id: change.projectId })
    if (kinds.has('item')) {
      const its = items.get(change.cursor)
      if (its === 'unknown') return 'unknown'
      for (const item of its ?? []) if (threads.has(item.threadId)) moved.push({ kind: 'item', id: item.id, threadId: item.threadId })
    }
    return moved
  }

  /**
   * The objects a watch's batch of changes moved, of what it asked for, by the cursor of the change each goes with: the
   * last of the batch that moved it, so several changes to one go as its newest, once. A change that moved some, all of
   * them sent with later changes, is given none (`[]`): the client has them coming. One whose objects couldn't all be
   * made, or that moved items not found cheaply, is left out, and goes without, so the client reads again what it touched.
   */
  const objectsFor = (changes: ReadonlyArray<ThreadChange>, wanted: ObjectsWanted) =>
    Effect.gen(function* () {
      const kinds = new Set(wanted.kinds.filter((kind) => (OBJECT_KINDS as ReadonlyArray<string>).includes(kind)))
      const threads = new Set(wanted.threads ?? [])
      const sent = new Map<number, Array<FeedObject>>()
      if (kinds.size === 0) return sent
      const items = kinds.has('item') && threads.size > 0 ? yield* foundFor(changes, threads) : new Map<number, Found>()
      const unmade = new Set<number>()
      const movedAt = new Map<string, { readonly moved: Moved; readonly cursor: number }>()
      for (const change of changes) {
        const moved = movedBy(change, kinds, threads, items)
        if (moved === 'unknown') {
          unmade.add(change.cursor)
          continue
        }
        if (moved.length > 0) sent.set(change.cursor, [])
        for (const one of moved) {
          const key = keyOf(one.kind, one.id)
          movedAt.delete(key)
          movedAt.set(key, { moved: one, cursor: change.cursor })
        }
      }
      yield* Effect.forEach(
        movedAt.values(),
        ({ moved, cursor: at }) =>
          Effect.map(objectAt(moved, at), (object) => {
            if (object === undefined) unmade.add(at)
            else sent.get(at)?.push(object)
          }),
        { concurrency: MADE_AT_ONCE, discard: true },
      )
      for (const at of unmade) sent.delete(at)
      // In the same order whichever was made first.
      for (const objects of sent.values()) objects.sort((a, b) => keyOf(kindOf(a), a.id).localeCompare(keyOf(kindOf(b), b.id)))
      return sent
    })

  return {
    /** Keeps a card the watcher worked out, read at its `at`, for the change that said so, while a watch asks for cards. */
    keep: (object: FeedObject, forChange: number) => void keep(object, forChange),
    asking,
    objectsFor,
  }
}

export type Objects = ReturnType<typeof objectReads>
