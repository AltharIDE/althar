import { useEffect } from 'react'

/*
 * What a card in a thread has half written, kept while the card isn't drawn:
 * scrolled far from, or behind another view of the task. A card is given the
 * name it is kept under (`memory`), its own among every card's; without one it
 * keeps nothing.
 */

/** How many are kept: the last written. */
const MOST = 40

const kept = new Map<string, unknown>()

/** What was half written under `memory` as its card was last drawn. */
export const halfWritten = <T>(memory: string | undefined): T | undefined =>
  memory === undefined ? undefined : (kept.get(memory) as T | undefined)

/** Lets go of it: sent, saved or put away. */
export const forgetHalfWritten = (memory: string | undefined) => {
  if (memory !== undefined) kept.delete(memory)
}

/** Lets go of them all, as each test starts with none. */
export const forgetAllHalfWritten = () => kept.clear()

/** Keeps `now` under `memory` as it is written; undefined where nothing is. */
export function useHalfWritten(memory: string | undefined, now: unknown) {
  useEffect(() => {
    if (memory === undefined) return
    kept.delete(memory)
    if (now === undefined) return
    kept.set(memory, now)
    const oldest = kept.keys().next()
    if (kept.size > MOST && oldest.done !== true) kept.delete(oldest.value)
  })
}
