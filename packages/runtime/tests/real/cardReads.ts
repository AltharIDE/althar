import { Clock, Effect, Layer } from 'effect'

import { Busy } from '../../src/workflow/busy/busy'
import { Changes } from '../../src/workflow/changes/changes'
import { Sessions } from '../../src/sessions/sessions'

/*
 * What screens' reads read besides the store, for the responsiveness run (`ALTHAR_COUNT_READS=1`): each time a read of
 * Queries reads Althar's own state of its agents (Sessions), the places among the agents at work and the lines that
 * wait for one (Busy), what a task's change holds and opens (Changes), or the time, counted by the module of
 * read/queries/ (or kit/git/standsOn.ts) that read it, from the stack as it reads. A card's reads are those of cards.ts,
 * standing.ts and the kit's lines (kit.ts); the rest are the screens' own. Only Queries is given these wrapped: the
 * runtime's other parts read theirs as they are, and with the setting off nothing is wrapped at all. Taking a stack at
 * each read costs the runtime's thread a few microseconds, so a run that counts is not one that times.
 */

/** Where a read is made, by the first frame of the stack in a module of these. */
const WHERE = /\/src\/(read\/queries\/[A-Za-z]+|kit\/git\/standsOn)\.ts:/

/** The module that made the read under way, as `read/queries/cards`, or none where no module of ours is on the stack. */
const madeIn = () => {
  const limit = Error.stackTraceLimit
  Error.stackTraceLimit = 14
  const stack = new Error().stack ?? ''
  Error.stackTraceLimit = limit
  return WHERE.exec(stack)?.[1]
}

/** Counts of each read, by `module what`: `read/queries/cards sessions.running`. */
export const cardReads = () => {
  const counts = new Map<string, number>()
  const note = (what: string) => {
    const where = madeIn()
    if (where !== undefined) counts.set(`${where} ${what}`, (counts.get(`${where} ${what}`) ?? 0) + 1)
  }
  /** A service whose every member, read, is counted as a read of it. */
  const watched = <S extends object>(name: string, service: S): S =>
    new Proxy(service, {
      get: (target, key, receiver) => {
        if (typeof key === 'string') note(`${name}.${key}`)
        return Reflect.get(target, key, receiver) as unknown
      },
    })
  /** The time, counted as read wherever it is read in milliseconds: what a rule decides by; a span's own times are nanoseconds. */
  const timed = (clock: Clock.Clock): Clock.Clock => ({
    currentTimeMillisUnsafe: () => {
      note('time')
      return clock.currentTimeMillisUnsafe()
    },
    currentTimeMillis: Effect.suspend(() => {
      note('time')
      return clock.currentTimeMillis
    }),
    currentTimeNanosUnsafe: () => clock.currentTimeNanosUnsafe(),
    currentTimeNanos: clock.currentTimeNanos,
    monotonicTimeNanosUnsafe: () => clock.monotonicTimeNanosUnsafe(),
    monotonicTimeNanos: clock.monotonicTimeNanos,
    sleep: (duration) => clock.sleep(duration),
  })
  return {
    /** What Queries is given in place of the runtime's own: provide it to `Queries.layer`. */
    layer: Layer.mergeAll(
      Layer.effect(
        Sessions,
        Effect.gen(function* () {
          return watched('sessions', yield* Sessions)
        }),
      ),
      Layer.effect(
        Busy,
        Effect.gen(function* () {
          return watched('busy', yield* Busy)
        }),
      ),
      Layer.effect(
        Changes,
        Effect.gen(function* () {
          return watched('changes', yield* Changes)
        }),
      ),
      Layer.effect(
        Clock.Clock,
        Effect.gen(function* () {
          return timed(yield* Clock.Clock)
        }),
      ),
    ),
    /** The counts since it was last reset, and reset, where asked. */
    read: (reset: boolean) => {
      const made = Object.fromEntries([...counts].sort(([, a], [, b]) => b - a))
      if (reset) counts.clear()
      return made
    },
  }
}
