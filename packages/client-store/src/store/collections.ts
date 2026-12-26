import { type CollectionKey, collectionName, type CollectionPlace, comparePlaces } from '@althar/contracts'

/*
 * Collections as a client holds them (docs/plans/sync.md, "Collections: lists that know what they hold"): a parent and
 * its members of one kind, in an order, each knowing which part of itself it holds and as of where. A part held reaches
 * the newest, from a place, or is all of it; the feed sends every change of a scope, so a part that reaches the newest
 * stays whole as members arrive, and each older page read takes it further back. What a member is, and where it goes,
 * is its object's (`collectionsOf`): a collection only says how much of itself it holds.
 */

/** A collection the store holds, or has held and keeps. */
export interface Held {
  readonly key: CollectionKey
  readonly name: string
  /**
   * Where the part held begins: every member from here to the newest is held. Null where it is all of it; undefined
   * where none of it is read yet, or what was read was let go.
   */
  from: CollectionPlace | null | undefined
  /** Its version as read, for a collection its record rewrites: a part read at another is let go. */
  version: number | null
  /** The log whose changes move it, as read: a fresh read of that log lets it go. */
  log: string | null
  /** Where the workspace's order stood when it was last current: a change it missed after this leaves it out of date. */
  asOf: number
  /** The first change it missed, since it was last current: where it catches up from. Null while current. */
  staleFrom: number | null
  /**
   * Its log can't be gone on with (`SnapshotRequired`): it shows what it held until its newest part is read again, by a
   * read asked after then (`after`, the store's mark), which then takes the place of what it held, in one update, as
   * TanStack DB's truncate does in its sync transaction. Null while it goes on.
   */
  truncated: { readonly after: number } | null
  /** The newest read of its newest part, or of what moved in it, that landed, by the store's mark as it was asked. */
  readAfter: number
  /**
   * The newest read that moved it on but landed behind where the store stood, by its mark: it is out of date from a
   * change the read came before, which a read asked now sees. 0 for none.
   */
  behindAfter: number
  /** A press that waited out its time waits for it to be read by a read asked after this mark; -1 for none. */
  checkAfter: number
  /** Its last read failed, or answered what this client can't use, or left it needing what it asked: it waits to be asked again. */
  failed: boolean
  /** The workspace has no such thread or project: it is read again once a screen holds it anew, or a change touches it. */
  missing: boolean
  /** How many screens hold it now. */
  holders: number
  /** When it was last let go by a screen, by the store's count of those let go: what is kept longest unheld goes first. */
  usedAt: number
}

export const heldOf = (key: CollectionKey): Held => ({
  key,
  name: collectionName(key),
  from: undefined,
  version: null,
  log: null,
  asOf: 0,
  staleFrom: null,
  truncated: null,
  readAfter: 0,
  behindAfter: 0,
  checkAfter: -1,
  failed: false,
  missing: false,
  holders: 0,
  usedAt: 0,
})

/** Whether a place is in the part held from `from`. */
export const within = (from: CollectionPlace | null | undefined, place: CollectionPlace) =>
  from === null || (from !== undefined && comparePlaces(place, from) >= 0)

/** Of two places a part begins at, the one further back: null, all of it, before any. */
export const furtherBack = (a: CollectionPlace | null, b: CollectionPlace | null) =>
  a === null || b === null ? null : comparePlaces(a, b) <= 0 ? a : b

/** A member's place in its collection, and the key of its object. */
export interface Placed {
  readonly place: CollectionPlace
  readonly key: string
}

const compare = (a: Placed, b: Placed) => comparePlaces(a.place, b.place) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0)

/** Where one goes in a list kept in order: the first not before it. */
const lowerBound = (list: ReadonlyArray<Placed>, one: Placed) => {
  let low = 0
  let high = list.length
  while (low < high) {
    const middle = (low + high) >>> 1
    if (compare(list[middle] as Placed, one) < 0) low = middle + 1
    else high = middle
  }
  return low
}

/** Every collection's members as placed, in order, whatever part of each is held. */
export const makePlacement = () => {
  const lists = new Map<string, Array<Placed>>()
  return {
    add(name: string, one: Placed) {
      let list = lists.get(name)
      if (list === undefined) lists.set(name, (list = []))
      list.splice(lowerBound(list, one), 0, one)
    },
    remove(name: string, one: Placed) {
      const list = lists.get(name)
      if (list === undefined) return
      const at = lowerBound(list, one)
      if (list[at]?.key === one.key) list.splice(at, 1)
    },
    /** The members placed from `from` on, in order: all of them for null. */
    from(name: string, from: CollectionPlace | null): ReadonlyArray<Placed> {
      const list = lists.get(name) ?? []
      return from === null ? list : list.slice(lowerBound(list, { place: from, key: '' }))
    },
  }
}
