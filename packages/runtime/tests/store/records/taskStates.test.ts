import { Database, RowNotFound } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { moveTask, moveTaskFrom } from '../../../src/store/records/taskStates'

/*
 * A task's state is written by store/records/taskStates.ts alone: from wherever the task
 * stands, or only from where its caller read it, checked against its
 * lifecycle; an edge the lifecycle forbids fails under the tests
 * (docs/plans/refactor.md, 2.3).
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

const logged = () => {
  const lines: Array<Readonly<Record<string, unknown>>> = []
  const logger = Logger.make((options) => lines.push({ ...options.fiber.getRef(References.CurrentLogAnnotations) }))
  return { lines, layer: Logger.layer([logger]) }
}

/** A store of its own for each test, with what it logs kept; a task stands in it alone, without its project or who made it. */
const store = (logs: Layer.Layer<never>) => Layer.merge(Database.layer({ filename: ':memory:' }), logs)

const made = (n: number, state: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `task_${hex(n)}`
    yield* sql`INSERT INTO tasks ${sql.insert({
      id,
      projectId: `proj_${hex(1)}`,
      title: 'Fix the login page',
      slug: `fix-the-login-page-${n}`,
      state,
      createdByActorId: `actor_${hex(1)}`,
      createdAt: '2026-11-30T09:00:00.000Z',
    })}`
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string; settledAt: string | null; revision: number }>`
      SELECT state, settled_at, revision FROM tasks WHERE id = ${id}`
    return found
  })

describe('a task’s state', () => {
  it.effect('moves along its lifecycle with what else changes, and returns its new revision', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* made(1, 'draft')
      assert.strictEqual(yield* moveTask(id, { to: 'open', by: 'Runs.run' }), 2)
      assert.strictEqual(yield* moveTask(id, { to: 'done', set: { settledAt: '2026-11-30T10:00:00.000Z' }, by: 'Tasks.markDone' }), 3)
      assert.deepStrictEqual(yield* row(id), { state: 'done', settledAt: '2026-11-30T10:00:00.000Z', revision: 3 })
      // Settled again where it stood, it takes no edge: nothing is said.
      assert.strictEqual(
        yield* moveTask(id, { to: 'done', set: { settledAt: '2026-11-30T11:00:00.000Z' }, by: 'changeShipping.settleIfDone' }),
        4,
      )
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('moves one only from where its caller read it: reopened as a draft since, it is left where it is', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      // Settling a merged task reads where it stands before git's work and moves it after: reopened as a draft between the two,
      // it isn't settled.
      const id = yield* made(1, 'draft')
      const settled = { to: 'done', set: { settledAt: '2026-11-30T10:00:00.000Z' }, by: 'changeShipping.settleIfDone' } as const
      assert.isUndefined(yield* moveTaskFrom(id, { from: 'abandoned', ...settled }))
      assert.deepStrictEqual(yield* row(id), { state: 'draft', settledAt: null, revision: 1 })
      const abandoned = yield* made(2, 'abandoned')
      assert.strictEqual(yield* moveTaskFrom(abandoned, { from: 'abandoned', ...settled }), 2)
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('fails as a change did: for a task that isn’t there, and where the store refuses what it would be', () =>
    Effect.gen(function* () {
      const missing = yield* Effect.flip(moveTask(`task_${hex(9)}`, { to: 'open', by: 'Runs.run' }))
      assert.instanceOf(missing, RowNotFound)
      // Settled, a task says when as a time; along an edge or off one, the store's check refuses another and nothing changes.
      const id = yield* made(1, 'open')
      const refused = yield* Effect.flip(moveTask(id, { to: 'done', set: { settledAt: 'now' }, by: 'Reviews.settle' }))
      assert.strictEqual(refused._tag, 'SqlError')
      const off = yield* Effect.flip(moveTask(id, { to: 'draft', set: { settledAt: 'now' }, by: 'taskStates.test' }))
      assert.strictEqual(off._tag, 'SqlError')
      assert.deepStrictEqual(yield* row(id), { state: 'open', settledAt: null, revision: 1 })
    }).pipe(Effect.provide(store(Layer.empty))),
  )
})
