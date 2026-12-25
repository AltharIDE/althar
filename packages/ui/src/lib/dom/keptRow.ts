import { useState } from 'react'

/**
 * The row the arrows are on in a list its field keeps the focus of. Once moved to, by the keys or the pointer, it is
 * kept by its id: where the list changes under it, Enter still takes the row that is lit, not the one that took its
 * place. Untouched it is the first, whichever that is, and one that is gone gives way to the row now there.
 */
export const useKeptRow = <Id>(ids: readonly Id[]) => {
  const [on, setOn] = useState<{ readonly index: number; readonly id?: Id }>({ index: 0 })
  const kept = on.id === undefined ? -1 : ids.indexOf(on.id)
  return {
    at: kept === -1 ? Math.min(on.index, Math.max(ids.length - 1, 0)) : kept,
    /** Moves to the row at `index`, whose id is `id` where the list isn't the one drawn. */
    moveTo: (index: number, id: Id | undefined = ids[index]) => setOn(id === undefined ? { index } : { index, id }),
    /** Back to the first, as words typed anew find other rows. */
    toFirst: () => setOn({ index: 0 }),
  }
}
