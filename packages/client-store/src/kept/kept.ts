import type { Effect } from 'effect'

import type { KeptChanges, KeptState } from '../store/store'

/*
 * Where a client keeps the store between runs, so it opens on what it last showed and the feed goes on from where it
 * stood, rather than reading everything again (docs/plans/sync.md, 2.2). Each client keeps it its own way: the desktop
 * in its window's storage, the phone in its own. What it keeps is the store's to say: it is given what changed since it
 * last wrote (`KeptChanges`), each object by its key and each collection by its name, and gives back all of it as it
 * stands (`KeptState`). A write that is whole takes the place of everything kept. Tests keep it in memory
 * (`memoryKept`, from the testing entry).
 */
export interface Kept {
  /** What was kept, for the workspace it is of; none where nothing was, or it was of another workspace. */
  readonly read: Effect.Effect<KeptState | undefined, unknown>
  /** What changed since the last write: put each object and collection, let each gone go, and keep where it stands. */
  readonly write: (changes: KeptChanges) => Effect.Effect<void, unknown>
  readonly clear: Effect.Effect<void, unknown>
}
