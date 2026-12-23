import type { DisplayList } from '@betteroffice/xlsx'
import { expect, it, vi } from 'vite-plus/test'

import { loadFace } from '../../src/office/fonts'
import { sheetFonts } from '../../src/sheet/fonts'

/* Which faces a frame's cells wait for before they are painted. */

vi.mock('../../src/office/fonts', { spy: true })

const said = (fontFamily: string | undefined, more: { readonly bold?: true; readonly italic?: true } = {}) =>
  ({ commands: [{ op: 'text', text: 'Total', fontFamily, ...more }, { op: 'fillRect' }] }) as unknown as DisplayList

const scope = () => {
  const fonts = new Set<FontFace>()
  vi.stubGlobal('self', { fonts })
  const load = sheetFonts()
  vi.unstubAllGlobals()
  return { load, names: () => [...fonts].map((face) => `${face.family} ${face.weight} ${face.style}`) }
}

it('are those its words name, each loaded once, a chart’s by the first it lists', async () => {
  const { load, names } = scope()
  await load([said('Calibri'), said('"Cambria", sans-serif'), said('Calibri', { bold: true }), said('Calibri', { italic: true })])
  await load([said('Calibri')])
  expect(names().toSorted()).toEqual(['Calibri 400 italic', 'Calibri 400 normal', 'Calibri 700 normal', 'Cambria 400 normal'])
})

it('are the computer’s own where the app ships none, names none, or can’t load it', async () => {
  const { load, names } = scope()
  vi.mocked(loadFace).mockRejectedValueOnce(new Error('It is not there'))
  await load([said('Calibri'), said('No Such Family'), said(undefined)])
  expect(names()).toEqual([])
})
