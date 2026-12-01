import { Cause, Context, Deferred, type Duration, Effect, Exit, type Fiber, Layer, type Scope } from 'effect'

/*
 * The runtime's background work, started by name (docs/plans/refactor.md, 2.1): each loop that wakes on a timer, a
 * queue or the record growing, and the work a round hands to a fiber of its own. It is forked as `Effect.forkScoped`
 * and `Effect.forkIn` fork it, from the fiber that starts it, in the same scope, so it stops, fails and is interrupted
 * as it always was; the registry only knows of it. A loop says where its rounds are (`round`), the moment it gathers
 * after waking among them, and sleeps through the registry (`sleep`, on Effect's Clock), which a tick cuts short. So
 * a test can wait until nothing is under way (`settled`), and run a timer loop's next round now rather than wait for
 * its time (`tick`), through `settle` and `tick` in tests/support.ts. Nothing in the app waits on either or ticks:
 * there a sleep is the Clock's alone, and a round only counts.
 */

/** What a loop is given: where its rounds are, and a sleep a tick cuts short. */
export interface Loop {
  /** One round of the loop's work, run as it is: while it runs, the loop is busy. A tick's round is over as it ends. */
  readonly round: <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>
  /** Sleeps as `Effect.sleep` does, on the Clock, unless a tick is waiting for a round: then it is over at once. */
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
  /**
   * Starts one piece of work by name, forked as `run` forks a loop: a round of its own from the moment it is forked
   * until it ends. For what a round hands to a fiber of its own, so whatever waits for the round waits for it too.
   */
  readonly fork: {
    <A, E, R>(name: string, effect: Effect.Effect<A, E, R>): Effect.Effect<Fiber.Fiber<A, E>, never, R | Scope.Scope>
    <A, E, R>(name: string, effect: Effect.Effect<A, E, R>, scope: Scope.Scope): Effect.Effect<Fiber.Fiber<A, E>, never, R>
  }
  /** For tests: what runs, by name, until its fiber ends. */
  readonly running: Effect.Effect<ReadonlyArray<Work>>
  /**
   * For tests: over once nothing the registry knows is in a round, its own and what it forked through `fork`, with no
   * time of its own. What a round forks any other way isn't waited for: `runtime-unnamed-forks` counts it.
   */
  readonly settled: Effect.Effect<void>
  /**
   * For tests: asks each loop of that name for its next round now, cutting its sleep short, and is over once that round
   * is. It fails as that round failed, or as the loop ended before it; and at once where no loop runs by that name, work
   * forked once (`fork`) included, which has no round to ask for.
   */
  readonly tick: (name: string) => Effect.Effect<void, unknown>
}

interface Entry {
  readonly name: string
  /** A loop, with rounds a tick asks for; else work forked once (`fork`), one round from fork to end. */
  readonly loop: boolean
  busy: number
  /** Sleeping through the registry now: between rounds, or gathering in one. */
  sleeping: number
  rounds: number
  /** The rounds it will have been through once the round the last tick asked for is over. */
  tickedTo: number
  /** Done by a tick: what its sleeps wait on, besides the Clock, until the round the tick asked for is over. */
  tick: Deferred.Deferred<void>
  /** The ticks waiting for their round: each told as it ends, or as the work ends before it. */
  waiting: Array<{ readonly to: number; readonly told: Deferred.Deferred<void, unknown> }>
}

const entryOf = (name: string, loop: boolean): Entry => ({
  name,
  loop,
  busy: 0,
  sleeping: 0,
  rounds: 0,
  tickedTo: 0,
  tick: Deferred.makeUnsafe(),
  waiting: [],
})

/** What a tick that waited for a round is told where the work ended or was stopped before that round was over. */
const before = (name: string, exit: Exit.Exit<unknown, unknown>): Exit.Exit<void, unknown> =>
  Exit.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause)
    ? Exit.failCause(exit.cause)
    : Exit.die(new Error(`${name} ended before the round a tick asked for was over.`))

