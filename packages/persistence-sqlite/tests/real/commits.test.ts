import { type ChildProcess, spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { cpus, platform, tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { Ids, newId, now } from '@althar/domain'
import { it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Database from '../../src/database/database'
import { keepWhatChangesAreOf } from '../../src/writes/changeOf'
import { Ledger } from '../../src/writes/ledger'
import { seedRun } from '../fixtures'
import { WebCrypto } from '../support'

/*
 * How fast the store commits, on this computer's own disk, run by hand, never in CI:
 *
 *   cd packages/persistence-sqlite
 *   bun run test:commits                                        # every row below, about three minutes
 *   ALTHAR_COMMITS_OUT=commits.json bun run test:commits        # and its numbers as JSON
 *
 * A small commit is what an agent's tool call writes most: its item's content and revision, and the change feed's row
 * for it (the ledger's `notify`, with what the change is of beside it). Each is timed, one after another, for a few
 * seconds a row, at the runtime's settings (`synchronous = NORMAL`, database.ts) and with a sync on every commit
 * (`FULL`); on a Mac also with `fullfsync`, which makes FULL flush the disk's own cache, as macOS's fsync doesn't;
 * idle, and with every core and the disk busy as the responsiveness run's load makes them (the runtime's
 * tests/real/load.ts `stress`: a process spinning on each core, and two that write 32 MB and sync it, over and over).
 * Then changes are written in groups of 1, 4, 16, 64 and 256 a transaction. Each is timed twice: through SQLite alone
 * (`node:sqlite`, the statements the ledger runs, with a reader open beside the writer as the store keeps one), and
 * through the store's client, the ledger's `notify` and Effect's transaction. Neither is the runtime's own `updateItem`,
 * which also encodes the item's content, reads a tool call's status and records the change (`change()`): the second is
 * near it, not it.
 *
 * Settings, from the environment: `ALTHAR_COMMIT_SECONDS` a row (3), `ALTHAR_COMMIT_BATCHES` (1,4,16,64,256),
 * `ALTHAR_COMMIT_LOADS` (idle,busy), `ALTHAR_COMMIT_WAYS` (sqlite,store), `ALTHAR_STRESS` cores and disk writers (every
 * core, 2).
 */

const setting = (name: string, otherwise: string) => process.env[name] ?? otherwise
const SECONDS = Number(setting('ALTHAR_COMMIT_SECONDS', '3'))
const BATCHES = setting('ALTHAR_COMMIT_BATCHES', '1,4,16,64,256').split(',').map(Number)
const LOADS = setting('ALTHAR_COMMIT_LOADS', 'idle,busy').split(',') as ReadonlyArray<'idle' | 'busy'>
const WAYS = setting('ALTHAR_COMMIT_WAYS', 'sqlite,store').split(',') as ReadonlyArray<'sqlite' | 'store'>
const [CORES = cpus().length, DISKS = 2] = setting('ALTHAR_STRESS', `${cpus().length},2`).split(',').map(Number)
const OUT = setting('ALTHAR_COMMITS_OUT', join(import.meta.dirname, '../../test-results/commits.json'))

/** How each commit is made durable: the runtime's, a sync on every commit, and on a Mac that sync through the disk's cache. */
const MODES = [
  { name: 'NORMAL', pragmas: ['PRAGMA synchronous = NORMAL'] },
  { name: 'FULL', pragmas: ['PRAGMA synchronous = FULL'] },
  ...(platform() === 'darwin'
    ? [{ name: 'FULL, fullfsync', pragmas: ['PRAGMA synchronous = FULL', 'PRAGMA fullfsync = ON', 'PRAGMA checkpoint_fullfsync = ON'] }]
    : []),
] as const

/** An agent's message as an item holds it: a few hundred characters of prose, as JSON. */
const content = (n: number) =>
  JSON.stringify({ text: `The checkout retries once when the payment call fails (${n}). `.repeat(6), streaming: n % 2 === 0 })

/** The load the responsiveness run puts on the computer (the runtime's tests/real/load.ts `stress`), at normal priority. */
const stress = (cores: number, disks: number) => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-stress-'))
  const children: Array<ChildProcess> = []
  const start = (code: string) => children.push(spawn(process.execPath, ['-e', code], { stdio: 'ignore' }))
  for (let index = 0; index < cores; index += 1) start('let x = 0; for (;;) { x = (x * 31 + 7) % 1000003 }')
  for (let index = 0; index < disks; index += 1)
    start(`
      const fs = require('node:fs')
      const file = ${JSON.stringify(join(folder, `disk-${index}`))}
      const chunk = Buffer.alloc(4 * 1024 * 1024, 7)
      for (;;) { const fd = fs.openSync(file, 'w'); for (let i = 0; i < 8; i += 1) fs.writeSync(fd, chunk); fs.fsyncSync(fd); fs.closeSync(fd); fs.rmSync(file) }
    `)
  return {
    stop: () => {
      for (const child of children) child.kill('SIGKILL')
      rmSync(folder, { recursive: true, force: true })
    },
  }
}

const ms = (from: bigint) => Number(process.hrtime.bigint() - from) / 1e6

interface Row {
  readonly way: string
  readonly mode: string
  readonly load: string
  /** Changes a transaction. */
  readonly batch: number
  readonly commits: number
  readonly commitsPerSecond: number
  readonly changesPerSecond: number
  /** Each commit's time, from its first statement to its COMMIT returning, in ms. */
  readonly p50: number
  readonly p99: number
  readonly p999: number
  readonly max: number
}

const row = (way: string, mode: string, load: string, batch: number, times: ReadonlyArray<number>, seconds: number): Row => {
  const sorted = [...times].sort((a, b) => a - b)
  const at = (share: number) => Math.round((sorted[Math.min(sorted.length - 1, Math.floor(share * sorted.length))] ?? 0) * 1000) / 1000
  return {
    way,
    mode,
    load,
    batch,
    commits: sorted.length,
    commitsPerSecond: Math.round(sorted.length / seconds),
    changesPerSecond: Math.round((sorted.length * batch) / seconds),
    p50: at(0.5),
    p99: at(0.99),
    p999: at(0.999),
    max: Math.round((sorted.at(-1) ?? 0) * 1000) / 1000,
  }
}

/** A store made as the runtime makes one, with a task, its thread and one item an agent writes to; and that item. */
const made = (filename: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { projectId, threadId } = yield* seedRun
    const itemId = yield* newId(Ids.threadItem)
    const createdAt = yield* now
    yield* sql`INSERT INTO thread_items ${sql.insert({ id: itemId, projectId, threadId, sequence: 1, kind: 'agent_message', content: content(0), createdAt })}`
    return { filename, projectId, threadId, itemId }
  })

type Made = Effect.Success<ReturnType<typeof made>>

/** Through SQLite alone: the statements the ledger runs for an item's change, in transactions of `batch`, for `seconds`. */
const throughSqlite = (store: Made, pragmas: ReadonlyArray<string>, batch: number, seconds: number) => {
  const db = new DatabaseSync(store.filename)
  // The live writer's settings (database.ts, and the client's WAL and busy wait), then the mode's. It locks the file in
  // the normal way: only migrations hold it exclusively, and the runtime's ownership is a lock on `althar.sqlite.owner`.
  for (const pragma of ['PRAGMA busy_timeout = 5000', 'PRAGMA journal_mode = WAL', 'PRAGMA foreign_keys = ON', ...pragmas]) db.exec(pragma)
  // A reader open beside it, as the store's read lane keeps them (ReadLane): the WAL's index is then shared memory.
  const reader = new DatabaseSync(store.filename, { readOnly: true })
  reader.exec('PRAGMA query_only = ON')
  reader.prepare('SELECT count(*) AS n FROM thread_items').get()
  const update = db.prepare('UPDATE thread_items SET content = ?, revision = revision + 1 WHERE id = ?')
  const feed = db.prepare(`
    INSERT INTO change_log (project_id, aggregate_type, aggregate_id, aggregate_revision, changed_at, checkpoint)
    VALUES (?, 'thread_item', ?, ?, ?, lower(hex(randomblob(16)))) RETURNING cursor`)
  const of = db.prepare(keepWhatChangesAreOf('c.cursor = ?'))
  const times: Array<number> = []
  let n = 0
  const began = process.hrtime.bigint()
  while (ms(began) < seconds * 1000) {
    const one = process.hrtime.bigint()
    db.exec('BEGIN IMMEDIATE')
    for (let index = 0; index < batch; index += 1) {
      n += 1
      update.run(content(n), store.itemId)
      const added = feed.get(store.projectId, store.itemId, n + 1, new Date().toISOString()) as { cursor: number }
      of.run(added.cursor)
    }
    db.exec('COMMIT')
    times.push(ms(one))
  }
  const took = ms(began) / 1000
  reader.close()
  db.exec('PRAGMA wal_checkpoint(TRUNCATE)')
  db.close()
  return { times, seconds: took }
}

/** Through the store as the runtime writes: its client, Effect's transaction and the ledger's `notify`. */
const throughStore = (store: Made, pragmas: ReadonlyArray<string>, batch: number, seconds: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const ledger = yield* Ledger
    for (const pragma of pragmas) yield* sql.unsafe(pragma)
    const times: Array<number> = []
    let n = 0
    const began = process.hrtime.bigint()
    while (ms(began) < seconds * 1000) {
      const one = process.hrtime.bigint()
      yield* sql.withTransaction(
        Effect.gen(function* () {
          for (let index = 0; index < batch; index += 1) {
            n += 1
            yield* sql`UPDATE thread_items SET content = ${content(n)}, revision = revision + 1 WHERE id = ${store.itemId}`
            yield* ledger.notify({
              projectId: store.projectId as never,
              aggregateType: 'thread_item',
              aggregateId: store.itemId,
              aggregateRevision: n + 1,
            })
          }
        }),
      )
      times.push(ms(one))
    }
    const took = ms(began) / 1000
    yield* sql`PRAGMA wal_checkpoint(TRUNCATE)`
    return { times, seconds: took }
  })

