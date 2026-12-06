/*
 * The projects whose first-connections card was put away, as the window's
 * storage keeps them: a store of its own, apart from the card's view, so
 * what reads or resets it (each test, as it starts) loads none of the view.
 * Storage that can't be read keeps none.
 */

const STORED = 'althar.firstConnections'

const listeners = new Set<() => void>()
let last: { readonly raw: string | null; readonly hidden: ReadonlyArray<string> } = { raw: null, hidden: [] }
export const readHidden = (): ReadonlyArray<string> => {
  let raw: string | null = null
  try {
    raw = window.localStorage.getItem(STORED)
  } catch {
    return last.hidden
  }
  if (raw === last.raw) return last.hidden
  let hidden: ReadonlyArray<string> = []
  try {
    const parsed: unknown = raw === null ? null : JSON.parse(raw)
    if (Array.isArray(parsed)) hidden = parsed.filter((id): id is string => typeof id === 'string')
  } catch {
    hidden = []
  }
  last = { raw, hidden }
  return hidden
}
export const hideCard = (projectId: string) => {
  const hidden = [...new Set([...readHidden(), projectId])]
  let raw: string | null = JSON.stringify(hidden)
  try {
    window.localStorage.setItem(STORED, raw)
  } catch {
    // Put away for this window only.
    raw = last.raw
  }
  last = { raw, hidden }
  listeners.forEach((listener) => listener())
}
export const subscribeHidden = (listener: () => void) => {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

/** Forgets the cards put away, as each test starts. */
export const forgetHiddenCards = () => {
  last = { raw: null, hidden: [] }
}
