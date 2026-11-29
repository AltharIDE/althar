import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { RouterProvider } from '@tanstack/react-router'
import { Room } from '@althar/ui'
import { StrictMode, useEffect } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/services'
import { askToOpen } from '../../src/renderer/features/canvases/opening'
import { makeRouter } from '../../src/renderer/router'
import { fakeHost } from '../../tests/fixtures'
import { CANVAS, CHAT_TASK, LEAD_THREAD, makeClient, PROJECT, TABS } from './data'
import { DIRECTIONS, lab, type LabState, LOOKS, MOMENTS, useLab, WHERE } from './state'
import { beside } from './wrapped'
import s from './lab.module.css'

/*
 * The artifact-in-chat lab (README.md): the desktop app's window, whole, in
 * the browser, on made-up data, with the lab's bar under it. The bar swaps
 * the card's direction in place (A–D), steps through the artifact's life
 * (1–4), moves the window between the coordinator's thread, a lead's and the
 * artifact's room (P, L, R), and picks the drawing look its first minutes
 * share between the card and the room (X–Z). T turns it dark, N narrows it to
 * the app's narrowest window, M stills every motion, as reduced motion does.
 */

window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))
window.localStorage.removeItem('althar.drafts')

const client = makeClient()
const host = fakeHost()
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })
const cache = makeQueryClient()
const services = { client, host, cache, feed: follow(client, cache) }
const router = makeRouter({ client, cache })

/** The window where the bar says: the project's conversation, the lead's task, or the artifact's own room. */
const go = (s: LabState) => {
  if (s.where === 'lead') return void router.navigate({ to: '/threads/$threadId', params: { threadId: LEAD_THREAD } })
  if (s.where === 'room') {
    // Drawing its first version, it is opened by its chat's task; once published, by its canvas.
    askToOpen(PROJECT, s.m === 0 ? CHAT_TASK : CANVAS)
    return void router.navigate({ to: '/projects/$projectId', params: { projectId: PROJECT }, search: { room: Room.Artifacts } })
  }
  void router.navigate({ to: '/projects/$projectId', params: { projectId: PROJECT }, search: { room: Room.Talk } })
}

/** A change in the bar or the window reads the world again: the threads, the artifact, its drawing. */
const read = new Set(['thread', 'coordinator', 'canvases', 'canvas', 'canvasText', 'artifactsDrawing'])
let was = lab.get()
lab.subscribe(() => {
  const now = lab.get()
  void cache.invalidateQueries({ predicate: (query) => read.has(String(query.queryKey[0])) })
  // A new direction or moment starts with nothing open beside the conversation.
  if (now.d !== was.d || now.m !== was.m) beside.close?.()
  if (now.where !== was.where || (now.where === 'room' && now.m !== was.m)) go(now)
  was = now
})

/** A: talking to it is in its room. Moment 4 of A opens there. */
const settle = (change: Partial<LabState>): Partial<LabState> => {
  const next = { ...lab.get(), ...change }
  return next.d === 'a' && next.m === 3 && change.where === undefined ? { ...change, where: 'room' } : change
}

function Bar() {
  const { d, m, where, look, dark, narrow, still } = useLab()
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, [contenteditable="true"]') !== null)) return
      const key = event.key.toLowerCase()
      const direction = DIRECTIONS.find((one) => one.kbd.toLowerCase() === key)
      const place = WHERE.find((one) => one.kbd.toLowerCase() === key)
      const drawn = LOOKS.find((one) => one.kbd.toLowerCase() === key)
      const change: Partial<LabState> | null =
        direction !== undefined
          ? { d: direction.key }
          : place !== undefined
            ? { where: place.key }
            : drawn !== undefined
              ? { look: drawn.key }
              : /^[1-4]$/.test(key)
                ? { m: Number(key) - 1 }
                : key === 'arrowright'
                  ? { m: lab.get().m + 1 }
                  : key === 'arrowleft'
                    ? { m: lab.get().m - 1 }
                    : key === 't'
                      ? { dark: !lab.get().dark }
                      : key === 'n'
                        ? { narrow: !lab.get().narrow }
                        : key === 'm'
                          ? { still: !lab.get().still }
                          : null
      if (change === null) return
      // The bar's keys are its own: the app's never hear them.
      event.preventDefault()
      event.stopImmediatePropagation()
      lab.set(settle(change))
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [])
  return (
    <div className={s.bar} role="toolbar" aria-label="The lab’s directions">
      <span className={s.group}>
        {DIRECTIONS.map((one) => (
          <button
            key={one.key}
            type="button"
            aria-pressed={d === one.key}
            title={one.story}
            onClick={() => lab.set(settle({ d: one.key }))}
          >
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
      </span>
      <span className={s.group}>
        {MOMENTS.map((one, i) => (
          <button key={one.kbd} type="button" aria-pressed={m === i} onClick={() => lab.set(settle({ m: i }))}>
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
      </span>
      <span className={s.group}>
        {WHERE.map((one) => (
          <button key={one.key} type="button" aria-pressed={where === one.key} onClick={() => lab.set({ where: one.key })}>
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
      </span>
      <span className={s.group} title="How its first minutes look, before anything is published: in the room, and small in the thread">
        {LOOKS.map((one) => (
          <button key={one.key} type="button" aria-pressed={look === one.key} title={one.story} onClick={() => lab.set({ look: one.key })}>
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
      </span>
      <span className={s.gap} />
      <button type="button" aria-pressed={narrow} onClick={() => lab.set({ narrow: !narrow })}>
        <kbd>N</kbd> Narrow
      </button>
      <button type="button" aria-pressed={dark} onClick={() => lab.set({ dark: !dark })}>
        <kbd>T</kbd> Dark
      </button>
      <button type="button" aria-pressed={still} onClick={() => lab.set({ still: !still })}>
        <kbd>M</kbd> Still
      </button>
    </div>
  )
}

function Lab() {
  const { narrow } = useLab()
  useEffect(() => go(lab.get()), [])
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
