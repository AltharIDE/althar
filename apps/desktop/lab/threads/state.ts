import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; what the address asks for,
 * on load, comes first (for a screenshot). The address stays as loaded: the
 * app's router keeps its place in the address's hash.
 */

/** The directions: A threads, B captains, C the coordinator's, D where things are. */
export const DIRECTIONS = ['a', 'b', 'c', 'd'] as const
export type Direction = (typeof DIRECTIONS)[number]

/** How many threads the project has: a few, a crowd, or none yet. */
export const CROWDS = ['some', 'many', 'none'] as const
export type Crowd = (typeof CROWDS)[number]

/** What each direction calls the view, in the project's header. */
export const TAB: Record<Direction, string> = { a: 'Threads', b: 'Captains', c: 'Threads', d: 'Project' }

export const NAMES: Record<Direction, string> = {
  a: 'Threads',
  b: 'Captains',
  c: 'Coordinator’s threads',
  d: 'Where things are',
}

export interface LabState {
  readonly direction: Direction
  readonly crowd: Crowd
  readonly dark: boolean
  readonly narrow: boolean
}

const KEPT = 'threads-lab'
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
  crowd: pick('crowd', CROWDS, kept.crowd, 'some'),
  dark: flag('theme', 'dark', kept.dark),
  narrow: flag('narrow', '1', kept.narrow),
}
const listeners = new Set<() => void>()

declare global {
  // eslint-disable-next-line no-var
  var __labTab: string | undefined
}

const paint = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
  globalThis.__labTab = TAB[state.direction]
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

/** The next of a choice, round again after the last. */
export const nextOf = <T>(all: ReadonlyArray<T>, now: T, back = false): T =>
  all[(all.indexOf(now) + (back ? all.length - 1 : 1)) % all.length]!
