import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'
import './looks.css'

import { RouterProvider } from '@tanstack/react-router'
import { StrictMode, useEffect } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { keys, makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { makeRouter } from '../../src/renderer/router'
import { fakeHost } from '../../tests/fixtures'
import { chatStore } from './directions/chats/engine'
import { DIRECTIONS, lab, useLab } from './state.ts'
import { makeClient, makeHomes, NEWS, TABS } from './world.ts'
import s from './lab.module.css'

/*
 * The home lab (README.md): the desktop app's window, whole, in the browser, on made-up data, with the lab's bar under
 * it. 0 is today's home; A–C a chat bound to no project; D–F a home with more use to it; G–J bolder. Q empties what needs you (the
 * home at rest), W narrows the window to the app's narrowest, T turns it dark.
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
const host = fakeHost({ homes: makeHomes() })
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })
const cache = makeQueryClient()
chatStore.bind(cache)
const services = { client, host, cache, feed: follow(client, cache) }
const router = makeRouter({ client, cache })

/** The home, wherever the window was. */
const goHome = () => void router.navigate({ to: '/' })

/** Quiet changes what the runtime says: the home is read again. */
const setQuiet = (quiet: boolean) => {
  lab.set({ quiet })
  void cache.invalidateQueries({ queryKey: keys.home })
}

function Bar() {
  const { pick, quiet, narrow, dark } = useLab()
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
          ? () => {
              lab.set({ pick: to.id })
              goHome()
            }
          : key === 'Q'
            ? () => setQuiet(!now.quiet)
            : key === 'W'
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
  // The round in view names its directions; the others show only their keys, so the bar keeps to one line.
  const inView = DIRECTIONS.find((one) => one.id === pick)?.round
  const round = (name: string, which: string) => (
    <span className={s.choice} role="group" aria-label={name} data-folded={(which !== inView && which !== 'today') || undefined}>
      <span className={s.choiceName}>{name}</span>
      {DIRECTIONS.filter((one) => one.round === which).map((one) => (
        <button
          key={one.id}
          type="button"
          aria-pressed={pick === one.id}
          title={one.name}
          onClick={() => {
            lab.set({ pick: one.id })
            goHome()
          }}
        >
          <kbd>{one.key}</kbd> <span className={s.choiceLabel}>{one.name}</span>
        </button>
      ))}
    </span>
  )
  return (
    <div className={s.bar} role="toolbar" aria-label="Lab">
      <span className={s.name}>Home</span>
      {round('', 'today')}
      <span className={s.rule} />
      {round('Chat', 'chat')}
      <span className={s.rule} />
      {round('More use', 'home')}
      <span className={s.rule} />
      {round('Calm', 'bold')}
      <span className={s.rule} />
      {round('Drawn', 'drawn')}
      <span className={s.gap} />
      <button type="button" aria-pressed={quiet} onClick={() => setQuiet(!quiet)}>
        <kbd>Q</kbd> Quiet
      </button>
      <button type="button" aria-pressed={narrow} onClick={() => lab.set({ narrow: !narrow })}>
        <kbd>W</kbd> Narrow
      </button>
      <button type="button" aria-pressed={dark} onClick={() => lab.set({ dark: !dark })}>
        <kbd>T</kbd> Dark
      </button>
    </div>
  )
}

/** macOS's traffic lights, where the system draws them over the window's bar. */
function Lights() {
  return (
    <span className={s.lights} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  )
}

function Lab() {
  const { narrow } = useLab()
  useEffect(() => {
    const to = new URLSearchParams(window.location.search).get('to')
    // Any place in the window, for a screenshot: ?to=/projects/p_althar.
    if (to !== null) void router.navigate({ to: to as never })
    else goHome()
  }, [])
  return (
    <div className={s.lab}>
      <div className={s.desk}>
        <div className={s.window} data-narrow={narrow || undefined} data-lab-window>
          <ServicesProvider value={services}>
            <RouterProvider router={router} />
          </ServicesProvider>
          <Lights />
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
