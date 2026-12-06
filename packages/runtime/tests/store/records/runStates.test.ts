import { Database, RowNotFound } from '@althar/persistence-sqlite'
import { takeRefused } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { RefuseForbidden } from '../../../src/store/records/records'
import { moveRun } from '../../../src/store/records/runStates'

/*
 * A run's state is written by store/records/runStates.ts alone: from wherever the run
 * stands, checked against its lifecycle. An edge the lifecycle forbids fails
 * under the tests; a release takes it all the same and says so
 * (docs/plans/refactor.md, 2.3).
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

const logged = () => {
  const lines: Array<Readonly<Record<string, unknown>>> = []
  const logger = Logger.make((options) => lines.push({ ...options.fiber.getRef(References.CurrentLogAnnotations) }))
  return { lines, layer: Logger.layer([logger]) }
}

/** A store of its own for each test, with what it logs kept; a run stands in it alone, without its task, plan or project. */
const store = (logs: Layer.Layer<never>) => Layer.merge(Database.layer({ filename: ':memory:' }), logs)

const made = (n: number, state: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `run_${hex(n)}`
    yield* sql`INSERT INTO runs ${sql.insert({
      id,
      projectId: `proj_${hex(1)}`,
      taskId: `task_${hex(1)}`,
      planId: `plan_${hex(n)}`,
      workflowVersionId: `wver_${hex(1)}`,
      policyId: `pol_${hex(1)}`,
      state,
      createdAt: '2026-11-30T09:00:00.000Z',
    })}`
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string; planId: string | null; endedAt: string | null; revision: number }>`
      SELECT state, plan_id, ended_at, revision FROM runs WHERE id = ${id}`
    return found
  })

describe('a run’s state', () => {
  it.effect('moves along its lifecycle with what else changes, and returns its new revision', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* made(1, 'running')
      assert.strictEqual(yield* moveRun(id, { to: 'suspended', by: 'Tasks.suspend' }), 2)
      assert.strictEqual(yield* moveRun(id, { to: 'running', by: 'runRecovery.resume' }), 3)
      assert.strictEqual(
        yield* moveRun(id, { to: 'cancelled', set: { endedAt: '2026-11-30T10:00:00.000Z', planId: null }, by: 'Runs.unstart' }),
        4,
      )
      assert.deepStrictEqual(yield* row(id), { state: 'cancelled', planId: null, endedAt: '2026-11-30T10:00:00.000Z', revision: 4 })
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('refuses an edge its lifecycle forbids under the tests, which a release takes and says with whose move it was', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      // No writer of a run takes one; this test's own move stands for one that would.
      const id = yield* made(1, 'suspended')
      const failed = moveRun(id, { to: 'failed', set: { endedAt: '2026-11-30T10:00:00.000Z' }, by: 'runStates.test' })
      const refused = yield* Effect.exit(failed)
      assert.isTrue(Exit.isFailure(refused) && Cause.hasDies(refused.cause))
      assert.lengthOf(takeRefused(), 1)
      assert.deepStrictEqual(yield* row(id), { state: 'suspended', planId: `plan_${hex(1)}`, endedAt: null, revision: 1 })
      yield* Effect.provideService(failed, RefuseForbidden, false)
      assert.deepStrictEqual(yield* row(id), {
        state: 'failed',
        planId: `plan_${hex(1)}`,
        endedAt: '2026-11-30T10:00:00.000Z',
        revision: 2,
      })
      assert.deepStrictEqual(lines, [{ id, from: 'suspended', to: 'failed', by: 'runStates.test' }])
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('fails as a change did: for a run that isn’t there, and where the store refuses what it would be', () =>
    Effect.gen(function* () {
      const missing = yield* Effect.flip(moveRun(`run_${hex(9)}`, { to: 'cancelled', by: 'Projects.remove' }))
      assert.instanceOf(missing, RowNotFound)
      // Ended, a run says when as a time; along an edge or off one, the store's check refuses another and nothing changes.
      const id = yield* made(1, 'running')
      const refused = yield* Effect.flip(moveRun(id, { to: 'succeeded', set: { endedAt: 'now' }, by: 'Runs.ends' }))
      assert.strictEqual(refused._tag, 'SqlError')
      const off = yield* Effect.flip(moveRun(id, { to: 'admitted', set: { endedAt: 'now' }, by: 'Runs.ends' }))
      assert.strictEqual(off._tag, 'SqlError')
      assert.deepStrictEqual(yield* row(id), { state: 'running', planId: `plan_${hex(1)}`, endedAt: null, revision: 1 })
    }).pipe(Effect.provide(store(Layer.empty))),
  )
})
