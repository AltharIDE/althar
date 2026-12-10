import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; the address picks it on load, for a screenshot
 * (`?look=b&narrow=1`). The look is the settings system's direction: today's, or A, B, C. It is set on the page's
 * root (`data-look`), where the system's parts and the seams read it.
 */

export type Look = 'today' | 'a' | 'b' | 'c'

export interface LookInfo {
  readonly id: Look
  /** Its key on the bar. */
  readonly key: string
  readonly name: string
  /** What it is, in a few words, for the bar's tip. */
  readonly what: string
}

export const LOOKS: ReadonlyArray<LookInfo> = [
  { id: 'today', key: '0', name: 'Today', what: 'Settings as main has them' },
  { id: 'a', key: 'A', name: 'Panels', what: 'Each section a white panel on the canvas, ruled only inside' },
  { id: 'b', key: 'B', name: 'Modules', what: 'Panels in Computers’ language: what a page keeps opens in place, with a way back' },
  { id: 'c', key: 'C', name: 'Studio', what: 'Panels in the project’s own colour, with a nod to the Mac' },
]

export interface LabState {
  readonly look: Look
  readonly narrow: boolean
}

const KEPT = 'settings-lab'
const kept = ((): Partial<LabState> => {
  try {
    return JSON.parse(window.localStorage.getItem(KEPT) ?? '{}') as Partial<LabState>
  } catch {
    return {}
  }
})()
const params = new URLSearchParams(window.location.search)
const lookOf = (value: string | null | undefined): Look | undefined => LOOKS.find((one) => one.id === value)?.id

let state: LabState = {
  look: lookOf(params.get('look')) ?? lookOf(kept.look) ?? 'a',
  narrow: params.has('narrow') ? params.get('narrow') === '1' : (kept.narrow ?? false),
}
const listeners = new Set<() => void>()

const paint = () => {
  document.documentElement.dataset.theme = 'light'
  document.documentElement.dataset.look = state.look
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

/** The look picked: the system's parts draw it, and today's parts draw themselves. */
export const useLook = (): Look => useLab().look
