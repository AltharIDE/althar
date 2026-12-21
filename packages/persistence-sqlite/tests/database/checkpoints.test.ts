import { mkdtempSync, rmSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { until } from '@althar/testing/effect'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import * as Database from '../../src/database/database'

/** A store on disk in a folder of its own, checkpointed as `told` hears, its folder removed after. */
const onDisk = <A, E>(
  within: (
    filename: string,
    said: ReadonlyArray<{ readonly log: number; readonly checkpointed: number }>,
  ) => Effect.Effect<A, E, SqlClient.SqlClient>,
) => {
  const folder = mkdtempSync(join(tmpdir(), 'althar-store-checkpoints-'))
  const filename = join(folder, 'profile.sqlite')
  const said: Array<{ readonly log: number; readonly checkpointed: number }> = []
  const layer = Database.layer({ filename, checkpoints: { every: 20, told: (one) => said.push(one) } })
  return Effect.scoped(Effect.flatMap(Layer.build(layer), (context) => Effect.provideContext(within(filename, said), context))).pipe(
    Effect.ensuring(Effect.sync(() => rmSync(folder, { recursive: true, force: true }))),
  )
}

describe('the store’s checkpoints', () => {
  it.live('are never a commit’s: a worker copies the WAL back into the file, off the thread that answers the person', () =>
    onDisk((filename, said) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [setting] = yield* sql<{ walAutocheckpoint: number }>`PRAGMA wal_autocheckpoint`
        assert.strictEqual(setting?.walAutocheckpoint, 0)
        yield* sql`CREATE TABLE written (body TEXT NOT NULL) STRICT`
        const before = statSync(filename).size
        // Past the thousand pages at which a commit would have checkpointed itself, one commit at a time.
        const body = 'x'.repeat(16_000)
        for (let index = 0; index < 400; index += 1) yield* sql`INSERT INTO written (body) VALUES (${body})`
        // The worker copied it all back: the file holds it, and nothing in the WAL is left to copy.
        yield* until(
          Effect.sync(() => said.at(-1)),
          (last) => last !== undefined && last.log > 0 && last.checkpointed === last.log && statSync(filename).size > before + 400 * 16_000,
          'the WAL copied back into the store',
        )
        const [{ n } = { n: 0 }] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM written`
        assert.strictEqual(n, 400)
      }),
    ),
  )
})
