import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { vectors } from '@althar/testing/vectors'
import { describe, expect, it } from '@effect/vitest'

import { openWorkerStore } from '../../../packages/runtime/src/api/workerWorkspace/store'

/*
 * The worker ledger's tables as the TypeScript makes them, held where the Rust makes the same
 * (`apps/runtime/crates/workers/tests/ledger.rs`), as either runtime opens a ledger the other made. `ALTHAR_WRITE_VECTORS=1`
 * writes them.
 */

describe('The worker ledger, kept as a vector for the Rust', () => {
  it('has the tables it has', async () => {
    const profile = mkdtempSync(join(tmpdir(), 'althar-ledger-'))
    try {
      const store = await openWorkerStore(profile, `home_${'1'.repeat(32)}`, () => 0)
      store.close()
      const db = new DatabaseSync(join(profile, 'workers', 'ledger.sqlite'))
      const made = db.prepare('SELECT name, sql FROM sqlite_master WHERE sql IS NOT NULL ORDER BY name').all()
      db.close()
      expect(made.length).toBeGreaterThan(15)
      const { vector, kept } = vectors(join(import.meta.dirname, '../crates/workers/tests/vectors/ledger.json'))
      for (const { name, sql } of made) vector(String(name), null, String(sql).replace(/\s+/g, ' '))
      kept()
    } finally {
      rmSync(profile, { recursive: true, force: true })
    }
  })
})
