import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks (README.md): the moment (1–5), nothing new, one
 * ready to view, several, one still drawing, and one ready beside something
 * else that waits on you; where the window is, its width and appearance.
 * Read from the address as the page loads (`?m=3&w=artifacts&theme=dark`), so
 * a screenshot opens on one; never written back, as the app's router takes a
 * change to the address as a navigation.
 */

export const MOMENTS = [
  { kbd: '1', label: 'Nothing new' },
  { kbd: '2', label: 'One ready' },
  { kbd: '3', label: 'Several' },
  { kbd: '4', label: 'One drawing' },
  { kbd: '5', label: 'With Needs you' },
] as const

export const WHERE = [
  { key: 'tasks', kbd: 'H', label: 'Tasks' },
  { key: 'artifacts', kbd: 'R', label: 'Artifacts' },
] as const
export type Where = (typeof WHERE)[number]['key']

/** The window's width: the browser's, or a fixed one; 880 is the app's narrowest. */
export const SIZES = [
  { key: 'fit', label: 'Fit' },
  { key: '1280', label: '1280' },
  { key: '880', label: '880' },
] as const
export type Size = (typeof SIZES)[number]['key']

export interface LabState {
  /** Which moment, from 0. */
  readonly m: number
  readonly where: Where
  readonly size: Size
  readonly dark: boolean
  /** The artifacts opened in this moment, by id: seen, so no longer new. */
  readonly seen: ReadonlySet<string>
  /** Those opened whose card hasn't shown it yet: coming back to Artifacts, their mark morphs away there. */
  readonly settling: ReadonlySet<string>
}

const params = new URLSearchParams(window.location.search)
const pick = <K extends string>(all: ReadonlyArray<{ key: K }>, asked: string | null, otherwise: K): K =>
  all.find((one) => one.key === asked)?.key ?? otherwise

let state: LabState = {
  m: Math.max(0, Math.min(MOMENTS.length - 1, Number(params.get('m') ?? '2') - 1 || 0)),
  where: pick(WHERE, params.get('w'), 'tasks'),
  size: pick(SIZES, params.get('size'), 'fit'),
  dark: params.get('theme') === 'dark',
  seen: new Set((params.get('seen') ?? '').split(',').filter((one) => one !== '')),
  settling: new Set(),
}
const listeners = new Set<() => void>()

const theme = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
}
theme()

export const lab = {
  get: () => state,
  set: (change: Partial<LabState>) => {
    // A new moment starts with nothing opened yet.
    const moved = change.m !== undefined && change.m !== state.m
    const next = { ...state, ...(moved ? { seen: new Set<string>(), settling: new Set<string>() } : {}), ...change }
    next.m = Math.max(0, Math.min(MOMENTS.length - 1, next.m))
    state = next
    theme()
    for (const listener of listeners) listener()
  },
  /** One opened: seen, at once; its card shows it going when it next shows. */
  see: (id: string) => {
    if (state.seen.has(id)) return
    lab.set({ seen: new Set([...state.seen, id]), settling: new Set([...state.settling, id]) })
  },
  /** Its card has shown it going. */
  settled: (id: string) => {
    if (!state.settling.has(id)) return
    lab.set({ settling: new Set([...state.settling].filter((one) => one !== id)) })
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)
