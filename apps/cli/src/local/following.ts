import {
  type FeedPosition,
  type FeedPositions,
  type HeardEvent,
  isKnownEvent,
  refusedAs,
  type ThreadSnapshot,
  type WatchEvent,
} from '@althar/contracts'
import { Cause, Clock, Deferred, Duration, Effect, Exit, Fiber, Queue, Stream } from 'effect'

import type { Printer } from '../terminal/printer'

/*
 * Following the command line's thread: what its watch hears and the thread
 * read again after each change to it, printed in the order they came, and a
 * watch that breaks watched again from where it was.
 */

/**
 * What the printer is told, in the order it came: what the watch heard, a change to read the thread again for, the person's
 * answer to a permission here, or a line of the CLI's own.
 */
export type Step =
  | { readonly _tag: 'Heard'; readonly event: WatchEvent }
  /**
   * To `settle` the end of these turns, which waited for the thread to say how they went, as it tells it now; or `again`,
   * for what was heard that waits for a read to go through.
   */
  | { readonly _tag: 'Changed'; readonly settle?: ReadonlyArray<string>; readonly again?: boolean }
  | { readonly _tag: 'Answered'; readonly decision: 'allow' | 'reject' }
  /** A line of the CLI's own, without its line break. */
  | { readonly _tag: 'Said'; readonly text: string }
  /** Everything told before it printed, as the person leaves. */
  | { readonly _tag: 'Settled'; readonly done: Deferred.Deferred<void> }

/**
 * How long a turn's end waits for the thread to say how it went, at most, before it is said as the thread tells it then;
 * and how often a read that failed is tried again for what waits on it.
 */
export const HOLD = Duration.seconds(1)

/** How long what was heard waits for a read of the thread that keeps failing, at most, before it is written all the same. */
export const WAITS = Duration.seconds(5)

/** How long the read as the person leaves may take before what waited is written as it is: leaving never waits on it. */
export const LEAVING_READ = Duration.seconds(2)

/**
 * Prints each step in the order it came: what the watch heard as it is, and a change as the thread reads again in its
 * place, so nothing heard after a change comes out before what the change brought, however long the read takes. Changes
 * in a row are read once. A read that fails says so, and the next change reads again. A turn's end the printer holds
 * (`holding`) is read again, to settle, `hold` after; and before what a later turn says (`holds`), or the person leaving.
 * Where that read fails, or reads are failing, what was heard waits, with all after it, for a change or `hold` on to read
 * the thread again, and is written once a read goes through or it has waited `waits`: it isn't read again for each piece.
 */
export const inOrder = (
  out: Printer,
  read: Effect.Effect<ThreadSnapshot, unknown>,
  write: (text: string) => void,
  failed: (cause: Cause.Cause<unknown>) => string,
  hold: Duration.Duration = HOLD,
  waits: Duration.Duration = WAITS,
) =>
  Effect.gen(function* () {
    const steps = yield* Queue.unbounded<Step>()
    // What the last read that failed said: said once, until a read goes through or another failure says otherwise.
    let lastFailed: string | undefined
    /** The thread read and printed, or what went wrong; whether it was read. */
    const printed = (settle: boolean | ReadonlyArray<string>) =>
      read.pipe(
        Effect.map((thread) => {
          lastFailed = undefined
          write(out.read(thread, settle))
          return true
        }),
        Effect.catch((error) =>
          Effect.sync(() => {
            const said = `! ${failed(Cause.fail(error))}`
            if (said !== lastFailed) write(out.said(said))
            lastFailed = said
          }).pipe(Effect.as(false)),
        ),
      )
    /** A step that needs no read, written. */
    const show = (step: Step) => {
      if (step._tag === 'Heard') write(out.heard(step.event))
      else if (step._tag === 'Said') write(out.said(step.text))
      else if (step._tag === 'Answered') write(out.answered(step.decision))
    }
    const later = (step: Step) =>
      Effect.forkChild(
        Effect.delay(
          Effect.sync(() => Queue.offerUnsafe(steps, step)),
          hold,
        ),
      )
    // The turns whose end a read to settle is on its way for.
    const settling = new Set<string>()
    // What was heard that waits for a read to go through, with what came after it, and since when; and whether a read for it
    // is on its way. A read to settle a turn's end, on its way, reads for it too: no more than a read a time.
    let waiting: { readonly since: number; readonly steps: Array<Step> } | undefined
    let again = false
    const readAgain = Effect.suspend(() => {
      if (waiting === undefined || again || settling.size > 0) return Effect.void
      again = true
      return later({ _tag: 'Changed', again: true })
    })
    /** What waited, written in order. */
    const release = () => {
      const held = waiting?.steps ?? []
      waiting = undefined
      for (const step of held) show(step)
    }
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          const taken = yield* Queue.takeAll(steps)
          let settle: Array<string> = []
          for (const [at, step] of taken.entries()) {
            if (step._tag === 'Settled') {
              // The person leaves: a turn's end that waits is said as the thread tells it now, where it can be read in a
              // moment, and what was heard after it goes after it, read or not.
              if (out.holding.length > 0 || waiting !== undefined) yield* printed(true).pipe(Effect.timeout(LEAVING_READ), Effect.ignore)
              release()
              yield* Deferred.succeed(step.done, undefined)
            } else if (step._tag !== 'Changed') {
              // What the CLI says itself goes as it is said; only what was heard waits for what it follows.
              if (step._tag !== 'Heard') show(step)
              else if (waiting !== undefined) waiting.steps.push(step)
              else if (!out.holds(step.event)) show(step)
              // A change taken with it reads for it: it waits for that read rather than reading twice.
              else if (taken.slice(at + 1).some((one) => one._tag === 'Changed'))
                waiting = { since: yield* Clock.currentTimeMillis, steps: [step] }
              // Read first, unless reads are failing: then a change, or the time on, reads again.
              else if (lastFailed === undefined && (yield* printed(true))) show(step)
              else {
                waiting = { since: yield* Clock.currentTimeMillis, steps: [step] }
                yield* readAgain
              }
            } else {
              for (const turnId of step.settle ?? []) settling.delete(turnId)
              settle = [...settle, ...(step.settle ?? [])]
              if (step.again === true) again = false
              if (taken[at + 1]?._tag === 'Changed') continue
              const wasRead = yield* printed(waiting === undefined ? settle : true)
              settle = []
              if (waiting !== undefined && (wasRead || (yield* Clock.currentTimeMillis) - waiting.since >= Duration.toMillis(waits)))
                release()
              // Each turn whose end it holds, read again to settle it once its time is up: after a read that failed too, a
              // time on, so a turn's end isn't left for the next change to say.
              const fresh = out.holding.filter((turnId) => !settling.has(turnId))
              for (const turnId of fresh) settling.add(turnId)
              if (fresh.length > 0) yield* later({ _tag: 'Changed', settle: fresh })
              yield* readAgain
            }
          }
        }),
      ),
    )
    return (step: Step) => void Queue.offerUnsafe(steps, step)
  })

