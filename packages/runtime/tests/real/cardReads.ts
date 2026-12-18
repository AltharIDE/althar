import { Clock, Effect, Fiber, Layer, Option, type Tracer } from 'effect'

import { Busy } from '../../src/workflow/busy/busy'
import { Changes } from '../../src/workflow/changes/changes'
import { Sessions } from '../../src/sessions/sessions'

/*
 * What screens' reads read besides the store, for the responsiveness run (`ALTHAR_COUNT_READS=1`): each time a read of
 * Queries reads Althar's own state of its agents (Sessions), the places among the agents at work and the lines that
 * wait for one (Busy), what a task's change holds and opens (Changes), or the time. Each is counted by the module of
 * read/queries/ (or kit/git/standsOn.ts) that read it, where its frame is on the stack as it reads; else by the span the
 * fiber reading it is in: the nearest `Queries.` span, or else the outermost, the call or loop it serves. A read made
 * through an effect (`Clock.currentTimeMillis`, `DateTime.now`) runs after its generator has yielded, so only the span
 * says where it was made. A card's reads are those of cards.ts, standing.ts and the kit's lines (kit.ts); the rest are
 * the screens' own. Sessions, Busy and Changes are wrapped only as Queries is given them; the time is wrapped for the
 * whole runtime (`clock`), as an effect reads the clock of the fiber it runs on, and a read of it in no span of ours is
 * counted as `elsewhere`. With the setting off nothing is wrapped at all. Taking a stack at each read costs the
 * runtime's thread a few microseconds, so a run that counts is not one that times.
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

/**
 * Who read the time in place, without an effect (`currentTimeMillisUnsafe`), where no module of ours did: the first
 * frame outside this file, as its file and function, `Pool.js item`. Effect's own machinery reads it so (a pool's idle
 * times, a cache's expiry, a log line's date), as code that decides by the time reads it through an effect.
 */
const caller = () => {
  const limit = Error.stackTraceLimit
  Error.stackTraceLimit = 8
  const lines = (new Error().stack ?? '').split('\n').slice(1)
  Error.stackTraceLimit = limit
  const frame = lines.find((line) => !line.includes('cardReads.ts')) ?? ''
  const named = /at (?:async )?([^ ]+) \((?:.*\/)?([^/]+?):\d+:\d+\)/.exec(frame)
  if (named !== null) return `${named[2]} ${named[1]}`
  return /(?:.*\/)?([^/]+?):\d+:\d+\)?$/.exec(frame)?.[1] ?? 'unknown'
}

/** The span the reading fiber is in, as `span Queries.card`, or the outermost one, as `in GetBoard`; none outside any. */
const spannedIn = () => {
  let span: Tracer.AnySpan | undefined = Fiber.getCurrent()?.cache.span
  const innermost = span?._tag === 'Span' ? span.name : undefined
  let outermost: string | undefined
  while (span !== undefined && span._tag === 'Span') {
    if (span.name.startsWith('Queries.'))
      return innermost === span.name ? `span ${span.name}` : `span ${span.name}, within ${innermost?.split(' ').slice(0, 3).join(' ')}`
    outermost = span.name
    span = Option.getOrUndefined(span.parent)
  }
  return outermost === undefined ? undefined : `in ${outermost}`
}

/** Counts of each read, by `module what`: `read/queries/cards sessions.running`. */
export const cardReads = () => {
  const counts = new Map<string, number>()
  const note = (what: string) => {
    const where = madeIn() ?? spannedIn() ?? 'elsewhere'
    counts.set(`${where} ${what}`, (counts.get(`${where} ${what}`) ?? 0) + 1)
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
      note(madeIn() === undefined ? `time, in place, by ${caller()}` : 'time')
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
    ),
    /** The runtime's clock, counted: provide it around the whole run, as the fiber an effect runs on gives it its clock. */
    clock: <A, E, R>(effect: Effect.Effect<A, E, R>) =>
      Effect.gen(function* () {
        return yield* Effect.provideService(effect, Clock.Clock, timed(yield* Clock.Clock))
      }),
    /** The counts since it was last reset, and reset, where asked. */
    read: (reset: boolean) => {
      const made = Object.fromEntries([...counts].sort(([, a], [, b]) => b - a))
      if (reset) counts.clear()
      return made
    },
  }
}
