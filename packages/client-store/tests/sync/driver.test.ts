import { assert, describe, it } from '@effect/vitest'
import {
  ApiError,
  type CollectionAsk,
  type CollectionKey,
  COLLECTION_PAGE,
  ConnectionInfo,
  type FeedObject,
  type FeedPositions,
  type ObjectsWanted,
} from '@althar/contracts'
import { Effect, Exit, Fiber, Schema, Scope, Stream } from 'effect'
import { TestClock } from 'effect/testing'

import {
  AGAIN,
  GATHER,
  type Workspace,
  workspaceOf,
  KEEP_AFTER,
  type Kept,
  type KeptChanges,
  KEPT_UNHELD,
  LET_GO,
  makeLoader,
  makeStore,
  makeSync,
  WAITS,
} from '../../src'
import { makeFakeWorkspace, memoryKept } from '../../src/testing'
import { delivered, held, idle } from '../support/idle'
import { renaming, titles } from '../support/objects'

const pick = (view: { readonly read: boolean; readonly failed: boolean } | undefined) => ({ read: view?.read, failed: view?.failed })

const titlesOf = (members: ReadonlyArray<FeedObject> | undefined) => titles(members ?? [])

/** A workspace with a project and two tasks, and a store of it. */
const started = Effect.gen(function* () {
  const fake = makeFakeWorkspace()
  const projectId = fake.addProject()
  const first = fake.addTask(projectId, 'first')
  const second = fake.addTask(projectId, 'second')
  fake.deliver()
  const sync = yield* makeSync(fake.workspace)
  const open: CollectionKey = { of: 'open', projectId }
  return { fake, sync, projectId, first, second, open }
})