/**
 * How long before a watch that broke is watched again: at first, and at most, as the pause doubles while it keeps
 * breaking; and how long one stays up before it is taken to be back without hearing a change.
 */
export const REWATCH = { first: Duration.seconds(1), most: Duration.seconds(30), steady: Duration.seconds(30) }

/**
 * The thread watched from `from`, where it was read in each of the workspace's logs, told step by step: a change to it as a
 * change, the rest as heard; and as a change too, a log the workspace can't go on with from where the watch stood
 * (`SnapshotRequired`), or one that went on without it, as anything of the thread may have been missed there. A watch
 * that breaks, or ends, is watched again from the last change it heard in each log, so nothing in between is missed,
 * after a pause that doubles while it keeps breaking. It is back once it hears a change, or stays up a while: a watch
 * replays what is being drafted as it starts, which says nothing of whether the changes come. The person is told once
 * that it broke, and once it is back. A watch the workspace refuses whole, none of its places the workspace's now (its store
 * replaced, or another workspace there), is watched again from where each log stands as `afresh` reads it, and the thread read
 * again: at once the first time, and after the pause where the workspace refuses those too.
 */
export const watching = (
  watch: (from: FeedPositions) => Stream.Stream<HeardEvent, unknown>,
  from: FeedPositions,
  afresh: Effect.Effect<FeedPositions, unknown>,
  threadId: string,
  tell: (step: Step) => void,
  failed: (cause: Cause.Cause<unknown>) => string,
  pauses: { readonly first: Duration.Duration; readonly most: Duration.Duration; readonly steady: Duration.Duration } = REWATCH,
) =>
  Effect.gen(function* () {
    // Each log's place, the workspace's own among them.
    const places = new Map<string, FeedPosition>(from.logs.map((place) => [place.log, place]))
    let workspaceId = from.workspaceId
    let pause = pauses.first
    let broken = false
    // Whether the places were read afresh since the watch was last back.
    let refreshed = false
    /** The watch is back: the next break waits the least again, and the person hears it, if they heard it broke. */
    const back = () => {
      pause = pauses.first
      refreshed = false
      if (!broken) return
      broken = false
      tell({ _tag: 'Said', text: '● Watching the thread again.' })
    }
    for (;;) {
      const steady = yield* Effect.forkChild(Effect.delay(Effect.sync(back), pauses.steady))
      const exit = yield* Effect.exit(
        watch({ workspaceId, logs: [...places.values()] }).pipe(
          Stream.filter(isKnownEvent),
          Stream.runForEach((event) =>
            Effect.sync(() => {
              if (event._tag === 'SnapshotRequired') {
                if (event.position === null) places.delete(event.log)
                else places.set(event.log, event.position)
                tell({ _tag: 'Changed' })
              } else if (event._tag !== 'Changed') tell({ _tag: 'Heard', event })
              else {
                back()
                const held = places.get(event.log)
                if (held !== undefined && event.sequence <= held.sequence) return
                places.set(event.log, { log: event.log, sequence: event.sequence, checkpoint: event.checkpoint })
                // A log that went on without the watch may have said anything of the thread. One it held no place in
                // begins here: a project made meanwhile, from its start, or an archived one's, which the workspace only follows.
                const skipped = held !== undefined && event.sequence > held.sequence + 1
                if (event.threadId === threadId || skipped) tell({ _tag: 'Changed' })
              }
            }),
          ),
        ),
      )
      yield* Fiber.interrupt(steady)
      if (Exit.isFailure(exit) && refusedAs(Cause.squash(exit.cause), 'SnapshotRequired')) {
        const read = yield* Effect.exit(afresh)
        if (Exit.isSuccess(read)) {
          workspaceId = read.value.workspaceId
          places.clear()
          for (const place of read.value.logs) places.set(place.log, place)
          tell({ _tag: 'Changed' })
          if (!refreshed) {
            refreshed = true
            continue
          }
        }
      }
      if (!broken) {
        broken = true
        const why = Exit.isFailure(exit) ? failed(exit.cause) : 'it ended'
        tell({ _tag: 'Said', text: `! The watch of the thread stopped (${why}); watching it again.` })
      }
      yield* Effect.sleep(pause)
      pause = Duration.min(Duration.times(pause, 2), pauses.most)
    }
  })
