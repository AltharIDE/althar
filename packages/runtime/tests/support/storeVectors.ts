import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { Database, Ledger } from '@althar/persistence-sqlite'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { backgroundLayer } from '../../src/kit/background/background'
import { Artifacts } from '../../src/store/artifacts/artifacts'
import { RuntimeConfig, WebCrypto } from '../../src/store/instance/config'

/*
 * What vectors over a store share: the TypeScript and the Rust each make a new store, put the same rows in it, do the same,
 * and read the same back (apps/runtime/crates/store/tests/support). A vector's `seed` is the SQL that makes the rows, and
 * its rows are read by the SQL in `reads`, each row a list of its columns, so neither side names them its own way. Ids made
 * meanwhile are said by their kind and the order they are first read in, and the case's folder as `$FOLDER`.
 */

/** When every case starts, on a clock only the case moves. */
export const STARTS = Date.parse('2026-11-02T09:00:00.000Z')
export const at = (seconds = 0) => new Date(STARTS + seconds * 1000).toISOString()

/** An id a seed gives: `thr_00…01`. */
export const idOf = (prefix: string, n: number) => `${prefix}_${n.toString(16).padStart(32, '0')}`

export const PROJECT = idOf('proj', 1)
export const PERSON = idOf('act', 1)
export const SYSTEM = idOf('act', 2)
export const DEVICE = idOf('dev', 1)
export const TASK = idOf('task', 1)
/** The coordinator's thread, the task's, and the session of its lead. */
export const COORDINATOR = idOf('thr', 1)
export const THREAD = idOf('thr', 2)
export const SESSION = idOf('sess', 1)
export const TURN = idOf('turn', 1)

const quoted = (value: string | number | null) =>
  value === null ? 'NULL' : typeof value === 'number' ? String(value) : `'${value.replaceAll("'", "''")}'`

/** The SQL that makes a row. */
export const row = (table: string, columns: Readonly<Record<string, string | number | null>>) =>
  `INSERT INTO ${table} (${Object.keys(columns).join(', ')}) VALUES (${Object.values(columns).map(quoted).join(', ')})`

/** A project with its coordinator's thread, and a task with its thread, its lead's session and a turn of it. */
export const BASE: ReadonlyArray<string> = [
  row('devices', { id: DEVICE, name: 'Mac', created_at: at(-60) }),
  row('actors', { id: PERSON, kind: 'person', display_name: 'You', created_at: at(-60) }),
  row('actors', { id: SYSTEM, kind: 'system', display_name: 'Althar', created_at: at(-60) }),
  row('projects', { id: PROJECT, name: 'Checkout', slug: 'checkout', created_by_actor_id: PERSON, created_at: at(-60) }),
  row('tasks', {
    id: TASK,
    project_id: PROJECT,
    title: 'Fix the total',
    slug: 'fix-the-total',
    state: 'open',
    created_by_actor_id: PERSON,
    created_at: at(-50),
  }),
  row('threads', { id: COORDINATOR, project_id: PROJECT, kind: 'coordinator', owner_actor_id: PERSON, created_at: at(-60) }),
  row('threads', { id: THREAD, project_id: PROJECT, kind: 'task', task_id: TASK, created_at: at(-50) }),
  row('provider_sessions', {
    id: SESSION,
    project_id: PROJECT,
    thread_id: THREAD,
    agent_id: 'codex',
    state: 'ready',
    started_at: at(-40),
  }),
]

/** An item of the task's thread, as a store has it. */
export const itemRow = (n: number, kind: string, content: unknown, more: Readonly<Record<string, string | number | null>> = {}) =>
  row('thread_items', {
    id: idOf('item', n),
    project_id: PROJECT,
    thread_id: THREAD,
    sequence: n,
    kind,
    content: typeof content === 'string' ? content : JSON.stringify(content),
    created_at: at(n - 40),
    ...more,
  })