const storeLayer = (filename: string) => Ledger.layer.pipe(Layer.provideMerge(Layer.mergeAll(Database.layer({ filename }), WebCrypto)))

const say = (line: string) => void process.stdout.write(`${line}\n`)

const table = (rows: ReadonlyArray<Row>) => {
  const head = ['way', 'mode', 'load', 'batch', 'commits/s', 'changes/s', 'p50 ms', 'p99 ms', 'p99.9 ms', 'max ms']
  const lines = rows.map((one) => [
    one.way,
    one.mode,
    one.load,
    String(one.batch),
    String(one.commitsPerSecond),
    String(one.changesPerSecond),
    String(one.p50),
    String(one.p99),
    String(one.p999),
    String(one.max),
  ])
  const widths = head.map((_, index) => Math.max(head[index]!.length, ...lines.map((line) => line[index]!.length)))
  return [head, ...lines].map((line) => line.map((cell, index) => cell.padEnd(widths[index]!)).join('  ')).join('\n')
}

it.live('commits, at each setting, idle and with the disk busy', () =>
  Effect.gen(function* () {
    const folder = mkdtempSync(join(tmpdir(), 'althar-commits-'))
    const filename = join(folder, 'althar.sqlite')
    const store = yield* Effect.scoped(Effect.provide(made(filename), storeLayer(filename)))
    const rows: Array<Row> = []
    try {
      for (const load of LOADS) {
        const busy = load === 'busy' ? stress(CORES, DISKS) : undefined
        // Its processes take a moment to take the cores and the disk.
        if (busy !== undefined) yield* Effect.sleep('2 seconds')
        try {
          for (const way of WAYS)
            for (const mode of MODES)
              for (const batch of BATCHES) {
                const { times, seconds } =
                  way === 'sqlite'
                    ? throughSqlite(store, mode.pragmas, batch, SECONDS)
                    : yield* Effect.scoped(Effect.provide(throughStore(store, mode.pragmas, batch, SECONDS), storeLayer(filename)))
                const made = row(way, mode.name, load, batch, times, seconds)
                rows.push(made)
                say(JSON.stringify(made))
              }
        } finally {
          busy?.stop()
        }
      }
    } finally {
      rmSync(folder, { recursive: true, force: true })
    }
    say(`\n${table(rows)}\n`)
    mkdirSync(dirname(OUT), { recursive: true })
    writeFileSync(
      OUT,
      JSON.stringify(
        {
          platform: platform(),
          cores: cpus().length,
          node: process.version,
          seconds: SECONDS,
          stress: { cores: CORES, disks: DISKS },
          rows,
        },
        null,
        2,
      ),
    )
    say(`written to ${OUT}`)
  }),
)
