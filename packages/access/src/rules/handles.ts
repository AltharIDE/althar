import { call, currentRun } from './rules'

/**
 * Where each indexed list is kept in the rules: by a handle, in the run of the module that indexed it. The rules keep
 * the list ready to answer from, so a home indexes it once and asks of it on every call; the handle is let go when its
 * index is collected, and made again by indexing its list anew if the module started again since.
 */

interface Held {
  handle: number
  run: number
}

const held = new WeakMap<object, Held>()
const release = new FinalizationRegistry<Held>((kept) => {
  if (kept.run === currentRun()) call('drop', { handle: kept.handle })
})

export interface Indexed<List> {
  readonly handle: number
  readonly index: {
    readonly expiresAt: number
    readonly list: List
    readonly ancestry: ReadonlyArray<[string, ReadonlyArray<string>]>
  }
}

/** Indexes the list in the rules. Throws, saying where, if it isn't one. */
export const index = <List>(list: List): Indexed<List> => call<Indexed<List>>('index', { list })

/** Ties a handle to what stands for it, until that is collected. */
export const hold = (owner: object, handle: number): void => {
  const kept: Held = { handle, run: currentRun() }
  held.set(owner, kept)
  release.register(owner, kept)
}

/** The handle of an index in the module running now. */
export const handleOf = (owner: { readonly list: unknown }): number => {
  const kept = held.get(owner)
  if (kept === undefined) throw new Error('@althar/access: an index is made by indexList')
  if (kept.run !== currentRun()) {
    kept.handle = index(owner.list).handle
    kept.run = currentRun()
  }
  return kept.handle
}