describe('keeping the store current', () => {
  it.effect('gathers what is asked within a moment into one read', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, first } = yield* started
      yield* Effect.forkChild(sync.hold({ of: 'open', projectId }))
      yield* Effect.forkChild(sync.hold({ of: 'settled', projectId }))
      yield* TestClock.adjust(GATHER / 2)
      yield* Effect.forkChild(sync.hold({ of: 'items', threadId: fake.threadOf(first) }))
      yield* TestClock.adjust(GATHER / 2)
      yield* idle(sync, fake)
      assert.deepStrictEqual(
        fake.asked().map((asks) => asks.length),
        [3],
      )
      // What comes after the moment is read apart.
      yield* held(sync, fake, { of: 'projects' })
      assert.deepStrictEqual(
        fake.asked().map((asks) => asks.length),
        [3, 1],
      )
    }),
  )

  it.effect('shows what is held as the feed sends it, with no read', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const reads = fake.asked().length
      fake.addTask(projectId, 'third')
      yield* delivered(sync, fake)
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['first', 'second', 'third'])
      assert.strictEqual(fake.asked().length, reads)
    }),
  )

  it.effect('follows a thread while it is held and a moment after, then catches it up from where it missed', () =>
    Effect.gen(function* () {
      const { fake, sync, first } = yield* started
      const threadId = fake.threadOf(first)
      const key: CollectionKey = { of: 'items', threadId }
      yield* held(sync, fake, key)
      yield* idle(sync, fake)
      assert.deepStrictEqual(fake.followed(), [[threadId]])
      fake.say(threadId, 'one')
      yield* delivered(sync, fake)
      const reads = fake.asked().length
      yield* sync.release(key)
      yield* TestClock.adjust(LET_GO - 100)
      assert.deepStrictEqual(fake.followed(), [[threadId]])
      yield* TestClock.adjust(200)
      yield* idle(sync, fake)
      assert.deepStrictEqual(fake.followed(), [[]])
      // Unfollowed: kept, and out of date from its next change.
      fake.say(threadId, 'two')
      yield* delivered(sync, fake)
      assert.strictEqual(sync.store.getSnapshot().collections.get(`items:${threadId}`)?.stale, true)
      assert.strictEqual(fake.asked().length, reads)
      yield* held(sync, fake, key)
      yield* idle(sync, fake)
      assert.deepStrictEqual(fake.asked().at(-1)?.[0]?.since !== undefined, true)
      const view = sync.store.getSnapshot().collections.get(`items:${threadId}`)
      assert.deepStrictEqual([view?.stale, view?.members], [false, fake.fresh(key)])
    }),
  )

  it.effect('held again within the moment, a thread is followed on with no new watch', () =>
    Effect.gen(function* () {
      const { fake, sync, first } = yield* started
      const key: CollectionKey = { of: 'items', threadId: fake.threadOf(first) }
      yield* held(sync, fake, key)
      yield* idle(sync, fake)
      const reads = fake.asked().length
      yield* sync.release(key)
      yield* TestClock.adjust(LET_GO / 2)
      yield* held(sync, fake, key)
      yield* TestClock.adjust(LET_GO)
      yield* idle(sync, fake)
      assert.deepStrictEqual(fake.followed(), [[fake.threadOf(first)]])
      assert.strictEqual(fake.asked().length, reads)
    }),
  )

  it.effect('keeps so many threads unheld, letting those let go longest ago go', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId } = yield* started
      const threads = Array.from({ length: KEPT_UNHELD + 2 }, () => fake.threadOf(fake.addTask(projectId)))
      fake.deliver()
      for (const threadId of threads) {
        yield* held(sync, fake, { of: 'items', threadId })
        yield* sync.release({ of: 'items', threadId })
        yield* TestClock.adjust(1)
      }
      yield* TestClock.adjust(LET_GO)
      yield* idle(sync, fake)
      const kept = threads.filter((threadId) => sync.store.getSnapshot().collections.has(`items:${threadId}`))
      assert.deepStrictEqual(kept, threads.slice(2))
    }),
  )

  it.effect('holds two threads at once with one watch, that follows both', () =>
    Effect.gen(function* () {
      const { fake, sync, first, second } = yield* started
      const threads = [fake.threadOf(first), fake.threadOf(second)]
      yield* Effect.forkChild(sync.hold({ of: 'items', threadId: threads[0] as string }))
      yield* Effect.forkChild(sync.hold({ of: 'items', threadId: threads[1] as string }))
      yield* idle(sync, fake)
      assert.strictEqual(fake.watching(), 1)
      assert.deepStrictEqual(fake.followed(), [threads.toSorted()])
    }),
  )

  it.effect('keeps so many boards unheld too, and opens on no more than that of what it kept', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const boards = Array.from({ length: KEPT_UNHELD + 2 }, (): CollectionKey => ({ of: 'open', projectId: fake.addProject() }))
      fake.deliver()
      const kept = memoryKept()
      const run = yield* Scope.make()
      const sync = yield* Scope.provide(makeSync(fake.workspace, { kept }), run)
      // Held at once, every one stays; kept as they were.
      for (const key of boards) yield* held(sync, fake, key)
      const opened = (one: typeof sync) => [...one.store.getSnapshot().collections.keys()].filter((name) => name.startsWith('open:'))
      assert.strictEqual(opened(sync).length, KEPT_UNHELD + 2)
      yield* Scope.close(run, Exit.void)
      // Opened on them, none held, it keeps as many as it keeps unheld.
      const again = yield* makeSync(fake.workspace, { kept })
      assert.strictEqual(opened(again).length, KEPT_UNHELD)
      // Let go one by one, the boards let go longest ago go first.
      for (const key of boards) yield* held(again, fake, key)
      for (const key of boards) {
        yield* again.release(key)
        yield* TestClock.adjust(1)
      }
      assert.deepStrictEqual(
        opened(again),
        boards.slice(2).map((key) => `open:${key.of === 'open' ? key.projectId : ''}`),
      )
    }),
  )

  it.effect('starts over where the workspace refuses the watch whole, reading again what is held', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const reads = fake.asked().length
      fake.addTask(projectId, 'third')
      fake.refuseWatches()
      yield* idle(sync, fake)
      yield* TestClock.adjust(AGAIN)
      yield* idle(sync, fake)
      assert.deepStrictEqual(fake.asked().slice(reads), [[{ key: open }]])
      assert.deepStrictEqual(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members, fake.fresh(open))
      assert.strictEqual(fake.watching(), 1)
      // The feed goes on from where the new read stood.
      fake.addTask(projectId, 'fourth')
      yield* delivered(sync, fake)
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), [
        'first',
        'second',
        'third',
        'fourth',
      ])
    }),
  )

  it.effect('reads what the workspace works each kind out by each time it watches again, letting go a kind it works out anew', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, open } = yield* started
      fake.setProjections({ card: 1 })
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const reads = fake.asked().length
      // The workspace was upgraded meanwhile: the watch breaks, and the next finds cards worked out anew.
      fake.setProjections({ card: 2 })
      fake.endWatches()
      yield* idle(sync, fake)
      yield* TestClock.adjust(AGAIN)
      yield* idle(sync, fake)
      assert.strictEqual(fake.asked().length, reads + 1)
      assert.deepStrictEqual(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members, fake.fresh(open))
    }),
  )

  it.effect('shows a read that failed as failed, and asks again a moment after', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      fake.addTask(projectId, 'first')
      fake.deliver()
      let down = true
      const workspace: Workspace = {
        ...fake.workspace,
        getCollections: (asks) => (down ? Effect.fail('down') : fake.workspace.getCollections(asks)),
      }
      const sync = yield* makeSync(workspace)
      const open: CollectionKey = { of: 'open', projectId }
      yield* held(sync, fake, open)
      assert.deepStrictEqual(pick(sync.store.getSnapshot().collections.get(`open:${projectId}`)), { read: false, failed: true })
      down = false
      yield* TestClock.adjust(AGAIN)
      yield* idle(sync, fake)
      assert.deepStrictEqual(pick(sync.store.getSnapshot().collections.get(`open:${projectId}`)), { read: true, failed: false })
      assert.deepStrictEqual(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members, fake.fresh(open))
    }),
  )

  it.effect('waits for a read under way that it needs again, never asking it twice, in whichever order the reads land', () =>
    Effect.gen(function* () {
      for (const order of [undefined, <A>(held: ReadonlyArray<A>) => [...held].reverse()]) {
        const { fake, sync, projectId, open } = yield* started
        yield* held(sync, fake, { of: 'projects' })
        fake.pauseReads()
        yield* Effect.forkChild(sync.hold({ of: 'settled', projectId }))
        yield* TestClock.adjust(GATHER + 4)
        yield* Effect.forkChild(sync.hold(open))
        yield* TestClock.adjust(GATHER + 4)
        fake.resumeReads(order)
        yield* idle(sync, fake)
        yield* TestClock.adjust(AGAIN * 2)
        assert.deepStrictEqual(
          fake.asked().map((asks) => asks.map((ask) => ask.key.of)),
          [['projects'], ['settled'], ['open']],
        )
      }
    }),
  )

  it.effect('asks again at once for a read that landed behind one asked after it, never showing it failed', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, open } = yield* started
      const settled: CollectionKey = { of: 'settled', projectId }
      const failed: Array<boolean> = []
      sync.store.subscribe(() => failed.push(sync.store.getSnapshot().collections.get(`settled:${projectId}`)?.failed === true))
      fake.pauseReads()
      yield* Effect.forkChild(sync.hold(settled))
      yield* TestClock.adjust(GATHER + 4)
      // The workspace moves on before the next read is asked, which then stands further on than the first.
      fake.addTask(projectId, 'third')
      yield* Effect.forkChild(sync.hold(open))
      yield* TestClock.adjust(GATHER + 4)
      fake.resumeReads((reads) => [...reads].reverse())
      yield* idle(sync, fake)
      assert.deepStrictEqual(
        fake.asked().map((asks) => asks.map((ask) => ask.key.of)),
        [['settled'], ['open'], ['settled']],
      )
      assert.strictEqual(failed.includes(true), false)
      const view = sync.store.getSnapshot().collections.get(`settled:${projectId}`)
      assert.deepStrictEqual([view?.stale, view?.members], [false, fake.fresh(settled)])
    }),
  )

  it.effect('asks again at once for a board whose read was under way as a press waited out its time', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, first, second, open } = yield* started
      yield* held(sync, fake, open)
      const commandId = 'cmd_00000000000000000000000000000001'
      yield* sync.press({ commandId, edits: [renaming(first, 'renamed')] }, Effect.void)
      // The board is read again before the press waits out its time, and the read is held back past it.
      yield* TestClock.adjust(WAITS.answered - GATHER * 2)
      fake.pauseReads()
      fake.rename(second, 'by another', { unknown: true })
      fake.deliver()
      yield* TestClock.adjust(GATHER * 3)
      fake.resumeReads()
      yield* idle(sync, fake)
      assert.deepStrictEqual(
        fake.asked().map((asks) => asks.map((ask) => ask.key.of)),
        [['open'], ['open'], ['open']],
      )
      assert.deepStrictEqual(pick(sync.store.getSnapshot().collections.get(`open:${projectId}`)), { read: true, failed: false })
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [])
    }),
  )

  it.effect('reads the older page of a thread as a screen reaches its end', () =>
    Effect.gen(function* () {
      const { fake, sync, first } = yield* started
      const threadId = fake.threadOf(first)
      for (let said = 0; said < COLLECTION_PAGE.unsaid + 10; said += 1) fake.say(threadId, `said ${said}`)
      fake.deliver()
      const key: CollectionKey = { of: 'items', threadId }
      yield* held(sync, fake, key)
      assert.strictEqual(sync.store.getSnapshot().collections.get(`items:${threadId}`)?.members.length, COLLECTION_PAGE.unsaid)
      yield* Effect.forkChild(sync.older(key))
      yield* idle(sync, fake)
      const view = sync.store.getSnapshot().collections.get(`items:${threadId}`)
      assert.deepStrictEqual([view?.whole, view?.members], [true, fake.fresh(key)])
      // Held whole, there is no older page to read.
      const reads = fake.asked().length
      yield* sync.older(key)
      assert.strictEqual(fake.asked().length, reads)
    }),
  )

  it.effect('reads a kind in pages as long as the client says, its newest and each older one', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      const threadId = fake.threadOf(fake.addTask(projectId, 'first'))
      for (let said = 0; said < 25; said += 1) fake.say(threadId, `said ${said}`)
      fake.deliver()
      const sync = yield* makeSync(fake.workspace, { pages: { items: 10 } })
      const key: CollectionKey = { of: 'items', threadId }
      const holding = () => sync.store.getSnapshot().collections.get(`items:${threadId}`)?.members.length
      yield* held(sync, fake, key)
      assert.strictEqual(holding(), 10)
      yield* Effect.forkChild(sync.older(key))
      yield* idle(sync, fake)
      assert.strictEqual(holding(), 20)
      const paged = fake
        .asked()
        .flat()
        .filter((ask) => ask.key.of === 'items' && ask.since === undefined)
      assert.deepStrictEqual(
        paged.map((ask) => ask.limit),
        [10, 10],
      )
    }),
  )

  it.effect('says why an older page failed to whoever asked for it, and asks for it again', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      const first = fake.addTask(projectId, 'first')
      const threadId = fake.threadOf(first)
      for (let said = 0; said < COLLECTION_PAGE.unsaid + 10; said += 1) fake.say(threadId, `said ${said}`)
      fake.deliver()
      let down = false
      const workspace: Workspace = {
        ...fake.workspace,
        getCollections: (asks) => (down ? Effect.fail('down') : fake.workspace.getCollections(asks)),
      }
      const sync = yield* makeSync(workspace)
      const key: CollectionKey = { of: 'items', threadId }
      yield* held(sync, fake, key)
      down = true
      const asked = yield* Effect.forkChild(Effect.exit(sync.older(key)))
      yield* TestClock.adjust(GATHER)
      assert.deepStrictEqual(yield* Fiber.join(asked), Exit.fail('down'))
      // What it holds stays, and the page is asked again once the workspace answers.
      assert.strictEqual(sync.store.getSnapshot().collections.get(`items:${threadId}`)?.members.length, COLLECTION_PAGE.unsaid)
      down = false
      yield* Effect.forkChild(sync.older(key))
      yield* idle(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().collections.get(`items:${threadId}`)?.members, fake.fresh(key))
    }),
  )

  it.effect("truncates a log's collections the workspace can't go on with, and reads them again", () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      fake.addTask(projectId, 'third')
      fake.restartLog(projectId)
      yield* idle(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members, fake.fresh(open))
    }),
  )
})

