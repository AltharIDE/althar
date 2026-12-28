import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

/** A table as it is in the store: its key's columns, and its rows in the order they were made. */
export interface Table {
  readonly key: ReadonlyArray<string>
  readonly rows: ReadonlyArray<Readonly<Record<string, unknown>>>
}

export type Tables = Readonly<Record<string, Table>>

const opened = <A>(profile: string, read: (db: DatabaseSync) => A): A | undefined => {
  const file = join(profile, 'althar.sqlite')
  if (!existsSync(file)) return undefined
  const db = new DatabaseSync(file, { readOnly: true })
  try {
    return read(db)
  } finally {
    db.close()
  }
}

/** What FTS5 names an index's own tables. */
const SHADOWS = ['data', 'idx', 'content', 'docsize', 'config']

/**
 * Every table of a profile's store, but for what SQLite keeps itself and a full-text index's own tables, whose segments
 * follow how its writes were batched: what an index holds is compared by the table it is an index of.
 */
export const readTables = (profile: string): Tables =>
  opened(profile, (db) => {
    const named = db.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").all()
    const virtual = named.filter((one) => /^CREATE VIRTUAL/i.test(String(one.sql))).map((one) => String(one.name))
    const tables = named
      .map((one) => String(one.name))
      .filter((name) => !virtual.some((index) => name === index || SHADOWS.some((shadow) => name === `${index}_${shadow}`)))
    return Object.fromEntries(
      tables.map((name) => {
        const columns = db.prepare(`SELECT name, pk FROM pragma_table_info(?)`).all(name)
        const key = columns.filter((one) => Number(one.pk) > 0).map((one) => String(one.name))
        return [name, { key, rows: db.prepare(`SELECT * FROM "${name}"`).all() }]
      }),
    )
  }) ?? {}

/** An id of the workspace's, as `newId` makes one: what it is of, and 32 hexadecimal digits. */
export const ID = /\b([a-z][a-z0-9]*)_([0-9a-f]{32})\b/g

/** The last of what a store keeps in the order it was made: its feed's place and its record's. */
export interface Places {
  readonly cursor: number
  readonly sequence: number
}

export const placesIn = (profile: string): Places =>
  opened(profile, (db) => {
    const row = db
      .prepare('SELECT (SELECT max(cursor) FROM change_log) AS cursor, (SELECT max(sequence) FROM record_events) AS sequence')
      .get()
    return { cursor: Number(row?.cursor ?? 0), sequence: Number(row?.sequence ?? 0) }
  }) ?? { cursor: 0, sequence: 0 }

/** Every id in a profile's store; none where it has no store yet. */
export const idsIn = (profile: string): ReadonlySet<string> => new Set(JSON.stringify(readTables(profile)).match(ID) ?? [])
