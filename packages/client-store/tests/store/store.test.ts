import { assert, describe, it } from '@effect/vitest'
import type { HeardEvent } from '@althar/contracts'
import { Effect } from 'effect'

import { type Edit, makeStore, WAITS } from '../../src'
import { memoryKept, ownCard } from '../../src/testing'
import {
  answer,
  before,
  card,
  checkpointOf,
  changed,
  commandOf,
  gone,
  HOME,
  item,
  ITEMS,
  OPEN,
  OTHER,
  PROJECT,
  project,
  PROJECTS,
  range,
  renaming,
  said,
  sending,
  SETTLED,
  since,
  THREAD,
  titles,
} from '../support/objects'

const viewOf = (store: ReturnType<typeof makeStore>, name: string) => store.getSnapshot().collections.get(name)

/** A store holding a thread's items, read at cursor 10, and following the thread. */
const holdingThread = (...members: ReturnType<typeof item>[]) => {
  const store = makeStore()
  store.hold(ITEMS.key)
  store.watching(new Set([THREAD]))
  store.read([ITEMS], answer(10, [range(members, { version: 1 })]), 0)
  return store
}

describe('the store', () => {
  it('shows a collection held at once, as its outline, until it is read', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    const view = viewOf(store, `open:${PROJECT}`)
    assert.deepStrictEqual([view?.read, view?.whole, view?.members.length], [false, false, 0])
    assert.deepStrictEqual(store.needs(OPEN.key), { key: OPEN.key, want: 'newest' })
    store.read([OPEN], answer(5, [range([card('task_02', 4), card('task_01', 3)])]), 0)
    const read = viewOf(store, `open:${PROJECT}`)
    assert.deepStrictEqual(titles(read?.members ?? []), ['task_01', 'task_02'])
    assert.deepStrictEqual([read?.read, read?.whole, read?.stale], [true, true, false])
    assert.strictEqual(store.needs(OPEN.key), undefined)
  })

  it('takes a batch of the feed whole, in one update', () => {
    const store = holdingThread(item('item_1', 1, 9))
    let told = 0
    store.subscribe(() => (told += 1))
    store.heard([said(11, item('item_2', 2, 11)), said(12, item('item_3', 3, 12)), changed(13, { objects: [card('task_01', 13)] })], 0)
    assert.strictEqual(told, 1)
    assert.deepStrictEqual(titles(viewOf(store, `items:${THREAD}`)?.members ?? []), ['item_1', 'item_2', 'item_3'])
    assert.strictEqual(store.getSnapshot().cards.get('task_01')?.at, 13)
  })

  it('keeps the newer of two by where each holds for, and what went gone against an older read', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'first' })])]), 0)
    store.heard([changed(6, { objects: [card('task_01', 6, { title: 'second' })] })], 0)
    // A read made before the change lands after it: what it says of the card is older.
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'first' })])]), 0)
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['second'])
    // Asked before the card went, and answered after: what went stays gone.
    const asked = store.mark()
    store.heard([changed(7, { objects: [gone('card', 'task_01', 7)] })], 0)
    store.read([OPEN], answer(6, [range([card('task_01', 6, { title: 'second' })])]), 0, asked)
    assert.deepStrictEqual(viewOf(store, `open:${PROJECT}`)?.members, [])
  })

  it('holds a card the workspace worked out before the change that sends it as new as that change', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(8, [range([card('task_01', 8, { title: 'read' })])]), 0)
    // The watcher read the card at 7, and says it moved with the change at 9.
    store.heard([changed(9, { objects: [card('task_01', 7, { title: 'sent' })] })], 0)
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['sent'])
  })

  it('lets go of what a read no longer has, within the part it read', () => {
    const store = holdingThread(item('item_1', 1, 5), item('item_2', 2, 6), item('item_3', 3, 7))
    // The newest page from 2: item 3 hidden meanwhile, item 1 before the page, so kept.
    store.read([ITEMS], answer(12, [range([item('item_2', 2, 6)], { from: [2], version: 1 })]), 0)
    const view = viewOf(store, `items:${THREAD}`)
    assert.deepStrictEqual(titles(view?.members ?? []), ['item_1', 'item_2'])
    assert.strictEqual(view?.whole, true)
  })

  it('marks what a change touched out of date where the feed sent nothing of it, and catches it up from there', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.read([ITEMS], answer(10, [range([item('item_1', 1, 9)], { version: 1 })]), 0)
    // Not followed: the feed sends nothing of the thread's items.
    store.heard([said(11, item('item_2', 2, 11), { sent: false }), said(12, item('item_3', 3, 12), { sent: false })], 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.stale, true)
    assert.deepStrictEqual(store.needs(ITEMS.key), { key: ITEMS.key, want: 'since', cursor: 10, version: 1 })
    store.read(
      [since(ITEMS.key, 10, 1)],
      answer(12, [{ _tag: 'Changes', members: [item('item_2', 2, 11), item('item_3', 3, 12)], version: 1, log: PROJECT }]),
      0,
    )
    const view = viewOf(store, `items:${THREAD}`)
    assert.deepStrictEqual(titles(view?.members ?? []), ['item_1', 'item_2', 'item_3'])
    assert.strictEqual(view?.stale, false)
  })

  it('takes objects sent as the whole of what a followed thread moved, and none as not knowing', () => {
    const store = holdingThread(item('item_1', 1, 9))
    // Sent with a later change of the batch: the first is given none, and the thread stays current.
    store.heard([changed(11, { aggregateType: 'user_input', threadId: THREAD, objects: [] }), said(12, item('item_2', 2, 12))], 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.stale, false)
    // A turn's change the workspace can't tell the items of: it comes with none, and the thread catches up.
    store.heard([changed(13, { aggregateType: 'provider_session', threadId: THREAD })], 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.stale, true)
  })

  it('marks a read that lands behind the feed out of date from the first change it missed', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.hold(OPEN.key)
    store.read([OPEN], answer(10, [range([])]), 0)
    // The feed reaches 13, a change at 12 touching the thread, unfollowed; the thread's first read was made at 11. Each
    // is the next of the project's log; the workspace's order went on elsewhere between.
    store.heard(
      [
        changed(12, { sequence: 11, aggregateType: 'user_input', threadId: THREAD }),
        changed(13, { sequence: 12, objects: [card('task_01', 13)] }),
      ],
      0,
    )
    store.read([ITEMS], answer(11, [range([item('item_1', 1, 9)], { version: 1 })]), 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.stale, true)
    assert.deepStrictEqual(store.needs(ITEMS.key), { key: ITEMS.key, want: 'since', cursor: 11, version: 1 })
    // One made after it is current.
    store.read([ITEMS], answer(13, [range([item('item_1', 1, 9)], { version: 1 })]), 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.stale, false)
  })

  it('reads a conversation afresh whose version moved', () => {
    const store = holdingThread(item('item_1', 1, 9), item('item_2', 2, 10))
    store.heard([changed(11, { aggregateType: 'thread', aggregateId: THREAD, threadId: THREAD, objects: [] })], 0)
    assert.deepStrictEqual(store.needs(ITEMS.key), { key: ITEMS.key, want: 'since', cursor: 10, version: 1 })
    store.read([since(ITEMS.key, 10, 1)], answer(11, [{ _tag: 'Changes', members: [], version: 2, log: PROJECT }]), 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.read, false)
    assert.deepStrictEqual(store.needs(ITEMS.key), { key: ITEMS.key, want: 'newest' })
    store.read([ITEMS], answer(11, [range([item('item_1', 1, 9)], { version: 2 })]), 0)
    assert.deepStrictEqual(titles(viewOf(store, `items:${THREAD}`)?.members ?? []), ['item_1'])
  })

  it('reads older pages back to the start', () => {
    const store = makeStore()
    store.hold(SETTLED.key)
    const settled = (n: number) => card(`task_0${n}`, 5, { settledAt: `2026-01-02T00:00:0${n}.000Z` })
    store.read([SETTLED], answer(5, [range([settled(3), settled(4)], { from: ['2026-01-02T00:00:03.000Z', 'task_03'] })]), 0)
    assert.strictEqual(viewOf(store, `settled:${PROJECT}`)?.whole, false)
    const older = store.older(SETTLED.key)
    assert.deepStrictEqual(older, { key: SETTLED.key, want: 'older', before: ['2026-01-02T00:00:03.000Z', 'task_03'] })
    store.read([before(SETTLED.key, ['2026-01-02T00:00:03.000Z', 'task_03'])], answer(6, [range([settled(1), settled(2)])]), 0)
    const view = viewOf(store, `settled:${PROJECT}`)
    assert.deepStrictEqual(titles(view?.members ?? []), ['task_01', 'task_02', 'task_03', 'task_04'])
    assert.strictEqual(view?.whole, true)
    assert.strictEqual(store.older(SETTLED.key), undefined)
  })

  it('lets what it holds go where an older page is of another version, and takes none of what it holds no part of', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    // Before anything is read, an older page stands for nothing.
    store.read([before(ITEMS.key, [5])], answer(9, [range([item('item_1', 1, 9)], { version: 1 })]), 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.read, false)
    store.read([ITEMS], answer(10, [range([item('item_5', 5, 10)], { version: 1, from: [5] })]), 0)
    // The conversation was rewritten meanwhile: what is held is of the version before, and its newest is read again.
    store.read([before(ITEMS.key, [5])], answer(11, [range([item('item_1', 1, 11)], { version: 2 })]), 0)
    assert.deepStrictEqual([viewOf(store, `items:${THREAD}`)?.read, store.needs(ITEMS.key)], [false, { key: ITEMS.key, want: 'newest' }])
  })

  it('marks every coordinator held out of date by a change to every project', () => {
    const store = makeStore()
    const coordinator = { key: { of: 'items', threadId: 'thread_c' } } as const
    store.hold(PROJECTS.key)
    store.hold(coordinator.key)
    store.read(
      [PROJECTS, coordinator],
      answer(5, [range([project(PROJECT, 5, { coordinator: 'thread_c' })], { log: null }), range([], { version: 1 })]),
      0,
    )
    // A connection changed: what every coordinator says of it moves, and the feed can't say how.
    store.heard([changed(6, { aggregateType: 'connection', aggregateId: 'connection_1', projectId: null, log: HOME })], 0)
    assert.strictEqual(viewOf(store, 'items:thread_c')?.stale, true)
    assert.deepStrictEqual(store.needs(coordinator.key), { key: coordinator.key, want: 'since', cursor: 5, version: 1 })
  })
  it('moves a card that settles from the open cards to the settled ones in the same update, with no read', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(SETTLED.key)
    store.read([OPEN, SETTLED], answer(5, [range([card('task_01', 5)]), range([])]), 0)
    store.heard([changed(6, { objects: [card('task_01', 6, { settledAt: '2026-01-02T00:00:00.000Z' })] })], 0)
    assert.deepStrictEqual(viewOf(store, `open:${PROJECT}`)?.members, [])
    assert.deepStrictEqual(titles(viewOf(store, `settled:${PROJECT}`)?.members ?? []), ['task_01'])
  })

  it("truncates a log's collections where it can't go on, showing what they held until they are read again", () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold({ of: 'open', projectId: OTHER })
    store.read(
      [OPEN, { key: { of: 'open', projectId: OTHER } }],
      answer(5, [range([card('task_01', 4), card('task_02', 5)]), range([card('task_09', 5, { projectId: OTHER })], { log: OTHER })]),
      0,
    )
    store.heard(
      [{ _tag: 'SnapshotRequired', log: PROJECT, why: 'too_old', position: { log: PROJECT, sequence: 20, checkpoint: '0'.repeat(32) } }],
      0,
    )
    const view = viewOf(store, `open:${PROJECT}`)
    assert.deepStrictEqual([view?.stale, view?.members.length], [true, 2])
    assert.strictEqual(viewOf(store, `open:${OTHER}`)?.stale, false)
    assert.deepStrictEqual(store.needs(OPEN.key), { key: OPEN.key, want: 'newest' })
    assert.deepStrictEqual(store.positions()?.logs.find((one) => one.log === PROJECT)?.sequence, 20)
    // Read again: what it holds now takes the place of all it held, in one update.
    let told = 0
    store.subscribe(() => (told += 1))
    store.read([OPEN], answer(6, [range([card('task_03', 6)])]), 0)
    assert.strictEqual(told, 1)
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['task_03'])
  })

  it('tells who waits on where it stands of each batch it takes in, though nothing a screen reads moved', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
    let drawn = 0
    let heard = 0
    store.subscribe(() => (drawn += 1))
    const stop = store.onHeard(() => (heard += 1))
    // Another project's change: nothing held moves, but the store stands further on.
    store.heard([changed(6, { log: OTHER, projectId: OTHER, aggregateId: 'task_09', objects: [] })], 0)
    assert.deepStrictEqual([drawn, heard, store.cursor()], [0, 1, 6])
    stop()
    store.heard([changed(7, { log: OTHER, projectId: OTHER, aggregateId: 'task_09', objects: [] })], 0)
    assert.strictEqual(heard, 1)
  })

  it("reads a log's collections again where a change isn't the one after where it stands, and goes on from that change", () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
    const standing = () => store.positions()?.logs.find((one) => one.log === PROJECT)
    // The one where it stands, heard again: passed over.
    store.heard([changed(5, { objects: [card('task_01', 5, { title: 'again' })] })], 0)
    assert.deepStrictEqual(
      [viewOf(store, `open:${PROJECT}`)?.stale, titles(viewOf(store, `open:${PROJECT}`)?.members ?? [])],
      [false, ['task_01']],
    )
    // One past the next: the log went on without the store. What it moved isn't taken from it; the log is read again.
    store.heard([changed(8, { objects: [card('task_01', 8, { title: 'skipped to' })] })], 0)
    assert.deepStrictEqual(
      [viewOf(store, `open:${PROJECT}`)?.stale, titles(viewOf(store, `open:${PROJECT}`)?.members ?? [])],
      [true, ['task_01']],
    )
    assert.deepStrictEqual(store.needs(OPEN.key), { key: OPEN.key, want: 'newest' })
    assert.deepStrictEqual(standing(), { log: PROJECT, sequence: 8, checkpoint: checkpointOf(8) })
    store.read([OPEN], answer(8, [range([card('task_01', 8, { title: 'read again' })])]), 0)
    // From there it goes on as the log does.
    store.heard([changed(9, { objects: [card('task_01', 9, { title: 'next' })] })], 0)
    assert.deepStrictEqual(
      [viewOf(store, `open:${PROJECT}`)?.stale, titles(viewOf(store, `open:${PROJECT}`)?.members ?? [])],
      [false, ['next']],
    )
  })

  it("reads a log's collections again where a change says another history: back under where it stood, or another at its place", () => {
    for (const [sequence, checkpoint] of [
      [4, checkpointOf(4)],
      [5, '0'.repeat(32)],
    ] as const) {
      const store = makeStore()
      store.hold(OPEN.key)
      store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
      store.heard([{ ...changed(6, { objects: [card('task_01', 6, { title: 'elsewhere' })] }), sequence, checkpoint } as HeardEvent], 0)
      assert.deepStrictEqual(
        [viewOf(store, `open:${PROJECT}`)?.stale, titles(viewOf(store, `open:${PROJECT}`)?.members ?? [])],
        [true, ['task_01']],
      )
      assert.deepStrictEqual(
        store.positions()?.logs.find((one) => one.log === PROJECT),
        { log: PROJECT, sequence, checkpoint },
      )
    }
  })

  it('lets go of a kind the workspace now works out anew', () => {
    const store = makeStore()
    store.projections({ card: 1, item: 1, project: 1 })
    store.hold(OPEN.key)
    store.hold(PROJECTS.key)
    store.read([OPEN, PROJECTS], answer(5, [range([card('task_01', 5)]), range([project(PROJECT, 5)], { log: null })]), 0)
    store.projections({ card: 2, item: 1, project: 1 })
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.read, false)
    assert.strictEqual(store.getSnapshot().cards.size, 0)
    assert.strictEqual(viewOf(store, 'projects')?.members.length, 1)
  })

  it('keeps every part of a snapshot that did not change, and tells no one of an update that changed nothing', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(ITEMS.key)
    store.watching(new Set([THREAD]))
    store.read([OPEN, ITEMS], answer(5, [range([card('task_01', 5)]), range([item('item_1', 1, 5)], { version: 1 })]), 0)
    const before = store.getSnapshot()
    store.heard([said(6, item('item_2', 2, 6))], 0)
    const after = store.getSnapshot()
    assert.notStrictEqual(after, before)
    assert.strictEqual(after.cards, before.cards)
    assert.strictEqual(after.collections.get(`open:${PROJECT}`), before.collections.get(`open:${PROJECT}`))
    assert.strictEqual(after.items.get(THREAD)?.get('item_1'), before.items.get(THREAD)?.get('item_1'))
    let told = 0
    store.subscribe(() => (told += 1))
    // Heard already: the same change again moves nothing.
    store.heard([said(6, item('item_2', 2, 6))], 0)
    store.read([OPEN], answer(6, [range([card('task_01', 5)])]), 0)
    assert.strictEqual(told, 0)
    assert.strictEqual(store.getSnapshot(), after)
  })

  it('names the workspace and where each log stood from its first read, and keeps them from the feed on', () => {
    const store = makeStore()
    assert.strictEqual(store.positions(), null)
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([])]), 0)
    assert.deepStrictEqual(store.positions()?.workspaceId, HOME)
    store.heard([changed(6, { objects: [card('task_01', 6)] })], 0)
    store.read([OPEN], answer(4, [range([])]), 0)
    assert.deepStrictEqual(store.positions()?.logs.find((one) => one.log === PROJECT)?.sequence, 6)
  })

  it('keeps what it holds between runs, and opens on it', () => {
    const store = holdingThread(item('item_1', 1, 9))
    store.heard([changed(11, { objects: [card('task_01', 11)] })], 0)
    const kept = memoryKept()
    Effect.runSync(kept.write(store.keep()))
    const again = makeStore()
    const state = Effect.runSync(kept.read)
    if (state !== undefined) again.restore(state)
    again.hold(ITEMS.key)
    assert.deepStrictEqual(titles(viewOf(again, `items:${THREAD}`)?.members ?? []), ['item_1'])
    assert.strictEqual(again.needs(ITEMS.key), undefined)
    assert.deepStrictEqual(again.positions(), store.positions())
    assert.strictEqual(again.getSnapshot().cards.get('task_01')?.at, 11)
    // Put back, it has nothing more to keep.
    assert.strictEqual(again.unkept(), false)
  })

  it('keeps what changed since it was last kept: whole the first time, then what was put and what went, by key and name', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(PROJECTS.key)
    store.read(
      [OPEN, PROJECTS],
      answer(5, [range([card('task_01', 5), card('task_02', 5)]), range([project(PROJECT, 5)], { log: null })]),
      0,
    )
    const first = store.keep()
    assert.strictEqual(first.whole, true)
    assert.deepStrictEqual([first.objects.length, first.collections.length], [3, 2])
    assert.strictEqual(store.unkept(), false)
    // Held and not yet read, a collection has nothing to keep.
    store.hold(ITEMS.key)
    assert.strictEqual(store.unkept(), false)
    store.heard([changed(6, { objects: [gone('card', 'task_01', 6), card('task_02', 6, { title: 'renamed' })] })], 0)
    // A change it couldn't follow leaves open out of date; projects, forgotten, goes.
    store.heard([changed(7, { aggregateId: 'task_03' })], 0)
    store.release(PROJECTS.key)
    store.forget(PROJECTS.key)
    const next = store.keep()
    assert.strictEqual(next.whole, false)
    assert.deepStrictEqual(
      [next.objects.map(({ object }) => object.id), next.objectsGone, next.collections.map(({ key }) => key.of), next.collectionsGone],
      [['task_02'], ['card:task_01', `project:${PROJECT}`], ['open'], ['projects']],
    )
    assert.strictEqual(next.cursor, 7)
    // A write that failed: the next is whole again.
    store.keepAgainWhole()
    assert.strictEqual(store.keep().whole, true)
  })

  it('keeps a collection again only where what it keeps of it moved', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.read([ITEMS], answer(10, [range([item('item_5', 5, 10)], { version: 1, from: [5] })]), 0)
    store.keep()
    // The same read again, landing twice: nothing to keep.
    store.read([ITEMS], answer(10, [range([item('item_5', 5, 10)], { version: 1, from: [5] })]), 0)
    assert.strictEqual(store.unkept(), false)
    // Read from further back, it is kept again.
    store.read([ITEMS], answer(10, [range([item('item_4', 4, 10), item('item_5', 5, 10)], { version: 1, from: [4] })]), 0)
    assert.deepStrictEqual(
      store.keep().collections.map(({ from }) => from),
      [[4]],
    )
  })

  it('opens on what was kept before anything was read, and reads it all', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    const kept = store.keep()
    assert.deepStrictEqual([kept.positions, kept.collections], [null, []])
    const again = makeStore()
    again.restore(kept)
    again.hold(OPEN.key)
    assert.deepStrictEqual([again.positions(), again.needs(OPEN.key)], [null, { key: OPEN.key, want: 'newest' }])
  })

  it('keeps in memory what each write changed, and gives back all of it', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5), card('task_02', 5)])]), 0)
    const kept = memoryKept()
    Effect.runSync(kept.write(store.keep()))
    store.heard([changed(6, { objects: [gone('card', 'task_01', 6)] })], 0)
    Effect.runSync(kept.write(store.keep()))
    kept.failNext()
    assert.strictEqual(Effect.runSync(Effect.exit(kept.write(store.keep())))._tag, 'Failure')
    const state = Effect.runSync(kept.read)
    assert.deepStrictEqual([state?.cursor, state?.objects.map(({ object }) => object.id)], [6, ['task_02']])
    assert.strictEqual(kept.writes(), 2)
    Effect.runSync(kept.clear)
    assert.strictEqual(Effect.runSync(kept.read), undefined)
  })

  it('takes where it stands from the first read to land, so one asked before it that lands after is behind', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(PROJECTS.key)
    const older = store.mark()
    const newer = store.mark()
    // The projects, read at 9, land first; the open cards, read at 5, after: a change between touched them.
    store.read([PROJECTS], answer(9, [range([project(PROJECT, 9)], { log: null })]), 0, newer)
    assert.strictEqual(store.cursor(), 9)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'before' })])]), 0, older)
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.stale, true)
    assert.deepStrictEqual(store.needs(OPEN.key), { key: OPEN.key, want: 'newest' })
  })

  it("shows a thread or a project the workspace has none of as missing, not as empty, and asks again once it's held anew", () => {
    const store = holdingThread(item('item_1', 1, 9))
    store.read([ITEMS], answer(11, [{ _tag: 'NotFound' }]), 0)
    const view = viewOf(store, `items:${THREAD}`)
    assert.deepStrictEqual([view?.read, view?.missing, view?.members], [false, true, []])
    assert.strictEqual(store.getSnapshot().items.get(THREAD), undefined)
    assert.strictEqual(store.needs(ITEMS.key), undefined)
    // A change that touches it: it may be there now.
    store.heard([said(12, item('item_2', 1, 12), { sent: false })], 0)
    assert.deepStrictEqual(store.needs(ITEMS.key), { key: ITEMS.key, want: 'newest' })
    store.read([ITEMS], answer(12, [{ _tag: 'NotFound' }]), 0)
    store.release(ITEMS.key)
    store.hold(ITEMS.key)
    assert.deepStrictEqual([viewOf(store, `items:${THREAD}`)?.missing, store.needs(ITEMS.key)?.want], [false, 'newest'])
    // An older page of one gone: its newest is read.
    store.read([ITEMS], answer(13, [range([item('item_3', 3, 13)], { from: [3], version: 1 })]), 0)
    store.read([before(ITEMS.key, [3])], answer(14, [{ _tag: 'NotFound' }]), 0)
    assert.strictEqual(viewOf(store, `items:${THREAD}`)?.read, false)
  })

  it('shows a read that failed, or was answered in a way it does not know, as failed until one lands', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(PROJECTS.key)
    const sent = store.mark()
    store.failed([OPEN], sent)
    assert.deepStrictEqual([viewOf(store, `open:${PROJECT}`)?.failed, viewOf(store, `open:${PROJECT}`)?.read], [true, false])
    store.read([OPEN, PROJECTS], answer(5, [range([card('task_01', 5)]), { _tag: 'Unknown' }]), 0)
    assert.deepStrictEqual([viewOf(store, `open:${PROJECT}`)?.failed, viewOf(store, 'projects')?.failed], [false, true])
    store.stuck(OPEN.key)
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.failed, true)
    // Fewer answered than asked: what wasn't is failed.
    store.read([OPEN, ITEMS], answer(6, [range([card('task_01', 5)])]), 0)
    assert.deepStrictEqual([viewOf(store, `open:${PROJECT}`)?.failed, viewOf(store, `items:${THREAD}`)], [false, undefined])
  })

  it('forgets what was said gone once no read under way can land older', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
    const sent = store.mark()
    store.heard([changed(6, { objects: [gone('card', 'task_01', 6)] })], 0)
    // A read asked at 5 may still land with it: it is kept as gone.
    assert.strictEqual(store.keptGone(), 1)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0, sent)
    assert.deepStrictEqual(viewOf(store, `open:${PROJECT}`)?.members, [])
    assert.strictEqual(store.keptGone(), 0)
  })

  it('starts over where the order may have gone back: every collection read again takes the place of what it held', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(ITEMS.key)
    store.read([OPEN, ITEMS], answer(50, [range([card('task_01', 50)]), range([item('item_1', 1, 50)], { version: 1 })]), 0)
    store.heard([{ _tag: 'SnapshotRequired', log: PROJECT, why: 'elsewhere', position: null }], 0)
    assert.strictEqual(store.cursor(), 0)
    assert.deepStrictEqual(store.needs(ITEMS.key), { key: ITEMS.key, want: 'newest' })
    // The other database's order is behind: what it reads still takes the place of what was held.
    store.read([OPEN, ITEMS], answer(3, [range([card('task_02', 3)]), range([item('item_9', 1, 3)], { version: 1 })]), 0)
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['task_02'])
    assert.deepStrictEqual(titles(viewOf(store, `items:${THREAD}`)?.members ?? []), ['item_9'])
    // Refused whole: it stands nowhere until a read says where.
    store.startOver()
    assert.strictEqual(store.positions(), null)
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.stale, true)
    store.read([OPEN], answer(4, [range([card('task_02', 4)])]), 0)
    assert.deepStrictEqual([store.positions()?.workspaceId, store.cursor()], [HOME, 4])
  })

  it('forgets a board kept unheld with the cards only it held, and a thread with all its items', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(SETTLED.key)
    store.hold(ITEMS.key)
    store.read(
      [OPEN, SETTLED, ITEMS],
      answer(5, [
        range([ownCard(PROJECT, 5), card('task_01', 5)]),
        range([card('task_02', 5, { settledAt: '2026-01-02T00:00:00.000Z' })]),
        range([item('item_1', 1, 5), item('item_2', 2, 5, { withdrawn: true })], { version: 1 }),
      ]),
      0,
    )
    // One of no collection, as the feed brings a call on a task no board shows.
    store.heard([changed(6, { objects: [{ ...ownCard(PROJECT, 6), id: 'task_09' }] })], 0)
    for (const key of [OPEN.key, ITEMS.key]) {
      store.release(key)
      store.forget(key)
    }
    assert.deepStrictEqual([...store.getSnapshot().cards.keys()].toSorted(), ['task_02', 'task_09'])
    assert.strictEqual(store.getSnapshot().items.size, 0)
    assert.deepStrictEqual([...store.getSnapshot().collections.keys()], [`settled:${PROJECT}`])
    // Held, it is never forgotten.
    store.forget(SETTLED.key)
    assert.strictEqual(store.getSnapshot().collections.size, 1)
  })
})

