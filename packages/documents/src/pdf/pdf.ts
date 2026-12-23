import type { PDFDocumentProxy, PDFPageProxy } from 'pdfjs-dist'
import rendererUrl from 'pdfjs-dist/build/pdf.renderer.min.mjs?url'
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url'

import { readPart, type FileSource } from '../file/bytes'
import { layerMeasure } from '../pages/measure'
import { MOST_PIXELS, type Pages, type PageSize, type PagesNow } from '../pages/pages'
import { DocumentError } from '../worker/failure'
import { startWorker } from '../worker/start'
import { decodersAt, ShippedAssets } from './assets'
import { pdfLinks, pdfSpans, type PdfAnnotation, type PdfPageView, type PdfRun } from './text'

/*
 * A PDF, read by PDF.js: one worker reads the file and another paints its pages, so the window only lays them out. The
 * file is read a piece at a time, as its pages need it, so a large one opens as soon as a small one. A PDF's scripts
 * never run: what runs them isn't loaded.
 */

/** A PDF's own units, points, to CSS pixels. */
const POINT = 96 / 72

/** How much is read at once. */
const PIECE = 512 * 1024

/** How many pages' sizes are read before the first is shown: the rest take the first's until theirs are. */
const SIZED_FIRST = 4

/** The largest opened: PDF.js keeps room for all of a file, however little of it is read. */
export const PDF_BYTES = 2 * 1024 ** 3

/** The most pages shown: past about this many, they are taller together than a window can scroll. */
export const PDF_PAGES = 25_000

export interface PdfOptions {
  readonly password?: string
}

const failed = (error: unknown, password: string | undefined): unknown => {
  if (error instanceof DocumentError) return error
  const name = error instanceof Error ? error.name : ''
  if (name === 'PasswordException') return new DocumentError(password === undefined ? 'password' : 'wrong-password')
  return new DocumentError('damaged', error instanceof Error ? error.message : undefined)
}

