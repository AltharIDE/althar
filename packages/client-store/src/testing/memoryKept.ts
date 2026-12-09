import { collectionName } from '@althar/contracts'
import { Effect } from 'effect'

import type { Kept } from '../kept/kept'
import { keyOf } from '../store/objects'
import type { KeptChanges, KeptCollection, KeptEntry, KeptState } from '../store/store'

/*
 * The store kept in memory, for as long as it lives: the same across stores made from it, as a client's storage is
 * across runs. Each write puts what changed in its place, by key and by name, as a client's own storage would; the
 * objects are the home's, which nothing changes, so they are kept as given.
 */
export const memoryKept = (): Kept & { readonly writes: () => number; readonly failNext: () => void } => {
  let standing: Pick<KeptState, 'positions' | 'cursor' | 'projections'> | undefined
  const objects = new Map<string, KeptEntry>()
  const collections = new Map<string, KeptCollection>()
  let writes = 0
  let failing = false
  return {
    read: Effect.sync(() =>
      standing === undefined ? undefined : { ...standing, objects: [...objects.values()], collections: [...collections.values()] },
    ),
    write: (changes: KeptChanges) =>
      Effect.suspend(() => {
        if (failing) {
          failing = false
          return Effect.fail('storage full')
        }
        writes += 1
        if (changes.whole) {
          objects.clear()
          collections.clear()
        }
        for (const key of changes.objectsGone) objects.delete(key)
        for (const entry of changes.objects) objects.set(keyOf(entry.object), entry)
        for (const name of changes.collectionsGone) collections.delete(name)
        for (const one of changes.collections) collections.set(collectionName(one.key), one)
        standing = { positions: changes.positions, cursor: changes.cursor, projections: changes.projections }
        return Effect.void
      }),
    clear: Effect.sync(() => {
      standing = undefined
      objects.clear()
      collections.clear()
    }),
    /** How many writes it took. */
    writes: () => writes,
    /** The next write fails, as a client's storage that is full. */
    failNext: () => {
      failing = true
    },
  }
}
