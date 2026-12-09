import { ChangeCause } from '@althar/persistence-sqlite'
import { Cause, Context, Deferred, type Duration, Effect, Exit, type Fiber, Layer, Option, Queue, type Scope } from 'effect'

/**
 * Background work is Althar's own, whatever started it: a loop a command began, or a round it handed on, names no one
 * as the maker of what it changes (0122), so an agent's work on a turn a message started isn't the person's.
 */
const ownWork = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideService(effect, ChangeCause, null)

/*
 * The runtime's background work, started by name (docs/plans/refactor.md, 2.1): each loop that wakes on a timer, a
 * queue or the record growing, and the work a round hands to a fiber of its own. It is forked as `Effect.forkScoped`
 * and `Effect.forkIn` fork it, from the fiber that starts it, in the same scope, so it stops, fails and is interrupted
 * as it always was; the registry only knows of it. A loop says where its rounds are (`round`), the moment it gathers
 * after waking among them, sleeps through the registry (`sleep`, on Effect's Clock), which a tick cuts short, and takes
 * whatever else wakes it through it: from a queue (`take`), the record growing (`listen`, the ledger's feed) and each
 * event it hears (`stream`, Live's or the sign-ins'), each a queue offered to in the step that wakes it, so a wake that
 * came is the loop's work already, from the moment it comes to the end of the round it starts; one whose first round
 * comes first makes its queue its own before it (`claim`), and a back-off after a round that failed rests (`rest`).
 * So a test can wait until nothing is under way (`settled`), and run a timer loop's next round now rather than wait for
 * its time (`tick`), through `settle` and `tick` in tests/support/support.ts. Nothing in the app waits on either or
 * ticks: there a sleep is the Clock's alone, a take the queue's, and a round only counts.
 */

/** What a loop is given: where its rounds are, and a sleep a tick cuts short. */
export interface Loop {
  /** One round of the loop's work, run as it is: while it runs, the loop is busy. A tick's round is over as it ends. */
  readonly round: <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, R>
  /** Sleeps as `Effect.sleep` does, on the Clock, unless a tick is waiting for a round: then it is over at once. */
  readonly sleep: (duration: Duration.Input) => Effect.Effect<void>
  /**
   * Sleeps as `sleep` does, waiting out a back-off after a round that failed: meanwhile the loop is settled though a wake
   * waits in one of its queues, as nothing of it is under way until the back-off is over, however long that is. A test
   * that wants the round after it ticks the loop.
   */
  readonly rest: (duration: Duration.Input) => Effect.Effect<void>
  /**
   * Takes the next of what is offered to a queue the loop takes its work from, as `Queue.take` does, waiting until there
   * is one. From its first take the queue is the loop's: while anything waits in it, or what was taken hasn't begun its
   * round, the loop isn't settled, so `settled` never finds it idle with work still queued, however the scheduler runs
   * it between its rounds. Given `within`, it is over with nothing once that long has gone by, a sleep a tick cuts short.
   */
  readonly take: {
    <A, E>(queue: Queue.Dequeue<A, E>): Effect.Effect<A, E>
    <A, E>(queue: Queue.Dequeue<A, E>, within: Duration.Input): Effect.Effect<Option.Option<A>, E>
  }
  /**
   * Waits for the record to grow: takes the wake the ledger offers the feed it gave the loop (`Ledger.listen`), as `take`
   * takes from a queue, so from the moment what grew it is committed, the loop isn't settled until the round it starts is
   * over, or it waits again without one.
   */
  readonly listen: (feed: Queue.Dequeue<void>) => Effect.Effect<void>
  /**
   * Handles each event offered to the queue the loop hears them in (Live's `listen`, the sign-ins' `signedIn`) in a
   * round of its own, one at a time in the order they came, for as long as the loop runs, as `Stream.runForEach` would
   * with a round for each: each taken as `take` takes, so from the moment one is offered, the loop isn't settled until
   * it is handled. A round that fails ends the loop with its failure.
   */
  readonly stream: <A, E, R>(events: Queue.Dequeue<A>, each: (event: A) => Effect.Effect<unknown, E, R>) => Effect.Effect<never, E, R>
  /**
   * Makes a queue the loop's before it first takes from it (`take`, `listen`, `stream`), as for one whose first round
   * comes first: what is offered to it meanwhile is the loop's work already, though the loop takes it only once that
   * round is over.
   */
  readonly claim: (queue: Queue.Dequeue<unknown, unknown>) => Effect.Effect<void>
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
   * time of its own, and no loop has work waiting in a queue it takes from (`take`, `listen`, `stream`), or taken and not
   * yet in its round. What a round forks any other way isn't waited for: `runtime-unnamed-forks` counts it.
   */
  readonly settled: Effect.Effect<void>
  /**
   * For tests: until the scope closes, each round begins only after `turns` turns of the scheduler, as where other work
   * keeps the machine busy between what woke a loop and the round it starts; but for one a timer woke, which the test
   * moves the clock or ticks for. A loop that took its wake through the registry holds it meanwhile, and `settled` waits
   * for the round; one woken any other way looks idle until its round begins, so a test that settles then reads too
   * early, every time rather than now and again.
   */
  readonly late: (turns: number) => Effect.Effect<void, never, Scope.Scope>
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
  /** Its fiber has begun: until then, what it was started for is under way, though it hasn't reached a round. */
  started: boolean
  /** The queues it takes its work from (`take`, `listen`, `stream`): what waits in one is its work. */
  readonly queues: Set<Queue.Dequeue<unknown, unknown>>
  /** It took something from one of them whose round hasn't begun yet. */
  holding: boolean
  /** Waiting out a back-off (`rest`): settled, whatever waits in its queues. */
  resting: number
  /** Its last sleep between rounds ended on the Clock, and nothing was taken since: the next round is a timer's. */
  timed: boolean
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
  started: !loop,
  queues: new Set(),
  holding: false,
  resting: 0,
  timed: false,
})