export const openPdf = async (source: FileSource, signal: AbortSignal, options: PdfOptions = {}): Promise<Pages> => {
  const { PDFDataRangeTransport, PDFWorker, GlobalWorkerOptions, getDocument } = await import('pdfjs-dist')
  const closed = new AbortController()
  const asked = AbortSignal.any([signal, closed.signal])
  const start = await readPart(source, 0, PIECE, asked)
  if (start.total > PDF_BYTES) throw new DocumentError('too-large')

  // A piece that doesn't come stops the reading: PDF.js would wait for it for ever.
  let stop: (error: unknown) => void = () => {}
  const lost = new Promise<never>((_, reject) => {
    stop = reject
  })
  lost.catch(() => {})
  class Reader extends PDFDataRangeTransport {
    override requestDataRange(begin: number, end: number) {
      readPart(source, begin, end, asked).then(
        ({ bytes, total }) => {
          if (total === start.total) this.onDataRange(begin, bytes)
          else stop(new DocumentError('changed'))
        },
        (error: unknown) => stop(error),
      )
    }
  }

  const port = startWorker(workerUrl)
  const painter = startWorker(rendererUrl)
  const worker = PDFWorker.create({ port })
  GlobalWorkerOptions.rendererPorts = [painter]
  const task = getDocument({
    worker,
    range: new Reader(start.total, start.bytes),
    rangeChunkSize: PIECE,
    disableAutoFetch: true,
    disableStream: true,
    ...(options.password === undefined ? {} : { password: options.password }),
    useSystemFonts: true,
    useWorkerFetch: false,
    BinaryDataFactory: ShippedAssets,
    cMapUrl: 'cmaps/',
    standardFontDataUrl: 'standard_fonts/',
    wasmUrl: decodersAt(),
    canvasMaxAreaInBytes: 64 * 1024 * 1024,
    verbosity: 0,
  })
  const close = () => {
    closed.abort()
    void task
      .destroy()
      .catch(() => {})
      .finally(() => {
        port.terminate()
        painter.terminate()
      })
  }
  // Without one given, PDF.js asks for the password and waits.
  task.onPassword = () => stop(new DocumentError(options.password === undefined ? 'password' : 'wrong-password'))
  signal.addEventListener('abort', close, { once: true })

  const held = <T>(work: Promise<T>) => Promise.race([work, lost])
  const viewOf = (page: PDFPageProxy): PdfPageView => {
    const viewport = page.getViewport({ scale: POINT })
    return { width: viewport.width, height: viewport.height, transform: viewport.transform, scale: POINT * page.userUnit }
  }

  try {
    const pdf: PDFDocumentProxy = await held(task.promise)
    // What a file says it has, before anything is made for each.
    if (pdf.numPages > PDF_PAGES) throw new DocumentError('too-large')
    const first = await held(pdf.getPage(1))
    const like = viewOf(first)
    const sizes: Array<PageSize> = Array.from({ length: pdf.numPages }, () => ({ width: like.width, height: like.height }))
    const listeners = new Set<() => void>()
    let now: PagesNow = { sizes, versions: sizes.map(() => 0), whole: true }

    const sized = (index: number, page: PDFPageProxy): boolean => {
      const { width, height } = viewOf(page)
      const was = now.sizes[index]
      if (was === undefined || (was.width === width && was.height === height)) return false
      now = { ...now, sizes: now.sizes.map((size, at) => (at === index ? { width, height } : size)) }
      return true
    }
    const pageAt = async (index: number) => {
      const page = await held(pdf.getPage(index + 1))
      if (sized(index, page)) for (const listener of listeners) listener()
      return page
    }
    for (let index = 1; index < Math.min(SIZED_FIRST, pdf.numPages); index += 1) {
      sized(index, await held(pdf.getPage(index + 1)))
    }
    const measure = layerMeasure()

    return {
      now: () => now,
      onChange: (listener) => {
        listeners.add(listener)
        return () => listeners.delete(listener)
      },
      paint: async (index, density, given) => {
        const page = await pageAt(index)
        if (given.aborted) return null
        const { width, height } = viewOf(page)
        const scale = Math.min(density, Math.sqrt(MOST_PIXELS / (width * height)))
        const canvas = document.createElement('canvas')
        canvas.width = Math.max(1, Math.round(width * scale))
        canvas.height = Math.max(1, Math.round(height * scale))
        const painting = page.render({ canvas, viewport: page.getViewport({ scale: POINT * scale }) })
        const stopped = () => painting.cancel()
        given.addEventListener('abort', stopped, { once: true })
        try {
          await held(painting.promise)
          return canvas
        } catch (error) {
          if (given.aborted) return null
          throw error
        } finally {
          given.removeEventListener('abort', stopped)
        }
      },
      text: async (index) => {
        if (measure === undefined) return []
        const page = await pageAt(index)
        const { items } = await held(page.getTextContent())
        return pdfSpans(
          items.filter((item): item is typeof item & PdfRun => 'str' in item),
          viewOf(page),
          measure,
        )
      },
      links: async (index) => {
        const page = await pageAt(index)
        const annotations = (await held(page.getAnnotations({ intent: 'display' }))) as ReadonlyArray<PdfAnnotation>
        return pdfLinks(annotations, viewOf(page))
      },
      find: async (bookmark) => {
        const said: unknown = JSON.parse(bookmark)
        const target: unknown = typeof said === 'string' ? await held(pdf.getDestination(said)) : said
        if (!Array.isArray(target)) return null
        const [page, , , top] = target as ReadonlyArray<unknown>
        const index =
          typeof page === 'number'
            ? page
            : page === null || typeof page !== 'object'
              ? null
              : await held(pdf.getPageIndex(page as Parameters<typeof pdf.getPageIndex>[0]))
        if (index === null || index < 0 || index >= pdf.numPages) return null
        // Where it says how far down, in the page's units from its bottom.
        const view = viewOf(await pageAt(index))
        const down = typeof top === 'number' ? (view.transform[3] ?? 0) * top + (view.transform[5] ?? 0) : 0
        return { index, top: Math.min(1, Math.max(0, down / view.height)) }
      },
      close: () => {
        signal.removeEventListener('abort', close)
        close()
      },
    }
  } catch (error) {
    close()
    if (signal.aborted) throw error
    throw failed(error, options.password)
  }
}
