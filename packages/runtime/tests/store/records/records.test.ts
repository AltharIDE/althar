import { nodeAttemptLifecycle } from '@althar/domain'
import { Database } from '@althar/persistence-sqlite'
import { takeRefused } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { contained } from '../../../src/store/instance/failures'
import { ForbiddenMove, make, move, RefuseForbidden } from '../../../src/store/records/records'
import { moveTask } from '../../../src/store/records/taskStates'
import { runtime, task } from '../../support/support'

/*
 * A row's state moves along its lifecycle (store/records/records.ts, `move`): in one
 * statement from where it was expected to stand. An edge its lifecycle
 * forbids fails under the tests, and moves nothing; in a release it is said
 * in the log and made all the same (docs/plans/refactor.md, 2.3). Node
 * attempts stand in for any row: the store's own table, with nothing around
 * them.
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

/** What was logged: each line's words and what it was annotated with. */
const logged = () => {
  const lines: Array<{ readonly message: string; readonly level: string; readonly annotations: Readonly<Record<string, unknown>> }> = []
  const logger = Logger.make((options) =>
    lines.push({
      message: Array.isArray(options.message) ? options.message.join(' ') : String(options.message),
      level: options.logLevel,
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

/** As a release moves rows, where nothing refuses an edge its lifecycle forbids. */
const released = <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.provideService(effect, RefuseForbidden, false)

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

  it.effect('refuses an edge its lifecycle forbids under the tests, as a defect that names it, and moves nothing', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* attempt(1, 'succeeded')
      const exit = yield* Effect.exit(
        move(nodeAttemptLifecycle, 'node_attempts', id, { from: 'succeeded', to: 'running', by: 'Runs.started' }),
      )
      assert.isTrue(Exit.isFailure(exit) && Cause.hasDies(exit.cause))
      const said = String(Cause.squash(Exit.isFailure(exit) ? exit.cause : Cause.empty))
      assert.include(said, 'A node attempt may not move from succeeded to running')
      assert.include(said, 'by Runs.started')
      assert.deepInclude(yield* row(id), { state: 'succeeded', revision: 1 })
      assert.lengthOf(lines, 0)
      // Told to the tests' setup too, which fails a test that made one unless, as here, it takes it.
      assert.deepStrictEqual(takeRefused(), [said.replace(/^ForbiddenMove: /, '').replace(/^Error: /, '')])
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('lets a refused move through a catch that keeps every other failure to itself', () => {
    const { layer } = logged()
    return Effect.gen(function* () {
      const id = yield* attempt(1, 'succeeded')
      const forbidden = move(nodeAttemptLifecycle, 'node_attempts', id, { to: 'running', by: 'Runs.started' })
      const exit = yield* Effect.exit(forbidden.pipe(contained('records.test', () => 'kept')))
      assert.isTrue(Exit.isFailure(exit) && Cause.squash(exit.cause) instanceof ForbiddenMove)
      assert.deepInclude(yield* row(id), { state: 'succeeded', revision: 1 })
      assert.lengthOf(takeRefused(), 1)
      // Any other failure is kept to where it failed, as before.
      assert.strictEqual(yield* Effect.fail('gone').pipe(contained('records.test', () => 'kept')), 'kept')
      assert.strictEqual(yield* Effect.die(new Error('gone')).pipe(contained('records.test', () => 'kept')), 'kept')
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect(
    'in a release, says an edge its lifecycle forbids as an error, from where the row stood and whose move it was, and moves it all the same',
    () => {
      const { lines, layer } = logged()
      return Effect.gen(function* () {
        const id = yield* attempt(1, 'succeeded')
        const revision = yield* move(nodeAttemptLifecycle, 'node_attempts', id, {
          from: 'succeeded',
          to: 'running',
          set: { startedAt: '2026-11-30T09:01:00.000Z' },
          by: 'Runs.started',
        })
        assert.strictEqual(revision, 2)
        assert.deepInclude(yield* row(id), { state: 'running', startedAt: '2026-11-30T09:01:00.000Z', revision: 2 })
        assert.deepStrictEqual(lines, [
          {
            message: 'A node attempt moved along an edge its lifecycle forbids',
            level: 'Error',
            annotations: { id, from: 'succeeded', to: 'running', by: 'Runs.started' },
          },
        ])
      }).pipe(released, Effect.provide(store(layer)))
    },
  )

  it.effect('in a release, says only the edge it took, of the states it may move from', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const admitted = yield* attempt(1, 'admitted')
      const verifying = yield* attempt(2, 'verifying')
      for (const id of [admitted, verifying])
        yield* move(nodeAttemptLifecycle, 'node_attempts', id, { from: ['admitted', 'verifying'], to: 'cancelled', by: 'Tasks.suspend' })
      assert.deepInclude(yield* row(admitted), { state: 'cancelled', revision: 2 })
      assert.deepInclude(yield* row(verifying), { state: 'cancelled', revision: 2 })
      assert.deepStrictEqual(
        lines.map((line) => line.annotations),
        [{ id: verifying, from: 'verifying', to: 'cancelled', by: 'Tasks.suspend' }],
      )
    }).pipe(released, Effect.provide(store(layer)))
  })

  it.effect(
    'moves from wherever it stands where it says no state to move from, staying put is no edge, and in a release nor is a state it doesn’t know',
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
      }).pipe(released, Effect.provide(store(layer)))
    },
  )
})

describe('a row made', () => {
  /** An attempt's columns but its state, alone in the store. */
  const columns = (n: number) => ({
    id: `natt_${hex(n)}`,
    projectId: `proj_${hex(1)}`,
    nodeId: `node_${hex(n)}`,
    attemptNumber: 1,
    runAttemptId: `ratt_${hex(1)}`,
    controllerGeneration: 1,
    admittedAt: '2026-11-30T09:00:00.000Z',
  })

  it.effect(
    'is made in a state its lifecycle starts in, at its first revision; one it doesn’t start in is refused under the tests, and made in a release, said',
    () => {
      const { lines, layer } = logged()
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* sql`PRAGMA foreign_keys = OFF`
        yield* make(nodeAttemptLifecycle, 'node_attempts', { state: 'admitted', columns: columns(1), by: 'records.test' })
        assert.deepInclude(yield* row(`natt_${hex(1)}`), { state: 'admitted', revision: 1 })
        const exit = yield* Effect.exit(
          make(nodeAttemptLifecycle, 'node_attempts', { state: 'running', columns: columns(2), by: 'Runs.admit' }),
        )
        assert.isTrue(Exit.isFailure(exit) && Cause.squash(exit.cause) instanceof ForbiddenMove)
        assert.deepStrictEqual(takeRefused(), ["A node attempt may not be made running, where its lifecycle doesn't start: by Runs.admit"])
        assert.isUndefined(yield* row(`natt_${hex(2)}`))
        assert.lengthOf(lines, 0)
        yield* released(make(nodeAttemptLifecycle, 'node_attempts', { state: 'running', columns: columns(2), by: 'Runs.admit' }))
        assert.deepInclude(yield* row(`natt_${hex(2)}`), { state: 'running', revision: 1 })
        assert.deepStrictEqual(lines, [
          {
            message: "A node attempt was made where its lifecycle doesn't start",
            level: 'Error',
            annotations: { table: 'node_attempts', state: 'running', by: 'Runs.admit' },
          },
        ])
      }).pipe(Effect.provide(store(layer)))
    },
  )
})

