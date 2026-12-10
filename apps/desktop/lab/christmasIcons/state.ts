import { useSyncExternalStore } from 'react'

import { DIRECTIONS, type DirectionId, directionOf } from './directions'

/*
 * What the lab's bar picks, kept across reloads; the address picks it on load, for a screenshot (?look=b). The
 * frames follow it.
 */

const KEPT = 'christmas-icons-lab'
const params = new URLSearchParams(window.location.search)
const kept = (() => {
  try {
    return window.localStorage.getItem(KEPT)
  } catch {
    return null
  }
})()

let look: DirectionId = directionOf(params.get('look') ?? kept).id
const listeners = new Set<() => void>()

export const lab = {
  get: (): DirectionId => look,
  set: (next: DirectionId) => {
    if (next === look) return
    look = next
    window.localStorage.setItem(KEPT, look)
    const url = new URL(window.location.href)
    url.searchParams.set('look', look)
    window.history.replaceState(null, '', url)
    listeners.forEach((listener) => listener())
  },
  step: (by: 1 | -1) => {
    const at = DIRECTIONS.findIndex((one) => one.id === look)
    lab.set(DIRECTIONS[(at + by + DIRECTIONS.length) % DIRECTIONS.length]!.id)
  },
}

export const useLook = (): DirectionId =>
  useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => look,
  )
