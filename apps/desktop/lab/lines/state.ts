import { useSyncExternalStore } from 'react'

/** Today's lines, and the five directions. */
export type Direction = 'today' | 'a' | 'b' | 'c' | 'd' | 'e'
/** Whose thread: the coordinator's chat, or a task's. */
export type Place = 'chat' | 'task'
/** Where the last stretch stands: still happening, over, or stopped on something that needs the person. */
export type Moment = 'live' | 'over' | 'stuck'

export interface LabState {
  readonly dir: Direction
  readonly place: Place
  readonly moment: Moment
  /** How far the last stretch has come, by its steps (data.ts). */
  readonly at: number
  readonly playing: boolean
  readonly dark: boolean
  readonly narrow: boolean
  /** The sheet of every kind of line, in place of the window. */
  readonly kinds: boolean
}

export const DIRECTIONS: ReadonlyArray<{ readonly key: Direction; readonly hit: string; readonly label: string; readonly is: string }> = [
  { key: 'today', hit: '0', label: 'Today', is: 'Every line on its own, as the app draws them now.' },
  {
    key: 'a',
    hit: 'a',
    label: 'Between messages',
    is: 'Whatever stands between two messages is one line. It opens to a row for each thing.',
  },
  { key: 'b', hit: 'b', label: 'By story', is: 'One line for each story, rewritten as it goes, wherever it last moved.' },
  { key: 'c', hit: 'c', label: 'In the turn', is: 'No lines between messages. The turn’s own header says it, and its work holds it.' },
  { key: 'd', hit: 'd', label: 'At the foot', is: 'On the composer’s edge while it runs. Only outcomes stay in the thread.' },
  { key: 'e', hit: 'e', label: 'Mixed', is: 'In the turn while the agent works. Between messages, one line that opens to its stories.' },
]

const asked = new URLSearchParams(window.location.search)
const one = <T extends string>(name: string, of: ReadonlyArray<T>, otherwise: T): T =>
  of.find((value) => value === asked.get(name)) ?? otherwise

let state: LabState = {
  dir: one('d', ['today', 'a', 'b', 'c', 'd', 'e'], 'today'),
  place: one('p', ['chat', 'task'], 'chat'),
  moment: one('m', ['live', 'over', 'stuck'], 'over'),
  at: Number(asked.get('at') ?? -1),
  playing: false,
  dark: asked.get('dark') === '1',
  narrow: asked.get('narrow') === '1',
  kinds: asked.get('k') === '1',
}
const heard = new Set<() => void>()

export const lab = {
  get: () => state,
  set: (change: Partial<LabState>) => {
    state = { ...state, ...change }
    for (const listener of heard) listener()
  },
  subscribe: (listener: () => void) => {
    heard.add(listener)
    return () => void heard.delete(listener)
  },
}
export const useLab = () => useSyncExternalStore(lab.subscribe, lab.get)
