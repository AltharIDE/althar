import { SqliteClient } from '@effect/sql-sqlite-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { camelToSnake, snakeToCamel } from 'effect/String'

import * as Database from '../../src/database/database'
import { forgetMade, madeBefore, statementsOf } from '../../src/database/inMemory'
import { migrations } from '../../src/migrations'

const quoted = (name: string) => `"${name.replaceAll('"', '""')}"`

/**
 * Everything a store holds that a test could read: each object's definition, each table's columns and every row, SQLite's
 * own and virtual tables' included, but the schema's, whose pages are wherever each store put them.
 */
const whole = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const objects = yield* sql<{ readonly type: string; readonly name: string; readonly tblName: string; readonly sql: string | null }>`
    SELECT type, name, tbl_name, sql FROM sqlite_schema ORDER BY type, name`
  const tables = yield* sql<{ readonly name: string; readonly type: string }>`
    SELECT name, type FROM pragma_table_list WHERE schema = 'main' AND type IN ('table', 'shadow') AND name != 'sqlite_schema' ORDER BY name`
  const held: Record<string, { columns: ReadonlyArray<unknown>; rows: ReadonlyArray<string> }> = {}
  for (const table of tables) {
    const columns = yield* sql`SELECT * FROM pragma_table_xinfo(${table.name})`
    const names = yield* sql<{ readonly name: string }>`SELECT name FROM pragma_table_xinfo(${table.name})`
    const values = names.map((column) => `quote(${quoted(column.name)})`).join(` || ',' || `)
    const rows = yield* sql.unsafe<{ readonly line: string }>(`SELECT ${values} AS line FROM ${quoted(table.name)}`)
    held[table.name] = { columns, rows: rows.map((row) => row.line).toSorted() }
  }
  const [version] = yield* sql<{ readonly userVersion: number }>`PRAGMA user_version`
  const [keys] = yield* sql<{ readonly foreignKeys: number }>`PRAGMA foreign_keys`
  return { objects, held, version, keys }
})

const opened = Effect.provide(whole, Layer.fresh(Database.layer({ filename: ':memory:' })))

describe('a store in memory', () => {
  it.effect('is made as the first one this process migrated was, after it: the same objects, columns, rows and migrations run', () =>
    Effect.gen(function* () {
      forgetMade()
      const migrated = yield* opened
      assert.isDefined(madeBefore(), 'the first store in memory keeps what makes it')
      const made = yield* opened
      assert.deepStrictEqual(made, migrated)
      const recorded = made.held.schema_migrations?.rows ?? []
      assert.strictEqual(recorded.length, migrations.length, 'every migration recorded as run')
      // The schema has tables in each of SQLite's kinds that the copy treats apart: a virtual table and its own.
      assert.isTrue(made.objects.some((object) => object.sql?.startsWith('CREATE VIRTUAL TABLE') === true))
    }),
  )

  it.effect('with migrations of a test’s own is migrated as ever, and runs them', () =>
    Effect.gen(function* () {
      yield* opened
      const extra = { key: '9998_only_here', statements: ['CREATE TABLE only_here (id INTEGER PRIMARY KEY)'] }
      const own = yield* Effect.provide(whole, Layer.fresh(Database.layer({ filename: ':memory:', migrations: [...migrations, extra] })))
      assert.property(own.held, 'only_here')
      // What a store of the store's own is made by doesn't take it in.
      assert.notProperty((yield* opened).held, 'only_here')
    }),
  )

  it.effect('carries what an AUTOINCREMENT counter stands at past the rows left', () =>
    Effect.gen(function* () {
      const counted = {
        key: '9997_counted',
        statements: [
          'CREATE TABLE counted (id INTEGER PRIMARY KEY AUTOINCREMENT, what TEXT NOT NULL)',
          "INSERT INTO counted (what) VALUES ('first'), ('second'), ('third')",
          'DELETE FROM counted WHERE id > 1',
        ],
      }
      const { held, statements } = yield* Effect.provide(
        Effect.all({ held: whole, statements: statementsOf }),
        Layer.fresh(Database.layer({ filename: ':memory:', migrations: [...migrations, counted] })),
      )
      // Made again on a bare connection, by those statements alone.
      const again = yield* Effect.provide(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          assert.deepStrictEqual(yield* statementsOf, [], 'an empty store is made by nothing')
          for (const statement of statements) yield* sql.unsafe(statement)
          yield* sql`INSERT INTO counted (what) VALUES ('fourth')`
          const [next] = yield* sql<{ readonly id: number }>`SELECT max(id) AS id FROM counted`
          yield* sql`DELETE FROM counted WHERE what = 'fourth'`
          yield* sql`UPDATE sqlite_sequence SET seq = 3 WHERE name = 'counted'`
          return { remade: yield* whole, next: next?.id }
        }),
        Layer.fresh(SqliteClient.layer({ filename: ':memory:', transformQueryNames: camelToSnake, transformResultNames: snakeToCamel })),
      )
      assert.strictEqual(again.next, 4, 'the counter goes on from where it stood, not from the row left')
      assert.deepStrictEqual(again.remade.objects, held.objects)
      assert.deepStrictEqual(again.remade.held, held.held)
    }),
  )
})