describe('presses through the store', () => {
  it.effect('show at once, and let go in the update the workspace names them in', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, first, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const commandId = `cmd_${'a'.repeat(32)}`
      const answered = yield* sync.press(
        { commandId, edits: [renaming(first, 'renamed')] },
        Effect.sync(() => {
          fake.rename(first, 'renamed', { command: commandId })
          return 'taken' as const
        }),
      )
      // Its answer is the send's own.
      assert.strictEqual(answered, 'taken')
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['renamed', 'second'])
      yield* idle(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [commandId])
      yield* delivered(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [])
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['renamed', 'second'])
    }),
  )

  it.effect('are taken back at once where the workspace refuses them', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, first, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const commandId = `cmd_${'b'.repeat(32)}`
      const refusal = new ApiError({ reason: 'NotFound', message: 'No such task.', code: { _tag: 'NotFound' } })
      const exit = yield* Effect.exit(sync.press({ commandId, edits: [renaming(first, 'renamed')] }, Effect.fail(refusal)))
      // The caller hears the refusal itself.
      assert.deepStrictEqual(exit, Exit.fail(refusal))
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [])
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['first', 'second'])
    }),
  )

  it.effect('lost on the way, or interrupted, stay until their time is out, then go with what is read again', () =>
    Effect.gen(function* () {
      const { fake, sync, projectId, first, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const reads = fake.asked().length
      const lost = `cmd_${'d'.repeat(32)}`
      const closed = new ApiError({ reason: 'ConnectionClosed', message: 'Closed.', code: { _tag: 'ConnectionClosed' } })
      const exit = yield* Effect.exit(sync.press({ commandId: lost, edits: [renaming(first, 'renamed')] }, Effect.fail(closed)))
      assert.strictEqual(Exit.isFailure(exit), true)
      const hanging = `cmd_${'e'.repeat(32)}`
      const fiber = yield* Effect.forkChild(sync.press({ commandId: hanging, edits: [renaming(first, 'again')] }, Effect.never))
      yield* Effect.yieldNow
      yield* Fiber.interrupt(fiber)
      yield* idle(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [lost, hanging])
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['again', 'second'])
      yield* TestClock.adjust(WAITS.lost - 1)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [lost, hanging])
      // Its time out, the board is read again, and they go with that read: the workspace never had them.
      yield* TestClock.adjust(1)
      yield* idle(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [])
      assert.strictEqual(fake.asked().length, reads + 1)
      assert.deepStrictEqual(titlesOf(sync.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['first', 'second'])
    }),
  )

  it.effect('that the workspace took and names nothing for go once their time is out, with what is read again', () =>
    Effect.gen(function* () {
      const { fake, sync, first, open } = yield* started
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      const reads = fake.asked().length
      const commandId = `cmd_${'c'.repeat(32)}`
      yield* sync.press({ commandId, edits: [renaming(first, 'renamed')] }, Effect.void)
      yield* idle(sync, fake)
      yield* TestClock.adjust(WAITS.answered - 1)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [commandId])
      yield* TestClock.adjust(1)
      // Still shown until the read lands.
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [commandId])
      yield* idle(sync, fake)
      assert.deepStrictEqual(sync.store.getSnapshot().presses, [])
      assert.strictEqual(fake.asked().length, reads + 1)
    }),
  )
})

