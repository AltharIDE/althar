import { createHash } from 'node:crypto'

import { SHORT_SLEEP, type TestStart } from '@althar/contracts/testing'
import { Clock, Duration, Effect, Layer } from 'effect'
import { SecureRandom } from 'effect/crypto'

/*
 * What a runtime under test control stands on in place of the computer's clock and randomness: a clock that stands
 * still until it is moved, and ids random only by a seed, as `@althar/contracts/testing`'s control.ts says them for the
 * Rust runtime too. Two runtimes started and driven the same then write the same times and ids.
 */

/** Bytes random only by `seed`: SHA-256 of the seed, a colon and the block's number, a block after another from 0. */
export const seededBytes = (seed: string) => {
  let block = 0
  let left = Buffer.alloc(0)
  return (size: number): Uint8Array => {
    while (left.length < size) left = Buffer.concat([left, createHash('sha256').update(`${seed}:${block++}`).digest()])
    const taken = Uint8Array.from(left.subarray(0, size))
    left = left.subarray(size)
    return taken
  }
}

/** A clock that stands at `at` until it is advanced, but for its short sleeps, which take the computer's own time. */
const standingClock = (computer: Clock.Clock, at: number) => {
  let now = at
  let made = 0
  const sleepers = new Map<number, { readonly end: number; readonly wake: () => void }>()
  const nanos = () => BigInt(Math.round(now)) * 1_000_000n
  const clock: Clock.Clock = {
    currentTimeMillisUnsafe: () => now,
    currentTimeMillis: Effect.sync(() => now),
    currentTimeNanosUnsafe: nanos,
    currentTimeNanos: Effect.sync(nanos),
    monotonicTimeNanosUnsafe: nanos,
    monotonicTimeNanos: Effect.sync(nanos),
    sleep: (duration) => {
      const millis = Duration.toMillis(duration)
      if (millis <= SHORT_SLEEP) return computer.sleep(duration)
      if (!Number.isFinite(millis)) return Effect.never
      return Effect.callback<void>((resume) => {
        const id = made++
        sleepers.set(id, { end: now + millis, wake: () => resume(Effect.void) })
        return Effect.sync(() => void sleepers.delete(id))
      })
    },
  }
  const advance = (ms: number) =>
    Effect.sync(() => {
      now += ms
      const over = [...sleepers].filter(([, { end }]) => end <= now).toSorted(([a, one], [b, other]) => one.end - other.end || a - b)
      for (const [id, { wake }] of over) {
        sleepers.delete(id)
        wake()
      }
    })
  return { clock, advance }
}

/** What a runtime is started on for a harness: its clock, its randomness, and what moves each. */
export const standOf = (start: TestStart) => {
  const at = Date.parse(start.clock)
  if (Number.isNaN(at)) throw new Error(`The clock can't stand at ${start.clock}`)
  const { clock, advance } = standingClock(Effect.runSync(Clock.clockWith(Effect.succeed)), at)
  let bytes = seededBytes(start.ids)
  return {
    /** An effect on the standing clock, and everything it forks. */
    on: <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideService(effect, Clock.Clock, clock),
    random: Layer.succeed(
      SecureRandom.SecureRandom,
      SecureRandom.make((size) => bytes(size)),
    ),
    advance,
    seed: (seed: string) => Effect.sync(() => void (bytes = seededBytes(seed))),
  }
}

export type Stand = ReturnType<typeof standOf>
