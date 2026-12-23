import { Effect } from 'effect'

import type { BoardSnapshot } from '../api/tasks'
import type { HeardEvent } from '../api/workspace'
import type { CardObject, FeedObject, GoneObject } from '../sync/objects'
import { canonical } from './hearing'
import type { Client, Server } from './server'

/*
 * An object equals its read (sync plan, 1.6): what a watch was sent of a card, an item or a project is what reads of
 * the same give a client, made into an object as the contract says each is made (sync/objects.ts). A case lets what it
 * started settle and its watch hear all of it, then asks once of the newest of each: none differs, as every change that
 * moved one after sent it again. What the reads are made into is worked out from them alone, never from the object they
 * are compared with, so one that says what is no longer so is told apart.
 */

/** The objects a watch's changes carried, in the order they came. */
export const heardObjects = (heard: ReadonlyArray<HeardEvent>): ReadonlyArray<FeedObject> =>
  heard.flatMap((event) => (event._tag === 'Changed' && event.objects !== undefined ? event.objects : []))

const keyOf = (object: FeedObject) => `${object.kind === 'gone' ? object.of : object.kind}:${object.id}`

/** The newest of each object, by kind and id, as a client keeps them: of two, the one made later. */
export const newestObjects = (objects: ReadonlyArray<FeedObject>) => {
  const kept = new Map<string, FeedObject>()
  for (const object of objects) {
    const before = kept.get(keyOf(object))
    if (before === undefined || before.at <= object.at) kept.set(keyOf(object), object)
  }
  return [...kept.values()]
}

/**
 * A task's card as the contract makes one from its board's card and the calls it waits on: another task it names as it
 * waits named by id alone, who works Local on the server's computer apart (`here`), whether Home shows it as Home's
 * read lists it, and when the clock moves it, where the adapter says. Gone with neither a card nor a call, unless it is
 * a project's own.
 */
const cardOf = (input: {
  readonly id: string
  readonly projectId: string
  readonly at: number
  readonly task: BoardSnapshot['tasks'][number] | undefined
  readonly calls: BoardSnapshot['calls']
  readonly onHome: boolean
  readonly turnsAt: string | null | undefined
  readonly deviceId: string
  readonly own: boolean
}): CardObject | GoneObject => {
  const { task, calls } = input
  if (task === undefined && calls.length === 0 && !input.own) return { kind: 'gone', of: 'card', id: input.id, at: input.at }
  const plan = task?.plan
  const local = plan != null && 'localTaken' in plan ? (plan.localTaken ?? null) : undefined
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
    onHome: input.onHome,
    settled: task?.phase === 'settled',
    turnsAt: input.turnsAt ?? null,
    ...(local === undefined ? {} : { here: { deviceId: input.deviceId, localTaken: local === null ? null : { taskId: local.taskId } } }),
  }
}

/** A card as its board reads it now, in whichever project shows it: gone where none does. */
const cardRead = (server: Server, client: Client, id: string, at: number) =>
  Effect.gen(function* () {
    const { hostDeviceId } = yield* client.GetConnectionInfo({})
    const home = yield* client.GetHome({})
    for (const { id: projectId } of (yield* client.ListProjects()).projects) {
      const own = id === projectId
      const board = yield* client.GetBoard({ projectId })
      const task = own ? undefined : board.tasks.find((one) => one.taskId === id)
      const calls = board.calls.filter((call) => call.taskId === (own ? null : id))
      if (!own && task === undefined && calls.length === 0) continue
      const turnsAt = server.turnsAt === undefined || own ? null : yield* server.turnsAt(id)
      return cardOf({
        id,
        projectId,
        at,
        task,
        calls,
        onHome: task !== undefined && home.tasks.some((one) => one.taskId === id),
        turnsAt: turnsAt === null || !Number.isFinite(turnsAt) ? null : new Date(turnsAt).toISOString(),
        deviceId: hostDeviceId,
        own,
      })
    }
    return { kind: 'gone', of: 'card', id, at } satisfies FeedObject
  })

/** An item as a read gives it now, in the first of the threads followed that has it: gone where none does. */
const itemRead = (client: Client, threads: ReadonlyArray<string>, id: string, at: number) =>
  Effect.gen(function* () {
    for (const threadId of threads) {
      const item = yield* client.GetThreadItem({ threadId, itemId: id }).pipe(Effect.option)
      if (item._tag === 'Some' && item.value !== null) return { kind: 'item', id, threadId, at, item: item.value } satisfies FeedObject
    }
    return { kind: 'gone', of: 'item', id, at } satisfies FeedObject
  })

/** A project as the projects list it now, with its board's count of what it settled: gone where it isn't listed. */
const projectRead = (client: Client, id: string, at: number) =>
  Effect.gen(function* () {
    const listed = (yield* client.ListProjects()).projects.find((one) => one.id === id)
    if (listed === undefined) return { kind: 'gone', of: 'project', id, at } satisfies FeedObject
    const { settledTotal } = yield* client.GetBoard({ projectId: id })
    return { kind: 'project', id, at, project: listed, settledTotal } satisfies FeedObject
  })

/**
 * The newest of each object heard that a read now gives otherwise, each with what the read gave: none, where every one
 * equals its read. `threads` are those whose items the watch followed. Without the adapter's `turnsAt`, a card's is
 * left out of the comparison, as no read gives it.
 */
export const unlikeReads = (server: Server, client: Client, threads: ReadonlyArray<string>, heard: ReadonlyArray<FeedObject>) =>
  Effect.gen(function* () {
    const unlike: Array<{ readonly sent: FeedObject; readonly read: FeedObject }> = []
    for (const sent of newestObjects(heard)) {
      const kind = sent.kind === 'gone' ? sent.of : sent.kind
      const read =
        kind === 'item'
          ? yield* itemRead(client, threads, sent.id, sent.at)
          : kind === 'card'
            ? yield* cardRead(server, client, sent.id, sent.at)
            : yield* projectRead(client, sent.id, sent.at)
      const compared = (object: FeedObject) =>
        server.turnsAt === undefined && object.kind === 'card' ? { ...object, turnsAt: null } : object
      if (canonical(compared(read)) !== canonical(compared(sent))) unlike.push({ sent, read })
    }
    return unlike
  })