describe('kept between runs', () => {
  it.effect('opens on what it kept, and the feed goes on from where it stood', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      fake.addTask(projectId, 'first')
      fake.deliver()
      const kept = memoryKept()
      const open: CollectionKey = { of: 'open', projectId }
      const run = yield* Scope.make()
      const sync = yield* Scope.provide(makeSync(fake.workspace, { kept }), run)
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      yield* Scope.close(run, Exit.void)
      // Meanwhile, the workspace goes on.
      fake.addTask(projectId, 'second')
      fake.deliver()
      const reads = fake.asked().length
      const again = yield* makeSync(fake.workspace, { kept })
      // Shown at once, as kept; current, it asks nothing.
      yield* again.hold(open)
      assert.deepStrictEqual(titlesOf(again.store.getSnapshot().collections.get(`open:${projectId}`)?.members), ['first'])
      yield* idle(again, fake)
      assert.deepStrictEqual(again.store.getSnapshot().collections.get(`open:${projectId}`)?.members, fake.fresh(open))
      assert.strictEqual(fake.asked().length, reads)
    }),
  )

  it.effect('lets go of a kind the workspace works out anew since', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      fake.addTask(projectId, 'first')
      fake.deliver()
      fake.setProjections({ card: 1 })
      const kept = memoryKept()
      const open: CollectionKey = { of: 'open', projectId }
      const run = yield* Scope.make()
      const sync = yield* Scope.provide(makeSync(fake.workspace, { kept }), run)
      yield* held(sync, fake, open)
      yield* idle(sync, fake)
      yield* Scope.close(run, Exit.void)
      fake.setProjections({ card: 2 })
      const reads = fake.asked().length
      const again = yield* makeSync(fake.workspace, { kept })
      yield* held(again, fake, open)
      assert.strictEqual(fake.asked().length, reads + 1)
      assert.deepStrictEqual(again.store.getSnapshot().collections.get(`open:${projectId}`)?.members, fake.fresh(open))
    }),
  )

  it.effect('writes what changed a moment after, and all of it again after a write that failed', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      fake.addTask(projectId, 'first')
      fake.deliver()
      const memory = memoryKept()
      const wholes: Array<boolean> = []
      const kept: Kept = {
        ...memory,
        write: (changes: KeptChanges) =>
          Effect.suspend(() => {
            wholes.push(changes.whole)
            return memory.write(changes)
          }),
      }
      const open: CollectionKey = { of: 'open', projectId }
      const sync = yield* makeSync(fake.workspace, { kept })
      yield* held(sync, fake, open)
      yield* TestClock.adjust(KEEP_AFTER)
      yield* idle(sync, fake)
      fake.addTask(projectId, 'second')
      yield* delivered(sync, fake)
      memory.failNext()
      yield* TestClock.adjust(KEEP_AFTER)
      fake.addTask(projectId, 'third')
      yield* delivered(sync, fake)
      yield* TestClock.adjust(KEEP_AFTER)
      yield* idle(sync, fake)
      // Whole the first time; what changed the second, which failed; the third whole again.
      assert.deepStrictEqual(wholes, [true, false, true])
      assert.strictEqual(memory.writes(), 2)
      const state = yield* memory.read
      assert.deepStrictEqual(
        state?.collections.map(({ key }) => key),
        [open],
      )
    }),
  )
})

