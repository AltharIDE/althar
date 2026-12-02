import { linkSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { Worker } from 'node:worker_threads'

import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Deferred, Duration, Effect, Fiber, Layer, Logger, References } from 'effect'
import { SqlClient, type SqlError } from 'effect/sql'
import { TestClock } from 'effect/testing'

import * as Database from '../../src/database/database'
import { lane, reader, type Readers } from '../../src/database/readLane'
import { InMemory } from '../support'

/** A store on disk in a folder of its own, its context built for `within`, given its file, and the folder removed after. */
const onDisk = <A, E>(
  within: (filename: string) => Effect.Effect<A, E, SqlClient.SqlClient | Database.ReadLane>,
  options: Omit<Database.DatabaseOptions, 'filename'> = {},
) => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-store-readers-'))
  const filename = join(folder, 'profile.sqlite')
  return Effect.scoped(
    Effect.flatMap(Layer.build(Database.layer({ ...options, filename })), (context) => Effect.provideContext(within(filename), context)),
  ).pipe(Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))))
}

/** What was logged: each line's words and what it was annotated with. */
const logged = () => {
  const lines: Array<{ readonly message: string; readonly annotations: Readonly<Record<string, unknown>> }> = []
  const logger = Logger.make((options) =>
    lines.push({
      message: Array.isArray(options.message) ? options.message.map(String).join(' ') : String(options.message),
      annotations: { ...options.fiber.getRef(References.CurrentLogAnnotations) },
    }),
  )
  return { lines, layer: Logger.layer([logger]) }
}

/** A statement that keeps a reader busy a while: it counts to three million. */
const SLOW = 'WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 3000000) SELECT count(*) AS n FROM c'

/** A lane of the test's own on the store's file, with every worker it starts, closed after `within`. */
const ownLane = <A, E, R>(
  filename: string,
  within: (one: ReturnType<typeof lane>, workers: ReadonlyArray<Worker>) => Effect.Effect<A, E, R>,
) => {
  const workers: Array<Worker> = []
  const readers: Readers = { filename, busyTimeout: 5000, keep: 2000 }
  return Effect.flatMap(Clock.Clock, (clock) => {
    const one = lane('test', readers, clock, (given) => {
      const started = reader(given)
      workers.push(started)
      return started
    })
    return within(one, workers).pipe(Effect.ensuring(Effect.promise(async () => one.close())))
  })
}