describe('a runtime started as a release', () => {
  it.live('never refuses a move its lifecycle forbids, though the tests’ setup says to: it says it and makes it', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      assert.isFalse(yield* RefuseForbidden)
      const { task: created } = yield* task()
      // Nothing moves an open task back to a draft; this test's own move stands for one that would.
      yield* moveTask(created.taskId, { to: 'draft', by: 'records.test' })
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql`SELECT state FROM tasks WHERE id = ${created.taskId}`, [{ state: 'draft' }])
      assert.deepInclude(
        lines.map((line) => line.annotations),
        { id: created.taskId, from: 'open', to: 'draft', by: 'records.test' },
      )
    }).pipe(Effect.provide(Layer.merge(runtime(':memory:', {}, { release: true }), layer)))
  })

  it.live('refuses one where it isn’t a release, as under the tests', () =>
    Effect.gen(function* () {
      assert.isTrue(yield* RefuseForbidden)
      const { task: created } = yield* task()
      const exit = yield* Effect.exit(moveTask(created.taskId, { to: 'draft', by: 'records.test' }))
      assert.isTrue(Exit.isFailure(exit) && Cause.squash(exit.cause) instanceof ForbiddenMove)
      assert.lengthOf(takeRefused(), 1)
    }).pipe(Effect.provide(runtime())),
  )
})
