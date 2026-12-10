import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; the address picks it on load, for a screenshot
 * (`?d=b&quiet=1&dark=1`). 0 is today's home; A–C a chat not bound to a project; D–F a home with more use to it;
 * G–J the calm round, made to be looked at; K–N drawn as the site draws Althar.
 */

export interface Direction {
  readonly id: DirectionId
  /** Its key on the bar. */
  readonly key: string
  readonly name: string
  /** Which round it is in. */
  readonly round: 'today' | 'chat' | 'home' | 'bold' | 'drawn'
}

export const DIRECTIONS = [
  { id: 'today', key: '0', name: 'Today', round: 'today' },
  { id: 'a', key: 'A', name: 'Ask', round: 'chat' },
  { id: 'b', key: 'B', name: 'Scratch', round: 'chat' },
  { id: 'c', key: 'C', name: 'Drop-down', round: 'chat' },
  { id: 'd', key: 'D', name: 'The day', round: 'home' },
  { id: 'e', key: 'E', name: 'Start', round: 'home' },
  { id: 'f', key: 'F', name: 'This Mac', round: 'home' },
  { id: 'g', key: 'G', name: 'Greeting', round: 'bold' },
  { id: 'h', key: 'H', name: 'One by one', round: 'bold' },
  { id: 'i', key: 'I', name: 'Page', round: 'bold' },
  { id: 'j', key: 'J', name: 'Spread', round: 'bold' },
  { id: 'k', key: 'K', name: 'Tree', round: 'drawn' },
  { id: 'l', key: 'L', name: 'Ruler', round: 'drawn' },
  { id: 'm', key: 'M', name: 'Ask', round: 'drawn' },
  { id: 'n', key: 'N', name: 'Bento', round: 'drawn' },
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
  pick: pickOf(params.get('d')) ?? pickOf(kept.pick) ?? 'today',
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
