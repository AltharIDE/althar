import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber } from 'effect'
import { TestClock } from 'effect/testing'

import { keptNeeds, NEEDS_READ_AGAIN } from '../../../src/read/queries/workers'
import type { Need } from '../../../src/workspace/launches/toolNeeds'

/*
 * What a project's checkouts need, as Runs on's list of its workers says what each lacks: read from the files behind the
 * list, never on its way, as a slow disk or a mount gone away could hold a read of them for as long as it likes.
 */

const BUN: ReadonlyArray<Need> = [{ name: 'bun', why: 'bun.lock' }]
const NODE: ReadonlyArray<Need> = [{ name: 'node', version: '22', why: '.nvmrc' }]

/** A read of the files that answers only once the test lets it, each handed behind the list counted. */
const held = () =>
  Effect.gen(function* () {
    let found = BUN
    let open = yield* Deferred.make<void>()
    const fibers: Array<Fiber.Fiber<void>> = []
    const needsOf = keptNeeds(
      () =>
        Effect.suspend(() =>
          Effect.andThen(
            Deferred.await(open),
            Effect.sync(() => found),
          ),
        ),
      (scan) => Effect.map(Effect.forkChild(scan), (fiber) => void fibers.push(fiber)),
    )
    return {
      needsOf,
      reads: () => fibers.length,
      /** Lets the read under way answer with `needs`, and waits for it to be kept. */
      answer: (needs: ReadonlyArray<Need>) =>
        Effect.gen(function* () {
          found = needs
          yield* Deferred.succeed(open, undefined)
          yield* Fiber.join(fibers.at(-1)!)
          open = yield* Deferred.make<void>()
        }),
    }
  })

describe('what a project’s checkouts need, for its workers’ list', () => {
  it.effect('answers at once while the files are read, once however many lists ask, and has them after', () =>
    Effect.gen(function* () {
      const { needsOf, reads, answer } = yield* held()
      // The files never answer here: each list still does, with nothing known of them yet.
      assert.isUndefined(yield* needsOf('proj_a'))
      assert.isUndefined(yield* needsOf('proj_a'))
      assert.strictEqual(reads(), 1)
      yield* answer(BUN)
      assert.deepEqual(yield* needsOf('proj_a'), BUN)
      assert.strictEqual(reads(), 1)
    }),
  )

  it.effect('reads them again behind the list once old, answering with what it had until then', () =>
    Effect.gen(function* () {
      const { needsOf, reads, answer } = yield* held()
      yield* needsOf('proj_a')
      yield* answer(BUN)
      yield* TestClock.adjust(Duration.millis(NEEDS_READ_AGAIN - 1))
      assert.deepEqual(yield* needsOf('proj_a'), BUN)
      assert.strictEqual(reads(), 1)
      yield* TestClock.adjust(Duration.millis(1))
      // Old now: read again, the list answered meanwhile with what it had, however many ask.
      assert.deepEqual(yield* needsOf('proj_a'), BUN)
      assert.deepEqual(yield* needsOf('proj_a'), BUN)
      assert.strictEqual(reads(), 2)
      yield* answer(NODE)
      assert.deepEqual(yield* needsOf('proj_a'), NODE)
    }),
  )
})
