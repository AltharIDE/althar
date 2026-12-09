/*
 * A truncate (`a truncate`): TanStack DB's cases of a collection's synced rows under its optimistic ones as its sync
 * truncates, ported from @tanstack/db 1.0.0-rc.1.7, packages/db/tests/collection-truncate.test.ts, one for each of these
 * of its cases, in this order: "should preserve optimistic inserts when truncate completes before async mutation handler",
 * "drops a confirmed insert that a later truncate replacement omits", "should handle truncate on empty collection
 * followed by mutation sync", "should preserve optimistic value over server value when transaction active during
 * truncate", "should preserve optimistic delete when transaction still active during truncate", "should handle multiple
 * consecutive truncate operations", "should handle transaction completing between truncate and commit" and "should
 * handle new mutation on same key after truncate snapshot". Held to this store, a sync transaction is a batch of the feed
 * or a read, a truncate a log the workspace can't go on with, an optimistic mutation a press, and a transaction settling the
 * workspace naming the press's command. What each case asks is TanStack DB's; the code that holds the store to it is this
 * store's.
 *
 * An ordered part (`an ordered part`) is the store's own: TanStack DB's cursor tests have no ties, and these hold this
 * store to its own rules of where a part of a collection begins (contracts' sync/collections.ts), with no case of theirs.
 *
 * The cases ported are under TanStack DB's licence:
 *
 * MIT License
 *
 * Copyright (c) 2025 Kyle Mathews
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in all
 * copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */
import { assert, describe, it } from '@effect/vitest'

import { type Edit, makeStore } from '../../src'
import {
  answer,
  before,
  card,
  changed,
  commandOf,
  item,
  ITEMS,
  OPEN,
  PROJECT,
  range,
  renaming,
  said,
  sending,
  SETTLED,
  THREAD,
  titles,
} from '../support/objects'

const truncated = { _tag: 'SnapshotRequired', log: PROJECT, why: 'moved', position: null } as const
const membersOf = (store: ReturnType<typeof makeStore>, name: string) => titles(store.getSnapshot().collections.get(name)?.members ?? [])
const hiding = (id: string): Edit => ({ kind: 'card', id, to: () => null })

describe('a truncate', () => {
  it('keeps a press made before it, through the read that follows, until what the press caused arrives', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.watching(new Set([THREAD]))
    store.read([ITEMS], answer(5, [range([item('item_1', 1, 5)], { version: 1 })]), 0)
    store.press({ commandId: commandOf(1), edits: [sending(item('item_mine', 2, 5))] }, 0)
    store.heard([truncated], 1)
    store.read([ITEMS], answer(6, [range([item('item_1', 1, 5)], { version: 1 })]), 2)
    assert.deepStrictEqual(membersOf(store, `items:${THREAD}`), ['item_1', 'item_mine'])
    store.heard([said(7, item('item_2', 2, 7), { command: commandOf(1) })], 3)
    assert.deepStrictEqual(membersOf(store, `items:${THREAD}`), ['item_1', 'item_2'])
  })

  it('drops an object a press confirmed that the read after it no longer has', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
    store.heard([changed(6, { command: commandOf(1), objects: [card('task_02', 6)] })], 0)
    store.heard([truncated], 1)
    store.read([OPEN], answer(7, [range([card('task_01', 4)])]), 2)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['task_01'])
  })

  it('of an empty collection, then the sync of a press', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.watching(new Set([THREAD]))
    store.read([ITEMS], answer(5, [range([], { version: 1 })]), 0)
    store.heard([truncated], 0)
    store.press({ commandId: commandOf(1), edits: [sending(item('item_mine', 1, 5))] }, 1)
    store.read([ITEMS], answer(5, [range([], { version: 1 })]), 2)
    assert.deepStrictEqual(membersOf(store, `items:${THREAD}`), ['item_mine'])
    store.heard([said(6, item('item_1', 1, 6), { command: commandOf(1) })], 3)
    assert.deepStrictEqual(membersOf(store, `items:${THREAD}`), ['item_1'])
  })

  it("shows a press's value over the workspace's while the press is held", () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'server' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'pressed')] }, 0)
    store.heard([truncated], 1)
    store.read([OPEN], answer(6, [range([card('task_01', 6, { title: 'server again' })])]), 2)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['pressed'])
  })

  it('keeps an object a press hides hidden', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5), card('task_02', 5)])]), 0)
    store.press({ commandId: commandOf(1), edits: [hiding('task_01')] }, 0)
    store.heard([truncated], 1)
    store.read([OPEN], answer(6, [range([card('task_01', 6), card('task_02', 6)])]), 2)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['task_02'])
  })

  it('several in a row: what the last read says stands', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5)])]), 0)
    store.heard([truncated], 1)
    store.heard([truncated], 1)
    store.read([OPEN], answer(6, [range([card('task_02', 6)])]), 2)
    store.heard([truncated], 3)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['task_02'])
    store.read([OPEN], answer(7, [range([card('task_03', 7)])]), 4)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['task_03'])
    assert.strictEqual(store.getSnapshot().collections.get(`open:${PROJECT}`)?.stale, false)
  })

  it('with a press settling between it and the read', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'new')] }, 0)
    store.heard([truncated], 1)
    store.heard([changed(6, { sequence: 1, command: commandOf(1), objects: [card('task_01', 6, { title: 'new' })] })], 2)
    assert.deepStrictEqual(store.getSnapshot().presses, [])
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['new'])
    store.read([OPEN], answer(6, [range([card('task_01', 6, { title: 'new' })])]), 3)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['new'])
  })

  it('then a new press on the same object', () => {
    const store = makeStore()
    store.hold(OPEN.key)
    store.read([OPEN], answer(5, [range([card('task_01', 5, { title: 'old' })])]), 0)
    store.heard([truncated], 1)
    store.read([OPEN], answer(6, [range([card('task_01', 6, { title: 'read' })])]), 2)
    store.press({ commandId: commandOf(1), edits: [renaming('task_01', 'pressed')] }, 3)
    assert.deepStrictEqual(membersOf(store, `open:${PROJECT}`), ['pressed'])
  })
})

