import '@fontsource-variable/inter'
import '@fontsource-variable/jetbrains-mono'
import '@althar/ui/styles.css'
import '../../src/renderer/app.css'

import { RouterProvider } from '@tanstack/react-router'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import { follow } from '../../src/renderer/data/feed'
import { makeQueryClient } from '../../src/renderer/data/reads'
import { ServicesProvider } from '../../src/renderer/data/Services'
import { makeRouter } from '../../src/renderer/router'
import { fakeClient, fakeHost } from '../../tests/fixtures'
import { directionOf } from './directions'
import { drawingOf } from './draw/catalog'
import { pictureOf } from './draw/picture'
import { offerChristmas } from './settingsIcons'

/*
 * A frame of the lab: the desktop app's window, whole, on the tests' made-up data, open on Settings › Appearance and
 * scrolled to the app's icon. ?look= picks the direction, whose set Settings offers in place of main's six (its seam,
 * vite.config.ts), with its First snow chosen; ?theme=dark draws it dark. Keys pressed in it go to the lab's page.
 */

const params = new URLSearchParams(window.location.search)
const direction = directionOf(params.get('look'))
const chosen = params.get('icon') ?? direction.chosen
document.documentElement.dataset.theme = params.get('theme') === 'dark' ? 'dark' : 'light'

const choices = await Promise.all(
  direction.icons.map(async (key) => {
    const one = drawingOf(key)
    return { value: key, title: one.name, picture: one.shipped ?? (await pictureOf(key, one.draw ?? (() => ''))) }
  }),
)
offerChristmas(choices)

const { client } = fakeClient()
const host = fakeHost({ appIcon: async () => chosen as never })
// The page is the window: the app reads its host from here.
Object.defineProperty(window, 'althar', { value: host, configurable: true })
const cache = makeQueryClient()
window.location.hash = '#/settings/appearance'
const router = makeRouter({ client, cache })

const root = document.getElementById('root')
if (root !== null)
  createRoot(root).render(
    <StrictMode>
      <ServicesProvider value={{ client, host, cache, feed: follow(client, cache) }}>
        <RouterProvider router={router} />
      </ServicesProvider>
    </StrictMode>,
  )

// Once the icon's row is drawn, it is what the frame shows.
const until = Date.now() + 15_000
const settle = () => {
  const row = [...document.querySelectorAll('h3, h4, span, div')].find(
    (one) => one.childElementCount === 0 && one.textContent === 'App icon',
  )
  if (row === undefined) {
    if (Date.now() < until) window.setTimeout(settle, 100)
    return
  }
  // Its own pane scrolled, not the lab's page round the frame, as scrollIntoView would.
  for (let pane = row.parentElement; pane !== null; pane = pane.parentElement) {
    const { overflowY } = getComputedStyle(pane)
    if ((overflowY === 'auto' || overflowY === 'scroll') && pane.scrollHeight > pane.clientHeight) {
      pane.scrollTop += row.getBoundingClientRect().top - pane.getBoundingClientRect().top - 24
      break
    }
  }
  window.setTimeout(() => {
    document.body.dataset.ready = ''
  }, 400)
}
settle()

window.addEventListener('keydown', (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return
  window.parent.postMessage({ labKey: event.key }, '*')
})
