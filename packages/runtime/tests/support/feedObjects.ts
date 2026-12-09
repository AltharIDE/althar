import type { Api, FeedObject, WatchEvent } from '@althar/contracts'
import { Effect } from 'effect'
import type { RpcClient, RpcClientError } from 'effect/rpc'

import { cardObject, projectObject } from '../../src/read/queries/objects'

/*
 * An object equals its read (docs/plans/sync.md, 1.6): what the feed sends of a card, an item or a project is what a
 * read of the same at the same place in the feed gives, made into an object the same way. A feed test hears the watch's
 * objects (`heardObjects`), lets what it started settle, and asks `unlikeReads` of the newest of each: none, once nothing
 * moves them, as every change that moved one after sent it again.
 */

type Client = RpcClient.FromGroup<typeof Api, RpcClientError.RpcClientError>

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

/** What a read gives now of the object `like` is, made as the home makes it, at the same place. */
const readAgain = (client: Client, like: FeedObject): Effect.Effect<FeedObject, unknown> =>
  Effect.gen(function* () {
    const kind = like.kind === 'gone' ? like.of : like.kind
    if (kind === 'item') {
      const threadId = like.kind === 'item' ? like.threadId : undefined
      if (threadId === undefined) return like
      const item = yield* client.GetThreadItem({ threadId, itemId: like.id }).pipe(Effect.option)
      return item._tag === 'None' || item.value === null
        ? { kind: 'gone', of: 'item', id: like.id, at: like.at }
        : { kind: 'item', id: like.id, threadId, at: like.at, item: item.value }
    }
    if (kind === 'project') {
      const listed = (yield* client.ListProjects()).projects.find((one) => one.id === like.id)
      const board = listed === undefined ? undefined : yield* client.GetBoard({ projectId: like.id })
      return projectObject(
        like.id,
        like.at,
        listed === undefined || board === undefined ? undefined : { project: listed, settledTotal: board.settledTotal },
      )
    }
    const projectId = like.kind === 'card' ? like.projectId : undefined
    if (projectId === undefined) return like
    const own = like.id === projectId
    const board = yield* client.GetBoard({ projectId })
    return cardObject({
      id: like.id,
      projectId,
      at: like.at,
      task: own ? undefined : board.tasks.find((one) => one.taskId === like.id),
      calls: board.calls.filter((call) => call.taskId === (own ? null : like.id)),
      turnsAt: like.kind === 'card' && like.turnsAt !== null ? Date.parse(like.turnsAt) : null,
      deviceId: like.kind === 'card' ? (like.here?.deviceId ?? '') : '',
      own,
    })
  })

/** As JSON with its keys in order, so two alike are the same text however each was put together. */
const canonical = (value: unknown): string =>
  JSON.stringify(value, (_, one: unknown) =>
    one !== null && typeof one === 'object' && !Array.isArray(one)
      ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => a.localeCompare(b)))
      : one,
  )

/** The newest of each object heard that a read now gives otherwise: each with what the read gave. None, where every one equals its read. */
export const unlikeReads = (client: Client, heard: ReadonlyArray<FeedObject>) =>
  Effect.gen(function* () {
    const unlike: Array<{ readonly sent: FeedObject; readonly read: FeedObject }> = []
    for (const sent of newestObjects(heard)) {
      const read = yield* readAgain(client, sent)
      if (canonical(read) !== canonical(sent)) unlike.push({ sent, read })
    }
    return unlike
  })
