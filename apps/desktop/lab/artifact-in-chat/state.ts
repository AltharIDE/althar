import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks. The thread's way is settled: B, the artifact as a
 * picture in the thread that started it. What is still open is the look of
 * its first minutes, Print, in five variations (A–E), which the room shows
 * large and B's picture small. And the artifact's moment (1–4), where the
 * window is (the coordinator's thread, a lead's, the artifact's room), the
 * window's width, appearance and motion. Read from the address as the page
 * loads (`?z=rain&m=1&w=room&size=880`), so a screenshot opens on one; never
 * written back, as the app's router takes a change to the address as a
 * navigation.
 */

export const PRINTS = [
  { key: 'spill', kbd: 'A', label: 'Spill', story: 'The mark’s dots spill out into boards and set, then gather back.' },
  {
    key: 'press',
    kbd: 'B',
    label: 'Press',
    story: 'A cobalt roller passes over the mark and prints the boards behind it, then rolls back.',
  },
  {
    key: 'ripple',
    kbd: 'C',
    label: 'Ripple',
    story: 'Rings go out from the cobalt point across a field of dots; the boards glint as each passes.',
  },
  {
    key: 'inks',
    kbd: 'D',
    label: 'Two inks',
    story: 'Two plates, ink and cobalt, on their own screens, slide into register like a print, corner marks and all.',
  },
  {
    key: 'rain',
    kbd: 'E',
    label: 'Rain',
    story: 'The mark crumbles and its dots rain down, the boards stacking up from the bottom; then they lift away.',
  },
] as const
export type Print = (typeof PRINTS)[number]['key']

export const MOMENTS = [
  { kbd: '1', label: 'Drawing' },
  { kbd: '2', label: 'v1' },
  { kbd: '3', label: 'v2 later' },
  { kbd: '4', label: 'Talk to it' },
] as const

/** The artifact's life as the board sees it: drawing, its chat asking you, working on your answer, idle. */
export const BOARD_MOMENTS = [
  { kbd: '1', label: 'Drawing' },
  { kbd: '2', label: 'Asks you' },
  { kbd: '3', label: 'On your answer' },
  { kbd: '4', label: 'Idle' },
] as const

export const WHERE = [
  { key: 'coordinator', kbd: 'P', label: 'Coordinator' },
  { key: 'lead', kbd: 'L', label: 'Lead' },
  { key: 'room', kbd: 'R', label: 'Its room' },
  { key: 'board', kbd: 'O', label: 'Board' },
] as const
export type Where = (typeof WHERE)[number]['key']

/** How the artifact's card shows on the board: three ways, and today's, to compare. */
export const CARDS = [
  {
    key: 'picture',
    kbd: 'X',
    label: 'Picture',
    story: 'B’s picture on a card: its boards, or its print while it draws, over what its chat asks or is at.',
  },
  {
    key: 'marked',
    kbd: 'Y',
    label: 'Marked',
    story: 'The board’s own card, marked an artifact: its boards small where a task shows its pull request.',
  },
  { key: 'tile', kbd: 'Z', label: 'Tile', story: 'A tile that is mostly the artifact itself, its title on it, what it asks under it.' },
  {
    key: 'today',
    kbd: '0',
    label: 'Today',
    story: 'As today: an ordinary task card while it asks, then gone into Asides once you answer.',
  },
] as const
export type Card = (typeof CARDS)[number]['key']

/** The window's width: the browser's, or a fixed one; 880 is the app's narrowest. */
export const SIZES = [
  { key: 'fit', label: 'Fit' },
  { key: '1440', label: '1440' },
  { key: '1024', label: '1024' },
  { key: '880', label: '880' },
] as const
export type Size = (typeof SIZES)[number]['key']

/** What has been pressed in the window, which a new moment or place starts afresh. */
export interface Pressed {
  /** The direction pressed, opened beside the conversation. */
  readonly beside: number | null
  /** Words sent to its chat from the canvas beside the conversation. */
  readonly sent: string | null
}

export interface LabState extends Pressed {
  /** Which moment, from 0. */
  readonly m: number
  readonly where: Where
  /** Whose story the moments tell: the thread's, or the board's (its chat asks after v1), which the room goes on with. */
  readonly flow: 'thread' | 'board'
  readonly card: Card
  readonly print: Print
  readonly size: Size
  readonly dark: boolean
  /** Motion reduced: every look as its still. */
  readonly still: boolean
}

const FRESH: Pressed = { beside: null, sent: null }

const params = new URLSearchParams(window.location.search)
const pick = <K extends string>(all: ReadonlyArray<{ key: K }>, asked: string | null, otherwise: K): K =>
  all.find((one) => one.key === asked)?.key ?? otherwise

let state: LabState = {
  ...FRESH,
  m: Math.max(0, Math.min(3, Number(params.get('m') ?? '1') - 1 || 0)),
  where: pick(WHERE, params.get('w'), 'coordinator'),
  flow: params.get('w') === 'board' || params.get('flow') === 'board' ? 'board' : 'thread',
  card: pick(CARDS, params.get('card'), 'picture'),
  print: pick(PRINTS, params.get('z'), 'spill'),
  size: params.get('narrow') === '1' ? '880' : pick(SIZES, params.get('size'), 'fit'),
  dark: params.get('theme') === 'dark',
  still: params.get('still') === '1',
  ...(params.get('beside') === null ? {} : { beside: Number(params.get('beside')) }),
}
const listeners = new Set<() => void>()

const theme = () => {
  document.documentElement.dataset.theme = state.dark ? 'dark' : 'light'
  document.documentElement.toggleAttribute('data-lab-still', state.still)
}
theme()

export const lab = {
  get: () => state,
  set: (change: Partial<LabState>) => {
    const moved = (change.m !== undefined && change.m !== state.m) || (change.where !== undefined && change.where !== state.where)
    const next = { ...state, ...(moved ? FRESH : {}), ...change }
    // The board tells its own story, which its card's Open carries into the room; the threads, theirs.
    if (change.where === 'board') next.flow = 'board'
    if (change.where === 'coordinator' || change.where === 'lead') next.flow = 'thread'
    next.m = Math.max(0, Math.min(3, next.m))
    state = next
    theme()
    for (const listener of listeners) listener()
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)

/** Whether motion shows: off where the bar says still, or the system reduces it. */
export const moving = (s: LabState) => !s.still && !window.matchMedia('(prefers-reduced-motion: reduce)').matches
