import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { useRouterState, RouterProvider } from '@tanstack/react-router'
import { StrictMode, useEffect } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { makeRouter } from '../../src/renderer/router'
import { PROJECT_GROUPS } from '../../src/renderer/features/projectSettings/sections'
import { GROUPS } from '../../src/renderer/features/settings/setting/sections'
import { fakeHost } from '../../tests/fixtures'
import { HEADERS, lab, LOOKS, useLab } from './state.ts'
import { ALTHAR, makeClient, makeHomes, NEWS, TABS } from './world.ts'
import s from './lab.module.css'

/*
 * The settings lab (README.md): the desktop app's window, whole, in the browser, on made-up data, with the lab's bar
 * under it. 0 and A, B, C pick the settings system's look, in place, on whichever settings page is open. P opens a
 * project's settings and S Althar's own; [ and ] step through the pages of the one open. N narrows the window to the
 * app's narrowest.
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

const PROJECT_PAGES = PROJECT_GROUPS.flat()
const ALTHAR_PAGES = GROUPS.flat()

const toProject = (section: string) =>
  void router.navigate({ to: '/projects/$projectId', params: { projectId: ALTHAR }, search: { room: 'settings', section } as never })
const toAlthar = (section: string) => void router.navigate({ to: '/settings/$section', params: { section } })

/** Where the window is: a project's settings page, Althar's, or elsewhere. */
const whereOf = (pathname: string, search: Record<string, unknown>) => {
  if (pathname.startsWith('/settings/')) return { area: 'althar' as const, section: pathname.slice('/settings/'.length) }
  if (pathname.startsWith('/projects/') && search.room === 'settings')
    return { area: 'project' as const, section: typeof search.section === 'string' ? search.section : 'general' }
  return { area: null, section: null }
}

/** The page before or after the one open, in its area's order. */
const step = (by: 1 | -1) => {
  const { location } = router.state
  const where = whereOf(location.pathname, location.search as Record<string, unknown>)
  if (where.area === null) return toProject('general')
  const pages: ReadonlyArray<string> = where.area === 'project' ? PROJECT_PAGES : ALTHAR_PAGES
  const at = Math.max(0, pages.indexOf(where.section ?? ''))
  const next = pages[(at + by + pages.length) % pages.length] ?? pages[0]!
  return where.area === 'project' ? toProject(next) : toAlthar(next)
}

function Bar() {
  const { look, narrow, header } = useLab()
  const location = useRouterState({ router, select: (state) => state.location })
  const where = whereOf(location.pathname, location.search as Record<string, unknown>)
  useEffect(() => {
    // Before the app's own keys: the lab's keys are the lab's.
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, select, [contenteditable="true"]') !== null))
        return
      const key = event.key.toUpperCase()
      const toLook = LOOKS.find((one) => one.key === key)
      const toHeader = HEADERS.find((one) => one.key === key)
      const act =
        toLook !== undefined
          ? () => lab.set({ look: toLook.id })
          : toHeader !== undefined
            ? () => lab.set({ header: toHeader.id })
            : key === 'P'
              ? () => toProject('general')
              : key === 'S'
                ? () => toAlthar('agents')
                : key === '['
                  ? () => step(-1)
                  : key === ']'
                    ? () => step(1)
                    : key === 'N'
                      ? () => lab.set({ narrow: !lab.get().narrow })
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
      <span className={s.name}>Settings</span>
      <span className={s.choice} role="group" aria-label="Look">
        {LOOKS.map((one) => (
          <button key={one.id} type="button" title={one.what} aria-pressed={one.id === look} onClick={() => lab.set({ look: one.id })}>
            <kbd>{one.key}</kbd> {one.name}
          </button>
        ))}
      </span>
      <span className={s.rule} />
      <span className={s.choice} role="group" aria-label="Pages">
        <button type="button" aria-pressed={where.area === 'project'} onClick={() => toProject('general')}>
          <kbd>P</kbd> A project’s
        </button>
        <button type="button" aria-pressed={where.area === 'althar'} onClick={() => toAlthar('agents')}>
          <kbd>S</kbd> Althar’s own
        </button>
        <button type="button" onClick={() => step(-1)} aria-label="The page before">
          <kbd>[</kbd>
        </button>
        <button type="button" onClick={() => step(1)} aria-label="The page after">
          <kbd>]</kbd>
        </button>
      </span>
      {look === 'b' && where.area === 'project' && where.section === 'general' && (
        <>
          <span className={s.rule} />
          <span className={s.choice} role="group" aria-label="Header">
            {HEADERS.map((one) => (
              <button
                key={one.id}
                type="button"
                title={one.what}
                aria-pressed={one.id === header}
                onClick={() => lab.set({ header: one.id })}
              >
                <kbd>{one.key}</kbd> {one.name}
              </button>
            ))}
          </span>
        </>
      )}
      <span className={s.gap} />
      <button type="button" aria-pressed={narrow} onClick={() => lab.set({ narrow: !narrow })}>
        <kbd>N</kbd> Narrow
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
    const params = new URLSearchParams(window.location.search)
    // Any place in the window, for a screenshot: ?to=/settings/tasks, or ?section=rules for the project's.
    const to = params.get('to')
    if (to !== null) void router.navigate({ to: to as never })
    else if (params.has('section')) toProject(params.get('section') ?? 'general')
    else if (window.location.hash === '' || window.location.hash === '#/') toProject('general')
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
