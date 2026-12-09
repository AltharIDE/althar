import { useSyncExternalStore } from 'react'

/*
 * What the lab's bar picks, kept across reloads; the address picks it on load, for a screenshot
 * (`?item=mac&mac=b&fs=1`). Every item keeps its own direction, so picks add up: a This Mac
 * picked under 1 stays while 4 is looked at.
 */

export interface Direction {
  readonly id: string
  /** Its key on the bar: 0 for today's, then A, B, C… */
  readonly key: string
  readonly name: string
}

export interface Item {
  readonly id: ItemId
  readonly key: string
  readonly name: string
  readonly directions: ReadonlyArray<Direction>
}

const today: Direction = { id: 'today', key: '0', name: 'Today' }

export const ITEMS = [
  {
    id: 'mac',
    key: '1',
    name: 'This Mac',
    directions: [
      today,
      { id: 'a', key: 'A', name: 'Quiet' },
      { id: 'b', key: 'B', name: 'Glyph' },
      { id: 'c', key: 'C', name: 'Crumb' },
      { id: 'd', key: 'D', name: 'Tile' },
    ],
  },
  {
    id: 'merge',
    key: '2',
    name: 'Merges after checks',
    directions: [
      today,
      { id: 'a', key: 'A', name: 'One control' },
      { id: 'b', key: 'B', name: 'Checks line' },
      { id: 'c', key: 'C', name: 'Route lit' },
    ],
  },
  {
    id: 'full',
    key: '3',
    name: 'Full screen',
    directions: [today, { id: 'a', key: 'A', name: 'Shift left' }],
  },
  {
    id: 'bar',
    key: '4',
    name: 'Coordinator bar',
    directions: [
      today,
      { id: 'a', key: 'A', name: 'Refined' },
      { id: 'b', key: 'B', name: 'One bar' },
      { id: 'c', key: 'C', name: 'At the composer' },
      { id: 'd', key: 'D', name: 'Floating' },
    ],
  },
  {
    id: 'run',
    key: '5',
    name: 'Run menu',
    directions: [today, { id: 'a', key: 'A', name: 'Gone' }, { id: 'b', key: 'B', name: 'One line' }, { id: 'c', key: 'C', name: 'Info' }],
  },
  {
    id: 'artifacts',
    key: '6',
    name: 'Artifacts',
    directions: [
      today,
      { id: 'a', key: 'A', name: 'One row' },
      { id: 'b', key: 'B', name: 'Search first' },
      { id: 'c', key: 'C', name: 'Shelf' },
      { id: 'd', key: 'D', name: 'Spotlight' },
      { id: 'e', key: 'E', name: 'Rail' },
      { id: 'f', key: 'F', name: 'Sentence' },
    ],
  },
  {
    id: 'automations',
    key: '7',
    name: 'Automations',
    directions: [
      today,
      { id: 'a', key: 'A', name: 'Week' },
      { id: 'b', key: 'B', name: 'Ideas' },
      { id: 'c', key: 'C', name: 'Wide' },
      { id: 'd', key: 'D', name: 'Ghost' },
      { id: 'e', key: 'E', name: 'Posters' },
      { id: 'f', key: 'F', name: 'Lately' },
    ],
  },
  {
    id: 'settings',
    key: '8',
    name: 'Settings',
    directions: [
      today,
      { id: 'a', key: 'A', name: 'The system' },
      { id: 'b', key: 'B', name: 'Grouped' },
      { id: 'parts', key: 'P', name: 'Its parts' },
    ],
  },
] as const satisfies ReadonlyArray<Omit<Item, 'id'> & { id: string }>

export type ItemId = (typeof ITEMS)[number]['id']

export interface LabState {
  readonly item: ItemId
  /** Each item's direction, by its id. */
  readonly picks: Readonly<Record<ItemId, string>>
  /** The window full screen: no traffic lights. */
  readonly full: boolean
  readonly narrow: boolean
}

const KEPT = 'chrome-lab'
const kept = ((): Partial<LabState> => {
  try {
    return JSON.parse(window.localStorage.getItem(KEPT) ?? '{}') as Partial<LabState>
  } catch {
    return {}
  }
})()
const params = new URLSearchParams(window.location.search)
const itemOf = (value: string | null | undefined): ItemId | undefined => ITEMS.find((one) => one.id === value)?.id

const picks = Object.fromEntries(
  ITEMS.map((one) => {
    const asked = params.get(one.id) ?? kept.picks?.[one.id]
    return [one.id, one.directions.some((d) => d.id === asked) ? asked : 'today']
  }),
) as Record<ItemId, string>

let state: LabState = {
  item: itemOf(params.get('item')) ?? itemOf(kept.item) ?? 'mac',
  picks,
  full: params.has('fs') ? params.get('fs') === '1' : (kept.full ?? false),
  narrow: params.has('narrow') ? params.get('narrow') === '1' : (kept.narrow ?? false),
}
const listeners = new Set<() => void>()

const paint = () => {
  document.documentElement.dataset.theme = 'light'
  for (const one of ITEMS) document.documentElement.dataset[`lab${one.id[0]!.toUpperCase()}${one.id.slice(1)}`] = state.picks[one.id]
  document.documentElement.dataset.labFull = state.full ? '1' : '0'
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
  pick: (item: ItemId, direction: string) => lab.set({ picks: { ...state.picks, [item]: direction } }),
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
}

export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)

/** One item's direction, as the seams read it. */
export const usePick = (item: ItemId): string => useLab().picks[item]

/** Full screen, as the bar's seam reads it: only where the Full screen item's direction shifts the bar left. */
export const useFullShift = (): boolean => {
  const { full, picks } = useLab()
  return full && picks.full !== 'today'
}
