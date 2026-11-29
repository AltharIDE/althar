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
import { BOARD_MOMENTS, CARDS, lab, type LabState, MOMENTS, PRINTS, SIZES, useLab, WHERE } from './state'
import { beside } from './wrapped'
import s from './lab.module.css'

/*
 * The artifact-in-chat lab (README.md): the desktop app's window, whole, in
 * the browser, on made-up data, with the lab's bar under it. The thread shows
 * the artifact as B has it, a picture. The bar picks the print its first
 * minutes take, in the room and small in the thread (A–E), steps through the
 * artifact's life (1–4), moves the window between the coordinator's thread,
 * a lead's and the artifact's room (P, L, R), and sets the window's width
 * (N steps through them; Fit follows the browser, so dragging its edge or
 * the room's chat column shows the print laying itself out again). T turns
 * it dark, M stills every motion, as reduced motion does.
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
  if (s.where === 'board')
    return void router.navigate({ to: '/projects/$projectId', params: { projectId: PROJECT }, search: { room: Room.Board } })
  if (s.where === 'room') {
    // Drawing its first version, it is opened by its chat's task; once published, by its canvas.
    askToOpen(PROJECT, s.m === 0 ? CHAT_TASK : CANVAS)
    return void router.navigate({ to: '/projects/$projectId', params: { projectId: PROJECT }, search: { room: Room.Artifacts } })
  }
  void router.navigate({ to: '/projects/$projectId', params: { projectId: PROJECT }, search: { room: Room.Talk } })
}

/** A change in the bar or the window reads the world again: the threads, the artifact, its drawing. */
const read = new Set(['thread', 'coordinator', 'canvases', 'canvas', 'canvasText', 'artifactsDrawing', 'board'])
let was = lab.get()
lab.subscribe(() => {
  const now = lab.get()
  void cache.invalidateQueries({ predicate: (query) => read.has(String(query.queryKey[0])) })
  // A new moment starts with nothing open beside the conversation.
  if (now.m !== was.m) beside.close?.()
  if (now.where !== was.where || (now.where === 'room' && now.m !== was.m)) go(now)
  was = now
})

function Bar() {
  const { m, where, print, size, dark, still, flow, card } = useLab()
  const moments = flow === 'board' ? BOARD_MOMENTS : MOMENTS
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, [contenteditable="true"]') !== null)) return
      const key = event.key.toLowerCase()
      const printed = PRINTS.find((one) => one.kbd.toLowerCase() === key)
      const carded = CARDS.find((one) => one.kbd.toLowerCase() === key)
      const place = WHERE.find((one) => one.kbd.toLowerCase() === key)
      const at = SIZES.findIndex((one) => one.key === lab.get().size)
      const change: Partial<LabState> | null =
        printed !== undefined
          ? { print: printed.key }
          : carded !== undefined
            ? { card: carded.key }
            : place !== undefined
              ? { where: place.key }
              : /^[1-4]$/.test(key)
                ? { m: Number(key) - 1 }
                : key === 'arrowright'
                  ? { m: lab.get().m + 1 }
                  : key === 'arrowleft'
                    ? { m: lab.get().m - 1 }
                    : key === 'n'
                      ? { size: SIZES[(at + 1) % SIZES.length]!.key }
                      : key === 't'
                        ? { dark: !lab.get().dark }
                        : key === 'm'
                          ? { still: !lab.get().still }
                          : null
      if (change === null) return
      // The bar's keys are its own: the app's never hear them.
      event.preventDefault()
      event.stopImmediatePropagation()
      lab.set(change)
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [])
  return (
    <div className={s.bar} role="toolbar" aria-label="The lab’s choices">
      <span className={s.group} title="How its first minutes print, in the room and small in the thread">
        <span className={s.label}>Print</span>
        {PRINTS.map((one) => (
          <button
            key={one.key}
            type="button"
            aria-pressed={print === one.key}
            title={one.story}
            onClick={() => lab.set({ print: one.key })}
          >
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
      </span>
      <span className={s.group}>
        {moments.map((one, i) => (
          <button key={one.kbd} type="button" aria-pressed={m === i} onClick={() => lab.set({ m: i })}>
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
      {where === 'board' && (
        <span className={s.group} title="How the artifact’s card shows on the board">
          <span className={s.label}>Card</span>
          {CARDS.map((one) => (
            <button
              key={one.key}
              type="button"
              aria-pressed={card === one.key}
              title={one.story}
              onClick={() => lab.set({ card: one.key })}
            >
              <kbd>{one.kbd}</kbd> {one.label}
            </button>
          ))}
        </span>
      )}
      <span className={s.group} title="The window’s width: Fit follows the browser">
        <span className={s.label}>
          <kbd>N</kbd>
        </span>
        {SIZES.map((one) => (
          <button key={one.key} type="button" aria-pressed={size === one.key} onClick={() => lab.set({ size: one.key })}>
            {one.label}
          </button>
        ))}
      </span>
      <span className={s.gap} />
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
  const { size } = useLab()
  useEffect(() => go(lab.get()), [])
  return (
    <div className={s.lab}>
      <div className={s.desk}>
        <div className={s.window} data-size={size === 'fit' ? undefined : size} data-lab-window>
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
