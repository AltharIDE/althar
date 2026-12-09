import {
  type BoardCall,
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
import { Cause, Deferred, Effect, Exit, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../kit/errors/errors'
import type { ThreadChange } from './feed'
import { callsIn } from './calls'
import { type Cards, onHome } from './cards'
import type { QueriesKit, Store } from './kit'
import type { Queries } from './queries'

/*
 * Objects on the feed (docs/plans/sync.md, Phase 1): what a change moved of what screens are made of, made once on the
 * store's readers and kept, however many watch, and sent with the change to each watch that asked for its kind. A
 * task's card as the watcher works it out (cardWatcher.ts), a thread's item as a window reads it one by one
 * (`shown`), a project as the projects list it. Each is kept with where the feed stood as it was made (`at`), read
 * before its rows, so it says at least everything up to there: a change at or before that is sent the one kept, and
 * one after it makes it again. The watcher hands over each card it says changed, as it says so, so a card is worked
 * out once for the board's cached reads and every watch.
 *
 * Kept in memory, the newest `KEPT_OBJECTS` used, not in a table: an object is what reads give out now, and one not
 * kept is made again from the record as a read would make it, as after Althar starts. A table would write each on the
 * writer, as the watcher writes the board's cards, for every watch's sake: what the thread that answers the person
 * pays for is the reads it saves.
 */

/** How many objects are kept made: more than every screen of every client holds. */
const KEPT_OBJECTS = 20_000

/** How many objects a batch of changes makes at once: each may read a card's worktrees. */
const MADE_AT_ONCE = 8

/**
 * The number each kind is worked out by, as `ConnectionInfo` says it: raised where the home changes what an object of it
 * says rather than its shape, so a client drops what it kept of that kind and reads it again.
 */
export const PROJECTIONS: Readonly<Record<ObjectKind, number>> = { card: 1, item: 1, project: 1 }

/** An object a change moved, by kind and id, and the thread an item is in. */
interface Moved {
  readonly kind: ObjectKind
  readonly id: string
  readonly threadId?: string
}

const keyOf = (kind: string, id: string) => `${kind}:${id}`
const kindOf = (object: FeedObject) => (object.kind === 'gone' ? object.of : object.kind)

/**
 * A task's card as an object: its board's card and the calls it waits on, where it shows, when the clock alone moves it
 * next, and, apart, what is so only on this computer (who works Local here). Another task it names as it waits for a
 * place or a checkout is named by id alone, as the card of a project a client may not see would otherwise say its title.
 * Gone where the task has no card and waits on no call; a project's own calls (`own`) are its card whatever they are.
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
              : { ...task.queued, holders: task.queued.holders.map((holder) => ({ ...holder, title: '' })) },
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

/**
 * The objects the feed sends, kept as made: `keep`, for what the watcher worked out as it said so, and `objectsFor`, the
 * objects a batch of a watch's changes moved, each made once whoever asks.
 */
export const objectReads = (
  { run, onReaders, cursor, instance }: QueriesKit,
  { cardOnBoard, turnsAt }: Cards,
  reads: Pick<Queries['Service'], 'shown' | 'projectListed'>,
) => {
  const made = new Map<string, FeedObject>()
  /** The objects being made now, by key: one asked for meanwhile waits for it rather than making it again. */
  const making = new Map<string, Deferred.Deferred<FeedObject | undefined>>()

  /** Keeps an object, where it is newer than the one kept: the newest used are kept, the one used longest ago let go. */
  const keep = (object: FeedObject) => {
    const key = keyOf(kindOf(object), object.id)
    const kept = made.get(key)
    if (kept !== undefined && kept.at > object.at) return kept
    made.delete(key)
    made.set(key, object)
    if (made.size > KEPT_OBJECTS) {
      const oldest = made.keys().next().value
      if (oldest !== undefined) made.delete(oldest)
    }
    return object
  }

  /** A task's card, or a project's own calls, made as the watcher works it out: where the feed stood first, then its rows. */
  const makeCard = (id: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const at = yield* cursor
      const [row] = yield* sql<{ id: string; projectId: string; state: string; createdAt: string; settledAt: string | null }>`
        SELECT id, project_id, state, created_at, settled_at FROM tasks WHERE id = ${id}`
      if (row === undefined) {
        const [project] = yield* sql<{ id: string }>`SELECT id FROM projects WHERE id = ${id}`
        if (project === undefined) return { kind: 'gone', of: 'card', id, at } satisfies GoneObject
        const calls = (yield* callsIn(id)).filter((one) => one.call.taskId === null).map((one) => one.call)
        return cardObject({ id, projectId: id, at, task: undefined, calls, turnsAt: null, deviceId: instance.deviceId, own: true })
      }
      const shown = yield* cardOnBoard(row)
      const calls = (yield* callsIn(row.projectId)).filter((one) => one.call.taskId === id).map((one) => one.call)
      return cardObject({
        id,
        projectId: row.projectId,
        at,
        task: shown.read[0],
        calls,
        turnsAt: turnsAt(id),
        deviceId: instance.deviceId,
      })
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
   * An object as made at `at` or after: the one kept, else made once, whoever asks meanwhile. Undefined where it couldn't
   * be made: the change it goes with is sent without objects, and the client reads again what it touched.
   */
  const objectAt = (moved: Moved, at: number): Effect.Effect<FeedObject | undefined> =>
    Effect.gen(function* () {
      const key = keyOf(moved.kind, moved.id)
      const kept = made.get(key)
      if (kept !== undefined && kept.at >= at) return keep(kept)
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
      const object = yield* run(onReaders(make)).pipe(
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
      return object
    })

  /**
   * The items a message's input moved, as it was delivered, withdrawn or held (`user_input`), or as the turn that took it
   * moved (`turn_delivery`), which says whether it is claimed: those that show it, in its thread.
   */
  const itemsOfInput = (threadId: string, change: ThreadChange) =>
    run(
      onReaders(
        Effect.flatMap(SqlClient.SqlClient, (sql) =>
          change.aggregateType === 'user_input'
            ? sql<{ id: string }>`SELECT id FROM thread_items WHERE thread_id = ${threadId} AND user_input_id = ${change.aggregateId}`
            : sql<{ id: string }>`
                SELECT i.id FROM turn_delivery_inputs di JOIN thread_items i ON i.user_input_id = di.user_input_id
                WHERE di.delivery_id = ${change.aggregateId} AND i.thread_id = ${threadId}`,
        ),
      ),
    ).pipe(Effect.orElseSucceed(() => []))

  /** What a change moved of what `wanted` asks: its card, its project as listed, an item of a thread followed. */
  const movedBy = (change: ThreadChange, kinds: ReadonlySet<string>, threads: ReadonlySet<string>) =>
    Effect.gen(function* () {
      const moved: Array<Moved> = []
      if (kinds.has('card') && change.aggregateType === 'card') moved.push({ kind: 'card', id: change.aggregateId })
      if (kinds.has('project') && change.projectId !== null && touchesAny(change, 'projects'))
        moved.push({ kind: 'project', id: change.projectId })
      if (kinds.has('item') && change.threadId !== null && threads.has(change.threadId)) {
        const threadId = change.threadId
        if (change.aggregateType === 'thread_item') moved.push({ kind: 'item', id: change.aggregateId, threadId })
        // A message delivered changes its input, not its item, and so does the turn that took it: what shows it moves with them.
        if (change.aggregateType === 'user_input' || change.aggregateType === 'turn_delivery')
          for (const item of yield* itemsOfInput(threadId, change)) moved.push({ kind: 'item', id: item.id, threadId })
      }
      return moved
    })

  /**
   * The objects a watch's batch of changes moved, of what it asked for, by the cursor of the change each goes with: the
   * last of the batch that moved it, so several changes to one go as its newest, once. A change that moved some, all of
   * them sent with later changes, is given none (`[]`): the client has them coming. One whose objects couldn't all be
   * made is left out, and goes without, so the client reads again what it touched.
   */
  const objectsFor = (changes: ReadonlyArray<ThreadChange>, wanted: ObjectsWanted) =>
    Effect.gen(function* () {
      const kinds = new Set(wanted.kinds.filter((kind) => (OBJECT_KINDS as ReadonlyArray<string>).includes(kind)))
      const threads = new Set(wanted.threads ?? [])
      const sent = new Map<number, Array<FeedObject>>()
      if (kinds.size === 0) return sent
      const movedAt = new Map<string, { readonly moved: Moved; readonly cursor: number }>()
      for (const change of changes) {
        const moved = yield* movedBy(change, kinds, threads)
        if (moved.length > 0) sent.set(change.cursor, [])
        for (const one of moved) {
          const key = keyOf(one.kind, one.id)
          movedAt.delete(key)
          movedAt.set(key, { moved: one, cursor: change.cursor })
        }
      }
      const unmade = new Set<number>()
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
    /** Keeps a card the watcher worked out, at the cursor of the change that said so. */
    keep: (object: FeedObject) => void keep(object),
    objectsFor,
  }
}

export type Objects = ReturnType<typeof objectReads>