describe('a workspace through the calls of its connection', () => {
  it.effect('asks for collections, watches from where it stands, and reads how each kind is worked out', () =>
    Effect.gen(function* () {
      const asked: Array<ReadonlyArray<CollectionAsk>> = []
      const watched: Array<{ readonly positions: FeedPositions; readonly objects: ObjectsWanted }> = []
      const positions: FeedPositions = { workspaceId: `home_${'1'.repeat(32)}`, logs: [] }
      const info = Schema.decodeUnknownSync(ConnectionInfo)({
        identity: {
          workspaceId: positions.workspaceId,
          actorId: `act_${'2'.repeat(32)}`,
          deviceId: `dev_${'3'.repeat(32)}`,
          role: 'window',
        },
        hostDeviceId: `dev_${'4'.repeat(32)}`,
        apiVersion: 2,
        appVersion: '1.0.0',
        positions,
        projections: { card: 3 },
      })
      const workspace = workspaceOf({
        GetCollections: ({ collections }) =>
          Effect.sync(() => {
            asked.push(collections)
            return { cursor: 0, positions, collections: [] }
          }),
        WatchFrom: (input) => Stream.drain(Stream.fromEffect(Effect.sync(() => watched.push(input)))),
        GetConnectionInfo: () => Effect.succeed(info),
      })
      const ask: CollectionAsk = { key: { of: 'projects' } }
      yield* workspace.getCollections([ask])
      yield* Stream.runDrain(workspace.watchFrom(positions, { kinds: ['card'] }))
      assert.deepStrictEqual([asked, watched], [[[ask]], [{ positions, objects: { kinds: ['card'] } }]])
      assert.deepStrictEqual(yield* workspace.projections, { card: 3 })
    }),
  )
})

