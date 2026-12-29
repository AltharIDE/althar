import { initWasm, openPresentation, type SlidePrimitive } from '@betteroffice/pptx'
import { beforeAll, expect, it, vi } from 'vite-plus/test'

import * as faces from '../../src/office/fonts'
import { slideFonts } from '../../src/slides/fonts'
import { pptx, type Slide } from '../../src/testing/files'

/* Which of the app's faces a slide's words are laid out and drawn with. */

vi.mock('../../src/office/fonts', { spy: true })

beforeAll(() => initWasm())

const regular = { bold: false, italic: false }
const bold = { bold: true, italic: false }

const deckOf = (...slides: ReadonlyArray<Slide>) => {
  const handle = openPresentation(pptx(slides))
  const fonts = new Set<FontFace>()
  return {
    fonts,
    ...slideFonts(handle, fonts as unknown as FontFaceSet),
  }
}

const runsOf = (primitives: ReadonlyArray<SlidePrimitive>) =>
  primitives.flatMap((one) => (one.kind === 'textBox' ? one.lines.flatMap(({ runs }) => runs) : []))

it('loads a style the deck never named as a slide asks for it, once', async () => {
  const { load, layout, fonts } = deckOf({ title: 'Heavy', bold: 'box' }, { title: 'Heavier', bold: 'box' })
  await load({ families: [{ name: 'Arial', styles: [regular] }], scripts: [], hidden: [] })
  expect(fonts.size).toBe(1)
  const [first, second] = await Promise.all([layout(0), layout(1)])
  expect(fonts.size).toBe(2)
  const runs = [...runsOf(first.primitives), ...runsOf(second.primitives)]
  expect(new Set(runs.map(({ fontId }) => fontId)).size).toBe(1)
  // Laid out with the bold face, as it is where the deck names it.
  const named = deckOf({ title: 'Heavy', bold: true })
  await named.load({ families: [{ name: 'Arial', styles: [bold] }], scripts: [], hidden: [] })
  expect(runs[0]?.width).toBe(runsOf((await named.layout(0)).primitives)[0]?.width)
})

it('lays a slide out with the faces it has where one doesn’t load', async () => {
  const { load, layout, fonts } = deckOf({ title: 'Heavy', bold: 'box' })
  await load({ families: [{ name: 'Arial', styles: [regular] }], scripts: [], hidden: [] })
  const loads = vi.mocked(faces.loadFace)
  loads.mockClear()
  loads.mockRejectedValueOnce(new Error('It is not there'))
  for (const _ of [1, 2]) expect(runsOf((await layout(0)).primitives).map(({ text }) => text)).toEqual(['Heavy'])
  expect(fonts.size).toBe(1)
  // Not asked for again by each slide.
  expect(loads).toHaveBeenCalledTimes(1)
})

it('lays a deck that names no font out with PowerPoint’s own', async () => {
  const { load, layout, fonts } = deckOf({ title: 'Plain' })
  await load({ families: [], scripts: [], hidden: [] })
  expect(fonts.size).toBe(1)
  expect(vi.mocked(faces.presentationFace)).toHaveBeenLastCalledWith('Calibri', false, false)
  const [run] = runsOf((await layout(0)).primitives)
  expect(run?.width).toBeGreaterThan(0)
  expect(run?.fontFamily).toBe([...fonts][0]?.family)
})

it('draws no family whose face the browser refuses', async () => {
  vi.stubGlobal(
    'FontFace',
    class {
      load = () => Promise.reject(new Error('Not a font'))
    },
  )
  const { load, layout, fonts } = deckOf({ title: 'Plain 漢字' })
  await load({ families: [{ name: 'Arial', styles: [regular] }], scripts: ['cjk-sc'], hidden: [] })
  vi.unstubAllGlobals()
  expect(fonts.size).toBe(0)
  expect(
    runsOf((await layout(0)).primitives)
      .map(({ text }) => text)
      .join(''),
  ).toBe('Plain 漢字')
})
