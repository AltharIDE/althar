// Adapted from T3 Code and opencode (MIT): credits/t3code.txt, credits/opencode.txt.
import type { PageMethods } from '../pages/protocol'
import { serveWorker, Transfer } from '../worker/rpc'
import { openWordDocument, pageSize } from './document'

/* One worker holds one open Word document, and is stopped as it closes: the only way its memory is given back. */

let opened: Awaited<ReturnType<typeof openWordDocument>> | undefined

const required = () => {
  if (opened === undefined) throw new Error('The worker holds no document')
  return opened
}

serveWorker<PageMethods>({
  open: async ({ bytes }) => {
    if (opened !== undefined) throw new Error('The worker already holds a document')
    // A worker's global scope holds a FontFaceSet (CSS Font Loading); the window's types give it to documents only.
    const fonts = 'fonts' in self ? (self.fonts as FontFaceSet) : undefined
    opened = await openWordDocument(new Uint8Array(bytes), fonts)
    return { pages: opened.pages().map(pageSize), loading: opened.loading() }
  },
  layout: () => required().step(),
  paint: async ({ index, density }, signal) => {
    const painted = await required().paint(index, 1, density, signal)
    return painted === undefined ? undefined : new Transfer(painted, [painted.bitmap])
  },
  vectors: (bitmaps) => {
    required().vectors(bitmaps)
    return undefined
  },
  text: ({ index }) => required().text(index),
  bookmark: ({ name }) => {
    const target = required().target(name)
    const page = target === undefined ? undefined : required().pages()[target.index]
    return target === undefined || page === undefined ? undefined : { index: target.index, top: target.y / page.height }
  },
})
