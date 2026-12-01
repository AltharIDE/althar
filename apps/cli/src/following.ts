import { type HeardEvent, isKnownEvent, type ThreadSnapshot, type WatchEvent } from '@althar/contracts'
import { Cause, Deferred, Duration, Effect, Exit, Fiber, Queue, Stream } from 'effect'

import type { Printer } from './printer'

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
  /** To `settle` the end of these turns, which waited for the thread to say how they went, as it tells it now. */
  | { readonly _tag: 'Changed'; readonly settle?: ReadonlyArray<string> }
  | { readonly _tag: 'Answered'; readonly decision: 'allow' | 'reject' }
  /** A line of the CLI's own, without its line break. */
  | { readonly _tag: 'Said'; readonly text: string }
  /** Everything told before it printed, as the person leaves. */
  | { readonly _tag: 'Settled'; readonly done: Deferred.Deferred<void> }

/** How long a turn's end waits for the thread to say how it went, at most, before it is said as the thread tells it then. */
export const HOLD = Duration.seconds(1)

/**
 * Prints each step in the order it came: what the watch heard as it is, and a change as the thread reads again in its
 * place, so nothing heard after a change comes out before what the change brought, however long the read takes. Changes
 * in a row are read once. A read that fails says so, and the next change reads again. A turn's end the printer holds
 * (`holding`) is read again, to settle, `hold` after; and before what a later turn says, or the person leaving.
 */
export const inOrder = (
  out: Printer,
  read: Effect.Effect<ThreadSnapshot, unknown>,
  write: (text: string) => void,
  failed: (cause: Cause.Cause<unknown>) => string,
  hold: Duration.Duration = HOLD,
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
    // The turns whose end a read to settle is on its way for.
    const settling = new Set<string>()
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          const taken = yield* Queue.takeAll(steps)
          let settle: Array<string> = []
          for (const [at, step] of taken.entries()) {
            if (step._tag === 'Heard') {
              if (out.holds(step.event)) yield* printed(true)
              write(out.heard(step.event))
            } else if (step._tag === 'Said') write(out.said(step.text))
            else if (step._tag === 'Answered') write(out.answered(step.decision))
            else if (step._tag === 'Settled') {
              if (out.holding.length > 0) yield* printed(true)
              yield* Deferred.succeed(step.done, undefined)
            } else {
              for (const turnId of step.settle ?? []) settling.delete(turnId)
              settle = [...settle, ...(step.settle ?? [])]
              if (taken[at + 1]?._tag === 'Changed') continue
              yield* printed(settle)
              settle = []
              // Each turn whose end it holds, read again to settle it once its time is up: after a read that failed too, a
              // time on, so a turn's end isn't left for the next change to say.
              const fresh = out.holding.filter((turnId) => !settling.has(turnId))
              for (const turnId of fresh) settling.add(turnId)
              if (fresh.length > 0)
                yield* Effect.forkChild(
                  Effect.delay(
                    Effect.sync(() => Queue.offerUnsafe(steps, { _tag: 'Changed', settle: fresh })),
                    hold,
                  ),
                )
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
 * The thread watched from `since`, told step by step: a change to it as a change, the rest as heard. A watch that breaks,
 * or ends, is watched again from the last change it heard, so nothing in between is missed, after a pause that doubles
 * while it keeps breaking. It is back once it hears a change, or stays up a while: a watch replays what is being drafted as
 * it starts, which says nothing of whether the changes come. The person is told once that it broke, and once it is back.
 */
export const watching = (
  watch: (since: number) => Stream.Stream<HeardEvent, unknown>,
  since: number,
  threadId: string,
  tell: (step: Step) => void,
  failed: (cause: Cause.Cause<unknown>) => string,
  pauses: { readonly first: Duration.Duration; readonly most: Duration.Duration; readonly steady: Duration.Duration } = REWATCH,
) =>
  Effect.gen(function* () {
    let cursor = since
    let pause = pauses.first
    let broken = false
    /** The watch is back: the next break waits the least again, and the person hears it, if they heard it broke. */
    const back = () => {
      pause = pauses.first
      if (!broken) return
      broken = false
      tell({ _tag: 'Said', text: '● Watching the thread again.' })
    }
    for (;;) {
      const steady = yield* Effect.forkChild(Effect.delay(Effect.sync(back), pauses.steady))
      const exit = yield* Effect.exit(
        watch(cursor).pipe(
          Stream.filter(isKnownEvent),
          Stream.runForEach((event) =>
            Effect.sync(() => {
              if (event._tag !== 'Changed') tell({ _tag: 'Heard', event })
              else {
                back()
                cursor = event.cursor
                if (event.threadId === threadId) tell({ _tag: 'Changed' })
              }
            }),
          ),
        ),
      )
      yield* Fiber.interrupt(steady)
      if (!broken) {
        broken = true
        const why = Exit.isFailure(exit) ? failed(exit.cause) : 'it ended'
        tell({ _tag: 'Said', text: `! The watch of the thread stopped (${why}); watching it again.` })
      }
      yield* Effect.sleep(pause)
      pause = Duration.min(Duration.times(pause, 2), pauses.most)
    }
  })
