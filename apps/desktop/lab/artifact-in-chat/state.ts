import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks: the card's direction (A–D), the artifact's moment
 * (1–4), where the window is (the coordinator's thread, a lead's, or the
 * artifact's own room), the drawing look its first minutes share between
 * the card and the room (X–Z), and the window's appearance, width and
 * motion. Read from the address as the page loads (`?d=b&m=2&w=lead&look=y`),
 * so a screenshot opens on one; never written back, as the app's router
 * takes a change to the address as a navigation.
 */

export const DIRECTIONS = [
  { key: 'a', kbd: 'A', label: 'Card', story: 'A card, kept current: the latest version’s boards, and Open.' },
  { key: 'b', kbd: 'B', label: 'Picture', story: 'The artifact itself, large in the thread; each version arrives as a picture.' },
  { key: 'c', kbd: 'C', label: 'Line', story: 'One quiet line with a live thumbnail; pressed, a peek you can talk to it from.' },
  { key: 'd', kbd: 'D', label: 'Its chat', story: 'A window onto its chat: the boards, what it says, and a field to tell it.' },
] as const
export type Direction = (typeof DIRECTIONS)[number]['key']

export const MOMENTS = [
  { kbd: '1', label: 'Drawing' },
  { kbd: '2', label: 'v1' },
  { kbd: '3', label: 'v2 later' },
  { kbd: '4', label: 'Talk to it' },
] as const

export const WHERE = [
  { key: 'coordinator', kbd: 'P', label: 'Coordinator' },
  { key: 'lead', kbd: 'L', label: 'Lead' },
  { key: 'room', kbd: 'R', label: 'Its room' },
] as const
export type Where = (typeof WHERE)[number]['key']

export const LOOKS = [
  { key: 'x', kbd: 'X', label: 'Light', story: 'Althar’s light rises under the mark, as the window opens.' },
  { key: 'y', kbd: 'Y', label: 'Drafting', story: 'A drafting sheet: the scale ruler rules in the frames to come.' },
  { key: 'z', kbd: 'Z', label: 'Print', story: 'The mark’s halftone spills and sets into the frames, as a print does.' },
] as const
export type Look = (typeof LOOKS)[number]['key']

/** What has been pressed in the window, which a new direction, moment or place starts afresh. */
export interface Pressed {
  /** C: the peek open. */
  readonly peek: boolean
  /** B: the board pressed, opened beside the conversation. */
  readonly beside: number | null
  /** Words sent to its chat from the thread, where the direction takes them there. */
  readonly sent: string | null
}

export interface LabState extends Pressed {
  readonly d: Direction
  /** Which moment, from 0. */
  readonly m: number
  readonly where: Where
  readonly look: Look
  readonly dark: boolean
  readonly narrow: boolean
  /** Motion reduced: every look as its still. */
  readonly still: boolean
}

const FRESH: Pressed = { peek: false, beside: null, sent: null }

const params = new URLSearchParams(window.location.search)
const pick = <K extends string>(all: ReadonlyArray<{ key: K }>, asked: string | null, otherwise: K): K =>
  all.find((one) => one.key === asked)?.key ?? otherwise

let state: LabState = {
  ...FRESH,
  d: pick(DIRECTIONS, params.get('d'), 'a'),
  m: Math.max(0, Math.min(3, Number(params.get('m') ?? '1') - 1 || 0)),
  where: pick(WHERE, params.get('w'), 'coordinator'),
  look: pick(LOOKS, params.get('look'), 'x'),
  dark: params.get('theme') === 'dark',
  narrow: params.get('narrow') === '1',
  still: params.get('still') === '1',
  // A: talking to it is in its room, so its moment 4 opens there.
  ...(params.get('d') === 'a' && params.get('m') === '4' && params.get('w') === null ? { where: 'room' as const } : {}),
  ...(params.get('peek') === '1' ? { peek: true } : {}),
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
    const moved =
      (change.d !== undefined && change.d !== state.d) ||
      (change.m !== undefined && change.m !== state.m) ||
      (change.where !== undefined && change.where !== state.where)
    const next = { ...state, ...(moved ? FRESH : {}), ...change }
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
