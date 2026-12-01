import { nodeAttemptLifecycle } from '@althar/domain'
import { Database } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { move } from '../src/records'

/*
 * A row's state moves along its lifecycle (records.ts, `move`): in one
 * statement from where it was expected to stand, and an edge its lifecycle
 * forbids said in the log and made all the same, for a release before such
 * moves are refused (docs/plans/refactor.md, 2.3). Node attempts stand in
 * for any row: the store's own table, with nothing around them.
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

/** What was logged: each line's words and what it was annotated with. */
const logged = () => {
  const lines: Array<{ readonly message: string; readonly annotations: Readonly<Record<string, unknown>> }> = []
  const logger = Logger.make((options) =>
    lines.push({
      message: Array.isArray(options.message) ? options.message.join(' ') : String(options.message),
      annotations: { ...options.fiber.getRef(References.CurrentLogAnnotations) },
    }),
  )
  return { lines, layer: Logger.layer([logger]) }
}

/** An attempt standing in `state`, alone in the store: its node, run and project aren't there. */
const attempt = (n: number, state: string, holdReason: string | null = null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `natt_${hex(n)}`
    yield* sql`INSERT INTO node_attempts ${sql.insert({
      id,
      projectId: `proj_${hex(1)}`,
      nodeId: `node_${hex(n)}`,
      attemptNumber: 1,
      runAttemptId: `ratt_${hex(1)}`,
      controllerGeneration: 1,
      state,
      holdReason,
      admittedAt: '2026-11-30T09:00:00.000Z',
    })}`
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string; holdReason: string | null; startedAt: string | null; revision: number }>`
      SELECT state, hold_reason, started_at, revision FROM node_attempts WHERE id = ${id}`
    return found
  })

/** A store of its own for each test, with what it logs kept. */
const store = (logs: Layer.Layer<never>) => Layer.merge(Database.layer({ filename: ':memory:' }), logs)

describe('a move of a row’s state', () => {
  it.effect('moves it from where it stands along an edge, with what else changes and its next revision, and says nothing', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* attempt(1, 'admitted')
      const revision = yield* move(nodeAttemptLifecycle, 'node_attempts', id, {
        from: 'admitted',
        to: 'running',
        set: { startedAt: '2026-11-30T09:01:00.000Z' },
        by: 'records.test',
      })
      assert.strictEqual(revision, 2)
      assert.deepStrictEqual(yield* row(id), { state: 'running', holdReason: null, startedAt: '2026-11-30T09:01:00.000Z', revision: 2 })
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('leaves a row that stands elsewhere as it is, so of two moves from one state only one is made', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* attempt(1, 'admitted')
      const first = yield* move(nodeAttemptLifecycle, 'node_attempts', id, { from: 'admitted', to: 'running', by: 'records.test' })
      const second = yield* move(nodeAttemptLifecycle, 'node_attempts', id, { from: 'admitted', to: 'cancelled', by: 'records.test' })
      assert.strictEqual(first, 2)
      assert.isUndefined(second)
      assert.deepInclude(yield* row(id), { state: 'running', revision: 2 })
      // Nor is one moved from a state it no longer stands in along an edge the lifecycle forbids.
      const ended = yield* attempt(2, 'succeeded')
      assert.isUndefined(
        yield* move(nodeAttemptLifecycle, 'node_attempts', ended, { from: ['held', 'running'], to: 'admitted', by: 'records.test' }),
      )
      assert.deepInclude(yield* row(ended), { state: 'succeeded', revision: 1 })
      assert.isUndefined(yield* move(nodeAttemptLifecycle, 'node_attempts', `natt_${hex(9)}`, { to: 'running', by: 'records.test' }))
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('says an edge its lifecycle forbids, from where the row stood and whose move it was, and moves it all the same', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* attempt(1, 'held', 'machine_busy')
      const revision = yield* move(nodeAttemptLifecycle, 'node_attempts', id, {
        from: 'held',
        to: 'admitted',
        set: { holdReason: null },
        by: 'Runs.startPlaced',
      })
      assert.strictEqual(revision, 2)
      assert.deepInclude(yield* row(id), { state: 'admitted', holdReason: null, revision: 2 })
      assert.deepStrictEqual(lines, [
        {
          message: 'A node attempt moved along an edge its lifecycle forbids',
          annotations: { id, from: 'held', to: 'admitted', by: 'Runs.startPlaced' },
        },
      ])
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('says only the edge it took, of the states it may move from', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const admitted = yield* attempt(1, 'admitted')
      const running = yield* attempt(2, 'running')
      for (const id of [admitted, running])
        yield* move(nodeAttemptLifecycle, 'node_attempts', id, { from: ['admitted', 'running'], to: 'cancelled', by: 'Tasks.suspend' })
      assert.deepInclude(yield* row(admitted), { state: 'cancelled', revision: 2 })
      assert.deepInclude(yield* row(running), { state: 'cancelled', revision: 2 })
      assert.deepStrictEqual(
        lines.map((line) => line.annotations),
        [{ id: running, from: 'running', to: 'cancelled', by: 'Tasks.suspend' }],
      )
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect(
    'moves from wherever it stands where it says no state to move from, staying put is no edge, and nor is a state it doesn’t know',
    () => {
      const { lines, layer } = logged()
      return Effect.gen(function* () {
        const running = yield* attempt(1, 'running')
        assert.strictEqual(
          yield* move(nodeAttemptLifecycle, 'node_attempts', running, {
            to: 'running',
            set: { startedAt: '2026-11-30T09:02:00.000Z' },
            by: 'Runs.started',
          }),
          2,
        )
        assert.lengthOf(lines, 0)
        // A word a newer release may write is no state the lifecycle draws an edge from.
        const unknown = yield* attempt(2, 'paused')
        assert.strictEqual(yield* move(nodeAttemptLifecycle, 'node_attempts', unknown, { to: 'cancelled', by: 'Projects.remove' }), 2)
        assert.deepInclude(yield* row(unknown), { state: 'cancelled' })
        assert.deepStrictEqual(
          lines.map((line) => line.annotations),
          [{ id: unknown, from: 'paused', to: 'cancelled', by: 'Projects.remove' }],
        )
      }).pipe(Effect.provide(store(layer)))
    },
  )
})
