import { useSyncExternalStore } from 'react'

/*
 * WSL as the lab's made-up PC has it: its distros, as main would read them (wsl.exe --list --verbose, the registry), and
 * the one being made a home, a step at a time, as main would run the setup through wsl.exe rather than ssh. The address
 * picks a state for a screenshot: `&many=1` four distros and a server already a home, `&none=1` WSL with no distro,
 * `&ubuntu=setting&at=2` a setup at its third step, `&ubuntu=home` Ubuntu a home already, `&dialog=1` its dialog open,
 * `&folder=1` a folder in Ubuntu picked on New project.
 */

export interface Distro {
  readonly name: string
  /** WSL 1 or 2: a home runs in WSL 2 alone. */
  readonly version: 1 | 2
  readonly running: boolean
  /** WSL's default distro, the one `wsl` opens. */
  readonly default?: boolean
  /** What it says it is, once looked at (/etc/os-release). */
  readonly release?: string
}

const ONE: ReadonlyArray<Distro> = [{ name: 'Ubuntu', version: 2, running: true, default: true, release: 'Ubuntu 24.04.1 LTS' }]
const MANY: ReadonlyArray<Distro> = [
  ...ONE,
  { name: 'Debian', version: 2, running: false, release: 'Debian GNU/Linux 12' },
  { name: 'kali-linux', version: 2, running: false, release: 'Kali GNU/Linux Rolling' },
  { name: 'Ubuntu-20.04', version: 1, running: false, release: 'Ubuntu 20.04.6 LTS' },
]

/** The setup's steps through wsl.exe: no server to reach or key to trust, and althar-host comes from this PC. */
export const STEPS = ['Start {distro}', 'Look it over', 'Put althar-host there', 'Start it', 'Find its agents'] as const
export const DONE = STEPS.length

export interface WslState {
  /** WSL's distros on this PC; none where WSL has none. */
  readonly distros: ReadonlyArray<Distro>
  /** Several distros, and a server that's a home already: the crowded case. */
  readonly many: boolean
  /** Ubuntu as a home: not yet, being set up, or one. */
  readonly ubuntu: 'none' | 'setting' | 'home'
  /** The distro being set up, or picked to be. */
  readonly picked: string
  /** The step a setup is at, by its index in STEPS; DONE once done. */
  readonly at: number
  /** The WSL dialog is open. */
  readonly dialog: boolean
  /** A folder in a distro, picked on New project: its UNC path. */
  readonly folder: string | null
  /** D: the folder's project runs in WSL, not in Windows. */
  readonly runsInWsl: boolean
}

const params = new URLSearchParams(window.location.search)
const many = params.get('many') === '1'
const initial = (): WslState => ({
  distros: params.get('none') === '1' ? [] : many ? MANY : ONE,
  many,
  ubuntu: (['none', 'setting', 'home'] as const).find((one) => one === params.get('ubuntu')) ?? 'none',
  picked: 'Ubuntu',
  at: Number(params.get('at') ?? (params.get('ubuntu') === 'home' ? DONE : 0)),
  dialog: params.get('dialog') === '1',
  folder: params.get('folder') === '1' ? '\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api' : null,
  runsInWsl: true,
})

let state = initial()
const listeners = new Set<() => void>()
let timer: ReturnType<typeof setTimeout> | null = null
/** What a setup that's done does next: the window goes to the home it made, as connecting a home does. */
let onDone: (() => void) | null = null

export const wsl = {
  get: () => state,
  set: (change: Partial<WslState>) => {
    state = { ...state, ...change }
    for (const listener of listeners) listener()
  },
  subscribe: (listener: () => void) => {
    listeners.add(listener)
    return () => listeners.delete(listener)
  },
  /** Back to the start, as a direction is picked: no WSL home yet. */
  reset: (distros?: 'one' | 'many' | 'none') => {
    if (timer !== null) clearTimeout(timer)
    timer = null
    const which = distros ?? (state.distros.length === 0 ? 'none' : state.many ? 'many' : 'one')
    state = {
      ...initial(),
      distros: which === 'none' ? [] : which === 'many' ? MANY : ONE,
      many: which === 'many',
      ubuntu: 'none',
      at: 0,
      dialog: false,
      folder: null,
    }
    for (const listener of listeners) listener()
  },
  /** Sets the picked distro up, a step at a time, as main would; `then`, once it's a home. */
  setUp: (distro: string, then?: () => void) => {
    if (timer !== null) clearTimeout(timer)
    onDone = then ?? null
    wsl.set({ ubuntu: 'setting', picked: distro, at: 0 })
    const next = () => {
      const at = state.at + 1
      if (at >= DONE) {
        timer = null
        wsl.set({ ubuntu: 'home', at: DONE })
        onDone?.()
        return
      }
      wsl.set({ at })
      timer = setTimeout(next, at === 2 ? 1600 : 900)
    }
    timer = setTimeout(next, 900)
  },
}

export const useWsl = () => useSyncExternalStore(wsl.subscribe, wsl.get)

/** A distro's line under its name: its WSL and whether it runs. */
export const distroLine = (distro: Distro) =>
  distro.version === 1 ? 'WSL 1 · a home needs WSL 2' : `WSL 2 · ${distro.running ? 'Running' : 'Stopped'}`

/** Where a home is, under its name in the menus: a WSL distro on this PC, or its SSH target. */
export const isWsl = (home: { readonly ssh?: { readonly target: string } } | null | undefined) =>
  home?.ssh?.target.startsWith('wsl+') === true