describe('reading what is asked', () => {
  it.effect('tells whoever waits on a read cut short as the store stops, and on one gathered and never asked', () =>
    Effect.gen(function* () {
      const fake = makeFakeWorkspace()
      const projectId = fake.addProject()
      fake.deliver()
      // A workspace that never answers: the read is under way as the store stops.
      const workspace: Workspace = { ...fake.workspace, getCollections: () => Effect.never }
      const scope = yield* Scope.make()
      const loader = yield* makeLoader(workspace, makeStore(), () => Effect.void).pipe(Scope.provide(scope))
      const reading = yield* Effect.forkChild(Effect.exit(loader.load([{ key: { of: 'open', projectId }, want: 'newest' }])))
      yield* TestClock.adjust(GATHER)
      assert.deepStrictEqual(loader.busy(), { gathering: false, reading: true })
      const gathered = yield* Effect.forkChild(Effect.exit(loader.load([{ key: { of: 'settled', projectId }, want: 'newest' }])))
      yield* Effect.yieldNow
      assert.deepStrictEqual(loader.busy(), { gathering: true, reading: true })
      yield* Scope.close(scope, Exit.void)
      assert.strictEqual(Exit.isFailure(yield* Fiber.join(reading)), true)
      assert.strictEqual(Exit.isFailure(yield* Fiber.join(gathered)), true)
      assert.deepStrictEqual(loader.busy(), { gathering: false, reading: false })
    }),
  )
})