describe('an ordered part', () => {
  const tied = (n: number) => card(`task_0${n}`, 5, { settledAt: '2026-01-02T00:00:00.000Z' })

  it('ends at a place, never inside a tie: the older page goes on from it with nothing twice and nothing missed', () => {
    const store = makeStore()
    store.hold(SETTLED.key)
    const boundary = ['2026-01-02T00:00:00.000Z', 'task_04']
    store.read([SETTLED], answer(5, [range([tied(4), tied(5), tied(6)], { from: boundary })]), 0)
    store.read([before(SETTLED.key, boundary)], answer(5, [range([tied(1), tied(2), tied(3)])]), 0)
    assert.deepStrictEqual(membersOf(store, `settled:${PROJECT}`), ['task_01', 'task_02', 'task_03', 'task_04', 'task_05', 'task_06'])
  })

  it('holds a member that arrives before where it begins, and shows it once the page it is in is read', () => {
    const store = makeStore()
    store.hold(SETTLED.key)
    const boundary = ['2026-01-02T00:00:00.000Z', 'task_04']
    store.read([SETTLED], answer(5, [range([tied(4), tied(5)], { from: boundary })]), 0)
    store.heard([changed(6, { objects: [card('task_02', 6, { settledAt: '2026-01-02T00:00:00.000Z' })] })], 0)
    assert.deepStrictEqual(membersOf(store, `settled:${PROJECT}`), ['task_04', 'task_05'])
    store.read(
      [before(SETTLED.key, boundary)],
      answer(6, [range([tied(1), card('task_02', 6, { settledAt: '2026-01-02T00:00:00.000Z' })])]),
      0,
    )
    assert.deepStrictEqual(membersOf(store, `settled:${PROJECT}`), ['task_01', 'task_02', 'task_04', 'task_05'])
  })

  it('reads its newest part afresh when it missed a change, dropping the older pages it can no longer vouch for', () => {
    const store = makeStore()
    store.hold(ITEMS.key)
    store.read([ITEMS], answer(5, [range([item('item_3', 3, 5)], { from: [3], version: 1 })]), 0)
    store.read([before(ITEMS.key, [3])], answer(5, [range([item('item_1', 1, 5), item('item_2', 2, 5)], { version: 1 })]), 0)
    assert.strictEqual(store.getSnapshot().collections.get(`items:${THREAD}`)?.whole, true)
    store.heard([said(6, item('item_4', 4, 6), { sent: false })], 0)
    store.read([ITEMS], answer(6, [range([item('item_3', 3, 5), item('item_4', 4, 6)], { from: [3], version: 1 })]), 0)
    const view = store.getSnapshot().collections.get(`items:${THREAD}`)
    assert.deepStrictEqual([view?.whole, titles(view?.members ?? [])], [false, ['item_3', 'item_4']])
  })
})
