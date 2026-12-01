import { Cause, Context, Deferred, type Duration, Effect, Exit, type Fiber, Layer, type Scope } from 'effect'

/*
 * The runtime's background work, started by name (docs/plans/refactor.md, 2.1): each loop that wakes on a timer, a
 * queue or the record growing. It is forked as `Effect.forkScoped` and `Effect.forkIn` fork it, from the fiber that
 * starts it, in the same scope, so it stops, fails and is interrupted as it always was; the registry only knows of it.
 * A loop says where its rounds are (`round`) and sleeps between them through the registry (`sleep`, on Effect's
 * Clock), which a tick cuts short. So a test can wait until no round is under way, and run a timer loop's next round
 * now rather than wait for its time (`settle` and `tick`, tests/support.ts). Nothing else calls `tick`: in the app a
 * sleep is the Clock's alone.
 */

/** What a loop is given: where its rounds are, and a sleep a tick cuts short. */
export interface Loop {
  /** One round of the loop's work, run as it is: while it runs, the loop is busy. A tick asked for before it is spent on it. */
  readonly round: <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>
  /** Sleeps as `Effect.sleep` does, on the Clock, unless a tick comes first: then it is over at once. */
  readonly sleep: (duration: Duration.Input) => Effect.Effect<void>
}

/** Background work as the registry knows it. */
export interface Work {
  readonly name: string
  /** In a round now. */
  readonly busy: boolean
  /** How many rounds it has been through. */
  readonly rounds: number
  /** A tick asked for a round that isn't over yet. */
  readonly ticked: boolean
}

export interface BackgroundService {
  /** Starts a loop by name: forked in the caller's scope as `Effect.forkScoped` does, or in `scope` as `Effect.forkIn` does. */
  readonly run: {
    <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>): Effect.Effect<Fiber.Fiber<A, E>, never, R | Scope.Scope>
    <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>, scope: Scope.Scope): Effect.Effect<Fiber.Fiber<A, E>, never, R>
  }
  /**
   * Starts a loop by name that runs `round`, then sleeps `interval` on the Clock, for as long as its scope lasts. Its
   * first round comes after `first`, the interval unless said, or at once where it says `now`, as `Effect.repeat` runs
   * one. A round that fails ends the loop with its failure, as `Effect.forever` and `Effect.repeat` do.
   */
  readonly every: {
    <E, R>(
      name: string,
      interval: Duration.Input,
      round: Effect.Effect<unknown, E, R>,
      options?: { readonly first?: Duration.Input | 'now' },
    ): Effect.Effect<Fiber.Fiber<never, E>, never, R | Scope.Scope>
    <E, R>(
      name: string,
      interval: Duration.Input,
      round: Effect.Effect<unknown, E, R>,
      options: { readonly first?: Duration.Input | 'now'; readonly scope: Scope.Scope },
    ): Effect.Effect<Fiber.Fiber<never, E>, never, R>
  }
  /** What runs, by name, until its fiber ends. */
  readonly running: Effect.Effect<ReadonlyArray<Work>>
  /** Asks each loop of that name for its next round now, cutting its sleep short; `running` says when that round is over. */
  readonly tick: (name: string) => Effect.Effect<void, Cause.NoSuchElementError>
}

interface Entry {
  readonly name: string
  busy: number
  rounds: number
  /** The rounds it will have been through once the round the last tick asked for is over. */
  tickedTo: number
  /** Done by a tick: what its sleep waits on, besides the Clock. */
  tick: Deferred.Deferred<void>
}

/** A registry of its own, knowing only what is started through it. */
export const makeBackground = (): BackgroundService => {
  const entries = new Set<Entry>()

  const start = <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>, scope: Scope.Scope) =>
    Effect.suspend(() => {
      const entry: Entry = { name, busy: 0, rounds: 0, tickedTo: 0, tick: Deferred.makeUnsafe() }
      const loop: Loop = {
        round: (effect) =>
          Effect.acquireUseRelease(
            Effect.sync(() => {
              entry.busy += 1
              // The tick that brought this round on is spent: the next sleep is whole again.
              if (Deferred.isDoneUnsafe(entry.tick)) entry.tick = Deferred.makeUnsafe()
            }),
            () => effect,
            () =>
              Effect.sync(() => {
                entry.busy -= 1
                entry.rounds += 1
              }),
          ),
        // The tick is read as the sleep begins, never before: a round replaces one that is spent.
        sleep: (duration) => Effect.suspend(() => Effect.raceFirst(Deferred.await(entry.tick), Effect.sleep(duration))),
      }
      return Effect.tap(Effect.forkIn(work(loop), scope), (fiber) =>
        Effect.sync(() => {
          entries.add(entry)
          fiber.addObserver(() => entries.delete(entry))
        }),
      )
    })

  const run = <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>, scope?: Scope.Scope) =>
    scope === undefined ? Effect.flatMap(Effect.scope, (current) => start(name, work, current)) : start(name, work, scope)

  const every = <E, R>(
    name: string,
    interval: Duration.Input,
    round: Effect.Effect<unknown, E, R>,
    options: { readonly first?: Duration.Input | 'now'; readonly scope?: Scope.Scope } = {},
  ) =>
    run(
      name,
      (loop) => {
        const rounds = Effect.forever(Effect.andThen(loop.round(round), loop.sleep(interval)))
        return options.first === 'now' ? rounds : Effect.andThen(loop.sleep(options.first ?? interval), rounds)
      },
      options.scope,
    )

  return {
    // One implementation for each pair: where a scope is given, the caller's isn't needed.
    run: run as BackgroundService['run'],
    every: every as BackgroundService['every'],
    running: Effect.sync(() =>
      [...entries].map((entry) => ({
        name: entry.name,
        busy: entry.busy > 0,
        rounds: entry.rounds,
        ticked: entry.rounds < entry.tickedTo,
      })),
    ),
    tick: (name) =>
      Effect.suspend(() => {
        const named = [...entries].filter((entry) => entry.name === name)
        if (named.length === 0) return Effect.fail(new Cause.NoSuchElementError(`No background work is named ${name}.`))
        for (const entry of named) {
          entry.tickedTo = Math.max(entry.tickedTo, entry.rounds + entry.busy + 1)
          Deferred.doneUnsafe(entry.tick, Exit.void)
        }
        return Effect.void
      }),
  }
}

/**
 * The registry. Each runtime has one of its own (`backgroundLayer`, in Runtime.ts), so what a test reads is its
 * runtime's; work started outside a runtime, as the desktop's watch on its event loop is, is known to the process's.
 */
export const Background = Context.Reference<BackgroundService>('@althar/runtime/Background', { defaultValue: makeBackground })

/** A registry of its own, for one runtime. */
export const backgroundLayer = Layer.sync(Background, makeBackground)
