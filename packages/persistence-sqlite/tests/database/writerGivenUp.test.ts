import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer, Scheduler } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Database from '../../src/database/database'
import { InMemory } from '../support'

/*
 * The store's one writer, waited for by a fiber given up just as it takes it. Before Effect 4.1 the SQLite client took
 * the writer's connection in a lease that let an interrupt land between taking it and saying how to give it back, where
 * the fiber yields to the scheduler there: the connection was then kept for good, and every write after waited for ever,
 * as the runtime's tests hung closing. Each test gives up a wait for the writer at every point it can, the fiber yielding
 * after so few steps that one lands in that gap, and holds that the writer is free after each.
 */

/** More turns of the scheduler than a fiber forked takes to reach the writer. */
const turns = (count: number) => Effect.forEach(Array.from({ length: count }), () => Effect.yieldNow, { discard: true })

/** Where a wait for the writer given up left it taken, if one did: each point, until one does. */
const leftTaken = <E, R>(taking: (sql: SqlClient.SqlClient) => Effect.Effect<unknown, E, R>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    for (const steps of [2, 3, 4, 5, 6])
      for (let after = 0; after < 20; after += 1) {
        const gate = yield* Deferred.make<void>()
        const held = yield* Effect.forkChild(sql.withTransaction(Deferred.await(gate)))
        yield* turns(4)
        // It waits for the writer, yielding to the scheduler every few steps.
        const waiting = yield* Effect.forkChild(taking(sql).pipe(Effect.provideService(Scheduler.MaxOpsBeforeYield, steps)))
        yield* turns(4)
        yield* Deferred.succeed(gate, undefined)
        yield* turns(after)
        yield* Fiber.interrupt(waiting)
        yield* Fiber.join(held)
        // Once nothing holds it, a statement goes through.
        const next = yield* Effect.forkChild(sql`SELECT 1 AS one`)
        yield* turns(50)
        if (next.pollUnsafe() === undefined) {
          yield* Fiber.interrupt(next)
          return `given up ${after} turns after it was let go, yielding every ${steps} steps`
        }
      }
    return undefined
  })

describe('the store’s writer, waited for and given up', () => {
  it.effect('is free after a read given up as it took it', () =>
    Effect.gen(function* () {
      const lane = yield* Database.ReadLane
      assert.isUndefined(yield* leftTaken((sql) => lane.read(sql`SELECT 1 AS one`)))
    }).pipe(Effect.provide(Layer.fresh(InMemory))),
  )

  it.effect('is free after a transaction given up as it took it', () =>
    Effect.gen(function* () {
      assert.isUndefined(yield* leftTaken((sql) => sql.withTransaction(sql`SELECT 1 AS one`)))
    }).pipe(Effect.provide(Layer.fresh(InMemory))),
  )
})
