import { describe, expect, it, vi } from 'vite-plus/test'

import { openWorkbook, WorkerClosedError } from '../../src/index'
import type { SheetFrame, SheetFrameRequest, SheetMethods } from '../../src/sheet/protocol'
import { WORKBOOK_BYTES } from '../../src/sheet/sheet'
import { xlsx, zip } from '../../src/testing/files'
import { failureOf } from '../../src/worker/failure'
import { createWorkerClient } from '../../src/worker/rpc'
import { app, unhurried } from '../support/app'
import { colourAt, inkIn, sizeOf } from '../support/pixels'
import { workerOf } from '../support/workers'

type Said = Parameters<typeof xlsx>

const opened = (...said: Said) => openWorkbook(app().serve('a.xlsx', xlsx(...said)), unhurried())

/** The workbook's worker as its grid asks it, open on this. */
const asked = async (...said: Said) => {
  vi.resetModules()
  const { worker } = workerOf(() => import('../../src/sheet/sheet.worker'))
  const client = createWorkerClient<SheetMethods>(worker)
  const bytes = xlsx(...said).buffer
  const view = { digitWidth: 7, themeFonts: { major: 'Calibri Light', minor: 'Calibri' } }
  await client.call('open', { bytes, view })
  return client
}
const request = (more: Partial<SheetFrameRequest> = {}): SheetFrameRequest => ({
  sheet: 0,
  x: 0,
  y: 0,
  width: 400,
  height: 200,
  ratio: 1,
  offset: { x: 0, y: 0 },
  wider: undefined,
  ...more,
})
const framed = async (client: Awaited<ReturnType<typeof asked>>, more: Partial<SheetFrameRequest> = {}): Promise<SheetFrame> => {
  const frame = await client.call('frame', request(more))
  if (frame === undefined) throw new Error('Nothing was drawn')
  return frame
}

describe('a workbook', () => {
  it('is its sheets that are seen, with how far each reaches', async () => {
    const book = await opened(
      {
        Summary: [
          ['Name', 'Total'],
          ['Ada', { formula: '3*2', value: 6 }],
        ],
        Secret: [['hidden']],
        Empty: [],
      },
      { Summary: { merged: ['A4:B5'], hiddenRows: [3], hiddenColumns: [4], frozen: { rows: 1, columns: 1 } }, Secret: { hidden: true } },
    )
    expect(book.tabs).toEqual([
      { index: 0, name: 'Summary' },
      { index: 2, name: 'Empty' },
    ])
    expect(book.first).toMatchObject({
      sheet: 0,
      layout: {
        info: { frozenRows: 1, frozenCols: 1 },
        used: { top: 0, left: 0, bottom: 4, right: 1 },
        merges: [{ top: 3, left: 0, bottom: 4, right: 1 }],
        hidden: { rows: [{ start: 2, end: 2 }], columns: [{ start: 3, end: 3 }] },
        chartWidth: 0,
      },
    })
    expect(await book.show(2)).toMatchObject({ info: { activeSheet: 2 }, used: undefined, merges: [] })
  })

  it('opens on the sheet it was left on, or on the first one seen where that one is hidden', async () => {
    const sheets = { One: [['1']], Two: [['2']], Three: [['3']] }
    expect((await opened(sheets, {}, 'Two')).first?.sheet).toBe(1)
    const left = await opened(sheets, { One: { hidden: true }, Three: { hidden: true } }, 'Three')
    expect([left.first?.sheet, left.tabs]).toEqual([1, [{ index: 1, name: 'Two' }]])
  })

  it('has nothing to show where every sheet of it is hidden', async () => {
    const book = await opened({ One: [['1']] }, { One: { hidden: true } })
    expect([book.first, book.tabs]).toEqual([null, []])
  })

  it('finds words in the sheets that are seen, as their cells show them', async () => {
    const book = await opened({ One: [['Total cost'], [null, 'total']], Two: [['A total']], Three: [['Total']] }, { Two: { hidden: true } })
    expect(await book.find('total')).toEqual({
      found: [
        { sheet: 0, cell: { row: 0, col: 0 } },
        { sheet: 0, cell: { row: 1, col: 1 } },
        { sheet: 2, cell: { row: 0, col: 0 } },
      ],
      more: false,
    })
    expect(await book.find('nowhere')).toEqual({ found: [], more: false })
    expect(await book.find('')).toEqual({ found: [], more: false })
  })

  it('stays on its sheet where another doesn’t open', async () => {
    const client = await asked({ One: [['one']], Two: [['two']] })
    await expect(client.call('show', { sheet: 9 })).rejects.toThrow('Sheet 9 could not open')
    expect(await client.call('cells', { sheet: 0, range: { top: 0, left: 0, bottom: 0, right: 0 } })).toEqual([['one']])
    expect((await client.call('show', { sheet: 1 })).info.activeSheet).toBe(1)
  })
})