describe('the separate read connections', () => {
  it.live('rejects a second database path made by hard-linking an open profile', () => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-store-alias-'))
    const filename = join(folder, 'profile.sqlite')
    const alias = join(folder, 'alias.sqlite')
    return Effect.scoped(
      Effect.gen(function* () {
        yield* Layer.build(Database.layer({ filename }))
        yield* Effect.sync(() => linkSync(filename, alias))
        const refused = yield* Effect.flip(Effect.provide(Effect.void, Database.layer({ filename: alias })))
        assert.strictEqual(refused._tag, 'SqlError')
      }),
    ).pipe(Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))))
  })

  it.live('read committed snapshots during a write, reject writes, and release ownership on close', () => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-store-read-'))
    const filename = join(folder, 'profile.sqlite')
    return Effect.gen(function* () {
      const store = Database.layer({ filename })
      yield* Effect.scoped(
        Effect.gen(function* () {
          const context = yield* Layer.build(store)
          yield* Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const reader = yield* Database.ReadLane
            yield* sql`CREATE TABLE sample (the_value TEXT NOT NULL) STRICT`
            yield* sql`INSERT INTO sample VALUES ('committed')`
            const select = sql<{ theValue: string }>`SELECT the_value FROM sample ORDER BY the_value`
            yield* sql.withTransaction(
              Effect.gen(function* () {
                yield* sql`INSERT INTO sample VALUES ('pending')`
                assert.deepEqual(yield* reader.read(select, 'background'), [{ theValue: 'committed' }])
                assert.deepEqual(yield* reader.read(select, 'interactive'), [{ theValue: 'committed' }])
                assert.lengthOf(yield* select, 2)
              }),
            )
            assert.lengthOf(yield* reader.read(select, 'interactive'), 2)
            assert.isTrue((yield* Effect.exit(reader.read(sql`DELETE FROM sample RETURNING the_value`)))._tag === 'Failure')
            const other = yield* Effect.flip(Effect.provide(Effect.void, Layer.fresh(store)))
            assert.instanceOf(other, Database.DatabaseInUse)
          }).pipe(Effect.provideContext(context))
        }),
      )
      yield* Effect.provide(Effect.void, Layer.fresh(store))
    }).pipe(Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))))
  })

  it.live('take reads past the 32 a lane holds, each when there is room, in the order they came', () =>
    onDisk(() =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const reader = yield* Database.ReadLane
        // Asked at once, a hundred statements fill the lane three times over before its worker answers the first.
        const answered: Array<number> = []
        const read = yield* Effect.forEach(
          Array.from({ length: 100 }, (_, index) => index),
          (index) =>
            Effect.tap(reader.read(sql<{ asked: number }>`SELECT ${index} AS asked`, 'interactive'), () =>
              Effect.sync(() => answered.push(index)),
            ),
          { concurrency: 'unbounded' },
        )
        assert.deepEqual(
          read.map(([row]) => row?.asked),
          Array.from({ length: 100 }, (_, index) => index),
        )
        assert.deepEqual(
          answered,
          Array.from({ length: 100 }, (_, index) => index),
        )
      }),
    ),
  )

  it.live('give a screen’s client what was committed, without waiting for the writer, and a transaction’s statements to the writer', () =>
    onDisk(() =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { client } = yield* Database.ReadLane
        yield* sql`CREATE TABLE sample (the_value TEXT NOT NULL) STRICT`
        yield* sql`INSERT INTO sample VALUES ('committed')`
        const select = client<{ theValue: string }>`SELECT the_value FROM sample ORDER BY the_value`
        // The writer is held by a transaction that wrote and hasn't committed: a read doesn't wait for it, nor see what it wrote.
        const wrote = yield* Deferred.make<void>()
        const commit = yield* Deferred.make<void>()
        const holding = yield* Effect.forkChild(
          sql.withTransaction(
            Effect.gen(function* () {
              yield* sql`INSERT INTO sample VALUES ('pending')`
              yield* Deferred.succeed(wrote, undefined)
              yield* Deferred.await(commit)
            }),
          ),
        )
        yield* Deferred.await(wrote)
        assert.deepEqual(yield* select, [{ theValue: 'committed' }])
        yield* Deferred.succeed(commit, undefined)
        yield* Fiber.join(holding)
        // Once it is committed, the next read has it.
        assert.deepEqual(yield* select, [{ theValue: 'committed' }, { theValue: 'pending' }])
        // In a transaction, the client's statements are the writer's: they see what it wrote, and may write.
        yield* client.withTransaction(
          Effect.gen(function* () {
            yield* client`INSERT INTO sample VALUES ('kept')`
            assert.lengthOf(yield* select, 3)
          }),
        )
        // Outside one, what it reads can't write.
        assert.strictEqual((yield* Effect.flip(client`INSERT INTO sample VALUES ('refused')`))._tag, 'SqlError')
        assert.lengthOf(yield* sql`SELECT the_value FROM sample`, 3)
        // What isn't a plain read is the writer's, as it was.
        const values = [['committed'], ['kept'], ['pending']]
        assert.deepEqual(yield* client`SELECT the_value FROM sample ORDER BY the_value`.values, values)
        assert.deepEqual(yield* client`SELECT the_value FROM sample ORDER BY the_value`.valuesUnprepared, values)
        assert.lengthOf((yield* client`SELECT the_value FROM sample`.raw) as ReadonlyArray<unknown>, 3)
      }),
    ),
  )

  it.live('refuse a read once the store is closed, saying so, rather than wait for a reader that is gone', () => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-store-closed-'))
    return Effect.gen(function* () {
      const [reader, select] = yield* Effect.scoped(
        Effect.flatMap(Layer.build(Database.layer({ filename: join(folder, 'profile.sqlite') })), (context) =>
          Effect.provideContext(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              return [yield* Database.ReadLane, sql`SELECT 1 AS one`] as const
            }),
            context,
          ),
        ),
      )
      // Its lane closed: not busy, as a full lane once said, and nothing waits for room that won't come.
      const refused = yield* Effect.flip(reader.read(select, 'interactive'))
      assert.match(String(refused.reason.cause), /The database reader closed/)
    }).pipe(Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))))
  })

  it.live('let a read be given up while it waits and while it runs, and go on with the next', () =>
    onDisk((filename) =>
      ownLane(filename, (one) =>
        Effect.gen(function* () {
          // A slow statement runs, with as many more sent to the worker behind it as it takes at once, and one past them
          // waits in the lane: that one is given up while it waits, and the slow one while it runs.
          const slow = yield* Effect.forkChild(one.run(SLOW, []))
          yield* Effect.yieldNow
          const sent = yield* Effect.forEach([10, 11, 12, 13, 14, 15, 16], (n) => Effect.forkChild(one.run(`SELECT ${n} AS n`, [])))
          yield* Effect.yieldNow
          const behind = yield* Effect.forkChild(one.run('SELECT 2 AS n', []))
          yield* Effect.yieldNow
          yield* Fiber.interrupt(behind)
          yield* Fiber.interrupt(slow)
          // Those sent are answered with their own rows, and so is the next, once the slow one's late answer has gone nowhere.
          assert.deepEqual(
            yield* Effect.forEach(sent, (fiber) => Effect.map(Fiber.join(fiber), ([row]) => row?.['n'])),
            [10, 11, 12, 13, 14, 15, 16],
          )
          assert.deepEqual(yield* one.run('SELECT 3 AS n', []), [{ n: 3 }])
          assert.deepEqual(yield* one.run('SELECT 4 AS n', []), [{ n: 4 }])
        }),
      ),
    ),
  )

  it.live('fail the reads whose worker stops under them, say so once, and start a new one for the next', () => {
    const { lines, layer } = logged()
    return onDisk((filename) =>
      ownLane(filename, (one, workers) =>
        Effect.gen(function* () {
          const slow = yield* Effect.forkChild(one.run(SLOW, []))
          const behind = yield* Effect.forkChild(one.run('SELECT 2 AS n', []))
          yield* until(
            Effect.sync(() => workers.length),
            (started) => started === 1,
            'the lane to start its worker',
          )
          yield* Effect.promise(() => workers[0]!.terminate())
          const stopped: SqlError.SqlError = yield* Effect.flip(Fiber.join(slow))
          assert.match(String(stopped.reason.cause), /stopped/)
          assert.strictEqual((yield* Effect.flip(Fiber.join(behind)))._tag, 'SqlError')
          assert.deepEqual(yield* one.run('SELECT 1 AS n', []), [{ n: 1 }])
          assert.lengthOf(workers, 2)
          assert.deepEqual(
            lines.filter((line) => line.message.startsWith('A store reader stopped')).map((line) => line.annotations),
            [{ lane: 'test' }],
          )
        }),
      ),
    ).pipe(Effect.provide(layer))
  })

  it.effect('say in the log a read that waited long for room, once in a while', () => {
    const { lines, layer } = logged()
    const waits = () => lines.filter((line) => line.message === 'A read waited for room on a store reader').map((line) => line.annotations)
    return onDisk((filename) =>
      ownLane(filename, (one) =>
        Effect.gen(function* () {
          // The lane full behind a slow statement, a read past it waits for room, a second by the clock, then is answered.
          const pastFull = (adjust: Duration.Input) =>
            Effect.gen(function* () {
              const full = yield* Effect.forEach(
                Array.from({ length: 32 }, (_, index) => (index === 0 ? SLOW : `SELECT ${index} AS n`)),
                (query) => Effect.forkChild(one.run(query, [])),
              )
              yield* Effect.yieldNow
              const past = yield* Effect.forkChild(one.run('SELECT 0 AS n', []))
              yield* Effect.yieldNow
              yield* TestClock.adjust(adjust)
              assert.deepEqual(yield* Fiber.join(past), [{ n: 0 }])
              yield* Effect.forEach(full, Fiber.join, { discard: true })
            })
          yield* pastFull('1 second')
          assert.deepEqual(waits(), [{ lane: 'test', waited_ms: 1000 }])
          // Another a moment after isn't said again; one once a while has passed is.
          yield* pastFull('1 second')
          assert.lengthOf(waits(), 1)
          yield* pastFull('5 seconds')
          assert.deepEqual(waits().at(-1), { lane: 'test', waited_ms: 5000 })
        }),
      ),
    ).pipe(Effect.provide(layer))
  })

  it.live('say where the store stands, alike until something is committed, and wait as long for a lock as the writer', () =>
    onDisk(
      () =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const { version, read } = yield* Database.ReadLane
          yield* sql`CREATE TABLE sample (n INTEGER NOT NULL) STRICT`
          const first = yield* version
          assert.strictEqual(yield* version, first)
          // A write under way doesn't move it, nor does it wait for it; once committed, it moves.
          const wrote = yield* Deferred.make<void>()
          const commit = yield* Deferred.make<void>()
          const holding = yield* Effect.forkChild(
            sql.withTransaction(
              Effect.gen(function* () {
                yield* sql`INSERT INTO sample VALUES (1)`
                yield* Deferred.succeed(wrote, undefined)
                yield* Deferred.await(commit)
              }),
            ),
          )
          yield* Deferred.await(wrote)
          assert.strictEqual(yield* version, first)
          yield* Deferred.succeed(commit, undefined)
          yield* Fiber.join(holding)
          const after = yield* version
          assert.notStrictEqual(after, first)
          // Each lane counts on its own connection: the two are never alike.
          assert.notStrictEqual(yield* Effect.provideService(version, Database.ReadPriority, 'interactive'), after)
          assert.deepEqual(yield* read(sql`PRAGMA busy_timeout`), [{ timeout: 1234 }])
        }),
      { busyTimeout: Duration.millis(1234) },
    ),
  )

  it.effect('read a statement asked for inside a transaction in the transaction, for a store in memory', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { read } = yield* Database.ReadLane
      yield* sql`CREATE TABLE sample (the_value TEXT NOT NULL) STRICT`
      // The transaction holds the writer: a read that waited for it would never end.
      const seen = yield* sql.withTransaction(
        Effect.andThen(sql`INSERT INTO sample VALUES ('pending')`, read(sql<{ theValue: string }>`SELECT the_value FROM sample`)),
      )
      assert.deepEqual(seen, [{ theValue: 'pending' }])
    }).pipe(Effect.provide(InMemory)),
  )

  it.effect('refuse a read from a fiber a transaction left going once it ended, for a store in memory', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { read } = yield* Database.ReadLane
      const ended = yield* Deferred.make<void>()
      // It reads after the transaction it was forked in is over, so it would read on the writer without holding it.
      const late = yield* sql.withTransaction(
        Effect.forkChild(Effect.andThen(Deferred.await(ended), Effect.flip(read(sql`SELECT 1 AS one`)))),
      )
      yield* Deferred.succeed(ended, undefined)
      assert.strictEqual((yield* Fiber.join(late))._tag, 'SqlError')
    }).pipe(Effect.provide(InMemory)),
  )

  it.effect('read on the writer, read-only, for a store in memory', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { client } = yield* Database.ReadLane
      yield* sql`CREATE TABLE sample (the_value TEXT NOT NULL) STRICT`
      yield* sql`INSERT INTO sample VALUES ('committed')`
      assert.deepEqual(yield* client<{ theValue: string }>`SELECT the_value FROM sample`, [{ theValue: 'committed' }])
      // A read that would write fails as it would on a reader, and leaves the writer as it was.
      assert.strictEqual((yield* Effect.flip(client`INSERT INTO sample VALUES ('refused')`))._tag, 'SqlError')
      yield* sql`INSERT INTO sample VALUES ('written')`
      yield* client.withTransaction(client`INSERT INTO sample VALUES ('kept')`)
      assert.lengthOf(yield* sql`SELECT the_value FROM sample`, 3)
    }).pipe(Effect.provide(InMemory)),
  )

  it.effect('read on the writer, read-only, among writes and reads given up, for a store in memory', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { client, read } = yield* Database.ReadLane
      yield* sql`CREATE TABLE sample (n INTEGER NOT NULL) STRICT`
      // Three hundred reads beside three hundred writes, a third of them in transactions: each write is kept, and no read
      // is refused, nor leaves the writer read-only for the writes beside it.
      const counts = Array.from({ length: 300 }, (_, index) =>
        Effect.map(
          index % 2 === 0
            ? client<{ n: number }>`SELECT count(*) AS n FROM sample`
            : read(sql<{ n: number }>`SELECT count(*) AS n FROM sample`),
          ([row]) => row?.n ?? -1,
        ),
      )
      const writes = Array.from({ length: 300 }, (_, index) =>
        Effect.as(
          index % 3 === 0 ? sql.withTransaction(sql`INSERT INTO sample VALUES (${index})`) : sql`INSERT INTO sample VALUES (${index})`,
          0,
        ),
      )
      const counted = yield* Effect.all([...counts, ...writes], { concurrency: 'unbounded' })
      assert.isTrue(counted.every((n) => n >= 0 && n <= 300))
      // Fifty reads given up as they go, each at another point, leave it as it was: it still writes, and reads stay read-only.
      for (let index = 0; index < 50; index += 1) {
        const given = yield* Effect.forkChild(client`SELECT count(*) AS n FROM sample`)
        for (let step = 0; step < index % 5; step += 1) yield* Effect.yieldNow
        yield* Fiber.interrupt(given)
      }
      yield* sql`INSERT INTO sample VALUES (300)`
      assert.deepEqual(yield* sql`SELECT count(*) AS n FROM sample`, [{ n: 301 }])
      assert.strictEqual((yield* Effect.flip(read(sql`INSERT INTO sample VALUES (301)`)))._tag, 'SqlError')
    }).pipe(Effect.provide(InMemory)),
  )
})
