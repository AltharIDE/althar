import { resolveObjectURL } from 'node:buffer'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { createCanvas } from '@napi-rs/canvas'
import { expect, onTestFinished, vi } from 'vite-plus/test'

import { serveWorkersAt } from '../../src/index'
import { InProcessWorker, type WorkerScope } from './workers'

/*
 * The app around the readers, in this process: the host that serves the person's files and the app's own code, a
 * worker for each file, and a page to paint on.
 */

export const HOST = 'https://althar.test'

/** The package's folder, which Vite names its files from. */
const PACKAGE = join(import.meta.dirname, '..', '..')

/** Each worker's code by its address, read afresh for each, as a worker's is. */
const CODE: ReadonlyArray<readonly [RegExp, (scope: WorkerScope) => unknown]> = [
  [/word\.worker\.ts/, () => import('../../src/word/word.worker')],
  [/slides\.worker\.ts/, () => import('../../src/slides/slides.worker')],
  [/sheet\.worker\.ts/, () => import('../../src/sheet/sheet.worker')],
  [/table\.worker\.ts/, () => import('../../src/table/table.worker')],
  [/notebook\.worker\.ts/, () => import('../../src/notebook/notebook.worker')],
  [
    /pdf\.worker/,
    async (scope) => {
      // @ts-expect-error -- PDF.js' worker has no types: it is only ever started.
      const { WorkerMessageHandler } = (await import('pdfjs-dist/legacy/build/pdf.worker.min.mjs')) as {
        readonly WorkerMessageHandler: { readonly initializeFromPort: (port: unknown) => void }
      }
      WorkerMessageHandler.initializeFromPort(scope)
    },
  ],
  // Its painter is only asked where the page has fonts of its own to share with it.
  [/pdf\.renderer/, () => undefined],
]

const loadCode = async (address: string, scope: WorkerScope) => {
  const said = await resolveObjectURL(address)?.text()
  const [, code = ''] = /^import "(.*)"$/.exec(said ?? '') ?? []
  const start = CODE.find(([name]) => name.test(code))?.[1]
  if (start === undefined) throw new Error(`No such worker: ${said}`)
  vi.resetModules()
  await start(scope)
}

let loading: Promise<unknown> = Promise.resolve()

/**
 * Loads one worker's code after another's, across tests too: two on their way at once would share one reading of it, which
 * answers for the first alone, as where a test stops a worker that is still loading and the next starts its own.
 */
const startCode = (address: string, scope: WorkerScope): Promise<void> => {
  const started = loading.then(() => loadCode(address, scope))
  loading = started.catch(() => undefined)
  return started
}

/**
 * The app, for one test: what it started stops as the test ends, which fails if anything was asked of another host.
 * `starts` hears of each worker as it is started, before anything is asked of it.
 */
export const app = (starts: () => void = () => {}) => {
  const files = new Map<string, (request: Request) => Response | Promise<Response>>()
  const asked: Array<{ readonly path: string; readonly range: string | null }> = []
  const strayed: Array<string> = []
  const workers: Array<InProcessWorker> = []

  const own = globalThis.fetch
  const read = async (input: string | URL | Request, init?: RequestInit): Promise<Response> => {
    const request = new Request(input, init)
    if (/^(?:blob|data|file):/.test(request.url)) return own(request)
    const { origin, pathname } = new URL(request.url)
    if (origin !== HOST) {
      strayed.push(request.url)
      throw new TypeError('Failed to fetch')
    }
    asked.push({ path: pathname, range: request.headers.get('range') })
    const file = files.get(pathname)
    if (file !== undefined) return file(request)
    // What the app ships beside its code, at the addresses Vite gave it.
    const path = pathname.startsWith('/@fs/')
      ? // As an address of a file: on Windows it starts with its drive.
        fileURLToPath(`file://${pathname.slice(4)}`)
      : join(PACKAGE, decodeURIComponent(pathname))
    return readFile(path).then(
      (bytes) => new Response(bytes),
      () => new Response(null, { status: 404 }),
    )
  }
  vi.stubGlobal('fetch', read)
  vi.stubGlobal(
    'Worker',
    class extends InProcessWorker {
      constructor(address: string) {
        super((scope) => startCode(address, scope))
        workers.push(this)
        starts()
      }
    },
  )
  if (!('document' in globalThis)) vi.stubGlobal('document', { createElement: pageCanvas, baseURI: `${HOST}/index.html` })
  serveWorkersAt((url) => new URL(url, HOST).href)

  onTestFinished(() => {
    for (const worker of workers) worker.terminate()
    vi.unstubAllGlobals()
    expect(strayed, 'asked of another host').toEqual([])
  })

  return {
    /** Serves a file of the person's, whole or by parts, as the host does. */
    serve: (name: string, content: Uint8Array | string) => {
      const bytes = typeof content === 'string' ? new TextEncoder().encode(content) : new Uint8Array(content)
      files.set(`/${name}`, (request) => partOf(bytes, request))
      return { url: `${HOST}/${name}`, bytes: bytes.length }
    },
    /** Answers for a file as the test says. */
    answer: (name: string, response: (request: Request) => Response | Promise<Response>) => {
      files.set(`/${name}`, response)
      return { url: `${HOST}/${name}` }
    },
    /** What was asked of the host, in order. */
    asked,
    workers,
    /** How many workers still run. */
    running: () => workers.filter((worker) => !worker.stopped).length,
  }
}

/** A file's bytes as the host answers for them: the range asked for, or all of them. */
export const partOf = (bytes: Uint8Array<ArrayBuffer>, request: Request): Response => {
  const range = /^bytes=(\d+)-(\d+)$/.exec(request.headers.get('range') ?? '')
  if (range === null) return new Response(bytes, { headers: { 'content-length': String(bytes.length) } })
  const [from, to] = [Number(range[1]), Math.min(Number(range[2]) + 1, bytes.length)]
  return new Response(bytes.slice(from, to), { status: 206, headers: { 'content-range': `bytes ${from}-${to - 1}/${bytes.length}` } })
}

/** A canvas on the page: it draws, or takes a worker's picture. */
export const pageCanvas = (): HTMLCanvasElement => {
  const canvas = createCanvas(1, 1)
  const draws = canvas.getContext.bind(canvas)
  return Object.assign(canvas, {
    getContext: (kind: string, options?: object) =>
      kind === 'bitmaprenderer'
        ? { transferFromImageBitmap: (bitmap: ImageBitmap) => draws('2d').drawImage(bitmap as never, 0, 0) }
        : draws('2d', options as never),
  }) as never
}

/** A signal nobody aborts. */
export const unhurried = () => new AbortController().signal
