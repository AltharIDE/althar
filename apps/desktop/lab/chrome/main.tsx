import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'
import './looks.css'

import { RouterProvider } from '@tanstack/react-router'
import { StrictMode, useEffect } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { makeRouter } from '../../src/renderer/router'
import { fakeHost } from '../../tests/fixtures'
import { ITEMS, type ItemId, lab, useLab } from './state.ts'
import { ALTHAR, makeClient, makeHomes, NEWS, TABS } from './world.ts'
import s from './lab.module.css'

/*
 * The chrome lab (README.md): the desktop app's window, whole, in the browser, on made-up data, with the lab's bar
 * under it. 1–8 pick the item, and take the window to where it shows; 0 and A, B, C… pick that item's direction, in
 * place. Every item keeps its pick, so they add up. F puts the window in full screen (no traffic lights), N narrows it
 * to the app's narrowest.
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
const services = { client, host, cache, feed: follow(client, cache) }
const router = makeRouter({ client, cache })

/** Where each item shows, in the window. */
const go = (item: ItemId) => {
  const project = (room: string, more: Record<string, string> = {}) =>
    void router.navigate({ to: '/projects/$projectId', params: { projectId: ALTHAR }, search: { room: room as never, ...more } })
  switch (item) {
    case 'mac':
    case 'full':
    case 'bar':
      return project('both')
    case 'run':
      return project('both')
    case 'merge':
      return void router.navigate({ to: '/threads/$threadId', params: { threadId: 'th_load-popover' } })
    case 'artifacts':
      return project('artifacts')
    case 'automations':
      return project('automations')
    case 'settings':
      return project('settings', { section: new URLSearchParams(window.location.search).get('section') ?? 'general' })
  }
}

/** Automations: one, as the person has, or two; the fake runtime reads it as the page loads. */
const two = window.localStorage.getItem('chrome-lab-autos') === '2'
const toggleTwo = () => {
  window.localStorage.setItem('chrome-lab-autos', two ? '1' : '2')
  window.location.reload()
}

function Bar() {
  const { item, picks, full, narrow } = useLab()
  const current = ITEMS.find((one) => one.id === item)!
  useEffect(() => {
    // Before the app's own keys: the lab's keys are the lab's.
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, select, [contenteditable="true"]') !== null))
        return
      const key = event.key.toUpperCase()
      const now = lab.get()
      const shown = ITEMS.find((one) => one.id === now.item)!
      const toItem = ITEMS.find((one) => one.key === key)
      const toDirection = shown.directions.find((one) => one.key === key)
      const act =
        toItem !== undefined
          ? () => {
              lab.set({ item: toItem.id })
              go(toItem.id)
            }
          : toDirection !== undefined
            ? () => lab.pick(shown.id, toDirection.id)
            : key === 'Z'
              ? () => lab.set({ full: !now.full })
              : key === 'N'
                ? () => lab.set({ narrow: !now.narrow })
                : key === 'M' && now.item === 'automations'
                  ? toggleTwo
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
      <span className={s.choice} role="group" aria-label="Item">
        {ITEMS.map((one) => (
          <button
            key={one.id}
            type="button"
            aria-pressed={one.id === item}
            onClick={() => {
              lab.set({ item: one.id })
              go(one.id)
            }}
          >
            <kbd>{one.key}</kbd> {one.name}
            {picks[one.id] !== 'today' && <i className={s.picked} />}
          </button>
        ))}
      </span>
      <span className={s.gap} />
      <span className={s.choice} role="group" aria-label={current.name}>
        {current.directions.map((one) => (
          <button key={one.id} type="button" aria-pressed={picks[item] === one.id} onClick={() => lab.pick(item, one.id)}>
            <kbd>{one.key}</kbd> {one.name}
          </button>
        ))}
      </span>
      {item === 'automations' && (
        <button type="button" aria-pressed={two} onClick={toggleTwo}>
          <kbd>M</kbd> Two of them
        </button>
      )}
      <span className={s.rule} />
      <button type="button" aria-pressed={full} onClick={() => lab.set({ full: !full })}>
        <kbd>Z</kbd> Full screen
      </button>
      <button type="button" aria-pressed={narrow} onClick={() => lab.set({ narrow: !narrow })}>
        <kbd>N</kbd> Narrow
      </button>
    </div>
  )
}

/** macOS's traffic lights, where the system draws them over the window's bar: gone in full screen. */
function Lights() {
  const { full } = useLab()
  if (full) return null
  return (
    <span className={s.lights} aria-hidden="true">
      <i />
      <i />
      <i />
    </span>
  )
}

/** For a screenshot, what the address asks to be open once the window is drawn: ?open=run, the Run menu's place picker. */
const OPENS: Record<string, () => HTMLElement | undefined> = {
  run: () => [...document.querySelectorAll<HTMLElement>('header button')].find((one) => one.textContent?.trim() === 'main'),
}

function Lab() {
  const { narrow } = useLab()
  useEffect(() => {
    const to = new URLSearchParams(window.location.search).get('to')
    // Any place in the window, for a screenshot: ?to=/settings/tasks.
    if (to !== null) void router.navigate({ to: to as never })
    else if (window.location.hash === '' || window.location.hash === '#/') go(lab.get().item)
    const open = OPENS[new URLSearchParams(window.location.search).get('open') ?? '']
    if (open === undefined) return
    let tries = 0
    const timer = window.setInterval(() => {
      const found = open()
      tries += 1
      if (found !== undefined || tries > 40) window.clearInterval(timer)
      found?.click()
    }, 150)
    return () => window.clearInterval(timer)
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
