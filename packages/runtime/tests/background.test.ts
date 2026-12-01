import { assert, describe, it } from '@effect/vitest'
import { Cause, Deferred, Duration, Effect, Exit, Fiber, Scope } from 'effect'
import { TestClock } from 'effect/testing'

import { Background, backgroundLayer } from '../src/Background'
import { onTestClock, settle, tick } from './support'

/*
 * Background work by name (Background.ts): each loop forked where it always was, in its scope, failing and stopping
 * as it did, and known by name to a test, which can wait until no round is under way and run a timer loop's next
 * round now, rather than wait for its time to pass.
 */

/** What the registry says of the work of that name. */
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
    onTestClock(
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
        yield* TestClock.adjust(Duration.hours(1))
        assert.strictEqual(rounds, 3)
      }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
    ),
  )

  it.effect('waits for a round under way, then runs the one a tick asked for meanwhile', () =>
    onTestClock(
      Effect.gen(function* () {
        const background = yield* Background
        const open = yield* Deferred.make<void>()
        let rounds = 0
        const round = Effect.andThen(
          Effect.sync(() => (rounds += 1)),
          Effect.suspend(() => (rounds === 1 ? Deferred.await(open) : Effect.void)),
        )
        yield* background.every('Held', Duration.hours(1), round, { first: 'now' })
        const settled = yield* Effect.forkChild(settle)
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
    ),
  )

  it.effect('marks the rounds of a loop that waits on something else, and cuts its sleep short on a tick', () =>
    onTestClock(
      Effect.gen(function* () {
        const background = yield* Background
        const seen: Array<string> = []
        yield* background.run('Listening', (loop) =>
          Effect.forever(Effect.andThen(loop.sleep(Duration.hours(1)), loop.round(Effect.sync(() => seen.push('looked'))))),
        )
        yield* settle
        assert.deepStrictEqual(seen, [])
        yield* tick('Listening')
        assert.deepStrictEqual(seen, ['looked'])
        assert.strictEqual((yield* named('Listening'))?.rounds, 1)
      }).pipe(Effect.scoped, Effect.provide(backgroundLayer)),
    ),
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
