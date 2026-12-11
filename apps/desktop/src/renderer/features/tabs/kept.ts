import { useLayoutEffect } from 'react'

import type { Client } from '../../data/client'
import { useServices } from '../../data/Services'
import type { ProjectSearch } from '../project/search'

/*
 * The screens the window keeps, so going back to a place is instant: the
 * home's, and the last few projects' and tasks' screens the person was on,
 * each as they left it (scrolled where it was, the view it was on, what it was reading).
 * The route of the place on show says so; the others stay mounted and
 * hidden (`KeptScreens`), doing nothing, until the person goes back to one or it
 * falls out: past the last `KEEP` of its kind, or once its project has no tab.
 * And one task's screen drawn ahead, hidden, as the person reaches for it
 * (`prepare`), so it opens as one kept does: shown, it is kept as any; another
 * shown, it goes.
 */

/** How many screens of each kind are kept, the one on show among them. */
export const KEEP = { home: 1, project: 4, thread: 3 } as const

/**
 * A place whose screen is kept: the home, with the chat it has open, by its task; a project, with what its address last
 * asked of it; or a task's thread.
 */
export type KeptPlace =
  | { readonly kind: 'home'; readonly chat?: string }
  | { readonly kind: 'project'; readonly projectId: string; readonly search: ProjectSearch }
  | { readonly kind: 'thread'; readonly threadId: string }

export interface KeptScreen {
  readonly key: string
  readonly place: KeptPlace
  /** Counts the times its route asked for it: a project's screen takes what its address asks anew each time. */
  readonly visit: number
}

export interface KeptState {
  /** In the order they were first shown, which never changes while kept: a screen moved in the page would lose its scroll. */
  readonly screens: ReadonlyArray<KeptScreen>
  /** The key of the one on show, if any is. */
  readonly shown: string | null
  /** A task's screen drawn ahead and never shown yet: it comes after the others, where it stays once shown. */
  readonly ahead: KeptScreen | null
}

export interface KeptStore {
  readonly subscribe: (listener: () => void) => () => void
  readonly get: () => KeptState
  /** Its route shows a place: its screen is kept from now, and the oldest of its kind past `KEEP` goes. */
  readonly show: (place: KeptPlace) => void
  /** Its route no longer shows it: it stays, hidden. */
  readonly hide: (key: string) => void
  /** Only what `keeps` says stays; the one on show always does. */
  readonly keepOnly: (keeps: (place: KeptPlace) => boolean) => void
  /** The person reaches for a place: its screen is drawn ahead, hidden, in place of any drawn ahead before, unless it is kept. */
  readonly prepare: (place: KeptPlace) => void
  /** The chat the home had open when it was last shown, which the Home tab opens it on again; none once it is let go. */
  readonly homeChat: () => string | undefined
  /** The home's open chat let go while the home isn't shown (it was made a task elsewhere): the Home tab opens the home bare. */
  readonly leaveHomeChat: () => void
}

export const keyOf = (place: KeptPlace) =>
  place.kind === 'home' ? 'home:' : place.kind === 'project' ? `project:${place.projectId}` : `thread:${place.threadId}`

const make = (): KeptStore => {
  let state: KeptState = { screens: [], shown: null, ahead: null }
  // Keys, the most recently shown last.
  let recent: ReadonlyArray<string> = []
  const listeners = new Set<() => void>()
  const set = (next: KeptState) => {
    if (next.screens === state.screens && next.shown === state.shown && next.ahead === state.ahead) return
    state = next
    listeners.forEach((listener) => listener())
  }
  return {
    subscribe: (listener) => {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    get: () => state,
    show: (place) => {
      const key = keyOf(place)
      const was = state.screens.find((screen) => screen.key === key)
      const screen = { key, place, visit: (was?.visit ?? 0) + 1 }
      recent = [...recent.filter((one) => one !== key), key]
      const kind = recent.filter((one) => one.startsWith(`${place.kind}:`))
      const gone = new Set(kind.slice(0, Math.max(0, kind.length - KEEP[place.kind])))
      recent = recent.filter((one) => !gone.has(one))
      // One already kept stays where it is in the page; a new one goes after the others, where one drawn ahead already is.
      const screens = was === undefined ? [...state.screens, screen] : state.screens.map((one) => (one.key === key ? screen : one))
      set({ screens: screens.filter((one) => !gone.has(one.key)), shown: key, ahead: null })
    },
    hide: (key) => {
      if (state.shown === key) set({ ...state, shown: null })
    },
    keepOnly: (keeps) => {
      const left = state.screens.filter((screen) => screen.key === state.shown || keeps(screen.place))
      const ahead = state.ahead !== null && keeps(state.ahead.place) ? state.ahead : null
      if (left.length === state.screens.length && ahead === state.ahead) return
      const keys = new Set(left.map((screen) => screen.key))
      recent = recent.filter((key) => keys.has(key))
      set({ ...state, screens: left.length === state.screens.length ? state.screens : left, ahead })
    },
    prepare: (place) => {
      const key = keyOf(place)
      if (state.ahead?.key === key || state.screens.some((screen) => screen.key === key)) return
      set({ ...state, ahead: { key, place, visit: 0 } })
    },
    homeChat: () => {
      const home = state.screens.find((screen) => screen.place.kind === 'home')?.place
      return home?.kind === 'home' ? home.chat : undefined
    },
    leaveHomeChat: () => {
      const home = state.screens.find((screen) => screen.place.kind === 'home')
      if (home === undefined || home.place.kind !== 'home' || home.place.chat === undefined) return
      const bare: KeptScreen = { ...home, place: { kind: 'home' } }
      set({ ...state, screens: state.screens.map((screen) => (screen === home ? bare : screen)) })
    },
  }
}

const stores = new WeakMap<Client, KeptStore>()

/** One store a client, as the tabs' is: a test's window starts with none kept. */
export const keptStoreOf = (client: Client): KeptStore => {
  const found = stores.get(client)
  if (found !== undefined) return found
  const made = make()
  stores.set(client, made)
  return made
}

/** A route says its place is on show, while it is: its screen shows, kept from then on. */
export const useShown = (place: KeptPlace) => {
  const store = keptStoreOf(useServices().client)
  const key = keyOf(place)
  const search = place.kind === 'project' ? place.search : place.kind === 'home' ? (place.chat ?? null) : null
  // Before the frame is painted, so the screen that shows is never a frame behind the address.
  useLayoutEffect(() => {
    store.show(place)
    return () => store.hide(key)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- the place is its key and, for a project or the home, what its address asks
  }, [store, key, search])
}
