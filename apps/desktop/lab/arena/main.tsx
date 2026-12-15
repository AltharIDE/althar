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
import { askToOpen } from '../../src/renderer/features/canvases/opening'
import { makeRouter } from '../../src/renderer/router'
import { BOOKING, GIFT, KILN, makeClient, TABS, TASK_THREAD } from './data'
import { isTyping } from './keys'
import s from './lab.module.css'
import { DIRECTIONS, hidden, lab, type LabState, LAST, MOMENTS, useLab } from './state'
import { host } from './window'

/*
 * The design arena lab (README.md): the desktop app's window, whole, in the
 * browser, on made-up data, with the page's bar under it. The bar swaps the
 * direction in place (A to D, keys too) and steps through the round's five
 * moments (← and →). H hides or shows the models' names, N narrows the
 * window. 1 and 2 are the arena's own: they flip between the two takes.
 */

window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))
window.localStorage.removeItem('althar.drafts')

const client = makeClient()
const cache = makeQueryClient()
const services = { client, host, cache, feed: follow(client, cache) }
const router = makeRouter({ client, cache })

/** Where the window is at a moment: the chat and the board, the artifact's room, or the task. */
const placeOf = ({ d, m }: LabState) => (d === 'b' ? 'gift' : d === 'd' ? 'booking' : d === 'c' && m > 0 ? 'task' : 'chat')
let place: string | null = null
const go = () => {
  const next = placeOf(lab.get())
  if (next === place) return
  place = next
  if (next === 'task') return void router.navigate({ to: '/threads/$threadId', params: { threadId: TASK_THREAD } })
  if (next !== 'chat') askToOpen(KILN, next === 'gift' ? GIFT : BOOKING)
  void router.navigate({
    to: '/projects/$projectId',
    params: { projectId: KILN },
    search: { room: next === 'chat' ? Room.Both : Room.Artifacts },
  })
}

/** A press in the lab, or a new moment, changes the world: the window reads it again. */
const changed = new Set(['canvases', 'canvas', 'thread', 'coordinator', 'board'])
let was = lab.get()
lab.subscribe(() => {
  const now = lab.get()
  const moved = now.d !== was.d || now.m !== was.m || now.chosen !== was.chosen || now.kept !== was.kept || now.hide !== was.hide
  was = now
  if (!moved) return
  void cache.invalidateQueries({ predicate: (query) => changed.has(String(query.queryKey[0])) })
  go()
})

function Bar() {
  const now = useLab()
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (isTyping(event)) return
      const key = event.key.toLowerCase()
      const at = lab.get()
      const found = DIRECTIONS.find((one) => one.key === key)
      const change: Partial<LabState> | null =
        found !== undefined
          ? { d: found.key, m: at.d === found.key ? at.m : 0 }
          : key === 'arrowright'
            ? { m: Math.min(LAST, at.m + 1) }
            : key === 'arrowleft'
              ? { m: Math.max(0, at.m - 1) }
              : key === 'h'
                ? { hide: !hidden(at) }
                : key === 'n'
                  ? { narrow: !at.narrow }
                  : null
      if (change === null) return
      // The bar's keys are its own: the app's (b and c change its rooms) never hear them.
      event.preventDefault()
      event.stopImmediatePropagation()
      lab.set(change)
    }
    window.addEventListener('keydown', onKey, true)
    return () => window.removeEventListener('keydown', onKey, true)
  }, [])
  return (
    <div className={s.bar} role="toolbar" aria-label="The lab’s directions">
      {DIRECTIONS.map((one) => (
        <button
          key={one.key}
          type="button"
          aria-pressed={now.d === one.key}
          title={one.is}
          onClick={() => lab.set({ d: one.key, m: now.d === one.key ? now.m : 0 })}
        >
          <kbd>{one.key.toUpperCase()}</kbd> {one.label}
        </button>
      ))}
      <span className={s.sep} aria-hidden="true" />
      {MOMENTS.map((label, at) => (
        <button key={label} type="button" aria-pressed={now.m === at} onClick={() => lab.set({ m: at })}>
          {label}
        </button>
      ))}
      <span className={s.gap} />
      <button type="button" aria-pressed={hidden(now)} disabled={now.m > 2} onClick={() => lab.set({ hide: !hidden(now) })}>
        <kbd>H</kbd> Names hidden
      </button>
      <button type="button" aria-pressed={now.narrow} onClick={() => lab.set({ narrow: !now.narrow })}>
        <kbd>N</kbd> Narrow
      </button>
    </div>
  )
}

function Lab() {
  const { narrow } = useLab()
  useEffect(go, [])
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
if (root !== null) createRoot(root).render(<Lab />)
