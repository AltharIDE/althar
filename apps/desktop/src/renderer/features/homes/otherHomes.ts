import { useEffect } from 'react'

import type { HomeState, HomesHost, HomesOverview } from '../../../homes/homes'
import { device } from '../../shared/words/device'
import { homeProblem, homesUi, keyOf, livenessOf, useHomesOverview, useHomeState, useHomesUi } from './useHomes'

/*
 * The window's homes as it goes between them in place (main/windows/
 * windowPlaces.ts): every home it can go to, with what waits on the person in
 * each and what runs there, as main counts them from the windows on them
 * (glances.ts), live while one is connected, the one it's on said apart; and
 * going to one, which shows in the window at once and lasts until the home's
 * own window has taken its place.
 */

export interface AHome {
  /** What main opens it by: `local`, or its saved id. */
  readonly id: string
  /** What main files its window and projects under: `local`, or its identity. */
  readonly key: string
  readonly name: string
  readonly local: boolean
  /** Calls waiting on the person there, where a window on it reads them now; 0 where none does. */
  readonly yours: number
  /** Tasks under way there, the same. */
  readonly working: number
  /** A window on it reads it now, parked or shown. */
  readonly live: boolean
}

/** Every home but the window's own, this computer first, each with what it last said of its projects. */
export const othersOf = (here: HomeState, overview: HomesOverview | null): AHome[] => {
  const own = keyOf(here.current.kind === 'local' ? 'local' : here.current.home)
  const of = (key: string) => {
    const projects = overview?.projects[key]
    const live = projects?.live === true
    const sum = (pick: (one: { working: number; yours: number }) => number) =>
      live ? (projects?.list.reduce((total, one) => total + pick(one), 0) ?? 0) : 0
    return { live, yours: sum((one) => one.yours), working: sum((one) => one.working) }
  }
  const homes: AHome[] = [
    { id: 'local', key: 'local', name: device.This, local: true, ...of('local') },
    ...(overview?.homes ?? []).map((home) => ({ id: home.id, key: home.homeId, name: home.name, local: false, ...of(home.homeId) })),
  ]
  return homes.filter((home) => home.key !== own)
}

/** Whether the window has another home to go to: a saved home, or this computer from a home's window. */
export const goesElsewhere = (here: HomeState, overview: HomesOverview | null) =>
  here.current.kind !== 'local' || (overview?.homes.length ?? 0) > 0

/**
 * How a home stands in the homes' menu, after its name: how many calls wait on the person there (a number), or else
 * how many tasks run there, that its connection dropped, or when it was last opened (words); nothing for this computer
 * with nothing going on.
 */
export const standingOf = (
  home: AHome,
  overview: HomesOverview | null,
  ago: (at: number | undefined) => string,
): number | string | null => {
  if (home.yours > 0) return home.yours
  if (home.working > 0) return `${home.working} running`
  if (home.local) return null
  const saved = overview?.homes.find((one) => one.id === home.id)
  if (saved !== undefined && livenessOf(overview, saved) === 'down') return 'Disconnected'
  return ago(overview?.opened[home.id])
}

/**
 * The window's homes, and going to one: in this window's place, at once as far as the window can show it (the menu
 * closes, and the home's name and a spinner take the chip until its window takes the place), or `apart`, in a window
 * of its own. A home that can't be gone to says why, in the menu, opened again.
 */
export const useOtherHomes = (homes: HomesHost | undefined) => {
  const here = useHomeState(homes)
  const overview = useHomesOverview(homes)
  const { going } = useHomesUi()
  // The window hidden, its place taken, or another window in front: nothing is under way here any more.
  useEffect(() => {
    if (going === null) return
    const settle = () => homesUi.set({ going: null })
    const hidden = () => {
      if (document.visibilityState === 'hidden') settle()
    }
    document.addEventListener('visibilitychange', hidden)
    window.addEventListener('blur', settle)
    // Where main brought another window forward without this one losing focus, as a quiet run does.
    const timer = setTimeout(settle, 20_000)
    return () => {
      document.removeEventListener('visibilitychange', hidden)
      window.removeEventListener('blur', settle)
      clearTimeout(timer)
    }
  }, [going])
  const go = (home: Pick<AHome, 'id' | 'name'>, apart = false) => {
    if (homes === undefined) return
    const opening = apart && homes.openApart !== undefined ? homes.openApart(home.id) : homes.open(home.id)
    homesUi.set({ menu: false, problem: null, going: apart ? null : home.name })
    void opening.catch((error: unknown) => homesUi.set({ going: null, problem: homeProblem(error), menu: homesUi.get().chips > 0 }))
  }
  return { here, overview, others: here === null ? [] : othersOf(here, overview), going, go }
}
