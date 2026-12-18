import type { QueryClient } from '@tanstack/react-query'

import type { HomesHost, HomeState, HomesOverview, RemoteHome } from '../../../src/homes/homes'
import { lab } from '../state'
import { PC_PROJECTS, WSL_PROJECTS } from '../world'
import { wsl } from './wsl'

/*
 * The lab's homes host: what main would say of this PC's homes. Today, This PC alone (and, crowded, a server). Once
 * Ubuntu (a WSL distro) is a home, it's saved beside This PC and the window can go there, which the lab does in place:
 * the same window reads Ubuntu's projects, as a home's own window would.
 */

/** A WSL distro's connection, as the lab writes it: wsl.exe runs althar-host in it over stdio, as ssh does on a server. */
export const UBUNTU: RemoteHome = {
  id: `remote_${'a'.repeat(32)}`,
  name: 'Ubuntu',
  homeId: `home_${'b'.repeat(32)}`,
  ssh: { target: 'wsl+Ubuntu' },
}
const STUDIO: RemoteHome = {
  id: `remote_${'5'.repeat(32)}`,
  name: 'studio',
  homeId: `home_${'6'.repeat(32)}`,
  ssh: { target: 'maya@studio' },
}

interface Router {
  navigate: (to: never) => unknown
}

let goTo: ((onWsl: boolean) => Promise<void>) | null = null
/** The window to Ubuntu once it's a home, or back to This PC. */
export const goHome = (onWsl: boolean) => void goTo?.(onWsl)

/** A project as a home's shelf shows it: its mark, and a task under way (docs-site is quiet). */
const shelved = (one: { readonly id: string; readonly name: string; readonly ink: string }) => ({
  id: one.id,
  name: one.name,
  ink: one.ink,
  working: one.name === 'docs-site' ? 0 : 1,
  yours: 0,
})

export const makeHomes = ({ cache, router }: { cache: QueryClient; router: Router }): HomesHost => {
  const off = () => () => undefined
  const nothing = async () => undefined
  const saved = (): ReadonlyArray<RemoteHome> => {
    const { many, ubuntu } = wsl.get()
    // D keeps WSL inside This PC's home: no home of its own.
    const wslHome = ubuntu === 'home' && lab.get().pick !== 'd' && lab.get().pick !== 'today'
    return [...(wslHome ? [UBUNTU] : []), ...(many ? [STUDIO] : [])]
  }
  const state = (): HomeState =>
    lab.get().onWsl
      ? { current: { kind: 'ssh', home: UBUNTU }, connection: 'connected' }
      : { current: { kind: 'local' }, connection: 'local' }
  const overview = (): HomesOverview => ({
    homes: saved(),
    windows: Object.fromEntries(saved().map((one) => [one.homeId, 'connected' as const])),
    // Each home's projects, by their marks, as main knows them: This PC's, and the distro's once it's a home.
    projects: {
      local: { live: true, list: PC_PROJECTS.map(shelved) },
      ...(saved().includes(UBUNTU) ? { [UBUNTU.homeId as string]: { live: lab.get().onWsl, list: WSL_PROJECTS.map(shelved) } } : {}),
    },
    opened: {},
  })
  const stateListeners = new Set<(state: HomeState) => void>()
  const overviewListeners = new Set<(overview: HomesOverview) => void>()
  const tell = () => {
    for (const listener of stateListeners) listener(state())
    for (const listener of overviewListeners) listener(overview())
  }
  lab.subscribe(tell)
  wsl.subscribe(tell)
  goTo = async (onWsl: boolean) => {
    lab.set({ onWsl })
    wsl.set({ dialog: false })
    await cache.invalidateQueries()
    void router.navigate({ to: '/' } as never)
  }
  return {
    state: async () => state(),
    list: async () => saved(),
    overview: async () => overview(),
    inspect: async () => Promise.reject(new Error('Not in the lab')),
    connect: nothing,
    save: nothing,
    open: async (id: string) => goTo?.(id === UBUNTU.id),
    openApart: async (id: string) => goTo?.(id === UBUNTU.id),
    openNew: nothing,
    rename: nothing,
    change: nothing,
    forget: nothing,
    restore: nothing,
    cancelCheck: nothing,
    reconnect: nothing,
    report: () => undefined,
    editors: async () => [
      { id: 'vscode', name: 'VS Code' },
      { id: 'cursor', name: 'Cursor' },
    ],
    openInEditor: async () => true,
    onState: (listener: (state: HomeState) => void) => {
      stateListeners.add(listener)
      return () => stateListeners.delete(listener)
    },
    onOverview: (listener: (overview: HomesOverview) => void) => {
      overviewListeners.add(listener)
      return () => overviewListeners.delete(listener)
    },
    onOpen: off,
    onProject: off,
    onNewProject: off,
  } as unknown as HomesHost
}
