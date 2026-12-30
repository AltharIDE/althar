import { Clock, Effect } from 'effect'

/*
 * A wait for a time by the wall clock. A timer stands still while the
 * computer sleeps, on a Mac and on Linux, so one set for a time an hour off
 * is late by as long as the computer slept meanwhile. This one looks at the
 * clock every few seconds, and says afterwards whether the computer slept.
 */

/** How long one sleep is at most: so soon after the computer wakes, it looks at the clock. */
const LOOKS_EVERY = 5_000

/** This much past when a sleep was to end, in milliseconds, the computer slept meanwhile. */
export const SLEPT_THROUGH = 10_000

export const wallWait = () => {
  let sleep: { readonly from: number; readonly end: number } | undefined
  return {
    /** Over once the clock says `at`, or once it finds the computer slept. */
    until: (at: number) =>
      Effect.gen(function* () {
        for (;;) {
          const now = yield* Clock.currentTimeMillis
          if (now >= at || (sleep !== undefined && now - sleep.end > SLEPT_THROUGH)) return
          sleep = { from: now, end: Math.min(at, now + LOOKS_EVERY) }
          yield* Effect.sleep(sleep.end - now)
        }
      }),
    /** Since when nothing looked at the clock, where the computer slept in the wait just over, however it was cut short. */
    slept: Effect.map(Clock.currentTimeMillis, (now) => {
      const last = sleep
      sleep = undefined
      return last !== undefined && now - last.end > SLEPT_THROUGH ? last.from : undefined
    }),
  }
}