/**
 * Nothing of it is under way: no round, nothing taken that hasn't begun its round, and nothing waiting in its queues, or
 * it waits out a back-off.
 */
const idle = (entry: Entry) =>
  entry.busy === 0 &&
  entry.started &&
  !entry.holding &&
  (entry.resting > 0 || [...entry.queues].every((queue) => Queue.sizeUnsafe(queue) === 0))

/** What a tick that waited for a round is told where the work ended or was stopped before that round was over. */
const before = (name: string, exit: Exit.Exit<unknown, unknown>): Exit.Exit<void, unknown> =>
  Exit.isFailure(exit) && !Cause.hasInterruptsOnly(exit.cause)
    ? Exit.failCause(exit.cause)
    : Exit.die(new Error(`${name} ended before the round a tick asked for was over.`))

/** A registry of its own, knowing only what is started through it. */
export const makeBackground = (): BackgroundService => {
  const entries = new Set<Entry>()
  /** How many turns of the scheduler a round waits for before it begins: none, but where a test says (`late`). */
  let late = 0
  const lateBy = (turns: number): Effect.Effect<void> => (turns <= 0 ? Effect.void : Effect.andThen(Effect.yieldNow, lateBy(turns - 1)))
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

  /** What it took no longer waits for its round: it begins one, or the loop went back to waiting without one. */
  const letGo = (entry: Entry) => {
    if (!entry.holding) return
    entry.holding = false
    change()
  }

  const start = <A, E, R>(name: string, work: (loop: Loop) => Effect.Effect<A, E, R>, scope: Scope.Scope) =>
    Effect.suspend(() => {
      const entry = entryOf(name, true)
      // The tick is read as the sleep begins, never before: the round that spends one makes the next.
      const sleep = (duration: Duration.Input) =>
        Effect.acquireUseRelease(
          Effect.sync(() => {
            entry.sleeping += 1
            letGo(entry)
          }),
          () => Effect.suspend(() => Effect.raceFirst(Deferred.await(entry.tick), Effect.sleep(duration))),
          (_, exit) =>
            Effect.sync(() => {
              entry.sleeping -= 1
              if (Exit.isSuccess(exit) && entry.busy === 0) entry.timed = true
            }),
        )
      // Settled from the moment it begins, though a wake waits: said, so `settled` looks again.
      const rest = (duration: Duration.Input) =>
        Effect.acquireUseRelease(
          Effect.sync(() => {
            entry.resting += 1
            change()
          }),
          () => sleep(duration),
          () => Effect.sync(() => void (entry.resting -= 1)),
        )
      // Taken and marked in one step, which nothing runs between: the queue is empty only once the loop holds what it held.
      const takeOne = <A, E>(queue: Queue.Dequeue<A, E>): Effect.Effect<A, E> =>
        Effect.suspend(() => {
          const taken = Queue.takeUnsafe(queue)
          if (taken === undefined) return Effect.andThen(Queue.peek(queue), takeOne(queue))
          if (Exit.isSuccess(taken)) {
            entry.holding = true
            entry.timed = false
          }
          return taken
        })
      const takes = <A, E>(queue: Queue.Dequeue<A, E>) =>
        Effect.sync(() => {
          entry.queues.add(queue as Queue.Dequeue<unknown, unknown>)
          letGo(entry)
        })
      const takeNext = <A, E>(queue: Queue.Dequeue<A, E>) => Effect.andThen(takes(queue), takeOne(queue))
      const takeWithin = <A, E>(queue: Queue.Dequeue<A, E>, within: Duration.Input) =>
        Effect.andThen(takes(queue), Effect.raceFirst(Effect.map(takeOne(queue), Option.some), Effect.as(sleep(within), Option.none<A>())))
      // Late where a test says, but for a round a timer woke, which the test moves the clock or ticks for.
      const round = <A, E, R>(effect: Effect.Effect<A, E, R>) => {
        const run = Effect.acquireUseRelease(
          Effect.sync(() => {
            entry.busy += 1
            entry.holding = false
            entry.timed = false
          }),
          () => effect,
          (_, exit) => Effect.sync(() => roundEnded(entry, exit)),
        )
        return Effect.suspend(() => (late === 0 || entry.timed ? run : Effect.andThen(lateBy(late), run)))
      }
      const loop: Loop = {
        round,
        sleep,
        rest,
        take: (<A, E>(queue: Queue.Dequeue<A, E>, within?: Duration.Input) =>
          within === undefined ? takeNext(queue) : takeWithin(queue, within)) as Loop['take'],
        listen: takeNext,
        stream: (events, each) => Effect.forever(Effect.flatMap(takeNext(events), (event) => round(each(event)))),
        claim: (queue) => Effect.sync(() => void entry.queues.add(queue)),
      }
      const begun = Effect.sync(() => {
        entry.started = true
        change()
      })
      return known(entry, Effect.forkIn(ownWork(Effect.andThen(begun, work(loop))), scope))
    })

  const forkOne = <A, E, R>(name: string, effect: Effect.Effect<A, E, R>, scope: Scope.Scope) =>
    Effect.suspend(() => {
      // Busy from the moment it is forked, before its fiber first runs: whatever waits for its round sees it at once.
      const entry = entryOf(name, false)
      entry.busy = 1
      // Its one round ends as its fiber does, before it goes.
      return known(
        entry,
        Effect.tap(Effect.forkIn(ownWork(effect), scope), (fiber) =>
          Effect.sync(() => void fiber.addObserver((exit) => roundEnded(entry, exit))),
        ),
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
        if ([...entries].every(idle)) return
        yield* Deferred.await(next)
      }
    }),
    late: (turns) =>
      Effect.asVoid(
        Effect.acquireRelease(
          Effect.sync(() => {
            const was = late
            late = turns
            return was
          }),
          (was) => Effect.sync(() => void (late = was)),
        ),
      ),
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
 * The registry. Each runtime has one of its own (`backgroundLayer`, in runtime.ts), so what a test reads is its
 * runtime's; work started outside a runtime, as the desktop's watch on its event loop is, is known to the process's.
 */
export const Background = Context.Reference<BackgroundService>('@althar/runtime/Background', { defaultValue: makeBackground })

/** A registry of its own, for one runtime. */
export const backgroundLayer = Layer.sync(Background, makeBackground)
