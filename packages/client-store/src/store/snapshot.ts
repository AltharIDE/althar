import type { CardObject, CollectionKey, CollectionPlace, ItemObject, ProjectObject } from '@althar/contracts'

/*
 * What a screen reads of the store, at one moment (`getSnapshot`): every object as shown, with what each press held
 * shows of it, and every collection held, each knowing how much of itself it holds. A snapshot never changes; the next
 * is another, which keeps every part that didn't change, so a screen that reads a part again finds the same one and
 * draws nothing anew (React's `useSyncExternalStore`).
 */

/** A collection as a screen reads it. */
export interface CollectionView<A = CardObject | ItemObject | ProjectObject> {
  readonly key: CollectionKey
  /** The members held, in its order: from where the part held begins to the newest. */
  readonly members: ReadonlyArray<A>
  /** Where the part held begins, for its next older page: null where it is all of it, undefined where none is read. */
  readonly from: CollectionPlace | null | undefined
  /** Some of it is read: one not yet read is drawn as its outline, never as empty. */
  readonly read: boolean
  /** All of it is held: only then is an empty one empty. */
  readonly whole: boolean
  /** Changed since it was last current, and not yet caught up: it shows what it held meanwhile. */
  readonly stale: boolean
  /**
   * Its last read failed, or answered what this client can't use, or left it needing what it asked: it is asked again
   * in a moment, and shows what it held meanwhile, or its outline, never as empty.
   */
  readonly failed: boolean
  /** The workspace has no such thread or project: not read, and asked again only once held anew or touched by a change. */
  readonly missing: boolean
  /** Its version as read, for a collection its record rewrites. */
  readonly version: number | null
}

export interface Snapshot {
  /** Every task's card shown, and each project's own, by id. */
  readonly cards: ReadonlyMap<string, CardObject>
  /** Every project listed, by id. */
  readonly projects: ReadonlyMap<string, ProjectObject>
  /** Each thread's items shown, by thread, then id. */
  readonly items: ReadonlyMap<string, ReadonlyMap<string, ItemObject>>
  /** Every collection held, or kept, by its name (`collectionName`). */
  readonly collections: ReadonlyMap<string, CollectionView>
  /** The presses held, by their command's id. */
  readonly presses: ReadonlyArray<string>
}

export const EMPTY: Snapshot = {
  cards: new Map(),
  projects: new Map(),
  items: new Map(),
  collections: new Map(),
  presses: [],
}
