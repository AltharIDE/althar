import { rasterize } from '../office/vectorPictures'
import { createWorkerClient } from '../worker/rpc'
import { MOST_PIXELS, type Pages, type PagesNow } from './pages'
import type { PageMethods } from './protocol'

/** A document of pages held by a worker of its own, which is stopped as it closes: the only way its memory is given back. */
export const openWorkerPages = async (worker: Worker, bytes: ArrayBuffer, signal: AbortSignal): Promise<Pages> => {
  const client = createWorkerClient<PageMethods>(worker)
  const opened = await client.call('open', { bytes }, { transfer: [bytes], signal, long: true }).catch((error: unknown) => {
    client.close()
    throw error
  })
  const listeners = new Set<() => void>()
  let now: PagesNow = { sizes: opened.pages, versions: opened.pages.map(() => 0), whole: !opened.loading }

  // The rest of a long document is laid out a short step at a time, so a page asked for meanwhile is painted between two.
  const layOut = async () => {
    for (;;) {
      const step = await client.call('layout', undefined, { long: true })
      if (!step.done) continue
      now = {
        sizes: step.pages,
        versions: step.pages.map((_, index) => (now.versions[index] ?? 0) + (step.kept[index] === true ? 0 : 1)),
        whole: true,
      }
      for (const listener of listeners) listener()
      return
    }
  }
  // Closed, or its worker stopped: what is asked of it next says so.
  if (opened.loading) void layOut().catch(() => {})

  return {
    now: () => now,
    onChange: (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    paint: async (index, density, given) => {
      const size = now.sizes[index]
      if (size === undefined) return null
      const asked = { index, density: Math.min(density, Math.sqrt(MOST_PIXELS / (size.width * size.height))) }
      let painted = await client.call('paint', asked, { signal: given })
      if (painted !== undefined && painted.vectors.length > 0) {
        const bitmaps = await Promise.all(painted.vectors.map(rasterize))
        await client.call('vectors', bitmaps, { transfer: bitmaps.flatMap((one) => (one.bitmap === undefined ? [] : [one.bitmap])) })
        painted.bitmap.close()
        painted = await client.call('paint', asked, { signal: given })
      }
      if (painted === undefined) return null
      const canvas = document.createElement('canvas')
      canvas.width = painted.bitmap.width
      canvas.height = painted.bitmap.height
      canvas.getContext('bitmaprenderer')?.transferFromImageBitmap(painted.bitmap)
      return canvas
    },
    text: (index) => client.call('text', { index }),
    // Its links are said by its words.
    links: () => Promise.resolve([]),
    find: async (bookmark) => (await client.call('bookmark', { name: bookmark })) ?? null,
    close: client.close,
  }
}
