import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; the address picks it on load, for a screenshot
 * (`?d=b&quiet=1&dark=1`). 0 is today's home; A the baseline, a chat on no project; E the next step from A;
 * B–D three takes on A, each with an idea of its own.
 */

export interface Direction {
  readonly id: DirectionId
  /** Its key on the bar. */
  readonly key: string
  readonly name: string
  /** Which round it is in. */
  readonly round: 'today' | 'base' | 'takes' | 'next'
}

export const DIRECTIONS = [
  { id: 'today', key: '0', name: 'Today', round: 'today' },
  { id: 'a', key: 'A', name: 'Ask', round: 'base' },
  { id: 'e', key: 'E', name: 'Centred', round: 'next' },
  { id: 'f', key: 'F', name: 'Greeting', round: 'next' },
  { id: 'g', key: 'G', name: 'Mark', round: 'next' },
  { id: 'h', key: 'H', name: 'Printed', round: 'next' },
  { id: 'i', key: 'I', name: 'Hello', round: 'next' },
  { id: 'j', key: 'J', name: 'Ask to', round: 'next' },
  { id: 'k', key: 'K', name: 'Pulse', round: 'next' },
  { id: 'l', key: 'L', name: 'Where to', round: 'next' },
  { id: 'm', key: 'M', name: 'Starters', round: 'next' },
  { id: 'o', key: 'O', name: 'Sentence', round: 'next' },
  { id: 'p', key: 'P', name: 'Printed words', round: 'next' },
  { id: 'r', key: 'R', name: 'Ripple', round: 'next' },
  { id: 's', key: 'S', name: 'Horizon', round: 'next' },
  { id: 'u', key: 'U', name: 'Drafted', round: 'next' },
  { id: 'v', key: 'V', name: 'Prism', round: 'next' },
  { id: 'w', key: 'W', name: 'Contours', round: 'next' },
  { id: 'x', key: 'X', name: 'Pressed', round: 'next' },
  { id: 'y', key: 'Y', name: 'Window', round: 'next' },
  { id: 'z', key: 'Z', name: 'Facets', round: 'next' },
  { id: 'b', key: 'B', name: 'Noticed', round: 'takes' },
  { id: 'c', key: 'C', name: 'Say it', round: 'takes' },
  { id: 'd', key: 'D', name: 'Answers', round: 'takes' },
] as const satisfies ReadonlyArray<Omit<Direction, 'id'> & { id: string }>

export type DirectionId = (typeof DIRECTIONS)[number]['id']

export interface LabState {
  readonly pick: DirectionId
  /** Nothing waits on the person: the home at rest. */
  readonly quiet: boolean
  /** The app's narrowest window. */
  readonly narrow: boolean
  readonly dark: boolean
}

const KEPT = 'home-lab'
const kept = ((): Partial<LabState> => {
  try {
    return JSON.parse(window.localStorage.getItem(KEPT) ?? '{}') as Partial<LabState>
  } catch {
    return {}
  }
})()
const params = new URLSearchParams(window.location.search)
const pickOf = (value: string | null | undefined): DirectionId | undefined => DIRECTIONS.find((one) => one.id === value)?.id
const flag = (name: string, was: boolean | undefined) => (params.has(name) ? params.get(name) === '1' : (was ?? false))

let state: LabState = {
  pick: pickOf(params.get('d')) ?? pickOf(kept.pick) ?? 'a',
  quiet: flag('quiet', kept.quiet),
  narrow: flag('narrow', kept.narrow),
  dark: flag('dark', kept.dark),
}
const listeners = new Set<() => void>()

const paint = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
  document.documentElement.dataset.labHome = state.pick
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

/** The direction picked, as the seams read it. */
export const usePick = (): DirectionId => useLab().pick
