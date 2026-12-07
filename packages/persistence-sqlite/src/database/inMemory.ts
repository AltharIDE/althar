import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

/*
 * A store in memory is only ever a test's, and a test opens a new one each time. Running every migration to make it
 * took a quarter of a second, more than most of the runtime's tests take besides. So the first store in memory this
 * process migrates is read back as the statements that make it again, and each later one with the store's own
 * migrations is made by running those instead: the same tables, indexes, views and triggers, the same rows, the same
 * migrations recorded as run, in a few milliseconds. One with migrations of a test's own is migrated as ever.
 * `tests/database/inMemory.test.ts` holds the two alike.
 */
let made: ReadonlyArray<string> | undefined

/** The statements that make a store in memory as this process first migrated one, where it has. */
export const madeBefore = (): ReadonlyArray<string> | undefined => made

/** Keeps the statements that make the store as it stands now, for the next store in memory to be made by. */
export const keepMade = Effect.gen(function* () {
  made ??= yield* statementsOf
})

/** Forgets what `keepMade` kept, so the next store in memory is migrated again: for the test that compares the two. */
export const forgetMade = (): void => {
  made = undefined
}

const quoted = (name: string) => `"${name.replaceAll('"', '""')}"`

/**
 * The statements that make the store as it stands: its tables, then their rows, then the indexes, views and triggers
 * over them, so no trigger fires as the rows go in. A virtual table's own tables are made by it, with what it keeps in
 * them, and SQLite's are its own: neither is written here.
 */
export const statementsOf = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const objects = yield* sql<{ readonly type: string; readonly name: string; readonly sql: string }>`
    SELECT type, name, sql FROM sqlite_schema WHERE sql IS NOT NULL AND name NOT LIKE 'sqlite_%' ORDER BY rowid`
  const kinds = yield* sql<{ readonly name: string; readonly type: string }>`SELECT name, type FROM pragma_table_list WHERE schema = 'main'`
  const shadow = new Set(kinds.filter((kind) => kind.type === 'shadow').map((kind) => kind.name))
  const plain = new Set(kinds.filter((kind) => kind.type === 'table').map((kind) => kind.name))
  const own = objects.filter((object) => !shadow.has(object.name))
  const tables = own.filter((object) => object.type === 'table')
  const rows: Array<string> = []
  for (const table of tables.filter((one) => plain.has(one.name))) {
    // Generated columns are left out, as SQLite makes them; table_info doesn't list them.
    const columns = yield* sql<{ readonly name: string }>`SELECT name FROM pragma_table_info(${table.name})`
    const values = columns.map((column) => `quote(${quoted(column.name)})`).join(` || ',' || `)
    const lines = yield* sql.unsafe<{ readonly line: string }>(`SELECT '(' || ${values} || ')' AS line FROM ${quoted(table.name)}`)
    if (lines.length > 0) {
      const names = columns.map((column) => quoted(column.name)).join(', ')
      rows.push(`INSERT INTO ${quoted(table.name)} (${names}) VALUES ${lines.map((row) => row.line).join(', ')}`)
    }
  }
  // AUTOINCREMENT's counters, which may stand past the rows left.
  const counters = kinds.some((kind) => kind.name === 'sqlite_sequence')
    ? yield* sql<{ readonly line: string }>`SELECT '(' || quote(name) || ',' || quote(seq) || ')' AS line FROM sqlite_sequence`
    : []
  if (counters.length > 0) {
    rows.push('DELETE FROM sqlite_sequence', `INSERT INTO sqlite_sequence (name, seq) VALUES ${counters.map((row) => row.line).join(', ')}`)
  }
  const over = (type: string) => own.filter((object) => object.type === type).map((object) => object.sql)
  return [...tables.map((table) => table.sql), ...rows, ...over('index'), ...over('view'), ...over('trigger')]
})