/** What a store holds, by a name each. */
export const READS = {
  items: `SELECT id, thread_id, sequence, kind, tool_call_id, content, subject_id, step, revision, created_at
    FROM thread_items ORDER BY thread_id, sequence, id`,
  feed: 'SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY cursor',
  artifacts: 'SELECT id, sha256, size, media_type, kind, sensitivity FROM artifacts ORDER BY rowid',
  links: 'SELECT artifact_id, subject_type, subject_id, role FROM artifact_links ORDER BY rowid',
} as const

/**
 * A vector's input as its case has it: the case's folder for `$FOLDER`, and `‹words×n›`, which a vector says long words by,
 * for the words n times.
 */
export const placed = <A>(value: A, folder = '$FOLDER'): A =>
  JSON.parse(
    JSON.stringify(value)
      .replaceAll('$FOLDER', JSON.stringify(folder).slice(1, -1))
      .replace(/‹([^×›]*)×(\d+)›/g, (_, words: string, times: string) => words.repeat(Number(times))),
  ) as A

/** Words with each id made meanwhile said by its kind and the order it is first said in, and the case's folder by name. */
export const said = (words: string, folder: string) => {
  const made = new Map<string, string>()
  const counts = new Map<string, number>()
  return words
    .replaceAll(JSON.stringify(folder).slice(1, -1), '$FOLDER')
    .replace(/\b([a-z]+)_(?!0{16})[0-9a-f]{32}\b/g, (id: string, prefix: string) => {
      const known = made.get(id)
      if (known !== undefined) return known
      const count = (counts.get(prefix) ?? 0) + 1
      counts.set(prefix, count)
      made.set(id, `${prefix}#${count}`)
      return `${prefix}#${count}`
    })
}

/** What each of `reads` gives, as rows of columns. */
export const readRows = (reads: Readonly<Record<string, string>>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows: Record<string, unknown> = {}
    for (const [name, query] of Object.entries(reads)) rows[name] = yield* sql.unsafe(query).values
    return rows
  })

/**
 * Runs `work` over a new store with the rows `seed` makes and a folder with `files`, by their paths in it and their bytes in
 * base64; what it gives, as JSON, with ids and the folder said as above.
 */
export const overStore = <A, E, R>(
  input: { readonly seed: ReadonlyArray<string>; readonly files?: Readonly<Record<string, string>> },
  work: (folder: string) => Effect.Effect<A, E, R>,
) =>
  Effect.gen(function* () {
    const root = yield* Effect.acquireRelease(
      Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-store-vectors-'))),
      (made) => Effect.sync(() => rmSync(made, { recursive: true, force: true })),
    )
    const folder = join(root, 'work')
    mkdirSync(folder)
    for (const [path, bytes] of Object.entries(input.files ?? {})) {
      mkdirSync(dirname(join(folder, path)), { recursive: true })
      writeFileSync(join(folder, path), Buffer.from(bytes, 'base64'))
    }
    const store = Layer.mergeAll(Ledger.layer, Artifacts.layer).pipe(
      Layer.provideMerge(Database.layer({ filename: ':memory:' })),
      Layer.provideMerge(WebCrypto),
      Layer.provideMerge(backgroundLayer),
      Layer.provideMerge(
        Layer.succeed(RuntimeConfig, {
          worktreeRoot: root,
          appVersion: 'test',
          deviceName: 'Mac',
          artifactsRoot: join(root, 'artifacts'),
        }),
      ),
    )
    const done = yield* Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* TestClock.setTime(STARTS)
      // A seed gives only the rows its case is about, not every row they stand on.
      yield* sql.unsafe('PRAGMA foreign_keys = OFF')
      for (const statement of input.seed) yield* sql.unsafe(statement)
      yield* sql.unsafe('PRAGMA foreign_keys = ON')
      return yield* work(folder)
    }).pipe(Effect.provide(store))
    return JSON.parse(said(JSON.stringify(done), folder)) as A
  }).pipe(Effect.scoped)
