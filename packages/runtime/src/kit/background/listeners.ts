import { Effect, Queue, type Scope } from 'effect'

/*
 * What a loop hears, said to each listener in a queue of its own (kit/background/background.ts). A PubSub hands what it
 * publishes straight to a taker waiting on it, where the registry can't see it until that taker's fiber runs again: a
 * test that settles meanwhile finds the loop idle with work about to start. Offered to a queue in the step that says it,
 * what is heard waits there, where the registry sees it, until the loop takes it through the registry (`loop.stream`).
 */

/** Those listening to what is said, each with a queue of its own. */
export interface Listeners<A> {
  /**
   * Says it to each listening now: offered to every queue at once, before anything else runs, and only then their takers
   * woken, as a taker woken may run there and then: one listening only from then on isn't told it, as with a PubSub.
   */
  readonly tell: (said: A) => Effect.Effect<void>
  /** A queue of the listener's own, offered all that is said from now until the scope closes, when it is shut down. */
  readonly listen: Effect.Effect<Queue.Dequeue<A>, never, Scope.Scope>
}

export const listeners = <A>(): Listeners<A> => {
  const listening = new Set<Queue.Queue<A>>()
  return {
    tell: (said) =>
      Effect.sync(() => {
        const now = [...listening]
        for (const one of now) Queue.offerUnsafe(one, said)
        // Woken now, rather than at the queue's next turn of the scheduler: as soon as a PubSub's subscriber would be.
        for (const one of now) Queue.flushUnsafe(one)
      }),
    listen: Effect.acquireRelease(
      Effect.tap(Queue.unbounded<A>(), (one) => Effect.sync(() => void listening.add(one))),
      (one) =>
        Effect.andThen(
          Effect.sync(() => void listening.delete(one)),
          Queue.shutdown(one),
        ),
    ),
  }
}
