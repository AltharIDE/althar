import { expect, it } from 'vite-plus/test'

import { serveWorkersAt } from '../../src/index'
import { decodersAt, ShippedAssets } from '../../src/pdf/assets'
import { app, HOST } from '../support/app'

const assets = new ShippedAssets()

it('reads what PDF.js asks for from what the app ships', async () => {
  const { asked } = app()
  const map = await assets.fetch({ kind: 'cMapUrl', filename: 'UniJIS-UCS2-H.bcmap' })
  expect(map.length).toBeGreaterThan(1000)
  expect((await assets.fetch({ kind: 'standardFontDataUrl', filename: 'FoxitSymbol.pfb' })).length).toBeGreaterThan(1000)
  expect(asked).toHaveLength(2)
})

it('has nothing that runs a PDF’s scripts, nor anything else it doesn’t ship', async () => {
  const { asked } = app()
  await expect(assets.fetch({ kind: 'wasmUrl', filename: 'quickjs-eval.wasm' })).rejects.toThrow('doesn’t ship')
  await expect(assets.fetch({ kind: 'iccUrl', filename: 'CGATS001Compat-v2-micro.icc' })).rejects.toThrow('doesn’t ship')
  expect(asked).toEqual([])
})

it('says which one didn’t load', async () => {
  app()
  serveWorkersAt(() => `${HOST}/moved`)
  await expect(assets.fetch({ kind: 'cMapUrl', filename: 'H.bcmap' })).rejects.toThrow('H.bcmap didn’t load.')
})

it('names the folder its decoders are in, for PDF.js to add their names to', () => {
  app()
  expect(decodersAt()).toMatch(/^https:\/\/althar\.test\/.*\/pdfjs-dist\/wasm\/$/)
})
