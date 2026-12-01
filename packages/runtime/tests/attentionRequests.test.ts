import { Database, RowNotFound } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { moveAttention } from '../src/attentionRequests'

/*
 * An attention request's state is written by attentionRequests.ts alone:
 * from wherever the call stands, checked against its lifecycle, an edge the
 * lifecycle forbids said in the log and taken all the same, as every writer
 * took it before (docs/plans/refactor.md, 2.3).
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

const logged = () => {
  const lines: Array<Readonly<Record<string, unknown>>> = []
  const logger = Logger.make((options) => lines.push({ ...options.fiber.getRef(References.CurrentLogAnnotations) }))
  return { lines, layer: Logger.layer([logger]) }
}

/** A store of its own for each test, with what it logs kept; a call stands in it alone, without its task, step or project. */
const store = (logs: Layer.Layer<never>) => Layer.merge(Database.layer({ filename: ':memory:' }), logs)

const asked = (n: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `attn_${hex(n)}`
    yield* sql`INSERT INTO attention_requests ${sql.insert({
      id,
      projectId: `proj_${hex(1)}`,
      taskId: `task_${hex(1)}`,
      kind: 'stuck',
      payload: '{"step":"implement"}',
      state: 'open',
      createdAt: '2026-11-30T09:00:00.000Z',
    })}`
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string; answeredAt: string | null; payload: string; revision: number }>`
      SELECT state, answered_at, payload, revision FROM attention_requests WHERE id = ${id}`
    return found
  })

describe('an attention request’s state', () => {
  it.effect('moves along its lifecycle with what else changes, and returns its new revision', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const answered = yield* asked(1)
      assert.strictEqual(
        yield* moveAttention(answered, {
          to: 'answered',
          set: { answeredAt: '2026-11-30T10:00:00.000Z', payload: '{"step":"implement","answer":"tell"}' },
          by: 'runRecovery.answerStuck',
        }),
        2,
      )
      assert.deepStrictEqual(yield* row(answered), {
        state: 'answered',
        answeredAt: '2026-11-30T10:00:00.000Z',
        payload: '{"step":"implement","answer":"tell"}',
        revision: 2,
      })
      const withdrawn = yield* asked(2)
      assert.strictEqual(yield* moveAttention(withdrawn, { to: 'withdrawn', by: 'Tasks.suspend' }), 2)
      assert.strictEqual((yield* row(withdrawn))?.state, 'withdrawn')
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('takes an edge its lifecycle forbids as it always did, and says so with whose move it was', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* asked(1)
      yield* moveAttention(id, { to: 'answered', set: { answeredAt: '2026-11-30T10:00:00.000Z' }, by: 'runRecovery.answerStuck' })
      // Its answer failed to carry on: the call is open again, to answer anew.
      yield* moveAttention(id, { to: 'open', set: { answeredAt: null }, by: 'runRecovery.reopenStuck' })
      yield* moveAttention(id, { to: 'withdrawn', by: 'Runs.unstuck' })
      assert.deepStrictEqual(yield* row(id), { state: 'withdrawn', answeredAt: null, payload: '{"step":"implement"}', revision: 4 })
      assert.deepStrictEqual(lines, [{ id, from: 'answered', to: 'open', by: 'runRecovery.reopenStuck' }])
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('fails as a change did: for a call that isn’t there, and where the store refuses what it would be', () =>
    Effect.gen(function* () {
      const missing = yield* Effect.flip(moveAttention(`attn_${hex(9)}`, { to: 'withdrawn', by: 'reconcile.reconcile' }))
      assert.instanceOf(missing, RowNotFound)
      // Its payload is JSON; along an edge or off one, the store's check refuses other words and nothing changes.
      const id = yield* asked(1)
      const refused = yield* Effect.flip(moveAttention(id, { to: 'withdrawn', set: { payload: 'withdrawn' }, by: 'Questions.withdraw' }))
      assert.strictEqual(refused._tag, 'SqlError')
      // Nothing in the runtime writes `expired` yet: this test's own move stands for one that would.
      yield* moveAttention(id, { to: 'expired', by: 'attentionRequests.test' })
      const off = yield* Effect.flip(moveAttention(id, { to: 'open', set: { payload: 'open' }, by: 'runRecovery.reopenStuck' }))
      assert.strictEqual(off._tag, 'SqlError')
      assert.deepStrictEqual(yield* row(id), { state: 'expired', answeredAt: null, payload: '{"step":"implement"}', revision: 2 })
    }).pipe(Effect.provide(store(Layer.empty))),
  )
})
