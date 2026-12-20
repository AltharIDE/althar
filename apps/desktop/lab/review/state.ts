import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; what the address asks for,
 * on load, comes first (for a screenshot). The address stays as loaded: the
 * app's router keeps its place in the address's hash.
 */

/** Today's change view, then the directions: A chapters, B the map, C the flow, D the calls to make, E what it made. */
export const DIRECTIONS = ['today', 'a', 'b', 'c', 'd', 'e'] as const
export type Direction = (typeof DIRECTIONS)[number]

export const NAMES: Record<Direction, string> = {
  today: 'Today',
  a: 'Chapters',
  b: 'Map',
  c: 'Flow',
  d: 'Calls to make',
  e: 'What it made',
}

/** The key that picks each. */
export const KEYS: Record<Direction, string> = { today: '0', a: 'a', b: 'b', c: 'c', d: 'd', e: 'e' }

export interface LabState {
  readonly direction: Direction
  readonly dark: boolean
  readonly narrow: boolean
}

const KEPT = 'review-lab'
const kept = ((): Partial<LabState> => {
  try {
    return JSON.parse(window.localStorage.getItem(KEPT) ?? '{}') as Partial<LabState>
  } catch {
    return {}
  }
})()
const params = new URLSearchParams(window.location.search)
const flag = (name: string, on: string, was: boolean | undefined) => (params.has(name) ? params.get(name) === on : (was ?? false))
const pick = <T extends string>(name: string, all: ReadonlyArray<T>, was: T | undefined, first: T): T => {
  const asked = params.get(name) ?? was
  return all.includes(asked as T) ? (asked as T) : first
}

let state: LabState = {
  direction: pick('direction', DIRECTIONS, kept.direction, 'a'),
  dark: flag('theme', 'dark', kept.dark),
  narrow: flag('narrow', '1', kept.narrow),
}
const listeners = new Set<() => void>()

declare global {
  // eslint-disable-next-line no-var
  var __labReviewOpen: boolean | undefined
}
// The task opens with its change open, unless the address says otherwise.
globalThis.__labReviewOpen = params.get('open') !== '0'

const paint = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
  // The change view portals to the page's body: the lab holds it inside the window, narrow or not (main.tsx).
  if (state.narrow) document.documentElement.dataset.labNarrow = ''
  else delete document.documentElement.dataset.labNarrow
}
paint()

export const lab = {
  get: () => state,
  set: (change: Partial<LabState>) => {
    state = { ...state, ...change }
    paint()
    window.localStorage.setItem(KEPT, JSON.stringify(state))
    for (const listener of listeners) listener()
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)

/** Where a direction starts, as the address asks (for a screenshot): `?at=watcher`. */
export const startAt = (fallback: string): string => params.get('at') ?? fallback
