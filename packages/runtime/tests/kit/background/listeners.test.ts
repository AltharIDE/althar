import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Fiber, Queue, Scope } from 'effect'

import { listeners } from '../../../src/kit/background/listeners'

/*
 * What a loop hears, each listener with a queue of its own (kit/background/listeners.ts): what is said waits in every
 * queue from the step that says it, where the registry of background work sees it, until its loop takes it.
 */

/** What waits in the queue now, taken. */
const waiting = <A>(queue: Queue.Dequeue<A>) => Effect.map(Queue.clear(queue), (all) => [...all])

describe('what a loop hears', () => {
  it.effect('waits in each listener’s queue from the step that says it, in the order said, from the moment it listens', () =>
    Effect.gen(function* () {
      const heard = listeners<string>()
      yield* heard.tell('before')
      const first = yield* heard.listen
      const second = yield* heard.listen
      yield* heard.tell('a')
      // In the queue already: nothing had to run to put it there.
      assert.strictEqual(Queue.sizeUnsafe(first), 1)
      yield* heard.tell('b')
      assert.deepStrictEqual(yield* waiting(first), ['a', 'b'])
      assert.deepStrictEqual(yield* waiting(second), ['a', 'b'])
    }).pipe(Effect.scoped),
  )

  it.effect('tells only those listening as it is said, though one it wakes listens anew there and then', () =>
    Effect.gen(function* () {
      const heard = listeners<string>()
      const first = yield* heard.listen
      const later: Array<Queue.Dequeue<string>> = []
      // Woken by what is said, it runs at once, in the step that wakes it, and listens again.
      const woken = yield* Effect.forkChild(
        Effect.andThen(
          Queue.take(first),
          Effect.flatMap(heard.listen, (one) => Effect.sync(() => later.push(one))),
        ),
      )
      yield* Effect.yieldNow
      yield* heard.tell('a')
      yield* Fiber.join(woken)
      assert.deepStrictEqual(yield* waiting(later[0]!), [], 'what woke it came before it listened')
      yield* heard.tell('b')
      assert.deepStrictEqual(yield* waiting(later[0]!), ['b'])
    }).pipe(Effect.scoped),
  )

  it.effect('tells a listener nothing once its scope closes, and stops what takes from its queue', () =>
    Effect.gen(function* () {
      const heard = listeners<string>()
      const scope = yield* Scope.make()
      const gone = yield* heard.listen.pipe(Scope.provide(scope))
      const taking = yield* Effect.forkChild(Queue.take(gone))
      yield* Effect.yieldNow
      yield* Scope.close(scope, Exit.void)
      assert.isTrue(Exit.hasInterrupts(yield* Fiber.await(taking)))
      yield* heard.tell('after')
      assert.strictEqual(Queue.sizeUnsafe(gone), 0)
    }),
  )
})
