// @vitest-environment jsdom
import { waitFor } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vite-plus/test'

import { mountGrid } from '../../src/sheet/grid'
import type { SheetFrame, SheetFrameRequest, SheetLayout } from '../../src/sheet/protocol'
import type { SheetWork } from '../../src/sheet/sheet'
import { SupersededError, WorkerClosedError } from '../../src/worker/rpc'
import { gridBox, heard, inCell } from '../support/gridBox'
import { colourAt } from '../support/pixels'

/* What a grid does with the frames it asks for: each is answered as the test says, when it says. */

const layout: SheetLayout = {
  info: {
    sheetIds: ['one'],
    sheetNames: ['One'],
    activeSheet: 0,
    contentWidth: 640,
    contentHeight: 2000,
    frozenRows: 0,
    frozenCols: 0,
    initialScrollX: 0,
    initialScrollY: 0,
    autoFilter: null,
  },
  used: { top: 0, left: 0, bottom: 99, right: 9 },
  merges: [],
  hidden: { rows: [], columns: [] },
  chartWidth: 0,
  chartHeight: 0,
}

/** A frame of one colour, of cells of the usual size, over just what was asked for, or another place. */
const frameOf = (request: SheetFrameRequest, colour: string, more: Partial<SheetFrame> = {}) => {
  const { x, y, width, height } = more.viewport ?? request
  const surface = new OffscreenCanvas(width, height)
  const context = surface.getContext('2d')!
  context.fillStyle = colour
  context.fillRect(0, 0, width, height)
  const tracks = (from: number, size: number, length: number) => {
    const first = Math.floor(from / size)
    return { first, offsets: Array.from({ length: Math.ceil(length / size) + 2 }, (_, at) => (first + at) * size - from) }
  }
  const [rows, columns] = [tracks(y, 20, height), tracks(x, 64, width)]
  const bitmap = surface.transferToImageBitmap()
  const close = vi.spyOn(bitmap, 'close')
  const frame = {
    bitmap,
    viewport: { x, y, width, height },
    grid: { startRow: rows.first, rowOffsets: rows.offsets, startCol: columns.first, colOffsets: columns.offsets },
    hyperlinks: [],
    frozen: { width: 0, height: 0 },
    end: { x: 100_000, y: 100_000 },
    ...more,
  } as SheetFrame
  return { frame, close }
}

