// @vitest-environment node
import { mkdirSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { heicToJpeg, readsHeic } from '../../../src/main/files/heic'
import { serveViewerCode } from '../../../src/main/files/viewerCode'

describe('the viewer’s own code, served from the bundle', () => {
  const bundle = mkdtempSync(join(tmpdir(), 'althar-bundle-'))
  const assets = join(bundle, 'assets')
  mkdirSync(join(assets, 'pdf'), { recursive: true })
  writeFileSync(join(bundle, 'index.html'), 'the window')
  writeFileSync(join(assets, 'pdf.worker-a1_B2.js'), 'export {}')
  writeFileSync(join(assets, 'pdf', 'openjpeg.wasm'), 'wasm')
  writeFileSync(join(assets, 'pdf', 'UniGB-UCS2-H.bcmap'), 'map')
  const get = (path: string) => serveViewerCode(assets)(new Request(path))

  it('gives a file of its assets as what it is, to a worker of no origin too', async () => {
    const worker = await get('althar-viewer://app/pdf.worker-a1_B2.js')
    expect([worker.status, worker.headers.get('content-type'), await worker.text()]).toEqual([200, 'text/javascript', 'export {}'])
    expect(worker.headers.get('access-control-allow-origin')).toBe('*')
    expect((await get('althar-viewer://app/pdf/openjpeg.wasm')).headers.get('content-type')).toBe('application/wasm')
    expect((await get('althar-viewer://app/pdf/UniGB-UCS2-H.bcmap')).headers.get('content-type')).toBe('application/octet-stream')
  })

  it('gives nothing else: no file above them, none hidden, none that isn’t there', async () => {
    for (const path of [
      'althar-viewer://app/../index.html',
      'althar-viewer://app/..%2Findex.html',
      'althar-viewer://app/.hidden',
      'althar-viewer://app/',
      'althar-viewer://app/gone.js',
      'althar-viewer://elsewhere/pdf.worker-a1_B2.js',
      'https://example.com/pdf.worker-a1_B2.js',
    ])
      expect((await get(path)).status, path).toBe(404)
    // Not an address a Request takes at all.
    expect((await serveViewerCode(assets)({ url: 'nonsense' } as Request)).status).toBe(404)
  })
})

describe('a HEIC photo as a JPEG', () => {
  const left = () => readdirSync(tmpdir()).filter((name) => name.startsWith('althar-photo-')).length

  it('is what macOS’ own converter makes of it, with nothing left behind', async () => {
    const before = left()
    const asked: Array<ReadonlyArray<string>> = []
    const made = await heicToJpeg('darwin', async (program, args) => {
      asked.push([program, ...args])
      writeFileSync(args.at(-1) ?? '', 'jpeg')
    })(new Uint8Array([1, 2]))
    expect(new TextDecoder().decode(made ?? new Uint8Array())).toBe('jpeg')
    expect(asked[0]?.[0]).toBe('/usr/bin/sips')
    expect(left()).toBe(before)
  })

  it('is none elsewhere, nor of what isn’t one', async () => {
    expect([readsHeic('darwin'), readsHeic('win32'), readsHeic('linux')]).toEqual([true, false, false])
    expect(await heicToJpeg('linux')(new Uint8Array())).toBeNull()
    expect(await heicToJpeg('darwin', () => Promise.reject(new Error('Not an image.')))(new Uint8Array())).toBeNull()
  })
})