/** A registry of its own, knowing only what is started through it. */
export const makeBackground = (): BackgroundService => {
  const entries = new Set<Entry>()
  /** Done, and made again, each time a round ends or work goes: what `settled` waits on between its looks. */
  let changed = Deferred.makeUnsafe<void>()
  // What waits on a deferred may run the moment it is done, so each is done only once all is said of the work.
  const change = () => {
    const was = changed
    changed = Deferred.makeUnsafe()
    Deferred.doneUnsafe(was, Exit.void)
  }

  /** A round ends: the ticks it was asked for are told how it went, and once the last is, the next sleep is whole again. */
  const roundEnded = (entry: Entry, exit: Exit.Exit<unknown, unknown>) => {
    entry.busy -= 1
    entry.rounds += 1
    const over = entry.waiting.filter((waiting) => waiting.to <= entry.rounds)
    entry.waiting = entry.waiting.filter((waiting) => waiting.to > entry.rounds)
    if (entry.rounds >= entry.tickedTo && Deferred.isDoneUnsafe(entry.tick)) entry.tick = Deferred.makeUnsafe()
    const told = Exit.isSuccess(exit) ? Exit.void : before(entry.name, exit)
    for (const one of over) Deferred.doneUnsafe(one.told, told)
    change()
  }

  /** Work goes as its fiber ends: what still waits for a round of it is told why there won't be one. */
  const gone = (entry: Entry, exit: Exit.Exit<unknown, unknown>) => {
    entries.delete(entry)
    const left = entry.waiting
    entry.waiting = []
    for (const one of left) Deferred.doneUnsafe(one.told, before(entry.name, exit))
    change()
  }

  /** Work known from the moment its fiber is forked until it ends. */
  const known = <A, E, R>(entry: Entry, forking: Effect.Effect<Fiber.Fiber<A, E>, never, R>) =>
    Effect.tap(forking, (fiber) =>
      Effect.sync(() => {
        entries.add(entry)
        fiber.addObserver((exit) => gone(entry, exit))
      }),
    )

  const start = <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>, scope: Scope.Scope) =>
    Effect.suspend(() => {
      const entry = entryOf(name, true)
      const loop: Loop = {
        round: (effect) =>
          Effect.acquireUseRelease(
            Effect.sync(() => void (entry.busy += 1)),
            () => effect,
            (_, exit) => Effect.sync(() => roundEnded(entry, exit)),
          ),
        // The tick is read as the sleep begins, never before: the round that spends one makes the next.
        sleep: (duration) =>
          Effect.acquireUseRelease(
            Effect.sync(() => void (entry.sleeping += 1)),
            () => Effect.suspend(() => Effect.raceFirst(Deferred.await(entry.tick), Effect.sleep(duration))),
            () => Effect.sync(() => void (entry.sleeping -= 1)),
          ),
      }
      return known(entry, Effect.forkIn(work(loop), scope))
    })

  const forkOne = <A, E, R>(name: string, effect: Effect.Effect<A, E, R>, scope: Scope.Scope) =>
    Effect.suspend(() => {
      // Busy from the moment it is forked, before its fiber first runs: whatever waits for its round sees it at once.
      const entry = entryOf(name, false)
      entry.busy = 1
      // Its one round ends as its fiber does, before it goes.
      return known(
        entry,
        Effect.tap(Effect.forkIn(effect, scope), (fiber) => Effect.sync(() => void fiber.addObserver((exit) => roundEnded(entry, exit)))),
      )
    })

  const run = <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>, scope?: Scope.Scope) =>
    scope === undefined ? Effect.flatMap(Effect.scope, (current) => start(name, work, current)) : start(name, work, scope)

  const fork = <A, E, R>(name: string, effect: Effect.Effect<A, E, R>, scope?: Scope.Scope) =>
    scope === undefined ? Effect.flatMap(Effect.scope, (current) => forkOne(name, effect, current)) : forkOne(name, effect, scope)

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
    fork: fork as BackgroundService['fork'],
    running: Effect.sync(() =>
      [...entries].map((entry) => ({
        name: entry.name,
        busy: entry.busy > 0,
        rounds: entry.rounds,
        ticked: entry.waiting.length > 0,
      })),
    ),
    settled: Effect.gen(function* () {
      for (;;) {
        // What was just woken starts its round first.
        yield* Effect.yieldNow
        const next = changed
        if ([...entries].every((entry) => entry.busy === 0)) return
        yield* Deferred.await(next)
      }
    }),
    tick: (name) =>
      Effect.suspend(() => {
        const all = [...entries].filter((entry) => entry.name === name)
        const named = all.filter((entry) => entry.loop)
        if (named.length === 0)
          return Effect.fail(
            new Cause.NoSuchElementError(
              all.length === 0
                ? `No background work is named ${name}.`
                : `${name} is work forked once, with no rounds to ask for: settle waits for it to end.`,
            ),
          )
        const told = named.map((entry) => {
          // Gathering in a round, it is that round; at work in one, the next; otherwise the next to begin.
          const to = entry.rounds + (entry.busy > 0 && entry.sleeping === 0 ? 2 : 1)
          const one = { to, told: Deferred.makeUnsafe<void, unknown>() }
          entry.waiting.push(one)
          entry.tickedTo = Math.max(entry.tickedTo, to)
          Deferred.doneUnsafe(entry.tick, Exit.void)
          return Deferred.await(one.told)
        })
        return Effect.all(told, { discard: true })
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
