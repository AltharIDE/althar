import type { CardObject } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'

import { board, cardsById, home, makeStore, pressesHeld, screensOf, thread, viewOf } from '../../src'
import { ownCard, question, taskCard, boardTask } from '../../src/testing'
import {
  answer,
  card,
  changed,
  commandOf,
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
  SETTLED,
  THREAD,
} from '../support/objects'

/** A project's own card, with a call of its coordinator's that waits on the person. */
const own = (projectId: string, at: number) =>
  ownCard(projectId, at, [question({ id: `call_${projectId}`, threadId: `coordinator_${projectId}` })])

const READ = { read: true, whole: true, stale: false, failed: false, missing: false }
const OUTLINE = { read: false, whole: false, stale: false, failed: false, missing: false }

/** A store with a project's board read: its own card, two open, two settled, and the projects listed. */
const withBoard = () => {
  const store = makeStore()
  for (const key of [OPEN.key, SETTLED.key, PROJECTS.key]) store.hold(key)
  store.read(
    [OPEN, SETTLED, PROJECTS],
    answer(10, [
      range([own(PROJECT, 9), card('task_02', 9), card('task_01', 9)]),
      range([card('task_03', 9, { settledAt: '2026-01-02T00:00:00.000Z' }), card('task_04', 9, { settledAt: '2026-01-03T00:00:00.000Z' })]),
      range([project(PROJECT, 9, { settledTotal: 2 })], { log: null }),
    ]),
    0,
  )
  return store
}

const ids = (cards: ReadonlyArray<CardObject | undefined>) => cards.map((one) => one?.id)

