import { Clock, Duration, Effect } from 'effect'

/**
 * A computer that may sleep during a test on the real clock: `suspend(ms)` has it sleep so long and wake. Its clock goes on
 * meanwhile and its timers don't, as on a Mac and on Linux, so a wait set before goes on where it was.
 */
export const sleepyComputer = () => {
  let asleep = 0
  const waits: Array<number> = []
  return {
    suspend: (millis: number) => Effect.sync(() => void (asleep += millis)),
    /** How long each wait begun until now was to take, in milliseconds. */
    waits: waits as ReadonlyArray<number>,
    /** Runs a test, its runtime and its fake agents on this computer's clock. */
    on: <A, E, R>(test: Effect.Effect<A, E, R>) =>
      Effect.flatMap(Clock.clockWith(Effect.succeed), (clock) => {
        const now = () => clock.currentTimeMillisUnsafe() + asleep
        return Effect.provideService(test, Clock.Clock, {
          currentTimeMillisUnsafe: now,
          currentTimeMillis: Effect.sync(now),
          currentTimeNanosUnsafe: () => BigInt(now()) * 1_000_000n,
          currentTimeNanos: Effect.sync(() => BigInt(now()) * 1_000_000n),
          monotonicTimeNanosUnsafe: () => clock.monotonicTimeNanosUnsafe(),
          monotonicTimeNanos: clock.monotonicTimeNanos,
          sleep: (duration) => {
            waits.push(Duration.toMillis(duration))
            return clock.sleep(duration)
          },
        })
      }),
  }
}
