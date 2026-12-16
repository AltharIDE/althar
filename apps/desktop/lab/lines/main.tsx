import './window'
// The language first: what the app and the kit read as their modules load is in it.
import '../../src/renderer/shared/window/language'

import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { RouterProvider } from '@tanstack/react-router'
import { Room } from '@althar/ui/foundations'
import { useEffect } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { chooseFace } from '../../src/renderer/features/task/chosenFaces'
import { makeRouter } from '../../src/renderer/router'
import { lastOf, makeClient, openingOf, PROJECT, TABS, TASK, TASK_THREAD } from './data'
import { isTyping } from './keys'
import { Kinds } from './Kinds'
import s from './lab.module.css'
import { DIRECTIONS, lab, type LabState, type Moment, type Place, useLab } from './state'
import { host } from './window'

/*
 * The system lines lab (README.md): the desktop app's window, whole, in the
 * browser, on made-up data, with the page's bar under it. The bar swaps how
 * the small lines between messages are drawn (0, then A to E), in the
 * coordinator's chat (1) or a task's thread (2), while things happen, once
 * they are over, or where something stopped; plays the last stretch (Space);
 * and turns the window dark (T) or narrow (N).
 */

window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))
window.localStorage.removeItem('althar.drafts')

// The task opens on its conversation, rather than on what it built.
chooseFace(TASK, 'talk')
if (lab.get().at < 0) lab.set({ at: openingOf(lab.get().place, lab.get().moment) })

const client = makeClient()
const cache = makeQueryClient()
const services = { client, host, cache, feed: follow(client, cache) }
const router = makeRouter({ client, cache })

let place: Place | undefined
const go = () => {
  const next = lab.get().place
  if (next === place) return
  place = next
  if (next === 'chat') void router.navigate({ to: '/projects/$projectId', params: { projectId: PROJECT }, search: { room: Room.Talk } })
  else void router.navigate({ to: '/threads/$threadId', params: { threadId: TASK_THREAD } })
}

/** A step of the last stretch changes the world: the window reads it again. */
const changed = new Set(['thread', 'coordinator', 'board'])
let was = lab.get()
let playing: ReturnType<typeof setTimeout> | undefined
const STEP = 1500
lab.subscribe(() => {
  const now = lab.get()
  const moved = now.at !== was.at || now.moment !== was.moment
  const played = now.playing && (moved || !was.playing)
  was = now
  if (moved) void cache.invalidateQueries({ predicate: (query) => changed.has(String(query.queryKey[0])) })
  go()
  if (!now.playing) clearTimeout(playing)
  else if (played) {
    clearTimeout(playing)
    playing = setTimeout(() => {
      const at = lab.get().at + 1
      const last = lastOf(lab.get().place, lab.get().moment)
      lab.set({ at: Math.min(at, last), playing: at < last })
    }, STEP)
  }
})

const toPlace = (next: Place, now: LabState): Partial<LabState> => ({
  kinds: false,
  playing: false,
  place: next,
  at: openingOf(next, now.moment),
})
const toMoment = (next: Moment, now: LabState): Partial<LabState> => ({
  kinds: false,
  playing: false,
  moment: next,
  at: openingOf(now.place, next),
})
const toStep = (by: number, now: LabState): Partial<LabState> => ({
  playing: false,
  at: Math.max(0, Math.min(lastOf(now.place, now.moment), now.at + by)),
})
/** Plays the last stretch from its start, however it ends. */
const play = (now: LabState): Partial<LabState> =>
  now.playing ? { playing: false } : { kinds: false, playing: true, moment: now.moment === 'stuck' ? 'stuck' : 'over', at: 0 }

