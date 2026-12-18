import { assert, describe, it } from '@effect/vitest'
import { ApiError, type CardObject, type CollectionKey, collectionName, comparePlaces, placeIn } from '@althar/contracts'
import { Effect, Exit, Scope } from 'effect'
import { TestClock } from 'effect/testing'

import { GATHER, type Kept, LET_GO, makeSync, type Sync, WAITS } from '../../src'
import { type FakeWorkspace, makeFakeWorkspace, memoryKept, type Random, seeded } from '../../src/testing'
import { idle } from '../support/idle'
import { renaming } from '../support/objects'

/*
 * The store held to a fresh read: a workspace changed at random, the feed sent now and then, reads landing behind it and
 * out of order, logs restarted, the watch refused or broken, the workspace upgraded, the client closed and opened again on
 * what it kept, screens holding and letting go of collections, more at once than a call reads, and pressing. After
 * every step, each press held shows, and one let go shows nothing older than what it caused; at the end every collection
 * the store holds current is what a read of it now gives, from where its part begins. Each seed makes the same run
 * every time.
 */

const SEEDS = Array.from({ length: 24 }, (_, index) => index + 1)
const STEPS = 90

const keysOf = (fake: FakeWorkspace): ReadonlyArray<CollectionKey> => [
  { of: 'projects' },
  ...fake.projects().flatMap((projectId): ReadonlyArray<CollectionKey> => [
    { of: 'open', projectId },
    { of: 'settled', projectId },
  ]),
  ...fake.threads().map((threadId): CollectionKey => ({ of: 'items', threadId })),
]

/** A press the test made: its task and title, where the store stood as it was made, and whether it is held. */
interface Pressed {
  readonly commandId: string
  readonly task: string
  readonly title: string
  readonly cursor: number
  held: boolean
}

/** The store as a client runs it: closed and opened again on what it kept, with what is held held again. */
interface Run {
  readonly kept: Kept
  sync: Sync
  scope: Scope.Closeable
  presses: Array<Pressed>
}

const hold = (run: Run, holding: Map<string, number>, key: CollectionKey) =>
  Effect.gen(function* () {
    holding.set(collectionName(key), (holding.get(collectionName(key)) ?? 0) + 1)
    yield* Effect.forkChild(run.sync.hold(key))
  })

