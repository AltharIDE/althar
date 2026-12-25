import type { ProjectId } from '@althar/domain'
import { Database, RowNotFound } from '@althar/persistence-sqlite'
import { takeRefused } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { admitAttempt, moveAttempt, reopenAttempt } from '../../../src/store/records/nodeAttempts'
import { RefuseForbidden } from '../../../src/store/records/records'

/*
 * A node attempt's state is written by store/records/nodeAttempts.ts alone: from wherever
 * the attempt stands, checked against its lifecycle. An edge the lifecycle
 * forbids fails under the tests; a release takes it all the same and says
 * so (docs/plans/refactor.md, 2.3).
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

const logged = () => {
  const lines: Array<Readonly<Record<string, unknown>>> = []
  const logger = Logger.make((options) => lines.push({ ...options.fiber.getRef(References.CurrentLogAnnotations) }))
  return { lines, layer: Logger.layer([logger]) }
}

/** A store of its own for each test, with what it logs kept; an attempt stands in it alone, without its node, run or project. */
const store = (logs: Layer.Layer<never>) => Layer.merge(Database.layer({ filename: ':memory:' }), logs)

const admitted = (n: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `natt_${hex(n)}`
    yield* admitAttempt({
      id,
      projectId: `proj_${hex(1)}` as ProjectId,
      nodeId: `node_${hex(n)}`,
      attemptNumber: 1,
      runAttemptId: `ratt_${hex(1)}`,
      generation: 1,
      input: '{"start":"now"}',
      admittedAt: '2026-11-30T09:00:00.000Z',
    })
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string; holdReason: string | null; revision: number }>`
      SELECT state, hold_reason, revision FROM node_attempts WHERE id = ${id}`
    return found
  })