const held = (from: Partial<SheetLayout> = {}) => {
  const asked: Array<{
    readonly request: SheetFrameRequest
    readonly answer: (frame?: SheetFrame) => void
    readonly fail: (error: Error) => void
  }> = []
  const positions: Array<{ readonly answer: (position: Awaited<ReturnType<SheetWork['position']>>) => void; readonly fail: () => void }> =
    []
  const work = {
    frame: (request: SheetFrameRequest) => new Promise<SheetFrame | undefined>((answer, fail) => asked.push({ request, answer, fail })),
    position: () => new Promise((answer, fail) => positions.push({ answer, fail: () => fail(new Error('It stopped')) })),
    cells: vi.fn<SheetWork['cells']>(() => Promise.resolve([['a']])),
    copy: vi.fn<SheetWork['copy']>(() => Promise.resolve(undefined)),
  } as unknown as SheetWork & { readonly cells: ReturnType<typeof vi.fn<SheetWork['cells']>> }
  const box = gridBox(500, 300)
  const events = heard()
  const grid = mountGrid(box.parts, work, { ...layout, ...from }, events)
  /** The colour of the cells, or of the paper where there are none. */
  const colour = () => (box.parts.canvas.width > 1 ? colourAt(box.parts.canvas, 300, 200) : null)
  const next = (count: number) => waitFor(() => asked[count - 1]).then((one) => one!)
  return { ...box, asked, positions, work, events, grid, colour, next }
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('a grid’s frames', () => {
  it('are paper until the first comes, asked for with a margin round them', async () => {
    const { next, colour } = held()
    const first = await next(1)
    expect(colour()).toBe('#ffffff')
    expect(first.request).toMatchObject({ sheet: 0, x: 0, y: 0, width: 448, height: 280, ratio: 1, wider: { x: 0, y: 0 } })
    first.answer(frameOf(first.request, '#cc0000').frame)
    await waitFor(() => colour() === '#cc0000')
  })

  it('are as fine as the screen', async () => {
    vi.stubGlobal('devicePixelRatio', 2)
    const { next, parts } = held()
    expect((await next(1)).request.ratio).toBe(2)
    expect([parts.canvas.width, parts.canvas.height, parts.canvas.style.width]).toEqual([1000, 600, '500px'])
  })

  it('move with the scroll until the next comes, whose place they give up', async () => {
    const { next, colour, parts } = held()
    const first = await next(1)
    const before = frameOf(first.request, '#cc0000')
    first.answer(before.frame)
    await waitFor(() => colour() === '#cc0000')
    parts.root.scrollTo({ left: 0, top: 2000 })
    const second = await next(2)
    expect(second.request).toMatchObject({ y: 2000, wider: { y: 2000 - 280 / 3 } })
    expect(before.close).not.toHaveBeenCalled()
    second.answer(frameOf(second.request, '#00cc00').frame)
    await waitFor(() => colour() === '#00cc00')
    expect(before.close).toHaveBeenCalled()
  })

  it('are dropped where a newer one came first', async () => {
    const { next, colour, parts } = held()
    const first = await next(1)
    parts.root.scrollTo({ left: 0, top: 500 })
    const second = await next(2)
    second.answer(frameOf(second.request, '#00cc00').frame)
    await waitFor(() => colour() === '#00cc00')
    const late = frameOf(first.request, '#cc0000')
    first.answer(late.frame)
    await waitFor(() => late.close.mock.calls.length === 1)
    expect(colour()).toBe('#00cc00')
  })

  it('are dropped where the person has scrolled back to what is painted', async () => {
    const { next, colour, parts } = held()
    const first = await next(1)
    first.answer(frameOf(first.request, '#cc0000', { viewport: { x: 0, y: 0, width: 600, height: 500 } }).frame)
    await waitFor(() => colour() === '#cc0000')
    parts.root.scrollTo({ left: 0, top: 3000 })
    const second = await next(2)
    parts.root.scrollTo({ left: 0, top: 0 })
    const away = frameOf(second.request, '#00cc00')
    second.answer(away.frame)
    await waitFor(() => away.close.mock.calls.length === 1)
    expect(colour()).toBe('#cc0000')
  })

  it('say that they can’t be drawn, and are asked for again as the person goes on', async () => {
    const { next, events, parts } = held()
    ;(await next(1)).answer(undefined)
    await waitFor(() => events.onTrouble.mock.calls.length === 1)
    parts.root.dispatchEvent(new Event('scroll'))
    ;(await next(2)).fail(new Error('It broke'))
    await waitFor(() => events.onTrouble.mock.calls.length === 2)
    expect(events.onTrouble.mock.calls).toEqual([['undrawn'], ['undrawn']])
    parts.root.dispatchEvent(new Event('scroll'))
    await next(3)
  })

  it('are no trouble where they only gave way to a newer one, or the workbook closed', async () => {
    const { next, events, parts, colour } = held()
    ;(await next(1)).fail(new SupersededError())
    parts.root.scrollTo({ left: 0, top: 100 })
    ;(await next(2)).fail(new WorkerClosedError())
    parts.root.scrollTo({ left: 0, top: 200 })
    const third = await next(3)
    third.answer(frameOf(third.request, '#cc0000').frame)
    await waitFor(() => colour() === '#cc0000')
    expect(events.onTrouble).not.toHaveBeenCalled()
  })

  it('are given back as the sheet closes, those on their way too', async () => {
    const { next, colour, parts, grid, events } = held()
    const first = await next(1)
    const shown = frameOf(first.request, '#cc0000')
    first.answer(shown.frame)
    await waitFor(() => colour() === '#cc0000')
    parts.root.scrollTo({ left: 0, top: 5000 })
    const second = await next(2)
    parts.root.scrollTo({ left: 0, top: 9000 })
    const third = await next(3)
    grid.close()
    const late = frameOf(second.request, '#00cc00')
    second.answer(late.frame)
    third.fail(new Error('It stopped'))
    await waitFor(() => late.close.mock.calls.length === 1)
    expect(shown.close).toHaveBeenCalled()
    expect(events.onTrouble).not.toHaveBeenCalled()
  })

  it('may come without a grid, which nothing can be chosen in', async () => {
    const { next, colour, press, events } = held()
    const first = await next(1)
    const { frame } = frameOf(first.request, '#cc0000', { grid: undefined })
    first.answer(frame)
    await waitFor(() => colour() === '#cc0000')
    press(...inCell(3, 1))
    expect(events.onCell.mock.lastCall?.[0].name).toBe('A1')
  })
})

describe('a jump to a cell', () => {
  it('gives way to what the person chose since, and goes nowhere where its place isn’t known', async () => {
    const { grid, positions, next, colour, press, parts, events } = held()
    const first = await next(1)
    first.answer(frameOf(first.request, '#cc0000').frame)
    await waitFor(() => colour() === '#cc0000')
    const far = { start: { x: 0, y: 1800 }, next: { x: 64, y: 1820 } }
    grid.select({ row: 90, col: 0 })
    press(...inCell(2, 1))
    positions[0]?.answer(far)
    grid.select({ row: 90, col: 0 })
    positions[1]?.answer(undefined)
    grid.select({ row: 90, col: 0 })
    positions[2]?.fail()
    grid.select({ row: 91, col: 0 })
    expect(parts.root.scrollTop).toBe(0)
    positions[3]?.answer({ start: { x: 0, y: 1820 }, next: { x: 64, y: 1840 } })
    await waitFor(() => parts.root.scrollTop === 1840 - 280)
    expect(events.onCell.mock.lastCall?.[0].name).toBe('A92')
  })

  it('never moves a cell that is frozen in its place', async () => {
    const { grid, positions, parts } = held({
      info: { ...layout.info, frozenRows: 2, frozenCols: 2, initialScrollX: 640, initialScrollY: 400 },
    })
    expect([parts.root.scrollLeft, parts.root.scrollTop]).toEqual([640, 400])
    grid.select({ row: 1, col: 1 })
    positions[0]?.answer({ start: { x: 64, y: 20 }, next: { x: 128, y: 40 } })
    grid.select({ row: 1, col: 90 })
    positions[1]?.answer({ start: { x: 6000, y: 20 }, next: { x: 6064, y: 40 } })
    await waitFor(() => parts.root.scrollLeft !== 640)
    expect(parts.root.scrollTop).toBe(400)
  })
})

it('says what is about the cell the person is on now, not the one before', async () => {
  const { grid, work, events } = held()
  const answers: Array<(rows: ReadonlyArray<ReadonlyArray<string>>) => void> = []
  work.cells.mockImplementation(() => new Promise((answer) => answers.push(answer)))
  await waitFor(() => events.onNear.mock.calls.length === 1)
  grid.select({ row: 50, col: 8 })
  grid.select({ row: 60, col: 8 })
  expect(work.cells.mock.lastCall).toEqual([0, { top: 55, left: 5, bottom: 65, right: 11 }])
  answers[1]?.([['now']])
  answers[0]?.([['before']])
  await waitFor(() => events.onNear.mock.calls.length === 2)
  expect(events.onNear.mock.lastCall).toEqual([[{ row: 55, col: 5, text: 'now' }]])
  work.cells.mockImplementation(() => Promise.reject(new Error('It stopped')))
  grid.select({ row: 61, col: 8 })
  expect(events.onNear).toHaveBeenCalledTimes(2)
})

it('draws nothing where the page gives it no canvas to draw on', async () => {
  const canvas = Object.assign(document.createElement('canvas'), { getContext: () => null })
  const parts = { ...gridBox().parts, canvas }
  const frame = vi.fn<SheetWork['frame']>()
  const work = {
    frame,
    cells: () => Promise.resolve([]),
    position: () => Promise.resolve(undefined),
    copy: () => Promise.resolve(undefined),
  }
  const events = heard()
  mountGrid(parts, work, layout, events)
  await waitFor(() => events.onNear.mock.calls.length === 1)
  await new Promise((resolve) => requestAnimationFrame(resolve))
  expect(frame).not.toHaveBeenCalled()
})
