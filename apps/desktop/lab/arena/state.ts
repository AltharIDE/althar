import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks (the direction, A to D, and its moment, 1 to 5)
 * and what has been pressed in the window: which take shows, at which size,
 * which was chosen. Read from the address as the page loads (`?d=b&m=3`), so
 * a screenshot opens on one, and never written after: the app's router takes
 * any change to the address as a navigation.
 */

export const DIRECTIONS = [
  { key: 'a', label: 'A question in the chat', is: 'Two drawn answers to one ask, names hidden' },
  { key: 'b', label: 'Two artifacts', is: 'One room, two artifacts, a chat each' },
  { key: 'c', label: 'One task, two leads', is: 'Two branches of the real site, one merges' },
  { key: 'd', label: 'One part', is: 'Two takes on a part you point at, in place' },
] as const
export type Direction = (typeof DIRECTIONS)[number]['key']

export const MOMENTS = ['Brief', 'At work', 'Compare', 'Chosen', 'After'] as const
export const LAST = MOMENTS.length - 1

/** One of the two takes, by where it stands: the first is on the left. */
export type Side = 'one' | 'two'
export const SIDES: ReadonlyArray<Side> = ['one', 'two']
export const other = (side: Side): Side => (side === 'one' ? 'two' : 'one')

/** Who drew an entry. The entries are real: each model drew its own from the same words (README.md). */
export type Maker = 'opus' | 'sol'

export type Size = 'desktop' | 'phone'

export interface LabState {
  readonly d: Direction
  /** Which moment, from 0. */
  readonly m: number
  /** Whether the names are hidden until the pick: as the direction has it, until H says otherwise. */
  readonly hide: boolean | null
  /** Which model stands on the left where names are hidden: dealt as the page loads. */
  readonly dealt: Maker
  /** The take chosen, once one is. */
  readonly chosen: Side | null
  /** A: the take shown beside the chat, or both; D: the take in place, or the page as it was. */
  readonly shown: Side | 'both'
  readonly was: boolean
  readonly size: Size
  /** B: who the composer speaks to. */
  readonly to: Side | 'both'
  /** B: one take (an ordinary artifact), or two. */
  readonly second: boolean
  /** After the pick: the other take looked at again. */
  readonly peek: boolean
  /** A: the standing offer taken (the winner leads designs from now on). */
  readonly kept: boolean
  readonly narrow: boolean
}

/** What a new moment or direction starts afresh. */
const FRESH = { shown: 'one', was: false, size: 'desktop', to: 'both', second: true, peek: false } as const

const params = new URLSearchParams(window.location.search)
const asked = params.get('d')
const deal = params.get('deal')

let state: LabState = {
  ...FRESH,
  d: DIRECTIONS.find((one) => one.key === asked)?.key ?? 'a',
  m: Math.max(0, Math.min(LAST, Number(params.get('m') ?? '1') - 1 || 0)),
  hide: params.get('names') === 'hidden' ? true : params.get('names') === 'shown' ? false : null,
  dealt: deal === 'opus' || deal === 'sol' ? deal : Math.random() < 0.5 ? 'opus' : 'sol',
  chosen: params.get('pick') === 'two' ? 'two' : params.get('pick') === 'one' ? 'one' : null,
  kept: false,
  narrow: params.get('narrow') === '1',
  ...(params.get('size') === 'phone' ? { size: 'phone' as const } : {}),
  ...(params.get('shown') === 'two' ? { shown: 'two' as const } : params.get('shown') === 'both' ? { shown: 'both' as const } : {}),
  ...(params.get('was') === '1' ? { was: true } : {}),
  ...(params.get('peek') === '1' ? { peek: true } : {}),
}
const listeners = new Set<() => void>()

/** Whether the names are hidden now: in A and D until the pick, in B and C never, unless H says otherwise. */
export const hidden = (s: LabState) => s.m < 3 && (s.hide ?? (s.d === 'a' || s.d === 'd'))

/** Who drew the take on a side. Where names show, the first picked (Opus) is on the left; where they hide, as dealt. */
export const makerOf = (s: LabState, side: Side): Maker => {
  const first = (s.hide ?? (s.d === 'a' || s.d === 'd')) ? s.dealt : 'opus'
  return side === 'one' ? first : first === 'opus' ? 'sol' : 'opus'
}

/** The take chosen: the one pressed, or the left one where a moment after the pick was opened by the bar. */
export const chosenOf = (s: LabState): Side => s.chosen ?? 'one'

export const lab = {
  get: () => state,
  set: (change: Partial<LabState>) => {
    const moved = (change.d !== undefined && change.d !== state.d) || (change.m !== undefined && change.m !== state.m)
    const turned = change.d !== undefined && change.d !== state.d
    state = {
      ...state,
      ...(moved ? FRESH : {}),
      // Another direction, or back before the pick: nothing is chosen yet.
      ...(turned || (change.m !== undefined && change.m < 3) ? { chosen: null, kept: false } : {}),
      ...change,
    }
    for (const listener of listeners) listener()
  },
  choose: (side: Side) => lab.set({ m: 3, chosen: side, shown: side }),
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)
