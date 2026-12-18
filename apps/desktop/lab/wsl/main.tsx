import './windows.ts'
import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { RouterProvider } from '@tanstack/react-router'
import { StrictMode, useEffect } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { makeRouter } from '../../src/renderer/router'
import { HomeConnections } from '../../src/renderer/features/homes/HomeConnections'
import { fakeHost } from '../../tests/fixtures'
import { makeHomes } from './directions/wslHomes'
import { labPickFolders } from './directions/LabWslFolder'
import { WslDialogHere } from './directions/WslDialog'
import { useWsl, wsl } from './directions/wsl'
import { DIRECTIONS, lab, useLab } from './state.ts'
import { makeClient, NEWS, TABS } from './world.ts'
import s from './lab.module.css'

/*
 * The WSL lab (README.md): the desktop app's window, whole, in the browser, as it is on a PC with Windows and WSL, on
 * made-up data, with the lab's bar under it. 0 is today's; A–D the directions (state.ts). M gives the PC four distros and
 * a server that's a home already, E WSL with no distro, N narrows the window to the app's narrowest, T turns it dark.
 */

// For a screenshot (?shot=1), nothing arrives moving: what enters is there at once, as with reduced motion.
if (new URLSearchParams(window.location.search).has('shot')) {
  document.documentElement.dataset.shot = ''
  const media = window.matchMedia.bind(window)
  window.matchMedia = (query: string) =>
    query.includes('prefers-reduced-motion') ? ({ ...media(query), matches: true, media: query } as MediaQueryList) : media(query)
}

// The tabs this window keeps, the same at every load.
window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))
// Althar's own tab, its news looked at and closed, as the person's window has it.
window.localStorage.setItem(NEWS, JSON.stringify({ seen: '99.0.0', closed: true }))

const client = makeClient()
const cache = makeQueryClient()
const router = makeRouter({ client, cache })
// A PC with Windows: This PC, Windows' caption buttons drawn by the app, Ctrl for its keys.
const host = fakeHost({ platform: 'win32', homes: makeHomes({ cache, router }), pickFolders: labPickFolders })
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })
const services = { client, host, cache, feed: follow(client, cache) }

/** Where the window goes when a direction is picked: its home. */
const goHome = () => void router.navigate({ to: '/' })

/** A direction picked, from the start: This PC's window, no WSL home yet. */
const start = (pick: (typeof DIRECTIONS)[number]['id']) => {
  lab.set({ pick, onWsl: false })
  wsl.reset()
  void cache.invalidateQueries()
  goHome()
}
/** WSL's distros as the bar picks them, from the start. */
const distros = (which: 'one' | 'many' | 'none') => {
  lab.set({ onWsl: false })
  wsl.reset(which)
  void cache.invalidateQueries()
  goHome()
}

function Bar() {
  const { pick, narrow, dark } = useLab()
  const { many, distros: found } = useWsl()
  useEffect(() => {
    // Before the app's own keys: the lab's keys are the lab's.
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, select, [contenteditable="true"]') !== null))
        return
      const key = event.key.toUpperCase()
      const now = lab.get()
      const to = DIRECTIONS.find((one) => one.key === key)
      const act =
        to !== undefined
          ? () => start(to.id)
          : key === 'M'
            ? () => distros(wsl.get().many ? 'one' : 'many')
            : key === 'E'
              ? () => distros(wsl.get().distros.length === 0 ? 'one' : 'none')
              : key === 'N'
                ? () => lab.set({ narrow: !now.narrow })
                : key === 'T'
                  ? () => lab.set({ dark: !now.dark })
                  : null
      if (act === null) return
      event.preventDefault()
      event.stopImmediatePropagation()
      act()
    }
    window.addEventListener('keydown', onKey, { capture: true })
    return () => window.removeEventListener('keydown', onKey, { capture: true })
  }, [])
  return (
    <div className={s.bar} role="toolbar" aria-label="Lab">
      {DIRECTIONS.map((one, at) => (
        <span key={one.id} className={s.choice}>
          {at === 1 && <span className={s.rule} />}
          <button type="button" aria-pressed={pick === one.id} onClick={() => start(one.id)}>
            <kbd>{one.key}</kbd> {one.name}
          </button>
        </span>
      ))}
      <span className={s.gap} />
      <button type="button" aria-pressed={many} onClick={() => distros(many ? 'one' : 'many')}>
        <kbd>M</kbd> Crowded
      </button>
      <button type="button" aria-pressed={found.length === 0} onClick={() => distros(found.length === 0 ? 'one' : 'none')}>
        <kbd>E</kbd> No distro
      </button>
      <button type="button" aria-pressed={narrow} onClick={() => lab.set({ narrow: !narrow })}>
        <kbd>N</kbd> Narrow
      </button>
      <button type="button" aria-pressed={dark} onClick={() => lab.set({ dark: !dark })}>
        <kbd>T</kbd> Dark
      </button>
    </div>
  )
}

function Lab() {
  const { narrow } = useLab()
  useEffect(() => {
    const to = new URLSearchParams(window.location.search).get('to')
    // Any place in the window, for a screenshot: ?to=/projects/p_api.
    if (to !== null) void router.navigate({ to: to as never })
    else goHome()
  }, [])
  return (
    <div className={s.lab}>
      <div className={s.desk}>
        <div className={s.window} data-narrow={narrow || undefined} data-lab-window>
          <ServicesProvider value={services}>
            <HomeConnections host={host} />
            <RouterProvider router={router} />
            <WslDialogHere />
          </ServicesProvider>
        </div>
      </div>
      <Bar />
    </div>
  )
}

const root = document.getElementById('root')
if (root !== null)
  createRoot(root).render(
    <StrictMode>
      <Lab />
    </StrictMode>,
  )
