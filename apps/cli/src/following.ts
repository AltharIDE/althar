import { type HeardEvent, isKnownEvent, type ThreadSnapshot, type WatchEvent } from '@althar/contracts'
import { Cause, Deferred, Duration, Effect, Exit, Queue, Stream } from 'effect'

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
  | { readonly _tag: 'Changed' }
  | { readonly _tag: 'Answered'; readonly decision: 'allow' | 'reject' }
  /** A line of the CLI's own, without its line break. */
  | { readonly _tag: 'Said'; readonly text: string }
  /** Everything told before it printed, as the person leaves. */
  | { readonly _tag: 'Settled'; readonly done: Deferred.Deferred<void> }

/**
 * Prints each step in the order it came: what the watch heard as it is, and a change as the thread reads again in its
 * place, so nothing heard after a change comes out before what the change brought, however long the read takes. Changes
 * in a row are read once. A read that fails says so, and the next change reads again.
 */
export const inOrder = (
  out: Printer,
  read: Effect.Effect<ThreadSnapshot, unknown>,
  write: (text: string) => void,
  failed: (cause: Cause.Cause<unknown>) => string,
) =>
  Effect.gen(function* () {
    const steps = yield* Queue.unbounded<Step>()
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          const taken = yield* Queue.takeAll(steps)
          for (const [at, step] of taken.entries()) {
            if (step._tag === 'Heard') write(out.heard(step.event))
            else if (step._tag === 'Said') write(out.said(step.text))
            else if (step._tag === 'Answered') write(out.answered(step.decision))
            else if (step._tag === 'Settled') yield* Deferred.succeed(step.done, undefined)
            else if (taken[at + 1]?._tag !== 'Changed')
              write(
                yield* read.pipe(
                  Effect.map((thread) => out.read(thread)),
                  Effect.catch((error) => Effect.succeed(out.said(`! ${failed(Cause.fail(error))}`))),
                ),
              )
          }
        }),
      ),
    )
    return (step: Step) => void Queue.offerUnsafe(steps, step)
  })

/** How long before a watch that broke is watched again: at first, and at most, as the pause doubles while it keeps breaking. */
export const REWATCH = { first: Duration.seconds(1), most: Duration.seconds(30) }

/**
 * The thread watched from `since`, told step by step: a change to it as a change, the rest as heard. A watch that breaks,
 * or ends, is watched again from the last change it heard, so nothing in between is missed, after a pause that doubles
 * while it keeps breaking. The person is told once that it broke, and once it hears again.
 */
export const watching = (
  watch: (since: number) => Stream.Stream<HeardEvent, unknown>,
  since: number,
  threadId: string,
  tell: (step: Step) => void,
  failed: (cause: Cause.Cause<unknown>) => string,
  pauses: { readonly first: Duration.Duration; readonly most: Duration.Duration } = REWATCH,
) =>
  Effect.gen(function* () {
    let cursor = since
    let pause = pauses.first
    let broken = false
    for (;;) {
      const exit = yield* Effect.exit(
        watch(cursor).pipe(
          Stream.filter(isKnownEvent),
          Stream.runForEach((event) =>
            Effect.sync(() => {
              if (broken) {
                broken = false
                pause = pauses.first
                tell({ _tag: 'Said', text: '● Watching the thread again.' })
              }
              if (event._tag !== 'Changed') tell({ _tag: 'Heard', event })
              else {
                cursor = event.cursor
                if (event.threadId === threadId) tell({ _tag: 'Changed' })
              }
            }),
          ),
        ),
      )
      if (!broken) {
        broken = true
        const why = Exit.isFailure(exit) ? failed(exit.cause) : 'it ended'
        tell({ _tag: 'Said', text: `! The watch of the thread stopped (${why}); watching it again.` })
      }
      yield* Effect.sleep(pause)
      pause = Duration.min(Duration.times(pause, 2), pauses.most)
    }
  })
