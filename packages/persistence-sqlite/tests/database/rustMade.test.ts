import { execFileSync, spawn, spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readdirSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createInterface } from 'node:readline'

import { assert, beforeAll, describe, it } from '@effect/vitest'
import { SqliteClient } from '@effect/sql-sqlite-node'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { startupProfile } from '../../../../apps/desktop/e2e/startupProfile'
import * as Database from '../../src/database/database'
import { statementsOf } from '../../src/database/inMemory'
import { idOf, migrations } from '../../src/migrations'

/*
 * The store both ways: Rust's store (althar-record, apps/runtime/crates/record) opens what this one made, this one
 * opens what Rust's made, and neither opens what the other holds. Its example (examples/record.rs) makes, opens and
 * holds a store, and says what it did as a line of JSON. It is built here, with cargo, unless ALTHAR_RECORD names it
 * built already (vite.rust.config.ts).
 */

const root = new URL('../../../../', import.meta.url).pathname
let example = ''

beforeAll(() => {
  if (process.env['ALTHAR_RECORD'] !== undefined) {
    example = process.env['ALTHAR_RECORD']
    return
  }
  const built = execFileSync(
    'cargo',
    ['build', '--locked', '--quiet', '-p', 'althar-record', '--example', 'record', '--message-format=json'],
    { cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
  )
  for (const line of built.split('\n')) {
    if (!line.startsWith('{')) continue
    const message = JSON.parse(line) as { reason?: string; target?: { name?: string }; executable?: string | null }
    if (message.reason === 'compiler-artifact' && message.target?.name === 'record' && typeof message.executable === 'string')
      example = message.executable
  }
  if (example === '') throw new Error('cargo built no example `record` for althar-record.')
})

interface Said {
  readonly migrated?: ReadonlyArray<number>
  readonly latest?: number
  readonly backup?: string | null
  readonly error?: string
  readonly project?: { readonly id: string; readonly name: string }
}

/** The example run once to its end: how it exited, and the line it said. */
const record = (...args: ReadonlyArray<string>) => {
  const run = spawnSync(example, args, { encoding: 'utf8' })
  const line = run.stdout.trim().split('\n').at(-1) ?? ''
  if (line === '') throw new Error(`record ${args.join(' ')} said nothing: ${run.stderr}`)
  return { code: run.status, said: JSON.parse(line) as Said }
}

const withFolder = <A, E, R>(use: (folder: string) => Effect.Effect<A, E, R>) =>
  Effect.acquireUseRelease(
    Effect.sync(() => mkdtempSync(join(tmpdir(), 'althar-rust-made-'))),
    use,
    (folder) => Effect.sync(() => rmSync(folder, { recursive: true, force: true })),
  )

/** A statement against a store's file, through a plain client: no lock taken, nothing migrated. */
const onFile = <A, E>(filename: string, use: Effect.Effect<A, E, SqlClient.SqlClient>) =>
  Effect.provide(use, Layer.fresh(SqliteClient.layer({ filename })))

/** What makes the store as it stands, with the times migrations were recorded at, which no two stores share, set aside. */
const madeOf = (filename: string) =>
  Effect.map(onFile(filename, statementsOf), (statements) =>
    statements.map((statement) => statement.replaceAll(/'\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}'/g, "'recorded'")),
  )

const recorded = (filename: string) =>
  onFile(
    filename,
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ migration_id: number; name: string }>`SELECT migration_id, name FROM schema_migrations ORDER BY migration_id`,
    ),
  )

