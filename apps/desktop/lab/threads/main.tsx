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
import { startSyncNow } from '../../src/renderer/data/synced'
import { makeRouter } from '../../src/renderer/router'
import { fakeHost } from '../../tests/fixtures'
import { CROWDS, DIRECTIONS, lab, NAMES, nextOf, useLab } from './state.ts'
import { ALTHAR, makeClient, TABS } from './world.ts'
import s from './lab.module.css'

/*
 * The threads lab (README.md): the desktop app's window, whole, in the
 * browser, on made-up data, opened on althar's Threads view, with the lab's
 * bar under it. A–D (or the keys) swap the direction in place; N goes
 * round the crowd (a few threads, many, none yet); T draws it dark and W
 * narrows the window to the app's narrowest.
 */

const CROWD_NAMES = { some: 'A few', many: 'Many', none: 'None yet' } as const

// The tabs this window keeps, the same at every load.
window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))

const client = makeClient()
const host = fakeHost()
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })
const cache = makeQueryClient()
const synced = startSyncNow(client.workspace)
void synced.hold({ of: 'projects' })
const services = { client, host, cache, feed: follow(client, cache, synced), synced }
const router = makeRouter({ client, cache, synced })

function Bar() {
  const { direction, crowd, dark, narrow } = useLab()
  useEffect(() => {
    // Before the app's own keys (c and b show its panes): the lab's keys are the lab's.
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, [contenteditable="true"]') !== null)) return
      const key = event.key.toLowerCase()
      const now = lab.get()
      const one = DIRECTIONS.find((each) => each === key)
      const act =
        one !== undefined
          ? () => lab.set({ direction: one })
          : key === 'n'
            ? () => lab.set({ crowd: nextOf(CROWDS, now.crowd, event.shiftKey) })
            : key === 't'
              ? () => lab.set({ dark: !now.dark })
              : key === 'w'
                ? () => lab.set({ narrow: !now.narrow })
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
      <span className={s.name}>Threads lab</span>
      {DIRECTIONS.map((one) => (
        <button key={one} type="button" aria-pressed={one === direction} onClick={() => lab.set({ direction: one })}>
          <kbd>{one.toUpperCase()}</kbd> {NAMES[one]}
        </button>
      ))}
      <span className={s.rule} />
      <span className={s.choice} role="group" aria-label="Threads">
        <span className={s.choiceName}>
          <kbd>N</kbd> Threads
        </span>
        {CROWDS.map((one) => (
          <button key={one} type="button" aria-pressed={one === crowd} onClick={() => lab.set({ crowd: one })}>
            {CROWD_NAMES[one]}
          </button>
        ))}
      </span>
      <span className={s.gap} />
      <button type="button" aria-pressed={dark} onClick={() => lab.set({ dark: !dark })}>
        <kbd>T</kbd> Dark
      </button>
      <button type="button" aria-pressed={narrow} onClick={() => lab.set({ narrow: !narrow })}>
        <kbd>W</kbd> Narrow
      </button>
    </div>
  )
}

function Lab() {
  const { narrow } = useLab()
  // Opened on althar's Threads, the first time.
  useEffect(() => {
    if (window.location.hash === '' || window.location.hash === '#/')
      void router.navigate({ to: '/projects/$projectId', params: { projectId: ALTHAR }, search: { room: 'threads' as never } })
  }, [])
  return (
    <div className={s.lab}>
      <div className={s.desk}>
        <div className={s.window} data-narrow={narrow || undefined} data-lab-window>
          <ServicesProvider value={services}>
            <RouterProvider router={router} />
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