describe('what a screen reads of the store', () => {
  it('reads a board: its own calls, its open cards oldest first, its settled newest first, and how many it settled', () => {
    const store = withBoard()
    const read = board(PROJECT)(store.getSnapshot())
    assert.strictEqual(read.own?.id, PROJECT)
    assert.deepStrictEqual(ids(read.open), ['task_01', 'task_02'])
    assert.deepStrictEqual(ids(read.settled), ['task_04', 'task_03'])
    assert.strictEqual(read.settledTotal, 2)
    assert.deepStrictEqual(read.openHeld, READ)
  })

  it('reads a board not yet read as its outline, never as empty', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    const read = board(PROJECT)(store.getSnapshot())
    assert.deepStrictEqual([read.own, read.open, read.settled, read.settledTotal], [undefined, [], [], null])
    assert.deepStrictEqual([read.openHeld, read.settledHeld], [OUTLINE, OUTLINE])
  })

  it('reads a thread and Home held by no screen as their outline', () => {
    const store = makeStore()
    assert.deepStrictEqual(thread(THREAD)(store.getSnapshot()), { items: [], held: OUTLINE, version: null, byId: new Map() })
    assert.deepStrictEqual(home()(store.getSnapshot()), { cards: [], calls: [], held: OUTLINE })
  })

  it('reads a board whose read failed as failed, and one the home has none of as missing', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.hold(SETTLED.key)
    store.failed([OPEN], store.mark())
    store.read([SETTLED], answer(10, [{ _tag: 'NotFound' }]), 0)
    const read = board(PROJECT)(store.getSnapshot())
    assert.deepStrictEqual(
      [read.openHeld, read.settledHeld],
      [
        { ...OUTLINE, failed: true },
        { ...OUTLINE, missing: true },
      ],
    )
    // Read in the end, it shows what it read.
    store.read([OPEN], answer(11, [range([card('task_01', 11)])]), 0)
    assert.deepStrictEqual(board(PROJECT)(store.getSnapshot()).openHeld, READ)
  })

  it('gives the same board while what it is made from is the same, and another once it moves', () => {
    const store = withBoard()
    store.hold(ITEMS.key)
    store.watching(new Set([THREAD]))
    store.read([ITEMS], answer(11, [range([item('item_1', 1, 11)], { version: 1 })]), 0)
    const select = board(PROJECT)
    const first = select(store.getSnapshot())
    // A thread moving moves no part of the board.
    store.heard([said(12, item('item_2', 2, 12), { sequence: 11 })], 0)
    assert.strictEqual(select(store.getSnapshot()), first)
    store.heard([changed(13, { sequence: 12, objects: [card('task_01', 13, { title: 'renamed' })] })], 0)
    const moved = select(store.getSnapshot())
    assert.notStrictEqual(moved, first)
    assert.deepStrictEqual(
      moved.open.map((one) => one.task?.title),
      ['renamed', 'task_02'],
    )
    // The card that didn't move is the one it was.
    assert.strictEqual(moved.open[1], first.open[1])
  })

  it('reads Home: the cards it shows across the projects, oldest first, and the calls that wait, each with its card', () => {
    const store = withBoard()
    const other = { key: { of: 'open', projectId: OTHER } } as const
    store.hold(other.key)
    // A task's call, on a card Home shows; and one on a card it doesn't show, which isn't Home's.
    const asking = taskCard({
      projectId: OTHER,
      at: 11,
      task: boardTask({ id: 'task_05', threadId: 'thread_task_05', title: 'asks', createdAt: '2026-01-01T00:00:05.000Z' }),
      calls: [question({ id: 'call_task_05', threadId: 'thread_task_05', taskId: 'task_05' })],
    })
    const away = {
      ...card('task_06', 11, { projectId: OTHER }),
      onHome: false,
      calls: [question({ id: 'call_task_06', threadId: 'thread_task_06' })],
    }
    store.read([other], answer(12, [range([own(OTHER, 11), card('task_00', 11, { projectId: OTHER }), asking, away], { log: OTHER })]), 0)
    const read = home()(store.getSnapshot())
    // Settled cards aren't on Home, nor one the workspace says isn't.
    assert.deepStrictEqual(ids(read.cards), ['task_00', 'task_01', 'task_02', 'task_05'])
    // The projects' own cards' calls, which aren't on Home themselves, and each task's on it.
    assert.deepStrictEqual(
      read.calls.map(({ card: one, call }) => [one.id, call.id]),
      [
        [PROJECT, `call_${PROJECT}`],
        [OTHER, `call_${OTHER}`],
        ['task_05', 'call_task_05'],
      ],
    )
    assert.deepStrictEqual(read.held, READ)
  })

  it('reads Home as not read until the projects are, and the open cards of each one listed', () => {
    const store = makeStore()
    store.hold(PROJECTS.key)
    assert.deepStrictEqual(home()(store.getSnapshot()).held, OUTLINE)
    store.read([PROJECTS], answer(10, [range([project(PROJECT, 9), project(OTHER, 9)], { log: null })]), 0)
    assert.deepStrictEqual(home()(store.getSnapshot()).held, { ...READ, read: false, whole: false })
    store.hold(OPEN.key)
    store.hold({ of: 'open', projectId: OTHER })
    store.read([OPEN], answer(11, [range([card('task_01', 11)])]), 0)
    store.read([{ key: { of: 'open', projectId: OTHER } }], answer(11, [{ _tag: 'NotFound' }]), 0)
    assert.deepStrictEqual(home()(store.getSnapshot()).held, { ...READ, read: false, whole: false, missing: true })
  })

  it('reads a thread: its items in order, how much of it is held, and the version it was read at', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.read([ITEMS], answer(10, [range([item('item_2', 2, 9), item('item_1', 1, 9)], { version: 3, from: [1] })]), 0)
    const select = thread(THREAD)
    const read = select(store.getSnapshot())
    assert.deepStrictEqual(
      read.items.map((one) => one.id),
      ['item_1', 'item_2'],
    )
    assert.deepStrictEqual([read.held, read.version], [{ ...READ, whole: false }, 3])
    assert.strictEqual(select(store.getSnapshot()), read)
  })

  it('reads every item of a thread it has by id, one past the part held too, as a change brings it', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.read([ITEMS], answer(10, [range([item('item_5', 5, 9)], { from: [5] })]), 0)
    const select = thread(THREAD)
    // Older than the part held, as a view its own pages read shows it: not among the items, but kept as it changes.
    store.heard([changed(11, { objects: [item('item_1', 1, 11)] })], 0)
    const read = select(store.getSnapshot())
    assert.deepStrictEqual(
      read.items.map((one) => one.id),
      ['item_5'],
    )
    assert.deepStrictEqual([...read.byId.keys()].toSorted(), ['item_1', 'item_5'])
  })

  it('reads cards by id from whichever collection holds them, and the same list while they are the same', () => {
    const store = withBoard()
    const select = cardsById(['task_03', 'task_09', 'task_01'])
    const read = select(store.getSnapshot())
    assert.deepStrictEqual(ids(read), ['task_03', undefined, 'task_01'])
    store.heard([changed(11, { objects: [card('task_02', 11, { title: 'moved' })] })], 0)
    assert.strictEqual(select(store.getSnapshot()), read)
    store.heard([changed(12, { objects: [card('task_01', 12, { title: 'moved' })] })], 0)
    assert.notStrictEqual(select(store.getSnapshot()), read)
  })

  it('reads the presses held, as they are held and let go', () => {
    const store = withBoard()
    const select = pressesHeld()
    assert.deepStrictEqual([...select(store.getSnapshot())], [])
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'pressed')] }, 0)
    assert.deepStrictEqual([...select(store.getSnapshot())], [commandOf(1)])
    assert.strictEqual(board(PROJECT)(store.getSnapshot()).open[0]?.task?.title, 'pressed')
    store.refused(commandOf(1))
    assert.deepStrictEqual([...select(store.getSnapshot())], [])
  })

  it('subscribes as React reads a store: told when it moves, and reading the same value while it is', () => {
    const store = withBoard()
    const view = viewOf(store, board(PROJECT))
    let told = 0
    const unsubscribe = view.subscribe(() => (told += 1))
    const first = view.getSnapshot()
    assert.strictEqual(view.getSnapshot(), first)
    store.heard([changed(11, { objects: [card('task_02', 11, { title: 'moved' })] })], 0)
    assert.strictEqual(told, 1)
    assert.notStrictEqual(view.getSnapshot(), first)
    unsubscribe()
    store.heard([changed(12, { objects: [card('task_02', 12, { title: 'again' })] })], 0)
    assert.strictEqual(told, 1)
  })

  it('gives each screen one view for its key, kept while the store is', () => {
    const store = withBoard()
    const screens = screensOf(store)
    assert.strictEqual(screensOf(store), screens)
    assert.strictEqual(screens.board(PROJECT), screens.board(PROJECT))
    assert.notStrictEqual(screens.board(PROJECT), screens.board(OTHER))
    assert.strictEqual(screens.home(), screens.home())
    assert.strictEqual(screens.thread(THREAD), screens.thread(THREAD))
    assert.strictEqual(screens.cardsById(['task_01', 'task_02']), screens.cardsById(['task_01', 'task_02']))
    assert.strictEqual(screens.pressesHeld(), screens.pressesHeld())
    // Read on each render, it reads the same value while the store doesn't move.
    const view = screens.board(PROJECT)
    const first = view.getSnapshot()
    assert.strictEqual(screens.board(PROJECT).getSnapshot(), first)
    assert.notStrictEqual(screensOf(makeStore()).board(PROJECT), view)
  })

  it('makes again a view asked for longest ago, past as many as it keeps', () => {
    const store = withBoard()
    const screens = screensOf(store)
    const first = screens.thread('thread_0')
    for (let index = 1; index <= 256; index += 1) screens.thread(`thread_${index}`)
    assert.notStrictEqual(screens.thread('thread_0'), first)
    // One asked for since stays.
    const kept = screens.thread('thread_256')
    screens.thread('thread_257')
    assert.strictEqual(screens.thread('thread_256'), kept)
  })
})