describe('presses', () => {
  it('show at once, and let go in the update that brings what they caused', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    const commandId = commandOf(1)
    store.press({ commandId, edits: [renaming('task_01', 'new')] }, 0)
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['new'])
    store.answered(commandId, 1)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandId])
    const seen: Array<string | undefined> = []
    store.subscribe(() => seen.push(store.getSnapshot().cards.get('task_01')?.task?.title))
    store.heard([changed(6, { command: commandId, objects: [card('task_01', 6, { title: 'new' })] })], 2)
    // Let go with what the workspace said: nothing between shows neither, nor both.
    assert.deepStrictEqual(seen, ['new'])
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })

  it('show over what the workspace says meanwhile, worked out from it', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    // Its agent settles it meanwhile: shown settled, and renamed.
    store.heard([changed(6, { objects: [card('task_01', 6, { title: 'old', settledAt: '2026-01-02T00:00:00.000Z' })] })], 1)
    const shown = store.getSnapshot().cards.get('task_01')
    assert.deepStrictEqual([shown?.task?.title, shown?.settled], ['new', true])
  })

  it('let go by what a change naming them made, never by a read or a change that only holds for later', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.heard([changed(7, { sequence: 6, aggregateType: 'task', command: commandOf(1), objects: [] })], 1)
    // Sent with a later change, made before the one that named the press: it holds for later, but doesn't show it.
    store.heard([changed(8, { sequence: 7, objects: [card('task_01', 6, { title: 'old' })] })], 2)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
    store.heard([changed(9, { sequence: 8, objects: [card('task_01', 9, { title: 'new' })] })], 3)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
    // Sent with a change naming it, made before that change, as a card the workspace worked out then said moved.
    store.press({ commandId: commandOf(2), edits: [renaming('task_01', 'newer')] }, 4)
    store.heard([changed(11, { sequence: 9, aggregateType: 'task', command: commandOf(2), objects: [] })], 5)
    store.heard([changed(12, { sequence: 10, command: commandOf(2), objects: [card('task_01', 10, { title: 'newer' })] })], 6)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })

  it('are held once by their command, and what is said of one not held changes nothing', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'first')] }, 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'again')] }, 0)
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['first'])
    const snapshot = store.getSnapshot()
    store.answered(commandOf(2), 1)
    store.lost(commandOf(2), 1)
    store.release(SETTLED.key)
    assert.deepStrictEqual(store.getSnapshot().presses, snapshot.presses)
    // Answered once, it stands where it was answered, whatever is said of it after.
    store.answered(commandOf(1), 1)
    store.lost(commandOf(1), 2)
    store.tick(1 + WAITS.answered - 1)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
  })

  it('are taken back at once where the workspace refuses them', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.refused(commandOf(1))
    assert.deepStrictEqual(titles(viewOf(store, `open:${PROJECT}`)?.members ?? []), ['old'])
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })

  it('that wait out their time have what they show in read again, and go in the update that brings it', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.answered(commandOf(1), 100)
    assert.strictEqual(store.nextWait(), 100 + WAITS.answered)
    store.tick(99 + WAITS.answered)
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.stale, false)
    // Answered and never named, as an intent Althar carries out later: what it shows in is read again.
    store.tick(100 + WAITS.answered)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.stale, true)
    assert.deepStrictEqual(store.needs(OPEN.key), { key: OPEN.key, want: 'newest' })
    // A read asked before then doesn't let it go, nor stand for the read it waits for.
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 5_200, 0)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
    assert.deepStrictEqual(store.needs(OPEN.key), { key: OPEN.key, want: 'newest' })
    const seen: Array<string | undefined> = []
    store.subscribe(() => seen.push(store.getSnapshot().cards.get('task_01')?.task?.title))
    store.read([OPEN], answer(8, [range([card('task_01', 8, { title: 'new' })])]), 5_300)
    assert.deepStrictEqual([seen, store.getSnapshot().presses], [['new'], []])
  })

  it('named, whose objects are never said again, and that shows in nothing held, go once their time is out', () => {
    const store = makeStore()
    // Its card came on the feed, in no collection held.
    store.heard([changed(5, { objects: [card('task_01', 5)] })], 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.heard([changed(7, { sequence: 6, aggregateType: 'task', command: commandOf(1), objects: [] })], 1)
    store.tick(WAITS.named)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
    store.tick(WAITS.named + 1)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })

  it('that wait until the workspace says their object is where they go, held past what named them, and bounded the same', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    const settling: Edit = { ...renaming('task_01', 'new'), until: (synced) => synced.kind === 'card' && synced.settled }
    store.press({ commandId: commandOf(1), edits: [settling] }, 0)
    // Named, its card said as new as that, but not yet where it goes, as a card worked out before its lead stopped.
    store.heard([changed(6, { command: commandOf(1), objects: [card('task_01', 6, { title: 'new' })] })], 1)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
    store.heard([changed(7, { objects: [card('task_01', 7, { title: 'new', settledAt: '2026-01-02T00:00:00.000Z' })] })], 2)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
    // Never said there, it goes as a press whose object is never said again does: read again once its wait is out.
    store.press({ commandId: commandOf(2), edits: [{ ...settling, until: () => false }] }, 3)
    store.heard([changed(8, { command: commandOf(2), objects: [card('task_01', 8, { title: 'new' })] })], 4)
    store.tick(4 + WAITS.named)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(2)])
    store.read([OPEN], answer(9, [range([card('task_01', 9, { title: 'new' })])]), 4 + WAITS.named + 1)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })

  it('lost on the way stay until named, or their time is out; a send that hangs is bounded the same', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.lost(commandOf(1), 10)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(1)])
    store.heard([changed(6, { command: commandOf(1), objects: [card('task_01', 6, { title: 'new' })] })], 20)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
    store.press({ commandId: commandOf(2), edits: [renaming('task_01', 'newer')] }, 100)
    assert.strictEqual(store.nextWait(), 100 + WAITS.sent)
    store.tick(100 + WAITS.sent)
    assert.strictEqual(viewOf(store, `open:${PROJECT}`)?.stale, true)
    // Read again, and the workspace never had it: the title from before it shows, in the update that lets it go.
    store.read([OPEN], answer(7, [range([card('task_01', 6, { title: 'new' })])]), 100 + WAITS.sent + 1)
    assert.deepStrictEqual([store.getSnapshot().presses, store.getSnapshot().cards.get('task_01')?.task?.title], [[], 'new'])
  })

  it('that wait to see what they show in read again go once that waits out too, or the collection is let go', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(SETTLED.key)
    store.read([OPEN, SETTLED], answer(5, [range([card('task_01', 5)]), range([])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.answered(commandOf(1), 0)
    store.tick(WAITS.answered)
    store.release(OPEN.key)
    // Held by none: the press asks for it itself.
    assert.deepStrictEqual(store.checks(), [{ key: OPEN.key, want: 'newest' }])
    store.tick(WAITS.answered + WAITS.checking)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
    store.press({ commandId: commandOf(2), edits: [renaming('task_01', 'newer')] }, 20_000)
    store.answered(commandOf(2), 20_000)
    store.tick(20_000 + WAITS.answered)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(2)])
    store.forget(OPEN.key)
    store.tick(20_001 + WAITS.answered)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })

  it('that make an object wait for the collection it shows in to be current through what they caused', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.read([ITEMS], answer(10, [range([item('item_1', 1, 9)], { version: 1 })]), 0)
    const mine = item('item_mine', 2, 10)
    store.press({ commandId: commandOf(1), edits: [sending(mine)] }, 0)
    assert.deepStrictEqual(titles(viewOf(store, `items:${THREAD}`)?.members ?? []), ['item_1', 'item_mine'])
    // Not followed: named, but the item the workspace made isn't here yet, so the message stays on its way.
    store.heard([said(11, item('item_2', 2, 11), { command: commandOf(1), sent: false })], 1)
    assert.deepStrictEqual(titles(viewOf(store, `items:${THREAD}`)?.members ?? []), ['item_1', 'item_mine'])
    store.read([since(ITEMS.key, 10, 1)], answer(11, [{ _tag: 'Changes', members: [item('item_2', 2, 11)], version: 1, log: PROJECT }]), 2)
    assert.deepStrictEqual(titles(viewOf(store, `items:${THREAD}`)?.members ?? []), ['item_1', 'item_2'])
  })

  it("that make an object go as the workspace's own arrives: sent with a change naming them, or said to be it", () => {
    const store = holdingThread(item('item_1', 1, 9))
    const mine = item('item_mine', 2, 10, { text: 'hello' })
    store.press({ commandId: commandOf(1), edits: [sending(mine)] }, 0)
    // Named by the change that made the message, the item sent with it.
    store.heard([said(11, item('item_2', 2, 11, { text: 'hello' }), { command: commandOf(1) })], 1)
    assert.deepStrictEqual(
      [titles(viewOf(store, `items:${THREAD}`)?.members ?? []), store.getSnapshot().presses],
      [['item_1', 'item_2'], []],
    )
    // Said to be it by its words: named by a change that made no item, it waits for one that says the same.
    store.press({ commandId: commandOf(2), edits: [sending(item('item_mine', 3, 11, { text: 'again' }), true)] }, 2)
    store.heard([changed(12, { aggregateType: 'task', command: commandOf(2), objects: [] })], 3)
    store.heard([said(13, item('item_3', 3, 13, { text: 'other' }))], 4)
    assert.deepStrictEqual(store.getSnapshot().presses, [commandOf(2)])
    store.heard([said(14, item('item_4', 4, 14, { text: 'again' }))], 5)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
  })
})