/** One thing the workspace, the feed, the client or a screen does. */
const step = (
  random: Random,
  fake: FakeWorkspace,
  run: Run,
  holding: Map<string, number>,
  count: { presses: number; projections: number },
) =>
  Effect.gen(function* () {
    const options = random.chance(0.1) ? { unknown: true } : {}
    const projectId = random.pick(fake.projects())
    const task = random.pick(fake.tasks())
    const threadId = random.pick(fake.threads())
    const roll = random.below(100)
    if (roll < 3) fake.addProject(`project ${roll}`, options)
    else if (roll < 12 && projectId !== undefined) fake.addTask(projectId, `task ${random.below(1000)}`, options)
    else if (roll < 18 && task !== undefined) fake.rename(task, `renamed ${random.below(1000)}`, options)
    else if (roll < 22 && task !== undefined) fake.settle(task, options)
    else if (roll < 25 && task !== undefined) fake.reopen(task, options)
    else if (roll < 27 && task !== undefined) fake.remove(task, options)
    else if (roll < 40 && threadId !== undefined) fake.say(threadId, `said ${random.below(1000)}`, options)
    else if (roll < 43 && threadId !== undefined) {
      const one = random.pick(fake.itemsOf(threadId))
      if (one !== undefined) fake.withdraw(one, options)
    } else if (roll < 45 && threadId !== undefined) {
      const one = random.pick(fake.itemsOf(threadId))
      if (one !== undefined) fake.hide(one, options)
    } else if (roll < 46 && threadId !== undefined) {
      const one = random.pick(fake.itemsOf(threadId))
      if (one !== undefined) fake.edit(one, `edited ${random.below(1000)}`, options)
    } else if (roll < 47 && threadId !== undefined) fake.rewrite(threadId, options)
    else if (roll < 50 && threadId !== undefined) fake.touch(threadId)
    else if (roll < 52 && projectId !== undefined) fake.renameProject(projectId, `project ${random.below(1000)}`, options)
    else if (roll < 65) fake.deliver()
    else if (roll < 72) {
      const key = random.pick(keysOf(fake))
      if (key !== undefined) yield* hold(run, holding, key)
    } else if (roll < 77) {
      const name = random.pick([...holding.keys()])
      const key = keysOf(fake).find((one) => collectionName(one) === name)
      if (name !== undefined && key !== undefined) {
        const left = (holding.get(name) ?? 1) - 1
        if (left === 0) holding.delete(name)
        else holding.set(name, left)
        yield* run.sync.release(key)
      }
    } else if (roll < 80) {
      const key = keysOf(fake).find((one) => collectionName(one) === random.pick([...holding.keys()]))
      if (key !== undefined) yield* Effect.forkChild(run.sync.older(key))
    } else if (roll < 85 && task !== undefined) {
      count.presses += 1
      const commandId = `cmd_${count.presses.toString(16).padStart(32, '0')}`
      const title = `pressed ${count.presses}`
      run.presses.push({ commandId, task, title, cursor: run.sync.store.cursor(), held: true })
      // Taken; refused by a code; lost on the way, never run; or run, and its answer lost.
      const how = random.below(10)
      const send: Effect.Effect<void, unknown> =
        how < 7
          ? Effect.sync(() => fake.rename(task, title, { command: commandId }))
          : how < 8
            ? Effect.fail(new ApiError({ reason: 'NotFound', message: 'No such task.', code: { _tag: 'NotFound' } }))
            : how < 9
              ? Effect.fail('lost')
              : Effect.andThen(
                  Effect.sync(() => fake.rename(task, title, { command: commandId })),
                  Effect.fail(new ApiError({ reason: 'ConnectionClosed', message: 'Closed.', code: { _tag: 'ConnectionClosed' } })),
                )
      yield* Effect.exit(run.sync.press({ commandId, edits: [renaming(task, title)] }, send))
    } else if (roll < 88) fake.pauseReads()
    else if (roll < 91) fake.resumeReads(random.chance(0.5) ? random.shuffle : undefined)
    else if (roll < 92 && projectId !== undefined) fake.restartLog(projectId)
    else if (roll < 96) yield* TestClock.adjust(random.below(LET_GO * 1.5))
    else if (roll < 97)
      // Every collection at once: more than one call reads.
      for (const key of keysOf(fake)) yield* hold(run, holding, key)
    else if (roll < 98) {
      // The workspace upgraded, working a kind out anew: the watch breaks, and the next finds it.
      count.projections += 1
      fake.setProjections({ card: count.projections, item: 1, project: 1 })
      fake.endWatches()
    } else if (roll < 99) {
      // Another database where the store stood: a log restarted elsewhere, or the watch refused whole.
      if (random.chance(0.5) && projectId !== undefined) fake.restartLog(projectId, 'elsewhere')
      else fake.refuseWatches()
    } else yield* reopen(run, fake, holding)
    for (let turn = 0; turn < 4; turn += 1) yield* Effect.yieldNow
    yield* TestClock.adjust(random.below(30))
  })

/** The client closes, keeping what it holds, and opens again on it; its screens hold what they held. */
const reopen = (run: Run, fake: FakeWorkspace, holding: Map<string, number>) =>
  Effect.gen(function* () {
    yield* Scope.close(run.scope, Exit.void)
    run.scope = yield* Scope.make()
    run.sync = yield* Scope.provide(makeSync(fake.workspace, { kept: run.kept }), run.scope)
    run.presses = []
    yield* Effect.forkChild(run.sync.hold({ of: 'projects' }))
    for (const [name, times] of holding) {
      const key = keysOf(fake).find((one) => collectionName(one) === name)
      if (key !== undefined) for (let time = 0; time < times; time += 1) yield* Effect.forkChild(run.sync.hold(key))
    }
  })

/** A card as a collection read and current shows it, where one does. */
const shownCurrent = (sync: Sync, task: string): CardObject | undefined => {
  for (const view of sync.store.getSnapshot().collections.values()) {
    if (!view.read || view.stale) continue
    const card = view.members.find((member): member is CardObject => member.kind === 'card' && member.id === task)
    if (card !== undefined) return card
  }
  return undefined
}

/**
 * Each press held shows: its card, where one is shown, has its title, or a later press's of the same task. One let go
 * since shows nothing older than it caused, or than the store stood at as it was pressed, where a collection read and
 * current shows its card and no press of the task is held.
 */
