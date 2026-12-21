import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { RouterProvider } from '@tanstack/react-router'
import { StrictMode, useEffect, useMemo } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { startSyncNow } from '../../src/renderer/data/synced'
import { chooseFace } from '../../src/renderer/features/task/chosenFaces'
import { makeRouter } from '../../src/renderer/router'
import { fakeHost } from '../../tests/fixtures'
import { RUN } from './run.ts'
import { DIRECTIONS, lab, MOMENT_NAMES, MOMENTS, NAMES, nextOf, useLab, type Direction, type Moment } from './state.ts'
import { makeClient, TABS } from './world.ts'
import s from './lab.module.css'

/*
 * The big work lab (README.md): the desktop app's window, whole, in the
 * browser, on made-up data, opened on the lead's task of a Rust rewrite, with
 * the lab's bar under it. A–C (or the keys) swap the direction in place; M
 * goes round the moments of the run (under way, out of usage, landing); T
 * draws it dark and W narrows the window to the app's narrowest.
 */

// The tabs this window keeps, the same at every load.
window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))

const host = fakeHost()
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })

/** The window's services, made again for each moment, so every read is the moment's. */
const servicesOf = (_moment: Moment) => {
  const client = makeClient()
  const cache = makeQueryClient()
  const synced = startSyncNow(client.workspace)
  void synced.hold({ of: 'projects' })
  const services = { client, host, cache, feed: follow(client, cache, synced), synced }
  return { services, router: makeRouter({ client, cache, synced }) }
}

/** The face each direction opens the lead's task on: A's Tasks, B's conversation, C's Plan. */
const FACE: Record<Direction, string> = { a: 'run', b: 'talk', c: 'run' }

function Bar() {
  const { direction, moment, dark, narrow } = useLab()
  useEffect(() => {
    // Before the app's own keys (c shows the conversation): the lab's keys are the lab's.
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
          : key === 'm'
            ? () => lab.set({ moment: nextOf(MOMENTS, now.moment, event.shiftKey) })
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
      <span className={s.name}>Big work lab</span>
      {DIRECTIONS.map((one) => (
        <button key={one} type="button" aria-pressed={one === direction} onClick={() => lab.set({ direction: one })}>
          <kbd>{one.toUpperCase()}</kbd> {NAMES[one]}
        </button>
      ))}
      <span className={s.rule} />
      <span className={s.choice} role="group" aria-label="Moment">
        <span className={s.choiceName}>
          <kbd>M</kbd> Moment
        </span>
        {MOMENTS.map((one) => (
          <button key={one} type="button" aria-pressed={one === moment} onClick={() => lab.set({ moment: one })}>
            {MOMENT_NAMES[one]}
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

function Window() {
  const { direction, moment } = useLab()
  // A new moment is a new workspace to read; a new direction opens the lead's task again on its face.
  const { services, router } = useMemo(() => servicesOf(moment), [moment])
  const opened = useMemo(() => {
    chooseFace(RUN.taskId, FACE[direction] as never)
    return `${direction}-${moment}`
  }, [direction, moment])
  useEffect(() => {
    const hash = window.location.hash
    if (hash === '' || hash === '#/' || hash.includes(RUN.threadId))
      void router.navigate({ to: '/threads/$threadId', params: { threadId: RUN.threadId } })
  }, [router, opened])
  return (
    <ServicesProvider key={opened} value={services}>
      <RouterProvider router={router} />
    </ServicesProvider>
  )
}

function Lab() {
  const { narrow } = useLab()
  return (
    <div className={s.lab}>
      <div className={s.desk}>
        <div className={s.window} data-narrow={narrow || undefined} data-lab-window>
          <Window />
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
