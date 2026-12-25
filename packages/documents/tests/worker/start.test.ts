import { resolveObjectURL } from 'node:buffer'
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test'

const started: Array<{ readonly address: string; readonly options: unknown; readonly worker: EventTarget }> = []

beforeEach(() => {
  started.length = 0
  vi.resetModules()
  vi.stubGlobal('location', { href: 'https://storybook.test/iframe.html' })
  vi.stubGlobal(
    'Worker',
    class extends EventTarget {
      constructor(address: string, options: unknown) {
        super()
        started.push({ address, options, worker: this })
      }
    },
  )
})

afterEach(() => {
  vi.unstubAllGlobals()
})

const codeOf = async (address: string) => (await resolveObjectURL(address)?.text()) ?? null

it('starts a worker from a blob that only imports its code, so it keeps the page’s policy', async () => {
  const { startWorker } = await import('../../src/worker/start')
  startWorker('/assets/word.worker.js')
  expect(started[0]?.address).toMatch(/^blob:/)
  expect(started[0]?.options).toEqual({ type: 'module' })
  expect(await codeOf(started[0]!.address)).toBe('import "https://storybook.test/assets/word.worker.js"')
})

it('reads the code from where the host serves it, once it says where', async () => {
  const { addressed, serveWorkersAt, startWorker } = await import('../../src/worker/start')
  serveWorkersAt((url) => `althar-app://code${url}`)
  expect(addressed('/assets/openjpeg.wasm')).toBe('althar-app://code/assets/openjpeg.wasm')
  startWorker('/assets/a"b.js')
  expect(await codeOf(started[0]!.address)).toBe(String.raw`import "althar-app://code/assets/a\"b.js"`)
})

it('gives the blob back once the worker has said anything', async () => {
  const { startWorker } = await import('../../src/worker/start')
  startWorker('/a.js')
  const { address, worker } = started[0]!
  expect(await codeOf(address)).not.toBeNull()
  worker.dispatchEvent(new MessageEvent('message'))
  expect(await codeOf(address)).toBeNull()
})