const pressesHold = (fake: FakeWorkspace, run: Run, seed: number, at: number) => {
  const held = new Set(run.sync.store.getSnapshot().presses)
  for (const press of run.presses) {
    const shown = run.sync.store.getSnapshot().cards.get(press.task)
    const latest = run.presses.findLast((one) => one.task === press.task && held.has(one.commandId))
    if (held.has(press.commandId)) {
      if (shown?.task != null) assert.strictEqual(shown.task.title, latest?.title, `seed ${seed}, step ${at}: ${press.commandId} not shown`)
      continue
    }
    if (!press.held) continue
    press.held = false
    if (latest !== undefined) continue
    const current = shownCurrent(run.sync, press.task)
    if (current?.task == null) continue
    const since = fake.titlesSince(press.task, fake.appliedAt(press.commandId) ?? press.cursor)
    assert.include(since, current.task.title, `seed ${seed}, step ${at}: ${press.commandId} let go to an older title`)
  }
}

/** An object as a screen reads it: where it was made is the store's to keep, of two alike. */
const shownAs = ({ at: _at, ...object }: { readonly at: number }) => object

/** Every collection the store holds current shows what a read of it now gives, from where its part begins. */
const heldToFresh = (fake: FakeWorkspace, sync: Sync, seed: number) => {
  const snapshot = sync.store.getSnapshot()
  let checked = 0
  for (const view of snapshot.collections.values()) {
    if (!view.read || view.stale) continue
    const from = view.from
    const fresh = fake
      .fresh(view.key)
      .filter((object) => from === null || from === undefined || comparePlaces(placeIn(view.key, object) ?? [], from) >= 0)
    assert.deepStrictEqual(view.members.map(shownAs), fresh.map(shownAs), `seed ${seed}: ${collectionName(view.key)}`)
    checked += 1
  }
  return checked
}

describe('the store against a workspace changed at random', () => {
  for (const seed of SEEDS)
    it.effect(`holds every collection to a fresh read (seed ${seed})`, () =>
      Effect.gen(function* () {
        const random = seeded(seed)
        const fake = makeFakeWorkspace()
        // Enough that every collection at once is more than one call reads.
        for (let project = 0; project < 5; project += 1) {
          const projectId = fake.addProject(`project ${project}`)
          for (let task = 0; task < 4; task += 1) fake.addTask(projectId, `task ${project}.${task}`)
        }
        fake.setProjections({ card: 0, item: 1, project: 1 })
        fake.deliver()
        const kept = memoryKept()
        const scope = yield* Scope.make()
        const run: Run = {
          kept,
          scope,
          sync: yield* Scope.provide(makeSync(fake.workspace, { kept }), scope),
          presses: [],
        }
        const holding = new Map<string, number>()
        const count = { presses: 0, projections: 0 }
        // Opened cold, with its first reads under way as the workspace goes on, landing in an order of their own.
        fake.pauseReads()
        yield* Effect.forkChild(run.sync.hold({ of: 'projects' }))
        for (let first = 0; first < 3; first += 1) {
          const key = random.pick(keysOf(fake))
          if (key !== undefined) yield* hold(run, holding, key)
          yield* TestClock.adjust(GATHER)
          fake.rename(random.pick(fake.tasks()) ?? '', `renamed cold ${first}`)
          fake.deliver()
        }
        fake.resumeReads(random.shuffle)
        for (let at = 0; at < STEPS; at += 1) {
          yield* step(random, fake, run, holding, count)
          pressesHold(fake, run, seed, at)
        }
        // Everything sent and read, every press done with by its cause or its time, and every collection caught up.
        fake.resumeReads()
        fake.deliver()
        yield* idle(run.sync, fake)
        for (let round = 0; round < 20 && run.sync.store.getSnapshot().presses.length > 0; round += 1) {
          yield* TestClock.adjust(WAITS.sent / 10)
          yield* idle(run.sync, fake)
          pressesHold(fake, run, seed, STEPS + round)
        }
        yield* TestClock.adjust(LET_GO * 2)
        yield* idle(run.sync, fake)
        assert.deepStrictEqual(run.sync.store.getSnapshot().presses, [], `seed ${seed}: presses held`)
        for (const name of ['projects', ...holding.keys()])
          assert.strictEqual(run.sync.store.getSnapshot().collections.get(name)?.stale, false, `seed ${seed}: ${name} held out of date`)
        assert.isAbove(heldToFresh(fake, run.sync, seed), 0)
      }),
    )
})
