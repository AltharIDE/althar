import { collectionName } from '@althar/contracts'
import { Effect } from 'effect'

import { keyOf } from '../store/objects'
import type { KeptChanges, KeptCollection, KeptEntry, KeptState } from '../store/store'
import type { Kept } from './kept'

/*
 * The store kept in memory, for as long as it lives: the same across stores made from it, as a client's storage is
 * across runs, so a client that connects again opens on what it showed and goes on from where it stood. Each write puts
 * what changed in its place, by key and by name; the objects are the workspace's, which nothing changes, so they are kept as
 * given. A client keeps it until it has storage of its own (the desktop's, until IndexedDB).
 */
export const keptInMemory = (): Kept => {
  let standing: Pick<KeptState, 'positions' | 'cursor' | 'projections'> | undefined
  const objects = new Map<string, KeptEntry>()
  const collections = new Map<string, KeptCollection>()
  return {
    read: Effect.sync(() =>
      standing === undefined ? undefined : { ...standing, objects: [...objects.values()], collections: [...collections.values()] },
    ),
    write: (changes: KeptChanges) =>
      Effect.sync(() => {
        if (changes.whole) {
          objects.clear()
          collections.clear()
        }
        for (const key of changes.objectsGone) objects.delete(key)
        for (const entry of changes.objects) objects.set(keyOf(entry.object), entry)
        for (const name of changes.collectionsGone) collections.delete(name)
        for (const one of changes.collections) collections.set(collectionName(one.key), one)
        standing = { positions: changes.positions, cursor: changes.cursor, projections: changes.projections }
      }),
    clear: Effect.sync(() => {
      standing = undefined
      objects.clear()
      collections.clear()
    }),
  }
}