describe('a node attempt’s state', () => {
  it.effect('starts admitted, at its first revision, under the first controller', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const id = yield* admitted(1)
      const [found] = yield* sql<{ state: string; controllerGeneration: number; input: string; revision: number }>`
        SELECT state, controller_generation, input, revision FROM node_attempts WHERE id = ${id}`
      assert.deepStrictEqual(found, { state: 'admitted', controllerGeneration: 1, input: '{"start":"now"}', revision: 1 })
    }).pipe(Effect.provide(store(Layer.empty))),
  )

  it.effect('moves along its lifecycle with what else changes, and returns its new revision', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* admitted(1)
      assert.strictEqual(yield* moveAttempt(id, { to: 'running', by: 'Runs.started', under: 1 }), 2)
      assert.strictEqual(
        yield* moveAttempt(id, { to: 'held', set: { holdReason: 'usage_limit' }, by: 'runCapacity.holdForLimit', under: 1 }),
        3,
      )
      assert.deepStrictEqual(yield* row(id), { state: 'held', holdReason: 'usage_limit', revision: 3 })
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('waits for its place before it starts, and is admitted again once it has one, along edges its lifecycle draws', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* admitted(1)
      yield* moveAttempt(id, { to: 'held', set: { holdReason: 'machine_busy' }, by: 'Runs.waitForPlace', under: 1 })
      yield* moveAttempt(id, { to: 'admitted', set: { holdReason: null }, by: 'Runs.startPlaced', under: 1 })
      assert.deepStrictEqual(yield* row(id), { state: 'admitted', holdReason: null, revision: 3 })
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect(
    'waits on the person again where a hand-over ended it failed, its end and its node’s taken back, unless it was taken over or its node moved on',
    () => {
      const { lines, layer } = logged()
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const ended = (id: string) =>
          Effect.gen(function* () {
            const [node] = yield* sql<{ nodeId: string }>`SELECT node_id FROM node_attempts WHERE id = ${id}`
            yield* sql`INSERT INTO nodes ${sql.insert({
              id: node?.nodeId ?? '',
              projectId: `proj_${hex(1)}`,
              executionId: `wexe_${id.slice(-32)}`,
              nodeKey: 'review',
              type: 'review',
              addedInRevision: 1,
              state: 'failed',
              createdAt: '2026-11-30T09:00:00.000Z',
            })}`
            yield* moveAttempt(id, { to: 'held', set: { holdReason: 'usage_limit' }, by: 'runCapacity.holdForLimit', under: 1 })
            yield* moveAttempt(id, {
              to: 'failed',
              set: { holdReason: null, endedAt: '2026-11-30T10:00:00.000Z' },
              by: 'runRecovery.carryOn',
              under: 1,
            })
            return node?.nodeId ?? ''
          })
        const nodeOf = (id: string) => Effect.map(sql<{ state: string }>`SELECT state FROM nodes WHERE id = ${id}`, ([node]) => node?.state)
        const endOf = (id: string) =>
          Effect.map(sql<{ endedAt: string | null }>`SELECT ended_at FROM node_attempts WHERE id = ${id}`, ([one]) => one?.endedAt)
        const id = yield* admitted(1)
        const node = yield* ended(id)
        assert.strictEqual(yield* reopenAttempt(id, 'Runs.stuckAsked', 1), 4)
        assert.deepStrictEqual(yield* row(id), { state: 'waiting_attention', holdReason: null, revision: 4 })
        assert.isNull(yield* endOf(id))
        assert.strictEqual(yield* nodeOf(node), 'running')
        // Waiting already, it is no hand-over's to open: left as it is.
        assert.isUndefined(yield* reopenAttempt(id, 'runRecovery.reopenStuck', 1))
        // Another attempt of its node took its place: it stays ended.
        const taken = yield* admitted(2)
        const its = yield* ended(taken)
        yield* sql`UPDATE node_attempts SET node_id = ${its}, attempt_number = 2 WHERE id = ${yield* admitted(3)}`
        assert.isUndefined(yield* reopenAttempt(taken, 'Runs.stuckAsked', 1))
        assert.deepStrictEqual(yield* row(taken), { state: 'failed', holdReason: null, revision: 3 })
        assert.strictEqual(yield* endOf(taken), '2026-11-30T10:00:00.000Z')
        assert.strictEqual(yield* nodeOf(its), 'failed')
        // Its node moved on meanwhile, as a review skipped: it stays ended, and the node where it is.
        const skipped = yield* admitted(4)
        const skippedNode = yield* ended(skipped)
        yield* sql`UPDATE nodes SET state = 'cancelled' WHERE id = ${skippedNode}`
        assert.isUndefined(yield* reopenAttempt(skipped, 'Runs.stuckAsked', 1))
        assert.strictEqual((yield* row(skipped))?.state, 'failed')
        assert.strictEqual(yield* nodeOf(skippedNode), 'cancelled')
        assert.lengthOf(lines, 0)
      }).pipe(Effect.provide(store(layer)))
    },
  )

  it.effect('refuses an edge its lifecycle forbids under the tests, which a release takes and says with whose move it was', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      // No writer takes one; this test's own move stands for one that would.
      const id = yield* admitted(1)
      yield* moveAttempt(id, { to: 'succeeded', by: 'Runs.ended', under: 1 })
      const running = moveAttempt(id, { to: 'running', by: 'nodeAttempts.test', under: 1 })
      const refused = yield* Effect.exit(running)
      assert.isTrue(Exit.isFailure(refused) && Cause.hasDies(refused.cause))
      assert.lengthOf(takeRefused(), 1)
      assert.deepStrictEqual(yield* row(id), { state: 'succeeded', holdReason: null, revision: 2 })
      yield* Effect.provideService(running, RefuseForbidden, false)
      assert.deepStrictEqual(yield* row(id), { state: 'running', holdReason: null, revision: 3 })
      assert.deepStrictEqual(lines, [{ id, from: 'succeeded', to: 'running', by: 'nodeAttempts.test' }])
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('fails as a change did: for an attempt that isn’t there, and where the store refuses what it would be', () =>
    Effect.gen(function* () {
      const missing = yield* Effect.flip(moveAttempt(`natt_${hex(9)}`, { to: 'running', by: 'Runs.started', under: 1 }))
      assert.instanceOf(missing, RowNotFound)
      // Held, an attempt says why; along an edge or off one, the store's check refuses it and nothing changes.
      const id = yield* admitted(1)
      const refused = yield* Effect.flip(moveAttempt(id, { to: 'held', by: 'runCheckouts.holdForCheckout', under: 1 }))
      assert.strictEqual(refused._tag, 'SqlError')
      yield* moveAttempt(id, { to: 'running', by: 'Runs.started', under: 1 })
      assert.strictEqual((yield* Effect.flip(moveAttempt(id, { to: 'held', by: 'runTools.waitForExternal', under: 1 })))._tag, 'SqlError')
      assert.deepStrictEqual(yield* row(id), { state: 'running', holdReason: null, revision: 2 })
    }).pipe(Effect.provide(store(Layer.empty))),
  )
})
