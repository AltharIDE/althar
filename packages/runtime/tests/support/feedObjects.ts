import type { Api, FeedObject, WatchEvent } from '@althar/contracts'
import { Effect } from 'effect'
import type { RpcClient, RpcClientError } from 'effect/rpc'

import { cardObject, projectObject } from '../../src/read/queries/objects'

/*
 * An object equals its read (docs/plans/sync.md, 1.6): what the feed sends of a card, an item or a project is what a
 * read of the same gives, made into an object the same way. A feed test hears the watch's objects (`heardObjects`),
 * lets what it started settle and the watch hear all of it, then asks `unlikeReads` once of the newest of each: none,
 * as every change that moved one after sent it again. What the read is made into is worked out from the reads and the
 * home alone, never from the object it is compared with, so an object that says what is no longer so is told apart.
 */

type Client = RpcClient.FromGroup<typeof Api, RpcClientError.RpcClientError>

/** What a card says that no read gives a client: when the home's clock moves it, and the computer the home is on. */
export interface Home {
  readonly turnsAt: (taskId: string) => Effect.Effect<number | null>
  /** `hostDeviceId`, as `GetConnectionInfo` says it. */
  readonly deviceId: string
  /** The threads the watch follows, where an item it says is gone is looked for. */
  readonly threads: ReadonlyArray<string>
}

/** The objects a watch's changes carried, in the order they came. */
export const heardObjects = (heard: ReadonlyArray<WatchEvent | { readonly _tag: 'Unknown' }>): ReadonlyArray<FeedObject> =>
  heard.flatMap((event) => (event._tag === 'Changed' && event.objects !== undefined ? event.objects : []))

/** The newest of each object, by kind and id, as a client keeps them: of two, the one made later. */
export const newestObjects = (objects: ReadonlyArray<FeedObject>) => {
  const kept = new Map<string, FeedObject>()
  for (const object of objects) {
    const key = `${object.kind === 'gone' ? object.of : object.kind}:${object.id}`
    const before = kept.get(key)
    if (before === undefined || before.at <= object.at) kept.set(key, object)
  }
  return [...kept.values()]
}

/** An item as a read gives it now, in the first of the threads that has it: gone where none does. */
const itemRead = (client: Client, threads: ReadonlyArray<string>, id: string, at: number) =>
  Effect.gen(function* () {
    for (const threadId of threads) {
      const item = yield* client.GetThreadItem({ threadId, itemId: id }).pipe(Effect.option)
      if (item._tag === 'Some' && item.value !== null) return { kind: 'item', id, threadId, at, item: item.value } satisfies FeedObject
    }
    return { kind: 'gone', of: 'item', id, at } satisfies FeedObject
  })

/** A card as its board reads it now, in whichever project shows it, made as the home makes it: gone where none does. */
const cardRead = (client: Client, home: Home, id: string, at: number) =>
  Effect.gen(function* () {
    for (const { id: projectId } of (yield* client.ListProjects()).projects) {
      const own = id === projectId
      const board = yield* client.GetBoard({ projectId })
      const task = own ? undefined : board.tasks.find((one) => one.taskId === id)
      const calls = board.calls.filter((call) => call.taskId === (own ? null : id))
      if (own || task !== undefined || calls.length > 0)
        return cardObject({
          id,
          projectId,
          at,
          task,
          calls,
          turnsAt: own ? null : yield* home.turnsAt(id),
          deviceId: home.deviceId,
          own,
        })
    }
    return { kind: 'gone', of: 'card', id, at } satisfies FeedObject
  })

/** A project as the projects list it now, with its board's count: gone where it isn't listed. */
const projectRead = (client: Client, id: string, at: number) =>
  Effect.gen(function* () {
    const listed = (yield* client.ListProjects()).projects.find((one) => one.id === id)
    const board = listed === undefined ? undefined : yield* client.GetBoard({ projectId: id })
    return projectObject(
      id,
      at,
      listed === undefined || board === undefined ? undefined : { project: listed, settledTotal: board.settledTotal },
    )
  })

/** As JSON with its keys in order, so two alike are the same text however each was put together. */
const canonical = (value: unknown): string =>
  JSON.stringify(value, (_, one: unknown) =>
    one !== null && typeof one === 'object' && !Array.isArray(one)
      ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => a.localeCompare(b)))
      : one,
  )

/**
 * The newest of each object heard that a read now gives otherwise, each with what the read gave: none, where every one
 * equals its read. Asked once, after what moved them settled and the watch heard all of it.
 */
export const unlikeReads = (client: Client, home: Home, heard: ReadonlyArray<FeedObject>) =>
  Effect.gen(function* () {
    const unlike: Array<{ readonly sent: FeedObject; readonly read: FeedObject }> = []
    for (const sent of newestObjects(heard)) {
      const kind = sent.kind === 'gone' ? sent.of : sent.kind
      const read =
        kind === 'item'
          ? yield* itemRead(client, home.threads, sent.id, sent.at)
          : kind === 'card'
            ? yield* cardRead(client, home, sent.id, sent.at)
            : yield* projectRead(client, sent.id, sent.at)
      if (canonical(read) !== canonical(sent)) unlike.push({ sent, read })
    }
    return unlike
  })
