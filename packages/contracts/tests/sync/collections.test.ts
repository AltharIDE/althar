import { assert, describe, it } from '@effect/vitest'
import { Schema } from 'effect'

import {
  type CardObject,
  CollectionAsk,
  type CollectionKey,
  collectionName,
  CollectionRead,
  CollectionsRead,
  collectionsOf,
  collectionsTouched,
  comparePlaces,
  type FeedObject,
  type ItemObject,
  memberKind,
  placeIn,
} from '../../src/index'

/*
 * One rule for where an object belongs (docs/plans/sync.md, "Collections"): the workspace reads a collection's members by it
 * and a client places an arriving object by it, so the two never disagree.
 */

const card = (task: Partial<NonNullable<CardObject['task']>> | null, more: Partial<CardObject> = {}): CardObject =>
  ({
    kind: 'card',
    id: 'task_1',
    projectId: 'proj_1',
    at: 4,
    task:
      task === null
        ? null
        : { taskId: 'task_1', state: 'open', createdAt: '2026-12-01T10:00:00.000Z', settledAt: null, phase: 'running', ...task },
    calls: [],
    onHome: false,
    settled: false,
    turnsAt: null,
    ...more,
  }) as unknown as CardObject

const item = (sequence: number, more: Record<string, unknown> = {}): ItemObject =>
  ({
    kind: 'item',
    id: `item_${sequence}`,
    threadId: 'thr_1',
    at: 9,
    item: { id: `item_${sequence}`, sequence, kind: 'agent_message', agentId: null, createdAt: '2026-12-01T10:00:00.000Z', ...more },
  }) as unknown as ItemObject

describe('collectionsOf', () => {
  it("puts an item in its thread's items at its sequence", () => {
    assert.deepStrictEqual(collectionsOf(item(7)), [{ key: { of: 'items', threadId: 'thr_1' }, place: [7] }])
  })

  it("puts no item a page leaves out: one of a kind this client can't show, and a message taken back", () => {
    assert.deepStrictEqual(collectionsOf({ ...item(7), item: null }), [])
    assert.deepStrictEqual(collectionsOf(item(7, { kind: 'user_message', input: { state: 'withdrawn' } })), [])
    assert.lengthOf(collectionsOf(item(7, { kind: 'user_message', input: { state: 'queued' } })), 1)
  })

  it("puts an open card among its project's open cards by when it was made, and a settled one among the settled by when it settled", () => {
    assert.deepStrictEqual(collectionsOf(card({})), [
      { key: { of: 'open', projectId: 'proj_1' }, place: ['2026-12-01T10:00:00.000Z', 'task_1'] },
    ])
    assert.deepStrictEqual(
      collectionsOf(card({ state: 'done', settledAt: '2026-12-02T10:00:00.000Z', phase: 'settled' }, { settled: true })),
      [{ key: { of: 'settled', projectId: 'proj_1' }, place: ['2026-12-02T10:00:00.000Z', 'task_1'] }],
    )
  })

  it('moves a card that settles from the open cards to the head of the settled ones, with no read', () => {
    const open = card({})
    const settled = card({ state: 'done', settledAt: '2026-01-09T10:00:00.000Z', phase: 'settled' }, { settled: true, at: 5 })
    assert.strictEqual(collectionName(collectionsOf(open)[0]!.key), 'open:proj_1')
    assert.strictEqual(collectionName(collectionsOf(settled)[0]!.key), 'settled:proj_1')
  })

  it("puts a project's own calls ahead of every task among its open cards", () => {
    const own = card(null, { id: 'proj_1' })
    const [first] = collectionsOf(own)
    assert.deepStrictEqual(first, { key: { of: 'open', projectId: 'proj_1' }, place: ['', 'proj_1'] })
    assert.isBelow(comparePlaces(first!.place, collectionsOf(card({}))[0]!.place), 0)
  })

  it("puts a task's card with calls but no task its board shows on no board, never in its project's own place", () => {
    assert.deepStrictEqual(collectionsOf(card(null, { id: 'task_1' })), [])
  })

  it("keeps an artifact's own chat only while it is open, as its board shows it", () => {
    assert.lengthOf(collectionsOf(card({ artifact: { canvasId: null } })), 1)
    assert.deepStrictEqual(collectionsOf(card({ artifact: { canvasId: null }, state: 'done', phase: 'settled' }, { settled: true })), [])
  })

  it('puts a project among the projects, and what is gone nowhere', () => {
    const project = { kind: 'project', id: 'proj_1', at: 1, project: {}, settledTotal: 0 } as unknown as FeedObject
    assert.deepStrictEqual(collectionsOf(project), [{ key: { of: 'projects' }, place: ['proj_1'] }])
    assert.deepStrictEqual(collectionsOf({ kind: 'gone', of: 'card', id: 'task_1', at: 2 }), [])
  })

  it('says where an object is in one collection, and not in another', () => {
    assert.deepStrictEqual(placeIn({ of: 'items', threadId: 'thr_1' }, item(3)), [3])
    assert.isUndefined(placeIn({ of: 'items', threadId: 'thr_2' }, item(3)))
    assert.strictEqual(memberKind({ of: 'settled', projectId: 'proj_1' }), 'card')
  })
})

