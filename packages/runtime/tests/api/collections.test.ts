import {
  type CollectionAsk,
  type CollectionKey,
  collectionName,
  collectionsOf,
  type CollectionsRead,
  comparePlaces,
  type FeedObject,
  placeIn,
} from '@althar/contracts'
import { scenarios } from '@althar/provider-adapters/testing'
import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Layer } from 'effect'

import { CatchingUp } from '../../src/read/queries/collections'
import { commandId, connected, connecting, hearing, heardObjects, newestObjects, said } from '../support/feedObjects'
import { repository } from '../support/support'

/*
 * Collections read in one call (docs/plans/sync.md, 2.2): each member is the object the feed sends for it, made the same
 * way, so a client keeps one store whichever brought it; a part read says where it begins, and pages back to the start;
 * and a thread kept but not followed catches up by what moved in it since, to what a fresh read gives.
 */

type Client = Effect.Success<typeof connected>['client']
type Read = CollectionsRead['collections'][number]

/** An object without where the workspace's order stood as it was made: two of the same thing alike, whenever each was made. */
const shape = (object: FeedObject) => JSON.stringify({ ...object, at: 0 }, (_, one: unknown) => canonical(one))
const canonical = (one: unknown) =>
  one !== null && typeof one === 'object' && !Array.isArray(one)
    ? Object.fromEntries(Object.entries(one).sort(([a], [b]) => a.localeCompare(b)))
    : one

const idOf = (object: FeedObject) => `${object.kind === 'gone' ? object.of : object.kind}:${object.id}`

const range = (read: Read | undefined) => {
  if (read?._tag !== 'Range') return assert.fail(`not a range: ${JSON.stringify(read)}`)
  return read
}

/** Members in their collection's order. */
const ordered = (key: CollectionKey, members: ReadonlyArray<FeedObject>) =>
  members.toSorted((a, b) => comparePlaces(placeIn(key, a) ?? [], placeIn(key, b) ?? []))

/** Every page of a collection, newest first, read back to its start a few at a time. */
const paged = (client: Client, key: CollectionKey, limit: number) =>
  Effect.gen(function* () {
    const pages: Array<ReturnType<typeof range>> = []
    let before: CollectionAsk['before']
    do {
      const { collections } = yield* client.GetCollections({ collections: [{ key, limit, ...(before === undefined ? {} : { before }) }] })
      const page = range(collections[0])
      pages.push(page)
      before = page.from ?? undefined
      assert.isAtMost(pages.length, 50)
    } while (before !== undefined)
    return pages
  })

