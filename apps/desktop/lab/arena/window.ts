import { fakeHost } from '../../tests/fixtures'
import { canvasShown } from './shown'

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
