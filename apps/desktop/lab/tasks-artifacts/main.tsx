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
import { makeRouter } from '../../src/renderer/router'
import { fakeHost } from '../../tests/fixtures'
import { makeClient, pictureOf, PROJECT, TABS } from './data'
import { CONTROLS, lab, type LabState, MARKS, MOMENTS, NAMES, SIZES, useLab, WHERE } from './state'
import s from './lab.module.css'

/*
 * The Tasks-beside-Artifacts lab (README.md): the desktop app's window, whole,
 * in the browser, on made-up data, with the lab's bar under it. The bar picks
 * how the project's views are named and laid out (A–C, and W for the first's
 * name), how an artifact you haven't opened is marked (X–Z), and the moment
 * (1–5). H and R put the window on the home view or on Artifacts; the
 * window's own switch moves it too, as it would. Opening an artifact sees it:
 * its mark goes, and the segment's once none is left. T turns it dark, N
 * steps the window's width.
 */

window.localStorage.setItem('althar.tabs', JSON.stringify(TABS))
window.localStorage.removeItem('althar.drafts')

const client = makeClient()
const host = fakeHost({
  canvases: {
    show: () => {},
    close: () => {},
    reload: () => {},
    still: async () => null,
    cover: async () => {},
    ground: () => {},
    chip: () => {},
    pins: async () => null,
    find: async () => null,
    clear: () => {},
    picture: async (manifest: string) => pictureOf(manifest),
    onGround: () => () => {},
    download: async () => ({ ok: false, problem: 'Not in the lab' }),
  },
} as unknown as Parameters<typeof fakeHost>[0])
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })
const cache = makeQueryClient()
const services = { client, host, cache, feed: follow(client, cache) }
const router = makeRouter({ client, cache })

/** The window where the bar says: the project's home view, or its Artifacts. */
const go = (s: LabState) =>
  void router.navigate({
    to: '/projects/$projectId',
    params: { projectId: PROJECT },
    search: { room: s.where === 'artifacts' ? Room.Artifacts : Room.Both },
  })

/*
 * An open page or boards draws in a view of the app's own, over the window; the lab draws its picture in that place
 * instead, so an artifact opened shows as itself.
 */
const places = document.createElement('style')
document.head.append(places)
const drawPlaces = () => {
  const ids = ['cnv_store_shots', 'cnv_onboarding', 'cnv_crashes']
  const version = {
    cnv_store_shots: lab.get().m === 0 || lab.get().m === 3 ? 1 : 2,
    cnv_onboarding: lab.get().m === 2 ? 3 : 2,
    cnv_crashes: 3,
  }
  places.textContent = ids
    .map((id) => {
      const picture = pictureOf(`m_${id}_${version[id as keyof typeof version]}`)
      return picture === null ? '' : `[data-canvas-page="${id}"] { background: url("${picture}") center / contain no-repeat; }`
    })
    .join('\n')
}
drawPlaces()

/** A change in the bar reads the world again: the board, the automations, the artifacts. */
const read = new Set(['board', 'coordinator', 'automations', 'canvases', 'canvas', 'canvasText', 'artifactsDrawing', 'canvasPicture'])
let was = lab.get()
lab.subscribe(() => {
  const now = lab.get()
  if (now.m !== was.m || now.dark !== was.dark) void cache.invalidateQueries({ predicate: (query) => read.has(String(query.queryKey[0])) })
  if (now.where !== was.where) go(now)
  drawPlaces()
  was = now
})

function Bar() {
  const { control, mark, m, name, where, size, dark } = useLab()
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (event.metaKey || event.ctrlKey || event.altKey) return
      if (target !== null && (target.isContentEditable || target.closest('input, textarea, [contenteditable="true"]') !== null)) return
      const key = event.key.toLowerCase()
      const now = lab.get()
      const laid = CONTROLS.find((one) => one.kbd.toLowerCase() === key)
      const marked = MARKS.find((one) => one.kbd.toLowerCase() === key)
      const place = WHERE.find((one) => one.kbd.toLowerCase() === key)
      const at = SIZES.findIndex((one) => one.key === now.size)
      const change: Partial<LabState> | null =
        laid !== undefined
          ? { control: laid.key }
          : marked !== undefined
            ? { mark: marked.key }
            : place !== undefined
              ? { where: place.key }
              : new RegExp(`^[1-${MOMENTS.length}]$`).test(key)
                ? { m: Number(key) - 1 }
                : key === 'arrowright'
                  ? { m: now.m + 1 }
                  : key === 'arrowleft'
                    ? { m: now.m - 1 }
                    : key === 'w'
                      ? { name: now.name === 'Tasks' ? 'Work' : 'Tasks' }
                      : key === 'n'
                        ? { size: SIZES[(at + 1) % SIZES.length]!.key }
                        : key === 't'
                          ? { dark: !now.dark }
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
      <span className={s.group} title="The project’s views: their names, their order, and where Automations goes">
        <span className={s.label}>Views</span>
        {CONTROLS.map((one) => (
          <button
            key={one.key}
            type="button"
            aria-pressed={control === one.key}
            title={one.story}
            onClick={() => lab.set({ control: one.key })}
          >
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
        <button type="button" title="What the first view is called" onClick={() => lab.set({ name: name === 'Tasks' ? 'Work' : 'Tasks' })}>
          <kbd>W</kbd> {NAMES.join(' / ').replace(name, `“${name}”`)}
        </button>
      </span>
      <span className={s.group} title="How an artifact you haven’t opened is marked">
        <span className={s.label}>Mark</span>
        {MARKS.map((one) => (
          <button key={one.key} type="button" aria-pressed={mark === one.key} title={one.story} onClick={() => lab.set({ mark: one.key })}>
            <kbd>{one.kbd}</kbd> {one.label}
          </button>
        ))}
      </span>
      <span className={s.group}>
        {MOMENTS.map((one, i) => (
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