describe('GetCollections', () => {
  it.live('reads each collection as the feed sends its members', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, settled } = yield* connected
        const { positions } = yield* client.GetConnectionInfo({})
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Collected' })
        const gone = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Settled' })
        yield* said(client, task.threadId)
        yield* client.AbandonTask({ commandId: commandId(), taskId: gone.id })
        yield* settled
        // The feed from the start, the project's log from its first change, made now: the newest of each object, as a
        // client that heard all of it keeps it.
        const start = { ...positions, logs: [...positions.logs, { log: project.id, sequence: 0, checkpoint: null }] }
        const watch = yield* hearing(
          client.WatchFrom({
            positions: start,
            objects: { kinds: ['card', 'item', 'project'], threads: [task.threadId, coordinator.threadId] },
          }),
          start,
        )
        yield* watch.upTo((yield* client.GetConnectionInfo({})).positions)
        const sent = new Map(newestObjects(heardObjects(watch.heard)).map((one) => [idOf(one), one]))
        const keys: ReadonlyArray<CollectionKey> = [
          { of: 'items', threadId: task.threadId },
          { of: 'items', threadId: coordinator.threadId },
          { of: 'open', projectId: project.id },
          { of: 'settled', projectId: project.id },
          { of: 'projects' },
        ]
        const read = yield* client.GetCollections({ collections: keys.map((key) => ({ key, limit: 200 })) })
        assert.lengthOf(read.collections, keys.length)
        assert.isNotEmpty(read.positions.logs)
        for (const [index, key] of keys.entries()) {
          const { members, from, log } = range(read.collections[index])
          // Read whole: every member the feed placed there is among them, and each is the feed's, as it sent it.
          assert.isNull(from, collectionName(key))
          assert.isNotEmpty(members, collectionName(key))
          assert.strictEqual(log, key.of === 'projects' ? null : project.id)
          for (const member of members) {
            assert.isAtMost(member.at, read.cursor)
            assert.strictEqual(placeIn(key, member) === undefined, false, `${collectionName(key)} holds ${idOf(member)}`)
            const heard = sent.get(idOf(member))
            assert.isDefined(heard, `${idOf(member)} in ${collectionName(key)} was never sent`)
            if (heard !== undefined) assert.strictEqual(shape(member), shape(heard), idOf(member))
          }
          const placed = [...sent.values()].filter((one) =>
            collectionsOf(one).some((where) => collectionName(where.key) === collectionName(key)),
          )
          assert.deepStrictEqual(members.map(idOf).toSorted(), placed.map(idOf).toSorted(), collectionName(key))
        }
        // The project's own calls come first among its open cards, then its tasks; the abandoned one is among the settled.
        const [open, settledCards] = [range(read.collections[2]), range(read.collections[3])]
        assert.strictEqual(ordered(keys[2]!, open.members)[0]?.id, project.id)
        assert.isTrue(open.members.some((one) => one.id === task.id))
        assert.deepStrictEqual(
          settledCards.members.map((one) => one.id),
          [gone.id],
        )
        // A conversation's version, as its thread says it.
        const thread = yield* client.GetThread({ threadId: task.threadId })
        assert.strictEqual(range(read.collections[0]).version, thread.conversationVersion ?? 1)
        assert.strictEqual(range(read.collections[1]).version, (yield* client.GetCoordinator({ projectId: project.id })).view?.version)
      }),
    ),
  )

  it.live('pages a collection from its newest back to its start, each part saying where it begins', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, settled } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Paged' })
        yield* said(client, task.threadId)
        const titles = ['One', 'Two', 'Three']
        for (const title of titles) {
          const made = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title })
          yield* client.AbandonTask({ commandId: commandId(), taskId: made.id })
        }
        yield* settled
        for (const key of [
          { of: 'items', threadId: task.threadId },
          { of: 'settled', projectId: project.id },
        ] satisfies ReadonlyArray<CollectionKey>) {
          const whole = range((yield* client.GetCollections({ collections: [{ key, limit: 200 }] })).collections[0])
          assert.isNull(whole.from)
          const pages = yield* paged(client, key, 1)
          assert.isAbove(pages.length, 2, collectionName(key))
          // Each page begins where it says, and the pages together are the whole, in order.
          for (const page of pages.slice(0, -1)) {
            const first = ordered(key, page.members)[0]
            if (first !== undefined) assert.deepStrictEqual(placeIn(key, first), page.from)
          }
          const together = pages.toReversed().flatMap((page) => ordered(key, page.members))
          assert.deepStrictEqual(together.map(shape), ordered(key, whole.members).map(shape), collectionName(key))
        }
      }),
    ),
  )

  it.live('catches a thread up by what moved in it since, to what a fresh read gives', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, settled } = yield* connected
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Before' })
        yield* said(client, task.threadId)
        yield* settled
        const keys: ReadonlyArray<CollectionKey> = [
          { of: 'items', threadId: task.threadId },
          { of: 'items', threadId: coordinator.threadId },
        ]
        const first = yield* client.GetCollections({ collections: keys.map((key) => ({ key, limit: 200 })) })
        // Meanwhile, not followed: the lead says more, and the task's card in the coordinator's thread is renamed.
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.hello, disposition: 'after_current' })
        yield* until(
          client.GetThread({ threadId: task.threadId }),
          (thread) =>
            thread.session !== null &&
            !thread.session.turnRunning &&
            thread.items.filter((item) => item.kind === 'agent_message' && item.content.text === 'Hello').length === 2,
          'the lead to say Hello again',
        )
        yield* client.RenameTask({ commandId: commandId(), taskId: task.id, title: 'After' })
        yield* settled
        const caught = yield* client.GetCollections({
          collections: keys.map((key, index) => ({
            key,
            since: { cursor: first.cursor, version: range(first.collections[index]).version },
          })),
        })
        const fresh = yield* client.GetCollections({ collections: keys.map((key) => ({ key, limit: 200 })) })
        for (const [index, key] of keys.entries()) {
          const changes = caught.collections[index]
          if (changes?._tag !== 'Changes') return assert.fail(`${collectionName(key)}: ${JSON.stringify(changes)}`)
          assert.isNotEmpty(changes.members, collectionName(key))
          // Applied as a client applies objects: each is the newest of its thread's, or leaves it.
          const held = new Map(range(first.collections[index]).members.map((one) => [one.id, one]))
          assert.isBelow(changes.members.length, held.size + changes.members.length)
          for (const one of changes.members) {
            if (one.kind === 'gone' || placeIn(key, one) === undefined) held.delete(one.id)
            else held.set(one.id, one)
          }
          assert.deepStrictEqual(
            ordered(key, [...held.values()]).map(shape),
            ordered(key, range(fresh.collections[index]).members).map(shape),
            collectionName(key),
          )
        }
        const renamed = range(fresh.collections[1]).members.find((one) => one.kind === 'item' && one.item?.kind === 'task')
        assert.strictEqual(renamed?.kind === 'item' && renamed.item?.kind === 'task' ? renamed.item.content.title : undefined, 'After')
      }),
    ),
  )

  it.live('says a thread or a project it has none of is not found, never empty, and refuses an ask for two parts at once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected
        const keys: ReadonlyArray<CollectionKey> = [
          { of: 'items', threadId: 'thr_missing' },
          { of: 'open', projectId: 'proj_missing' },
          { of: 'settled', projectId: 'proj_missing' },
        ]
        const read = yield* client.GetCollections({
          collections: [...keys.map((key) => ({ key })), { key: keys[0]!, since: { cursor: 0, version: 1 } }],
        })
        assert.deepStrictEqual(
          read.collections.map((one) => one._tag),
          ['NotFound', 'NotFound', 'NotFound', 'NotFound'],
        )
        const both = { key: keys[0]!, before: [3], since: { cursor: 0, version: 1 } } as unknown as CollectionAsk
        assert.isTrue(Exit.isFailure(yield* Effect.exit(client.GetCollections({ collections: [both] }))))
      }),
    ),
  )

  it.live('reads the newest page instead where what moved since can’t be told, and says why', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // Caught up through no more than a few dozen changes, so a test makes more cheaply.
        const { client, grant, settled } = yield* connecting(Layer.succeed(CatchingUp, { changes: 40, items: 200 }))
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Named 0' })
        yield* settled
        const key: CollectionKey = { of: 'items', threadId: task.threadId }
        const first = yield* client.GetCollections({ collections: [{ key }] })
        const version = range(first.collections[0]).version
        const since = (cursor: number, held: number | null) =>
          Effect.map(client.GetCollections({ collections: [{ key, since: { cursor, version: held } }] }), (read) => read.collections[0])
        assert.strictEqual(range(yield* since(first.cursor, (version ?? 1) + 1)).restarted, 'version')
        assert.strictEqual(range(yield* since(first.cursor + 1_000, version)).restarted, 'ahead')
        assert.strictEqual((yield* since(first.cursor, version))?._tag, 'Changes')
        // A kind read whole says so, and is read whole.
        const board = yield* client.GetCollections({
          collections: [{ key: { of: 'open', projectId: project.id }, since: { cursor: 0, version: null } }],
        })
        assert.strictEqual(range(board.collections[0]).restarted, 'whole')
        // More moved in the thread than one read catches up: its newest page.
        yield* Effect.forEach(
          Array.from({ length: 30 }, (_, n) => `Named ${n + 1}`),
          (title) => client.RenameTask({ commandId: commandId(), taskId: task.id, title }),
          { concurrency: 4, discard: true },
        )
        yield* settled
        const far = range(yield* since(first.cursor, version))
        assert.strictEqual(far.restarted, 'far')
        assert.isNull(far.from)
      }),
    ),
  )
})