/** What a key asks of the bar. */
const changeBy = (key: string, now: LabState): Partial<LabState> | null => {
  const direction = DIRECTIONS.find((one) => one.hit === key)
  if (direction !== undefined) return { kinds: false, dir: direction.key }
  switch (key) {
    case '1':
      return toPlace('chat', now)
    case '2':
      return toPlace('task', now)
    case 'l':
      return toMoment('live', now)
    case 'o':
      return toMoment('over', now)
    case 's':
      return toMoment('stuck', now)
    case 'arrowright':
      return toStep(1, now)
    case 'arrowleft':
      return toStep(-1, now)
    case ' ':
      return play(now)
    case 't':
      return { dark: !now.dark }
    case 'n':
      return { narrow: !now.narrow }
    case 'k':
      return { kinds: !now.kinds }
    default:
      return null
  }
}

const MOMENTS: ReadonlyArray<readonly [Moment, string, string]> = [
  ['live', 'L', 'Happening'],
  ['over', 'O', 'Over'],
  ['stuck', 'S', 'Stuck'],
]

function Bar() {
  const now = useLab()
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event)) return
      const key = event.key.toLowerCase()
      // Space presses what has focus, as anywhere.
      if (key === ' ' && event.target instanceof Element && event.target.closest('button, a') !== null) return
      const change = changeBy(key, lab.get())
      if (change === null) return
      // The bar's keys are its own: the app's (b and c change its rooms) never hear them.
      event.preventDefault()
      event.stopImmediatePropagation()
      lab.set(change)
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [])
  const direction = DIRECTIONS.find((one) => one.key === now.dir)
  const last = lastOf(now.place, now.moment)
  return (
    <div className={s.bar} role="toolbar" aria-label="The lab’s directions">
      <div className={s.line}>
        {DIRECTIONS.map((one) => (
          <button
            key={one.key}
            type="button"
            aria-pressed={!now.kinds && now.dir === one.key}
            onClick={() => lab.set({ kinds: false, dir: one.key })}
          >
            <kbd>{one.hit.toUpperCase()}</kbd> {one.label}
          </button>
        ))}
        <span className={s.is}>{direction?.is}</span>
        <span className={s.gap} />
        <button type="button" aria-pressed={now.kinds} onClick={() => lab.set({ kinds: !now.kinds })}>
          <kbd>K</kbd> Every line
        </button>
      </div>
      <div className={s.line}>
        <button type="button" aria-pressed={now.place === 'chat'} onClick={() => lab.set(toPlace('chat', now))}>
          <kbd>1</kbd> Coordinator
        </button>
        <button type="button" aria-pressed={now.place === 'task'} onClick={() => lab.set(toPlace('task', now))}>
          <kbd>2</kbd> Task
        </button>
        <span className={s.sep} aria-hidden="true" />
        {MOMENTS.map(([moment, hit, label]) => (
          <button key={moment} type="button" aria-pressed={now.moment === moment} onClick={() => lab.set(toMoment(moment, now))}>
            <kbd>{hit}</kbd> {label}
          </button>
        ))}
        <span className={s.sep} aria-hidden="true" />
        <button type="button" aria-label="Step back" disabled={now.at === 0} onClick={() => lab.set(toStep(-1, now))}>
          ←
        </button>
        <button type="button" aria-label="Step on" disabled={now.at >= last} onClick={() => lab.set(toStep(1, now))}>
          →
        </button>
        <button type="button" onClick={() => lab.set(play(now))}>
          <kbd>Space</kbd> {now.playing ? 'Stop' : 'Play'}
        </button>
        <span className={s.gap} />
        <button type="button" aria-pressed={now.dark} onClick={() => lab.set({ dark: !now.dark })}>
          <kbd>T</kbd> Dark
        </button>
        <button type="button" aria-pressed={now.narrow} onClick={() => lab.set({ narrow: !now.narrow })}>
          <kbd>N</kbd> Narrow
        </button>
      </div>
    </div>
  )
}

function Lab() {
  const { narrow, kinds } = useLab()
  useEffect(go, [])
  return (
    <div className={s.lab}>
      <div className={s.desk}>
        {kinds && <Kinds />}
        <div hidden={kinds} className={s.window} data-narrow={narrow || undefined} data-lab-window>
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
if (root !== null) createRoot(root).render(<Lab />)
