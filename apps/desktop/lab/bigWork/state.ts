import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; what the address asks for,
 * on load, comes first (for a screenshot). The address stays as loaded: the
 * app's router keeps its place in the address's hash.
 */

/** The directions: A the run's tasks as a face of the lead's task, B the lead's conversation with its crew docked, C the plan in waves. */
export const DIRECTIONS = ['a', 'b', 'c'] as const
export type Direction = (typeof DIRECTIONS)[number]

/** When in the run: under way, Claude's week run out, most of it landing. */
export const MOMENTS = ['under', 'out', 'landing'] as const
export type Moment = (typeof MOMENTS)[number]

export const NAMES: Record<Direction, string> = {
  a: 'Tasks face',
  b: 'Conversation and crew',
  c: 'Plan in waves',
}

export const MOMENT_NAMES: Record<Moment, string> = { under: 'Under way', out: 'Out of usage', landing: 'Landing' }

export interface LabState {
  readonly direction: Direction
  readonly moment: Moment
  readonly dark: boolean
  readonly narrow: boolean
}

const KEPT = 'big-work-lab'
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
  moment: pick('moment', MOMENTS, kept.moment, 'under'),
  dark: flag('theme', 'dark', kept.dark),
  narrow: flag('narrow', '1', kept.narrow),
}
const listeners = new Set<() => void>()

/** The task whose peek the address opens on load (?open=workers-grpc), for a screenshot. */
export const OPEN_AT_LOAD = params.get('open')

const paint = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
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
