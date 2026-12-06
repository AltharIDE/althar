import { Database } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, Logger, References } from 'effect'
import { SqlClient } from 'effect/sql'

import { keepSnapshot, snapshotColumns } from '../../../src/store/records/linkSnapshots'

/*
 * What an external link last saw is written by store/records/linkSnapshots.ts alone: its snapshot, and its state beside it, which
 * queries find and compare links by (docs/plans/refactor.md, 2.4).
 */

const hex = (n: number) => n.toString(16).padStart(32, '0')

const logged = () => {
  const lines: Array<Readonly<Record<string, unknown>>> = []
  const logger = Logger.make((options) => lines.push({ ...options.fiber.getRef(References.CurrentLogAnnotations) }))
  return { lines, layer: Logger.layer([logger]) }
}

/** A store of its own for each test, with what it logs kept; a link stands in it alone, without its task. */
const store = (logs: Layer.Layer<never>) => Layer.merge(Database.layer({ filename: ':memory:' }), logs)

const made = (snapshot: object) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`PRAGMA foreign_keys = OFF`
    const id = `xlink_${hex(1)}`
    yield* sql`INSERT INTO external_links ${sql.insert({
      id,
      projectId: `proj_${hex(1)}`,
      taskId: `task_${hex(1)}`,
      product: 'github',
      kind: 'change',
      externalId: '12',
      ref: 'meridian/api#12',
      key: '#12',
      url: 'https://github.test/meridian/api/pull/12',
      ...snapshotColumns(snapshot),
      createdAt: '2026-11-30T09:00:00.000Z',
      updatedAt: '2026-11-30T09:00:00.000Z',
    })}`
    return id
  })

const row = (id: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [found] = yield* sql<{ state: string | null; snapshot: string; listening: number; revision: number }>`
      SELECT state, snapshot, listening, revision FROM external_links WHERE id = ${id}`
    return found === undefined ? undefined : { ...found, snapshot: JSON.parse(found.snapshot) as unknown }
  })

describe('what a link last saw', () => {
  it.effect('is kept with its state beside its snapshot, and what else changes, as it is made and each time it is seen', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* made({ number: 12, state: 'open', draft: true })
      assert.deepStrictEqual(yield* row(id), {
        state: 'open',
        snapshot: { number: 12, state: 'open', draft: true },
        listening: 0,
        revision: 1,
      })
      // One that says no state, as an issue's, keeps none.
      assert.strictEqual(yield* keepSnapshot(id, { snapshot: { number: 12 }, by: 'changeHost.edit' }), 2)
      assert.deepInclude(yield* row(id), { state: null, revision: 2 })
      const seen = { number: 12, state: 'merged', draft: false }
      assert.strictEqual(yield* keepSnapshot(id, { snapshot: seen, set: { listening: 1 }, by: 'changeListening.poll' }), 3)
      assert.deepStrictEqual(yield* row(id), { state: 'merged', snapshot: seen, listening: 1, revision: 3 })
      assert.lengthOf(lines, 0)
    }).pipe(Effect.provide(store(layer)))
  })

  it.effect('says a merged pull request kept as anything else, with whose write it was, and keeps it as it is told', () => {
    const { lines, layer } = logged()
    return Effect.gen(function* () {
      const id = yield* made({ number: 12, state: 'merged' })
      yield* keepSnapshot(id, { snapshot: { number: 12, state: 'merged', title: 'Retry' }, by: 'changeHost.edit' })
      assert.lengthOf(lines, 0)
      yield* keepSnapshot(id, { snapshot: { number: 12, state: 'open' }, by: 'changeHost.markReady' })
      assert.deepInclude(yield* row(id), { state: 'open', revision: 3 })
      assert.deepStrictEqual(lines, [{ link: id, to: 'open', by: 'changeHost.markReady' }])
    }).pipe(Effect.provide(store(layer)))
  })
})
