import { Effect } from 'effect'

import { keptInMemory } from '../kept/inMemory'
import type { Kept } from '../kept/kept'
import type { KeptChanges } from '../store/store'

/*
 * The store kept in memory (kept/inMemory.ts), as a test reads it: how many writes it took, and a write that fails as a
 * client's storage that is full.
 */
export const memoryKept = (): Kept & { readonly writes: () => number; readonly failNext: () => void } => {
  const kept = keptInMemory()
  let writes = 0
  let failing = false
  return {
    read: kept.read,
    write: (changes: KeptChanges) =>
      Effect.suspend(() => {
        if (failing) {
          failing = false
          return Effect.fail('storage full')
        }
        writes += 1
        return kept.write(changes)
      }),
    clear: kept.clear,
    /** How many writes it took. */
    writes: () => writes,
    /** The next write fails, as a client's storage that is full. */
    failNext: () => {
      failing = true
    },
  }
}