describe('comparePlaces', () => {
  it('orders by each term in turn, numbers as numbers, so no two members tie', () => {
    assert.isBelow(comparePlaces([2], [10]), 0)
    assert.isBelow(comparePlaces(['2026-12-01', 'task_a'], ['2026-12-01', 'task_b']), 0)
    assert.isAbove(comparePlaces(['2026-12-02', 'task_a'], ['2026-12-01', 'task_b']), 0)
    assert.strictEqual(comparePlaces(['a', 1], ['a', 1]), 0)
    assert.isBelow(comparePlaces(['a'], ['a', 1]), 0)
  })
})

describe('collectionsTouched', () => {
  it("marks a thread's items, a board's cards and the projects by what a change touches", () => {
    const keys = collectionsTouched({ aggregateType: 'card', aggregateId: 'task_1', projectId: 'proj_1', threadId: null }, (projectId) =>
      projectId === 'proj_1' ? ['thr_c'] : [],
    ).map(collectionName)
    assert.deepStrictEqual(keys.toSorted(), ['items:thr_c', 'open:proj_1', 'projects', 'settled:proj_1'])
    assert.deepStrictEqual(
      collectionsTouched({ aggregateType: 'thread_item', aggregateId: 'item_1', projectId: 'proj_1', threadId: 'thr_1' }, () => []).map(
        collectionName,
      ),
      ['items:thr_1'],
    )
  })
})

describe('GetCollections', () => {
  it('takes an ask for one part of a collection, and refuses one for an older page and what moved since at once', () => {
    const decode = Schema.decodeUnknownSync(CollectionAsk)
    const key: CollectionKey = { of: 'items', threadId: 'thr_1' }
    assert.deepStrictEqual(decode({ key, before: [4] }), { key, before: [4] })
    assert.deepStrictEqual(decode({ key, since: { cursor: 3, version: 1 } }), { key, since: { cursor: 3, version: 1 } })
    assert.throws(() => decode({ key, before: [4], since: { cursor: 3, version: 1 } }))
  })

  it('reads a collection the workspace has no parent of as not found', () => {
    assert.deepStrictEqual(Schema.decodeUnknownSync(CollectionRead)({ _tag: 'NotFound' }), { _tag: 'NotFound' })
  })

  it("reads a newer workspace's other answer as Unknown, and a restart it doesn't know as unknown", () => {
    const decode = Schema.decodeUnknownSync(CollectionRead)
    assert.deepStrictEqual(decode({ _tag: 'Patches', members: [] }), { _tag: 'Unknown' })
    const range = decode({ _tag: 'Range', members: [], from: null, version: null, log: null, restarted: 'pruned' })
    assert.strictEqual(range._tag === 'Range' ? range.restarted : undefined, 'unknown')
  })

  it("leaves out a member of a kind it doesn't know", () => {
    const read = Schema.decodeUnknownSync(CollectionsRead)({
      cursor: 3,
      positions: { workspaceId: `home_${'0'.repeat(32)}`, logs: [] },
      collections: [{ _tag: 'Changes', members: [{ kind: 'note', id: 'n', at: 3 }], version: null, log: null }],
    })
    const [first] = read.collections
    assert.deepStrictEqual(first?._tag === 'Changes' ? first.members : undefined, [])
  })
})