describe('the cells of a frame', () => {
  it('are painted where its grid says they are', async () => {
    const client = await asked({ One: [['Words', null, 12]] })
    const frame = await framed(client)
    expect(sizeOf(frame.bitmap)).toEqual({ width: 400, height: 200 })
    expect(frame.grid).toMatchObject({ startRow: 0, startCol: 0 })
    expect(frame.grid?.colOffsets.slice(0, 4)).toEqual([0, 64, 128, 192])
    expect(frame.grid?.rowOffsets.slice(0, 3)).toEqual([0, 20, 40])
    const inCell = (col: number, row: number) => inkIn(frame.bitmap, { x: col * 64 + 2, y: row * 20 + 2, width: 60, height: 16 })
    expect(inCell(0, 0)).toBeGreaterThan(20)
    expect(inCell(2, 0)).toBeGreaterThan(5)
    expect(inCell(1, 0)).toBe(0)
    expect(inCell(0, 1)).toBe(0)
    expect(frame.hyperlinks).toEqual([])
    // The last cell of the sheet, short of which a scroll stops.
    expect(frame.end?.x).toBeGreaterThan(16_383 * 64 - 10)
    expect(frame.end?.y).toBeGreaterThan(1_048_575 * 20 - 10)
  })

  it('are as fine as the screen, and start where the window says', async () => {
    const client = await asked({ One: [['Words']] })
    const frame = await framed(client, { ratio: 2, offset: { x: 0.5, y: 0.25 } })
    expect(sizeOf(frame.bitmap)).toEqual({ width: 801, height: 401 })
    expect(inkIn(frame.bitmap, { x: 4, y: 4, width: 120, height: 32 })).toBeGreaterThan(80)
  })

  it('keep the frozen ones as the rest scroll, and the words that reach in from before', async () => {
    const rows = Array.from({ length: 60 }, (_, row) => [
      `Row ${row}`,
      null,
      row === 40 ? 'A sentence far longer than its own cell is wide' : null,
    ])
    const client = await asked({ One: rows }, { One: { frozen: { rows: 1, columns: 1 } } })
    const frame = await framed(client, { x: 200, y: 700 })
    expect(frame.frozen).toEqual({ width: 64, height: 20 })
    expect(inkIn(frame.bitmap, { x: 2, y: 2, width: 60, height: 16 })).toBeGreaterThan(20)
    // Its cell is scrolled away at the left, and its words go on over those after it.
    const down = 40 * 20 - 700
    expect(inkIn(frame.bitmap, { x: 70, y: down + 2, width: 60, height: 16 })).toBeGreaterThan(20)
    expect(inkIn(frame.bitmap, { x: 70, y: down + 22, width: 60, height: 16 })).toBe(0)
  })

  it('are those of a wider place where the engine draws it whole', async () => {
    const client = await asked({ One: [['Words']] })
    const wider = { x: 0, y: 0, width: 600, height: 400 }
    const frame = await framed(client, { wider })
    expect(frame.viewport).toEqual(wider)
    expect(sizeOf(frame.bitmap)).toEqual({ width: 600, height: 400 })
  })

  it('are drawn in parts where there are too many for the engine at once, with no seam between them', async () => {
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const row = Array.from({ length: 30 }, () => 'x')
    const client = await asked({ One: Array.from({ length: 150 }, () => row) }, { One: { width: 0.3, frozen: { rows: 2, columns: 3 } } })
    const large = { width: 4000, height: 4000, ratio: 0.25 }
    const frame = await framed(client, { ...large, wider: { x: 0, y: 0, width: 4200, height: 4200 } })
    expect(frame.viewport).toMatchObject({ width: 4000, height: 4000 })
    expect(frame.frozen).toEqual({ width: 6, height: 40 })
    const inRow = (y: number) => inkIn(frame.bitmap, { x: 0, y, width: 30, height: 5 })
    // The rows either side of the middle, where two parts meet, have as many words as any other.
    const usual = inRow(250)
    expect(usual).toBeGreaterThan(0)
    for (const y of [490, 495, 500, 505]) expect(Math.abs(inRow(y) - usual), `at ${y}`).toBeLessThanOrEqual(usual * 0.5)
    expect(await client.call('frame', request({ width: 30_000, height: 30_000, ratio: 0.01 }))).toBeUndefined()
    warned.mockRestore()
  })

  it('have their charts over them', async () => {
    const client = await asked({ One: [['A', 1]] }, { One: { bars: { Spring: 2, Summer: 5 } } })
    const chart = await client.call('show', { sheet: 0 })
    expect([chart.chartWidth, chart.chartHeight]).toEqual([640, 300])
    const frame = await framed(client, { width: 700, height: 400 })
    expect(inkIn(frame.bitmap, { x: 192, y: 20, width: 384, height: 260 })).toBeGreaterThan(500)
  })

  it('say where they lead', async () => {
    const client = await asked({ One: [['Out', 'In']] }, { One: { links: { A1: 'https://example.com/', B1: '#One!B9' } } })
    expect((await framed(client)).hyperlinks).toMatchObject([
      { top: 0, left: 0, externalTarget: 'https://example.com/' },
      { top: 0, left: 1, location: 'One!B9' },
    ])
  })

  it('are of the sheet asked for, whichever is on show', async () => {
    const client = await asked({ One: [], Two: [['Words']] })
    const ink = async (sheet: number) => inkIn((await framed(client, { sheet })).bitmap, { x: 2, y: 2, width: 60, height: 16 })
    expect(await ink(1)).toBeGreaterThan(20)
    expect(await ink(0)).toBe(0)
    expect(colourAt((await framed(client)).bitmap, 30, 10)).toBe('#ffffff')
  })
})

