import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks (README.md). The project's views: their names and
 * order, and where Automations goes (A–C), and what the first is called
 * (Tasks or Work). How unseen work shows, on the Artifacts view's segment and
 * on the artifact's card (X–Z). And the moment (1–5): nothing new, one ready
 * to view, several, one still drawing, and one ready beside the violet of
 * something that waits on you. Read from the address as the page loads
 * (`?c=b&i=y&m=3&w=artifacts&theme=dark`), so a screenshot opens on one;
 * never written back, as the app's router takes a change to the address as
 * a navigation.
 */

export const CONTROLS = [
  {
    key: 'a',
    kbd: 'A',
    label: 'Swapped',
    story: 'Tasks · Artifacts · Automations · Settings: the two you switch between first, in words.',
  },
  {
    key: 'b',
    kbd: 'B',
    label: 'Two words, two icons',
    story: 'Tasks · Artifacts in words; Automations and Settings as icons at the end of the same switch.',
  },
  {
    key: 'c',
    kbd: 'C',
    label: 'Automations in ⋯',
    story: 'Tasks · Artifacts · Settings; Automations moves into ⋯, its violet dot with it.',
  },
] as const
export type Control = (typeof CONTROLS)[number]['key']

export const MARKS = [
  {
    key: 'x',
    kbd: 'X',
    label: 'Dot',
    story: 'The conversation’s own news dot on the segment, once one finishes; a dot before the card’s title.',
  },
  {
    key: 'y',
    kbd: 'Y',
    label: 'Dot, live while drawing',
    story: 'An ink dot once one finishes, cobalt while one draws; the card says New first, or Drawing.',
  },
  {
    key: 'z',
    kbd: 'Z',
    label: 'On the picture',
    story: 'The segment as Y; the card’s picture carries an ink dot in its corner while it is new.',
  },
] as const
export type Mark = (typeof MARKS)[number]['key']

export const MOMENTS = [
  { kbd: '1', label: 'Nothing new' },
  { kbd: '2', label: 'One ready' },
  { kbd: '3', label: 'Several' },
  { kbd: '4', label: 'One drawing' },
  { kbd: '5', label: 'With Needs you' },
] as const

export const NAMES = ['Tasks', 'Work'] as const
export type Name = (typeof NAMES)[number]

export const WHERE = [
  { key: 'tasks', kbd: 'H', label: 'Home view' },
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
  readonly control: Control
  readonly mark: Mark
  /** Which moment, from 0. */
  readonly m: number
  readonly name: Name
  readonly where: Where
  readonly size: Size
  readonly dark: boolean
  /** The artifacts opened in this moment, by id: seen, so no longer new. */
  readonly seen: ReadonlySet<string>
}

const params = new URLSearchParams(window.location.search)
const pick = <K extends string>(all: ReadonlyArray<{ key: K }>, asked: string | null, otherwise: K): K =>
  all.find((one) => one.key === asked)?.key ?? otherwise

let state: LabState = {
  control: pick(CONTROLS, params.get('c'), 'a'),
  mark: pick(MARKS, params.get('i'), 'x'),
  m: Math.max(0, Math.min(MOMENTS.length - 1, Number(params.get('m') ?? '2') - 1 || 0)),
  name: params.get('name') === 'work' ? 'Work' : 'Tasks',
  where: pick(WHERE, params.get('w'), 'tasks'),
  size: pick(SIZES, params.get('size'), 'fit'),
  dark: params.get('theme') === 'dark',
  seen: new Set((params.get('seen') ?? '').split(',').filter((one) => one !== '')),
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
    const next = { ...state, ...(moved ? { seen: new Set<string>() } : {}), ...change }
    next.m = Math.max(0, Math.min(MOMENTS.length - 1, next.m))
    state = next
    theme()
    for (const listener of listeners) listener()
  },
  /** One opened: seen, at once. */
  see: (id: string) => {
    if (state.seen.has(id)) return
    lab.set({ seen: new Set([...state.seen, id]) })
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)
