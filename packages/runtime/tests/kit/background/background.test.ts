import { assert, describe, it } from '@effect/vitest'
import { Cause, Deferred, Duration, Effect, Exit, Fiber, Option, Queue, Scope } from 'effect'
import { TestClock } from 'effect/testing'

import { Background, backgroundLayer } from '../../../src/kit/background/background'
import { settle, tick } from '../../support/support'

/*
 * Background work by name (kit/background/background.ts): each loop forked where it always was, in its scope, failing and stopping
 * as it did, and known by name to a test, which can wait until no round is under way and run a timer loop's next
 * round now, rather than wait for its time to pass. Neither needs the test's clock to move.
 */

/** What the registry says of the work of that name. */
/** More turns of the scheduler than a settle that nothing holds takes to be over (six). */
const turns = Effect.forEach(Array.from({ length: 12 }), () => Effect.yieldNow, { discard: true })

const named = (name: string) =>
  Effect.flatMap(Background, (background) => Effect.map(background.running, (running) => running.find((work) => work.name === name)))

describe('background work by name', () => {
  it.effect('runs a timer loop on the Clock: after its interval, then every interval', () =>
    Effect.gen(function* () {
      const background = yield* Background
      let rounds = 0
      yield* background.every(
        'Sweep',
        Duration.minutes(5),
        Effect.sync(() => (rounds += 1)),
      )
      yield* TestClock.adjust(Duration.minutes(4))
      assert.strictEqual(rounds, 0)
      yield* TestClock.adjust(Duration.minutes(1))
      assert.strictEqual(rounds, 1)
      yield* TestClock.adjust(Duration.minutes(5))
      assert.strictEqual(rounds, 2)
      assert.deepStrictEqual(yield* named('Sweep'), { name: 'Sweep', busy: false, rounds: 2, ticked: false })
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('runs its first round at once, or after a wait of its own, where it says', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const rounds = { now: 0, later: 0 }
      yield* background.every(
        'Now',
        Duration.hours(1),
        Effect.sync(() => (rounds.now += 1)),
        { first: 'now' },
      )
      yield* background.every(
        'Later',
        Duration.hours(1),
        Effect.sync(() => (rounds.later += 1)),
        { first: Duration.minutes(2) },
      )
      yield* TestClock.adjust(Duration.minutes(1))
      assert.deepStrictEqual(rounds, { now: 1, later: 0 })
      yield* TestClock.adjust(Duration.minutes(1))
      assert.deepStrictEqual(rounds, { now: 1, later: 1 })
      yield* TestClock.adjust(Duration.hours(1))
      assert.deepStrictEqual(rounds, { now: 2, later: 2 })
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('ends a timer loop whose round fails with its failure, and knows it no more', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const loop = yield* background.every('Broken', Duration.minutes(1), Effect.fail('unreadable'), { first: 'now' })
      const exit = yield* Fiber.await(loop)
      assert.isTrue(Exit.isFailure(exit) && Cause.squash(exit.cause) === 'unreadable', 'failed as its round did')
      assert.isUndefined(yield* named('Broken'))
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('stops work with the scope it was started in, the caller’s or the one given', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const given = yield* Scope.make()
      const own = yield* Effect.scoped(background.run('Own', () => Effect.never))
      const kept = yield* background.run('Kept', () => Effect.never, given)
      assert.isTrue(Exit.hasInterrupts(yield* Fiber.await(own)), 'the caller’s scope closed')
      assert.deepStrictEqual(
        (yield* background.running).map((work) => work.name),
        ['Kept'],
      )
      yield* Scope.close(given, Exit.void)
      assert.isTrue(Exit.hasInterrupts(yield* Fiber.await(kept)))
      assert.deepStrictEqual(yield* background.running, [])
    }).pipe(Effect.provide(backgroundLayer)),
  )

  it.effect('says a tick for work it doesn’t know', () =>
    Effect.gen(function* () {
      const asked = yield* Effect.exit((yield* Background).tick('Nothing'))
      assert.isTrue(Exit.isFailure(asked) && Cause.squash(asked.cause) instanceof Cause.NoSuchElementError)
    }).pipe(Effect.provide(backgroundLayer)),
  )

  it.effect('runs a timer loop’s next round now on a tick, and sleeps its whole interval after it', () =>
    Effect.gen(function* () {
      const background = yield* Background
      let rounds = 0
      yield* background.every(
        'Sweep',
        Duration.hours(1),
        Effect.sync(() => (rounds += 1)),
      )
      yield* tick('Sweep')
      assert.strictEqual(rounds, 1)
      yield* tick('Sweep')
      assert.strictEqual(rounds, 2)
      // The tick is spent: the next round comes an interval after the last.
      yield* TestClock.adjust(Duration.minutes(59))
      assert.strictEqual(rounds, 2)
      yield* TestClock.adjust(Duration.minutes(1))
      assert.strictEqual(rounds, 3)
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('waits for a round under way, then runs the one a tick asked for meanwhile', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const open = yield* Deferred.make<void>()
      let rounds = 0
      const round = Effect.andThen(
        Effect.sync(() => (rounds += 1)),
        Effect.suspend(() => (rounds === 1 ? Deferred.await(open) : Effect.void)),
      )
      yield* background.every('Held', Duration.hours(1), round, { first: 'now' })
      const settled = yield* Effect.forkChild(settle())
      const ticked = yield* Effect.forkChild(tick('Held'))
      yield* Effect.yieldNow
      assert.deepStrictEqual(yield* named('Held'), { name: 'Held', busy: true, rounds: 0, ticked: true })
      assert.isUndefined(settled.pollUnsafe(), 'a round is under way')
      yield* Deferred.succeed(open, undefined)
      yield* Fiber.join(ticked)
      yield* Fiber.join(settled)
      assert.strictEqual(rounds, 2)
      assert.deepStrictEqual(yield* named('Held'), { name: 'Held', busy: false, rounds: 2, ticked: false })
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('marks the rounds of a loop that waits on something else, and cuts its sleep short on a tick', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const seen: Array<string> = []
      yield* background.run('Listening', (loop) =>
        Effect.forever(Effect.andThen(loop.sleep(Duration.hours(1)), loop.round(Effect.sync(() => seen.push('looked'))))),
      )
      yield* settle()
      assert.deepStrictEqual(seen, [])
      yield* tick('Listening')
      assert.deepStrictEqual(seen, ['looked'])
      assert.strictEqual((yield* named('Listening'))?.rounds, 1)
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('waits for the gathering a woken loop’s round begins with, which a tick cuts short', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const wake = yield* Queue.unbounded<void>()
      const seen: Array<string> = []
      yield* background.run('Woken', (loop) =>
        Effect.forever(
          Effect.andThen(
            Queue.take(wake),
            loop.round(
              Effect.andThen(
                loop.sleep(Duration.minutes(5)),
                Effect.sync(() => seen.push('gathered')),
              ),
            ),
          ),
        ),
      )
      yield* Queue.offer(wake, undefined)
      const settled = yield* Effect.forkChild(settle())
      // As many turns as a settle not held by the round would take to be over, and more.
      yield* turns
      assert.isUndefined(settled.pollUnsafe(), 'the round gathers')
      yield* tick('Woken')
      yield* Fiber.join(settled)
      assert.deepStrictEqual(seen, ['gathered'])
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('never finds a loop settled while work waits in a queue it takes from, or is taken and not yet in its round', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const work = yield* Queue.unbounded<string>()
      const wakes = yield* Queue.sliding<void>(1)
      const seen: Array<string> = []
      // A round takes some turns of the scheduler, as one that reads the store does: what is offered meanwhile waits.
      const handle = (one: string) =>
        Effect.andThen(
          turns,
          Effect.sync(() => void seen.push(one)),
        )
      yield* background.run('Taking', (loop) => Effect.forever(Effect.flatMap(loop.take(work), (one) => loop.round(handle(one)))))
      // As a loop woken by its queue or its time, whichever comes first.
      yield* background.run('Woken', (loop) =>
        Effect.forever(
          Effect.flatMap(loop.take(wakes, Duration.hours(1)), (woken) => loop.round(Option.isSome(woken) ? handle('woken') : Effect.void)),
        ),
      )
      // Offered before either loop has begun: settled only once each has done all of it.
      yield* Queue.offerAll(work, ['a', 'b', 'c'])
      yield* Queue.offer(wakes, undefined)
      yield* settle()
      assert.deepStrictEqual(
        seen.filter((one) => one !== 'woken'),
        ['a', 'b', 'c'],
      )
      assert.include(seen, 'woken')
      // Offered while they wait: the same.
      seen.length = 0
      yield* Queue.offerAll(work, ['d', 'e'])
      yield* Queue.offer(wakes, undefined)
      yield* settle()
      assert.deepStrictEqual(seen.toSorted(), ['d', 'e', 'woken'])
      assert.strictEqual((yield* named('Taking'))?.rounds, 5)
      // Nothing waits: settled at once, the timer loop still asleep.
      yield* settle()
      assert.strictEqual((yield* named('Woken'))?.rounds, 2)
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('holds a loop from the moment the record grows to the end of the round it starts, however late it begins', () =>
    Effect.gen(function* () {
      const background = yield* Background
      // A feed as the ledger gives a listener: one wake, however much grew since it was last taken.
      const feed = yield* Queue.sliding<void>(1)
      const unseen = yield* Queue.sliding<void>(1)
      const seen: Array<string> = []
      yield* background.run('Listening', (loop) =>
        Effect.forever(Effect.andThen(loop.listen(feed), loop.round(Effect.sync(() => void seen.push('read'))))),
      )
      // Woken past the registry, as loops were: idle to it until the round begins.
      yield* background.run('Past', (loop) =>
        Effect.forever(Effect.andThen(Queue.take(unseen), loop.round(Effect.sync(() => void seen.push('past'))))),
      )
      yield* settle()
      // Each round begins some turns of the scheduler after what woke it, as on a busy machine.
      yield* background.late(12)
      yield* Queue.offer(unseen, undefined)
      yield* settle()
      assert.deepStrictEqual(seen, [], 'settled before the round its wake started')
      yield* turns
      yield* settle()
      assert.deepStrictEqual(seen, ['past'])
      yield* Queue.offer(feed, undefined)
      yield* settle()
      assert.deepStrictEqual(seen, ['past', 'read'])
      assert.strictEqual((yield* named('Listening'))?.rounds, 1)
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('holds a loop whose first round comes before it listens, from what grows the record during that round', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const feed = yield* Queue.sliding<void>(1)
      let rounds = 0
      yield* background.run('Reading', (loop) =>
        Effect.gen(function* () {
          yield* loop.claim(feed)
          let first = true
          yield* Effect.forever(
            Effect.gen(function* () {
              if (!first) yield* loop.listen(feed)
              first = false
              // The record grows while it reads, as a commit beside it does.
              yield* loop.round(Effect.sync(() => (rounds += 1) === 1 && Queue.offerUnsafe(feed, undefined)))
            }),
          )
        }),
      )
      yield* settle()
      assert.strictEqual(rounds, 2)
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('is settled while it waits out a back-off, though the record grows meanwhile, and goes on once a tick ends it', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const feed = yield* Queue.sliding<void>(1)
      let rounds = 0
      yield* background.run('Backing off', (loop) =>
        Effect.forever(
          Effect.andThen(
            loop.listen(feed),
            loop
              .round(Effect.suspend(() => ((rounds += 1) === 1 ? Effect.fail('unreadable') : Effect.void)))
              .pipe(Effect.catch(() => loop.rest(Duration.hours(1)))),
          ),
        ),
      )
      yield* Queue.offer(feed, undefined)
      yield* settle()
      assert.strictEqual(rounds, 1)
      // It grows while the loop waits out its back-off: nothing is under way until it is over.
      yield* Queue.offer(feed, undefined)
      const settled = yield* Effect.forkChild(settle())
      yield* turns
      assert.isDefined(settled.pollUnsafe(), 'settled while it rests')
      yield* tick('Backing off')
      assert.strictEqual(rounds, 2)
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('handles each event it hears in a round of its own, in order, from the moment it is offered', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const events = yield* Queue.unbounded<string>()
      const seen: Array<string> = []
      // A round takes some turns of the scheduler, as one that reads the store does: what is offered meanwhile waits.
      const loop = yield* background.run('Hearing', (loop) =>
        loop.stream(events, (event) =>
          event === 'unreadable'
            ? Effect.fail(event)
            : Effect.andThen(
                turns,
                Effect.sync(() => void seen.push(event)),
              ),
        ),
      )
      yield* background.late(12)
      yield* Queue.offerAll(events, ['a', 'b'])
      yield* settle()
      assert.deepStrictEqual(seen, ['a', 'b'])
      yield* Queue.offer(events, 'c')
      yield* settle()
      assert.deepStrictEqual(seen, ['a', 'b', 'c'])
      assert.strictEqual((yield* named('Hearing'))?.rounds, 3)
      // One that fails ends the loop with its failure.
      yield* Queue.offer(events, 'unreadable')
      const exit = yield* Fiber.await(loop)
      assert.isTrue(Exit.isFailure(exit) && Cause.squash(exit.cause) === 'unreadable', 'failed as its round did')
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('waits for what a round hands to a fiber of its own through fork, and knows it no more once it ends', () =>
    Effect.gen(function* () {
      const background = yield* Background
      const open = yield* Deferred.make<void>()
      yield* background.run('Handing', (loop) => Effect.andThen(loop.round(background.fork('Handed', Deferred.await(open))), Effect.never))
      const settled = yield* Effect.forkChild(settle())
      yield* turns
      assert.deepStrictEqual(yield* named('Handed'), { name: 'Handed', busy: true, rounds: 0, ticked: false })
      assert.isUndefined(settled.pollUnsafe(), 'what the round handed on is under way')
      // Forked once, it has no round to ask for.
      assert.include(String(yield* Effect.flip(tick('Handed'))), 'forked once')
      yield* Deferred.succeed(open, undefined)
      yield* Fiber.join(settled)
      assert.isUndefined(yield* named('Handed'))
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('fails a tick as its round failed, or as the loop ended before it', () =>
    Effect.gen(function* () {
      const background = yield* Background
      yield* background.every('Dies', Duration.hours(1), Effect.die(new RangeError('Out of range')))
      const died = yield* Effect.exit(tick('Dies'))
      assert.isTrue(Exit.isFailure(died) && Cause.squash(died.cause) instanceof RangeError, 'died as its round did')
      yield* background.run('Ends', (loop) => Effect.andThen(loop.sleep(Duration.hours(1)), Effect.fail('unreadable')))
      const ended = yield* Effect.exit(tick('Ends'))
      assert.isTrue(Exit.isFailure(ended) && Cause.squash(ended.cause) === 'unreadable', 'failed as the loop did')
    }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
  )

  it.effect('knows only what is started in its own runtime: work outside one is the process’s', () =>
    Effect.gen(function* () {
      yield* (yield* Background).run('Elsewhere', () => Effect.never)
      const own = yield* Effect.flatMap(Background, (background) => background.running).pipe(Effect.provide(backgroundLayer))
      assert.deepStrictEqual(own, [])
      assert.include(
        (yield* (yield* Background).running).map((work) => work.name),
        'Elsewhere',
      )
    }).pipe(Effect.scoped),
  )
})
