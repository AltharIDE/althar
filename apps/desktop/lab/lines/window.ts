import { fakeHost } from '../../tests/fixtures'
import { lab } from './state'

/** The page is the window: the app reads its host from here, as its modules load. */
export const host = fakeHost()
Object.defineProperty(window, 'althar', { value: host, configurable: true })

/* Narrowed (N), the app's window is narrower than the browser's: what lays itself out by the window's width reads that. */
const NARROW = 880
const across = () => document.documentElement.clientWidth
Object.defineProperty(window, 'innerWidth', { get: () => (lab.get().narrow ? Math.min(NARROW, across()) : across()), configurable: true })

/** Light or dark, as the bar says rather than the system. */
let was = lab.get()
document.documentElement.dataset.theme = was.dark ? 'dark' : 'light'
lab.subscribe(() => {
  const now = lab.get()
  if (now.dark !== was.dark) document.documentElement.dataset.theme = now.dark ? 'dark' : 'light'
  const resized = now.narrow !== was.narrow
  was = now
  if (resized) window.dispatchEvent(new Event('resize'))
})
