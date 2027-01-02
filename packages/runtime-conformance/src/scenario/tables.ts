import { existsSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'
import { setTimeout } from 'node:timers/promises'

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

/** The id of a table's last row, for a column that names one no call answers with. */
export interface LastOf {
  readonly lastOf: string
}
const isLastOf = (value: object): value is LastOf => 'lastOf' in value

/** A row put into a table of a store: text, numbers and nulls as they are, what is made of others as JSON. */
export interface Put {
  readonly into: string
  readonly row: Readonly<Record<string, unknown>>
}

/** The last row of a table with other values in some of its columns, as `Put` writes them. */
export interface Changed {
  readonly last: string
  readonly set: Readonly<Record<string, unknown>>
}

/** The last row of a table, by what some of its columns say. */
export interface Recorded {
  readonly last: string
  readonly says: Readonly<Record<string, string | number | null>>
}

/**
 * The store turns down every such write of a table, or only those `when` says of, as where Althar stopped just before it, until
 * it takes them again.
 */
export type Refusing = { readonly refuses: 'INSERT' | 'UPDATE'; readonly of: string; readonly when?: string } | { readonly takes: string }

const refusing = (one: Refusing) =>
  'refuses' in one
    ? `CREATE TRIGGER "refused_${one.of}" BEFORE ${one.refuses} ON "${one.of}" ${one.when === undefined ? '' : `WHEN ${one.when} `}BEGIN SELECT RAISE(ABORT, 'Failed to execute statement'); END`
    : `DROP TRIGGER "refused_${one.takes}"`

/**
 * Puts rows into a profile's store, or changes them, beside the runtime that has it, all or none: what an agent, a tool or
 * an earlier Althar would have left there, where no scenario can have one do it on both runtimes yet. Or has it turn writes
 * down (`Refusing`).
 */
export const putBeside = (profile: string, rows: ReadonlyArray<Put | Changed | Refusing>): void => {
  const db = new DatabaseSync(join(profile, 'althar.sqlite'), { timeout: 5_000 })
  try {
    db.exec('BEGIN IMMEDIATE')
    for (const one of rows) {
      if ('refuses' in one || 'takes' in one) {
        db.exec(refusing(one))
        continue
      }
      const row = 'into' in one ? one.row : one.set
      const keys = Object.keys(row)
      const values = Object.values(row).map((value) => {
        if (typeof value !== 'object' || value === null) return value as string | number | null
        if (!isLastOf(value)) return JSON.stringify(value)
        return db.prepare(`SELECT id FROM "${value.lastOf}" ORDER BY rowid DESC LIMIT 1`).get()?.id ?? null
      })
      if ('into' in one)
        db.prepare(`INSERT INTO "${one.into}" (${keys.join(', ')}) VALUES (${keys.map(() => '?').join(', ')})`).run(...values)
      else
        db.prepare(
          `UPDATE "${one.last}" SET ${keys.map((key) => `${key} = ?`).join(', ')} WHERE rowid = (SELECT max(rowid) FROM "${one.last}")`,
        ).run(...values)
    }
    db.exec('COMMIT')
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
    // Neither has a row in a store just made.
    const last = (column: string, table: string) => `(SELECT coalesce(max(${column}), 0) FROM ${table}) AS ${column}`
    const row = db.prepare(`SELECT ${last('cursor', 'change_log')}, ${last('sequence', 'record_events')}`).get() as Record<string, unknown>
    return { cursor: Number(row.cursor), sequence: Number(row.sequence) }
  }) ?? { cursor: 0, sequence: 0 }

/** Whether the last row of a table says all of this. */
export const recorded = (profile: string, { last, says }: Recorded): boolean =>
  opened(profile, (db) => {
    const row = db.prepare(`SELECT * FROM "${last}" ORDER BY rowid DESC LIMIT 1`).get()
    return row !== undefined && Object.entries(says).every(([column, value]) => row[column] === value)
  }) ?? false

/** Every id in a profile's store; none where it has no store yet. */
export const idsIn = (profile: string): ReadonlySet<string> => new Set(JSON.stringify(readTables(profile)).match(ID) ?? [])

/** Each repository of a profile's projects, by its name, as its id: what no call says but by reading its git. */
export const bindingsIn = (profile: string): Readonly<Record<string, string>> =>
  opened(profile, (db) =>
    Object.fromEntries(
      db
        .prepare('SELECT display_name, id FROM repository_bindings')
        .all()
        .map((one) => [String(one.display_name), String(one.id)]),
    ),
  ) ?? {}

/**
 * What a step answers, takes back or speaks to, by its id: the message the person said last, the first thing still asked of
 * them, an agent's change to a setting made or asked for last, its last card of an automation, and the last plan, task and task's thread made. A window has them from the thread it shows, which a runtime may not serve whole yet.
 */
export const lastIn = (profile: string): Readonly<Record<string, string>> =>
  opened(profile, (db) => {
    const one = (sql: string) => db.prepare(sql).get()?.id
    const last = {
      said: one("SELECT id FROM thread_items WHERE kind = 'user_message' ORDER BY rowid DESC LIMIT 1"),
      asked: one("SELECT id FROM attention_requests WHERE state = 'open' ORDER BY rowid LIMIT 1"),
      asking: one('SELECT id FROM attention_requests ORDER BY rowid DESC LIMIT 1'),
      question: one("SELECT id FROM thread_items WHERE kind = 'question' ORDER BY rowid DESC LIMIT 1"),
      setting: one("SELECT id FROM thread_items WHERE kind = 'setting' ORDER BY rowid DESC LIMIT 1"),
      automation: one("SELECT id FROM thread_items WHERE kind = 'automation' ORDER BY rowid DESC LIMIT 1"),
      plan: one('SELECT id FROM task_plans ORDER BY rowid DESC LIMIT 1'),
      task: one('SELECT id FROM tasks ORDER BY rowid DESC LIMIT 1'),
      thread: one("SELECT id FROM threads WHERE kind = 'task' ORDER BY rowid DESC LIMIT 1"),
    }
    return Object.fromEntries(Object.entries(last).filter((kept): kept is [string, string] => typeof kept[1] === 'string'))
  }) ?? {}

/** Whether a profile's search holds all that was written: nothing marked to read again, and what was there before it filled. */
const searchable = (profile: string): boolean =>
  opened(
    profile,
    (db) =>
      db
        .prepare(
          `SELECT 1 FROM sqlite_master WHERE name = 'finder_dirty' AND NOT EXISTS (SELECT 1 FROM finder_dirty)
            AND (SELECT count(*) FROM finder_progress WHERE done = 1) = 5`,
        )
        .get() !== undefined,
  ) ?? true

/**
 * Waits until search holds all that was written. Its index looks at what changed every 300 ms of the computer's own
 * time, asleep between, which is settled: a runtime read sooner is told by how fast its run was. One that never
 * indexes is read as it is, and differs.
 */
export const indexed = async (profile: string): Promise<void> => {
  for (const until = Date.now() + 20_000; Date.now() < until && !searchable(profile);) await setTimeout(50)
}
