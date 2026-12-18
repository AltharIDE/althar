import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; the address picks it on load, for a screenshot
 * (`?d=b&dark=1`). 0 is today's Althar on a PC with WSL installed; A–D the directions (README.md).
 */

export interface Direction {
  readonly id: DirectionId
  /** Its key on the bar. */
  readonly key: string
  readonly name: string
}

export const DIRECTIONS = [
  { id: 'today', key: '0', name: 'Today' },
  { id: 'a', key: 'A', name: 'A way to connect' },
  { id: 'b', key: 'B', name: 'Found in the menu' },
  { id: 'c', key: 'C', name: 'The folder says' },
  { id: 'd', key: 'D', name: 'Runs in, per project' },
] as const satisfies ReadonlyArray<Omit<Direction, 'id'> & { id: string }>

export type DirectionId = (typeof DIRECTIONS)[number]['id']

export interface LabState {
  readonly pick: DirectionId
  /** The window is on Ubuntu, the WSL distro made a home, not on This PC. */
  readonly onWsl: boolean
  /** The app's narrowest window. */
  readonly narrow: boolean
  readonly dark: boolean
}

const KEPT = 'wsl-lab'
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
  onWsl: flag('wsl', false),
  narrow: flag('narrow', kept.narrow),
  dark: flag('dark', kept.dark),
}
const listeners = new Set<() => void>()

const paint = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
  document.documentElement.dataset.labWsl = state.pick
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
