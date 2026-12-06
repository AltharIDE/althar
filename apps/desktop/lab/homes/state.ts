import { useEffect, useRef, useState } from 'react'

import { asleepKey, type Count, downKey, homesFor, type LabHome, type Standing } from './world'

/*
 * The window as it stands, live: which home it's on, each home's tabs and the
 * one that has the window (or, where every home is in the window, one set of
 * tabs across them), what's open over it, and the calls answered. Each
 * moment of the lab's bar starts it somewhere; from there it's the person's
 * to click around.
 */

export type DirectionKey = 'a' | 'b' | 'c'
export type Moment = 'switch' | 'switched' | 'down' | 'asleep' | 'connect'

export interface Tabs {
  /** Projects' ids, in order. */
  readonly open: readonly string[]
  /** The one with the window; null for Home. */
  readonly current: string | null
}

/** Where every home's projects share one set of tabs (C). */
export const ALL = '*'

export interface World {
  readonly homes: readonly LabHome[]
  /** The home the window is on (A, B). */
  readonly on: string
  /** By home (A, B), or one set for all (C, under ALL). */
  readonly tabs: Readonly<Record<string, Tabs>>
  readonly menu: boolean
  readonly dialog: 'connect' | 'manage' | null
  /** A home just connected: its welcome has the window. */
  readonly welcome: string | null
  readonly said: Readonly<Record<string, string>>
}

/** A home's tabs as it was left: its projects with something going on, or its first. */
const tabsOf = (home: LabHome): Tabs => {
  const busy = home.projects.filter((project) => project.running.length > 0 || project.needs.length > 0)
  return { open: (busy.length > 0 ? busy : home.projects.slice(0, 1)).map((project) => project.id), current: null }
}

const withStanding = (homes: readonly LabHome[], key: string, standing: Standing) =>
  homes.map((home) => (home.key === key ? { ...home, standing } : home))

export const initial = (d: DirectionKey, count: Count, moment: Moment): World => {
  let homes = homesFor(count)
  if (moment === 'down') homes = withStanding(homes, downKey(), 'down')
  if (moment === 'asleep') homes = withStanding(homes, asleepKey, d === 'b' ? 'asleep' : 'waking')
  const second = homes[1]
  const tabs: Record<string, Tabs> = Object.fromEntries(homes.map((home) => [home.key, tabsOf(home)]))
  // One set across every home: this computer's, then what each other home has going on, as far as the bar holds.
  const across = homes.flatMap((home) => (home.kind === 'here' ? tabsOf(home).open : tabsOf(home).open.slice(0, 1))).slice(0, 6)
  tabs[ALL] = { open: across, current: null }
  let on = 'here'
  if (count !== '1' && second !== undefined) {
    if (moment === 'switched') {
      on = second.key
      const first = second.projects[0]!.id
      tabs[second.key] = { ...tabs[second.key]!, current: first }
      tabs[ALL] = { ...tabs[ALL], current: first }
    }
    if (moment === 'down' && d === 'a') on = downKey()
    if (moment === 'asleep' && d !== 'b') {
      on = asleepKey
      const kestrel = homes.find((home) => home.key === asleepKey)!.projects[0]!.id
      if (d === 'c')
        tabs[ALL] = { open: tabs[ALL].open.includes(kestrel) ? tabs[ALL].open : [...tabs[ALL].open, kestrel], current: kestrel }
    }
  }
  return {
    homes,
    on,
    tabs,
    menu: d === 'a' && moment === 'switch',
    dialog: moment === 'connect' ? 'connect' : null,
    welcome: null,
    said: {},
  }
}

export interface Acts {
  readonly pick: (key: string) => void
  readonly select: (id: string | null) => void
  readonly close: (id: string) => void
  readonly openProject: (home: string, project: string) => void
  readonly back: (key: string) => void
  readonly answer: (key: string, said: string) => void
  readonly menu: (open: boolean) => void
  readonly dialog: (dialog: World['dialog']) => void
  readonly connected: (name: string, target: string) => void
}

/** How long a home takes to wake or come back: long enough to see the window not wait for it. */
const WAKE = 2600

export const useWorld = (d: DirectionKey, count: Count, moment: Moment): readonly [World, Acts] => {
  const [world, setWorld] = useState(() => initial(d, count, moment))
  const timers = useRef<number[]>([])
  useEffect(() => () => timers.current.forEach((timer) => clearTimeout(timer)), [])
  const live = (key: string) => {
    timers.current.push(window.setTimeout(() => setWorld((was) => ({ ...was, homes: withStanding(was.homes, key, 'live') })), WAKE))
  }
  // A home that starts waking (Asleep, picked) wakes by itself, as it would.
  useEffect(() => {
    for (const home of world.homes) if (home.standing === 'waking') live(home.key)
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- once, for the moment it starts on
  }, [])
  const scope = d === 'c' ? ALL : world.on
  const wake = (was: World, key: string) => {
    const home = was.homes.find((one) => one.key === key)
    if (home?.standing !== 'asleep') return was.homes
    live(key)
    return withStanding(was.homes, key, 'waking')
  }
  const acts: Acts = {
    pick: (key) =>
      setWorld((was) =>
        d === 'c' ? { ...was, menu: false, dialog: 'manage' } : { ...was, on: key, menu: false, welcome: null, homes: wake(was, key) },
      ),
    select: (id) => setWorld((was) => ({ ...was, welcome: null, tabs: { ...was.tabs, [scope]: { ...was.tabs[scope]!, current: id } } })),
    close: (id) =>
      setWorld((was) => {
        const tabs = was.tabs[scope]!
        const at = tabs.open.indexOf(id)
        const open = tabs.open.filter((one) => one !== id)
        const current = tabs.current === id ? (open[Math.min(at, open.length - 1)] ?? null) : tabs.current
        return { ...was, tabs: { ...was.tabs, [scope]: { open, current } } }
      }),
    openProject: (home, project) =>
      setWorld((was) => {
        const key = d === 'c' ? ALL : home
        const tabs = was.tabs[key] ?? { open: [], current: null }
        const open = tabs.open.includes(project) ? tabs.open : [...tabs.open, project]
        return {
          ...was,
          on: d === 'c' ? was.on : home,
          welcome: null,
          dialog: null,
          menu: false,
          homes: wake(was, home),
          tabs: { ...was.tabs, [key]: { open, current: project } },
        }
      }),
    back: (key) => {
      setWorld((was) => ({ ...was, menu: false, homes: withStanding(was.homes, key, 'waking') }))
      live(key)
    },
    answer: (key, said) => setWorld((was) => ({ ...was, said: { ...was.said, [key]: said } })),
    menu: (open) => setWorld((was) => ({ ...was, menu: open })),
    dialog: (dialog) => setWorld((was) => ({ ...was, dialog, menu: false })),
    connected: (name, target) =>
      setWorld((was) => {
        const key = `new-${was.homes.length}`
        const home: LabHome = { key, name: name.trim() || 'nas', kind: 'server', where: target, standing: 'live', projects: [] }
        return {
          ...was,
          homes: [...was.homes, home],
          tabs: { ...was.tabs, [key]: { open: [], current: null } },
          on: d === 'c' ? was.on : key,
          dialog: null,
          welcome: key,
        }
      }),
  }
  return [world, acts] as const
}
