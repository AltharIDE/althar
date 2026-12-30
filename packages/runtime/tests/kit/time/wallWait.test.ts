import { assert, describe, it } from '@effect/vitest'
import { Clock, Effect, Fiber } from 'effect'

import { standOf } from '../../../src/api/testing/stand'
import { wallWait } from '../../../src/kit/time/wallWait'

/*
 * A wait for a time by the wall clock: a sleep of the computer's is no part
 * of it, and it is said. The stand's clock goes on in one step, as that of a
 * computer that slept and woke.
 */

const stand = () => standOf({ clock: '2026-11-30T09:00:00.000Z', ids: 'wall' })

/** Lets what was woken run on until it sleeps again. */
const settles = Effect.promise(() => new Promise((resolve) => setImmediate(resolve)))

describe('a wait for a time by the wall clock', () => {
  it.live('looks every few seconds, and is over as the time comes', () => {
    const { on, advance } = stand()
    return on(
      Effect.gen(function* () {
        const wait = wallWait()
        const from = yield* Clock.currentTimeMillis
        const waiting = yield* Effect.forkChild(wait.until(from + 12_000))
        for (const by of [5_000, 5_000, 1_999]) {
          yield* settles
          yield* advance(by)
        }
        yield* settles
        assert.isUndefined(waiting.pollUnsafe())
        yield* advance(1)
        yield* Fiber.join(waiting)
        assert.isUndefined(yield* wait.slept)
      }),
    )
  })

  it.live('is over soon after the computer wakes, and says since when it slept', () => {
    const { on, advance } = stand()
    return on(
      Effect.gen(function* () {
        const wait = wallWait()
        const from = yield* Clock.currentTimeMillis
        // An hour's sleep, waking long before the time: it carries on as before only once that was heard.
        const waiting = yield* Effect.forkChild(wait.until(from + 7_200_000))
        yield* settles
        yield* advance(5_000)
        yield* settles
        yield* advance(3_600_000)
        yield* Fiber.join(waiting)
        assert.strictEqual(yield* wait.slept, from + 5_000)
        assert.isUndefined(yield* wait.slept)
      }),
    )
  })

  it.live('says it of a wait cut short by something else, and not of a computer that was only slow', () => {
    const { on, advance } = stand()
    return on(
      Effect.gen(function* () {
        const wait = wallWait()
        const from = yield* Clock.currentTimeMillis
        const slow = yield* Effect.forkChild(wait.until(from + 5_000))
        yield* settles
        yield* advance(15_000)
        yield* Fiber.join(slow)
        assert.isUndefined(yield* wait.slept)
        const cut = yield* Effect.forkChild(wait.until(from + 60_000))
        yield* settles
        yield* Fiber.interrupt(cut)
        yield* advance(600_000)
        assert.strictEqual(yield* wait.slept, from + 15_000)
      }),
    )
  })
})