describe('a store Rust made', () => {
  it.effect('opens here with nothing to migrate, made as this store makes one', () =>
    withFolder((folder) =>
      Effect.gen(function* () {
        const rust = join(folder, 'rust.sqlite')
        const made = record('make', rust)
        assert.strictEqual(made.code, 0)
        assert.deepStrictEqual(made.said.migrated, migrations.map(idOf))
        assert.deepStrictEqual(made.said.project?.name, 'Made in Rust')

        // Opened here with a folder for copies: nothing is pending, so nothing is copied, and what Rust wrote reads back.
        const backups = join(folder, 'backups')
        mkdirSync(backups)
        const name = yield* Effect.scoped(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const [row] = yield* sql<{ name: string }>`SELECT name FROM projects WHERE id = ${made.said.project?.id ?? ''}`
            return row?.name
          }).pipe(Effect.provide(Layer.fresh(Database.layer({ filename: rust, backups })))),
        )
        assert.strictEqual(name, 'Made in Rust')
        assert.deepStrictEqual(readdirSync(backups), [])
        assert.deepStrictEqual(
          yield* recorded(rust),
          migrations.map((migration) => ({ migration_id: idOf(migration), name: migration.key.slice(5) })),
        )

        // A store each language made, untouched since: the same tables, indexes and triggers, as SQLite keeps their text,
        // and the same rows.
        const rustOpened = join(folder, 'rust-opened.sqlite')
        assert.strictEqual(record('open', rustOpened).code, 0)
        const typescript = join(folder, 'typescript.sqlite')
        yield* Effect.scoped(Layer.build(Layer.fresh(Database.layer({ filename: typescript }))))
        assert.deepStrictEqual(yield* madeOf(rustOpened), yield* madeOf(typescript))
      }),
    ),
  )
})

describe('a store TypeScript made', () => {
  it.effect('opens in Rust with nothing pending: a populated profile, at the newest migration', () =>
    withFolder((folder) =>
      Effect.gen(function* () {
        const profile = yield* Effect.promise(() => startupProfile(folder))
        const filename = join(profile, 'althar.sqlite')
        const backups = join(profile, 'backups')
        mkdirSync(backups)
        const opened = record('open', filename, '--backups', backups)
        assert.strictEqual(opened.code, 0)
        assert.deepStrictEqual(opened.said, { migrated: [], latest: Math.max(...migrations.map(idOf)), backup: null })
        assert.deepStrictEqual(readdirSync(backups), [])
        const [tasks] = yield* onFile(
          filename,
          Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ count: number }>`SELECT count(*) AS count FROM tasks`),
        )
        assert.strictEqual(tasks?.count, 1200)
      }),
    ),
  )
})

describe('a store either holds', () => {
  it.effect('is in use for Rust while TypeScript holds it', () =>
    withFolder((folder) =>
      Effect.gen(function* () {
        const filename = join(folder, 'althar.sqlite')
        yield* Effect.scoped(
          Effect.gen(function* () {
            yield* Layer.build(Layer.fresh(Database.layer({ filename })))
            const refused = record('open', filename)
            assert.deepStrictEqual([refused.code, refused.said.error], [3, 'DatabaseInUse'])
          }),
        )
        assert.strictEqual(record('open', filename).code, 0)
      }),
    ),
  )

  it.effect('is in use here while Rust holds it', () =>
    withFolder((folder) =>
      Effect.gen(function* () {
        const filename = join(folder, 'althar.sqlite')
        const holding = spawn(example, ['hold', filename], { stdio: ['pipe', 'pipe', 'inherit'] })
        const exited = new Promise<number | null>((resolve) => holding.on('exit', resolve))
        const [line] = yield* Effect.promise(() =>
          createInterface({ input: holding.stdout })
            [Symbol.asyncIterator]()
            .next()
            .then((next) => [next.value as string]),
        )
        assert.strictEqual((JSON.parse(line ?? '{}') as { held?: boolean }).held, true)

        const refused = yield* Effect.flip(Effect.scoped(Layer.build(Layer.fresh(Database.layer({ filename })))))
        assert.instanceOf(refused, Database.DatabaseInUse)

        holding.stdin.end()
        assert.strictEqual(yield* Effect.promise(() => exited), 0)
        yield* Effect.scoped(Layer.build(Layer.fresh(Database.layer({ filename }))))
      }),
    ),
  )
})