describe('cells read', () => {
  const sheet = {
    One: [
      ['Name', 'Change'],
      ['Ada', -5],
      ['=HYPERLINK("https://example.com")', { formula: 'B2*2', value: -10 }],
    ],
  }

  it('are their text as it shows, and nothing past them', async () => {
    const client = await asked(sheet)
    expect(await client.call('cells', { sheet: 0, range: { top: 1, left: 0, bottom: 3, right: 2 } })).toEqual([
      ['Ada', '-5', ''],
      ['=HYPERLINK("https://example.com")', '-10', ''],
      ['', '', ''],
    ])
    // A sheet that isn't there has none.
    expect(await client.call('cells', { sheet: 7, range: { top: 0, left: 0, bottom: 0, right: 1 } })).toEqual([['', '']])
  })

  it('are copied as they show, with nothing another program would run', async () => {
    const client = await asked(sheet)
    const copied = await client.call('copy', { sheet: 0, range: { top: 0, left: 0, bottom: 2, right: 1 } })
    const [head, first, second] = (copied ?? '').split('\n')
    expect([head?.trim(), first?.trim()]).toEqual(['Name\tChange', 'Ada\t-5'])
    expect(second).not.toMatch(/^=/)
    expect(second).toMatch(/\t-10\s*$/)
  })

  it('are not copied where there are more than the engine reads at once, or none', async () => {
    const client = await asked(sheet)
    expect(await client.call('copy', { sheet: 0, range: { top: 0, left: 0, bottom: 200_000, right: 1 } })).toBeUndefined()
    expect(await client.call('copy', { sheet: 7, range: { top: 0, left: 0, bottom: 0, right: 0 } })).toBeUndefined()
  })

  it('are where a scroll to them goes', async () => {
    const client = await asked(sheet)
    expect(await client.call('position', { sheet: 0, cell: { row: 2, col: 1 } })).toEqual({
      start: { x: 64, y: 40 },
      next: { x: 128, y: 60 },
    })
    const last = await client.call('position', { sheet: 0, cell: { row: 1_048_575, col: 16_383 } })
    expect(last?.next).toEqual(last?.start)
    expect(await client.call('position', { sheet: 7, cell: { row: 0, col: 0 } })).toBeUndefined()
  })
})

describe('a workbook that does not open', () => {
  it.each([
    ['damaged', 'is no zip', new TextEncoder().encode('Only words.'.repeat(10)), 0],
    ['password', 'is locked', new Uint8Array([0xd0, 0xcf, 0x11, 0xe0, ...Array<number>(600).fill(0)]), 0],
    ['damaged', 'holds no sheets', zip({ 'readme.txt': 'Nothing here' }), 1],
  ])('is %s where it %s', async (failure, _, file, started) => {
    const { serve, workers, running } = app()
    expect(await openWorkbook(serve('a.xlsx', file), unhurried()).catch(failureOf)).toBe(failure)
    expect([workers.length, running()]).toEqual([started, 0])
  })

  it('is too large where it is more than any computer opens, and never asked for', async () => {
    const { serve, asked: read } = app()
    const file = { ...serve('a.xlsx', xlsx({ One: [] })), bytes: WORKBOOK_BYTES + 1 }
    expect(await openWorkbook(file, unhurried()).catch(failureOf)).toBe('too-large')
    expect(read).toEqual([])
  })
})

describe("a workbook's worker", () => {
  it('stops as the workbook closes', async () => {
    const { serve, running } = app()
    const book = await openWorkbook(serve('a.xlsx', xlsx({ One: [['1']] })), unhurried())
    expect(running()).toBe(1)
    book.close()
    expect(running()).toBe(0)
    await expect(book.find('1')).rejects.toBeInstanceOf(WorkerClosedError)
  })

  it('holds one workbook, and answers for none before it', async () => {
    const client = await asked({ One: [['1']] })
    const bytes = xlsx({ One: [] }).buffer
    const view = { digitWidth: 7, themeFonts: { major: 'Calibri Light', minor: 'Calibri' } }
    await expect(client.call('open', { bytes, view })).rejects.toThrow('already holds a workbook')
    vi.resetModules()
    const empty = createWorkerClient<SheetMethods>(workerOf(() => import('../../src/sheet/sheet.worker')).worker)
    await expect(empty.call('show', { sheet: 0 })).rejects.toThrow('holds no workbook')
  })
})
