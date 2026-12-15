import { fakeHost } from '../../tests/fixtures'
import { canvasShown } from './shown'
import { lab } from './state'

/**
 * The page is the window: the app reads its host from here, as its modules
 * load. An HTML canvas is drawn in the window here (seams/CanvasPagePlace.tsx) rather
 * than by the main process, which would be told what to show and where.
 */
export const host = fakeHost({
  canvases: {
    show: (_threadId: string, target: { canvasId: string; version: number }) => canvasShown.set(target.canvasId, target.version),
    close: () => {},
    reload: () => {},
    still: async () => null,
    cover: async () => {},
    picture: async (manifest: string) => {
      // `gift_opus:2`, `booking:1` (data.ts): the picture kept of that version.
      const [canvas = '', version = '1'] = manifest.split(':')
      return canvas === 'booking' ? '/entries/booking/now.jpg' : `/entries/${canvas.replace('gift_', '')}/v${version}.jpg`
    },
  } as never,
})
Object.defineProperty(window, 'althar', { value: host, configurable: true })

/* Narrowed (N), the app's window is narrower than the browser's: what lays itself out by the window's width reads that. */
const NARROW = 880
const across = () => document.documentElement.clientWidth
Object.defineProperty(window, 'innerWidth', { get: () => (lab.get().narrow ? Math.min(NARROW, across()) : across()), configurable: true })
let narrow = lab.get().narrow
lab.subscribe(() => {
  if (lab.get().narrow === narrow) return
  narrow = lab.get().narrow
  window.dispatchEvent(new Event('resize'))
})
