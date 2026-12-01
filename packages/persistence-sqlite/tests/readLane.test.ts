import { linkSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Database from '../src/Database'
import { InMemory } from './support'

/** A store on disk in a folder of its own, its context built for `use`, and the folder removed after. */
const onDisk = <A, E>(use: Effect.Effect<A, E, SqlClient.SqlClient | Database.ReadLane>) => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-store-readers-'))
  return Effect.scoped(
    Effect.flatMap(Layer.build(Database.layer({ filename: join(folder, 'profile.sqlite') })), (context) =>
      Effect.provideContext(use, context),
    ),
  ).pipe(Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))))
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
    onDisk(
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
    onDisk(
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

  it.live('refuse a read once the store is closed, rather than wait for a reader that is gone', () => {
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
      assert.strictEqual((yield* Effect.flip(reader.read(select, 'interactive')))._tag, 'SqlError')
    }).pipe(Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))))
  })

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
})
