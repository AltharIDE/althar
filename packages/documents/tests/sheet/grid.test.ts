// @vitest-environment jsdom
import { waitFor } from '@althar/testing'
import { describe, expect, it } from 'vite-plus/test'

import { openWorkbook } from '../../src/index'
import { xlsx } from '../../src/testing/files'
import { app, unhurried } from '../support/app'
import { gridBox, heard, inCell } from '../support/gridBox'
import { colourAt, inkIn } from '../support/pixels'

/** A workbook's first sheet on show, painted. */
const shown = async (
  file: Parameters<typeof xlsx>,
  {
    start,
    zoom,
    width,
    height,
  }: { readonly start?: { row: number; col: number }; readonly zoom?: number; readonly width?: number; readonly height?: number } = {},
) => {
  const { serve } = app()
  const box = gridBox(width, height)
  const book = await openWorkbook(serve('a.xlsx', xlsx(...file)), unhurried())
  const events = heard()
  const grid = book.mount(box.parts, book.first!.layout, events, start, zoom)
  const { canvas } = box.parts
  // Its headers come with its first cells.
  await waitFor(() => canvas.width > 1 && colourAt(canvas, 2, 2) === '#f6f4f1')
  const cell = () => events.onCell.mock.lastCall?.[0].name
  return { ...box, book, grid, events, canvas, cell }
}

const people = [
  ['Name', 'Age', 'City'],
  ['Ada', 36, 'London'],
  ['Grace', 85, 'New York'],
]

describe('a sheet on show', () => {
  it('starts on its first cell, painted under its headers, and says what is about it', async () => {
    const { events, canvas, cell, parts } = await shown([{ One: people }])
    expect(events.onCell.mock.lastCall?.[0]).toEqual({ name: 'A1', row: 0, col: 0 })
    expect([canvas.width, canvas.height, canvas.style.width]).toEqual([500, 300, '500px'])
    const words = (row: number, col: number) => inkIn(canvas, { x: 52 + col * 64 + 3, y: 20 + row * 20 + 3, width: 58, height: 14 })
    expect(words(1, 0)).toBeGreaterThan(15)
    expect(words(6, 2)).toBe(0)
    // Its column and row are marked, and no other.
    expect(colourAt(canvas, 56, 3)).toBe('#e8defc')
    expect(colourAt(canvas, 120, 3)).toBe('#f6f4f1')
    await waitFor(() => events.onNear.mock.calls.length > 0)
    const near = events.onNear.mock.lastCall?.[0] ?? []
    expect(near).toHaveLength(11 * 7)
    expect(near.filter(({ text }) => text !== '').map(({ text }) => text)).toEqual(people.flat().map(String))
    expect(near[8]).toEqual({ row: 1, col: 1, text: '36' })
    expect(Number.parseFloat(parts.space.style.width)).toBeGreaterThan(500)
    expect(cell()).toBe('A1')
  })

  it('starts where it is told, scrolled into sight', async () => {
    const { cell, parts } = await shown([{ One: people }], { start: { row: 200, col: 30 } })
    expect(cell()).toBe('AE201')
    await waitFor(() => parts.root.scrollTop > 0)
    expect(parts.root.scrollTop).toBe(201 * 20 - (300 - 20))
    expect(parts.root.scrollLeft).toBe(31 * 64 - (500 - 52))
  })

  it('is painted anew as it scrolls, without its frozen cells moving', async () => {
    const rows = Array.from({ length: 300 }, (_, row) => [`Row ${row + 1}`, row])
    const { parts, canvas, press, cell } = await shown([{ One: rows }, { One: { frozen: { rows: 1, columns: 0 } } }])
    const frozen = { x: 55, y: 22, width: 58, height: 16 }
    expect(inkIn(canvas, frozen)).toBeGreaterThan(15)
    parts.root.scrollTo({ left: 0, top: 4000 })
    // The first row under the frozen one is the one scrolled to.
    const pressed = () => {
      press(60, 50)
      return cell()
    }
    await waitFor(pressed, (name) => name === 'A202')
    expect(inkIn(canvas, { x: 55, y: 60, width: 58, height: 200 })).toBeGreaterThan(200)
    press(60, 30)
    expect(cell()).toBe('A1')
    await waitFor(() => inkIn(canvas, { ...frozen, width: 40 }) > 15)
  })

  it('is drawn larger where it is zoomed, in the same place', async () => {
    const { grid, parts, canvas, press, cell } = await shown([{ One: Array.from({ length: 300 }, (_, row) => [`Row ${row + 1}`]) }], {
      zoom: 2,
    })
    expect(colourAt(canvas, 60, 30)).toBe('#f6f4f1')
    press(2 * (52 + 10), 2 * (20 + 20 + 10))
    expect(cell()).toBe('A2')
    parts.root.scrollTo({ left: 0, top: 2000 })
    grid.zoom(1)
    expect(parts.root.scrollTop).toBe(1000)
    grid.zoom(1)
    const pressed = () => {
      press(60, 30)
      return cell()
    }
    await waitFor(pressed, (name) => name === 'A51')
  })

  it('follows its box as it is made another size', async () => {
    const { canvas, resize } = await shown([{ One: people }])
    resize({ width: 800, height: 400 })
    await waitFor(() => canvas.width === 800)
    expect(canvas.height).toBe(400)
    // Too small to show a cell, it is left as it was.
    resize({ width: 40, height: 10 })
    resize({ width: 600, height: 400 })
    await waitFor(() => canvas.width === 600)
  })
})

describe('cells chosen by pointer', () => {
  it('are the one pressed, or those dragged over, or as far as a press with Shift', async () => {
    const { point, press, cell } = await shown([{ One: people }])
    press(...inCell(1, 1))
    expect(cell()).toBe('B2')
    point('pointerdown', ...inCell(1, 1))
    point('pointermove', ...inCell(3, 2))
    expect(cell()).toBe('B2:C4')
    point('pointerup', ...inCell(3, 2))
    point('pointermove', ...inCell(5, 5))
    expect(cell()).toBe('B2:C4')
    press(...inCell(0, 0), { shiftKey: true })
    expect(cell()).toBe('A1:B2')
  })

  it('are a whole row, column or sheet by its headers', async () => {
    const { point, press, cell } = await shown([{ One: people }])
    press(20, 50)
    expect(cell()).toBe('A2:XFD2')
    point('pointerdown', 20, 50)
    point('pointermove', 20, 90)
    point('pointerup', 20, 90)
    expect(cell()).toBe('A2:XFD4')
    point('pointerdown', 150, 8)
    point('pointermove', 220, 8)
    point('pointercancel', 220, 8)
    expect(cell()).toBe('B1:C1048576')
    press(5, 5)
    expect(cell()).toBe('A1:XFD1048576')
    point('pointerdown', 5, 5)
    point('pointermove', ...inCell(3, 3))
    expect(cell()).toBe('A1:XFD1048576')
  })

  it('are a merged cell whole, by its first one', async () => {
    const { press, cell } = await shown([{ One: people }, { One: { merged: ['B2:C3'] } }])
    press(...inCell(2, 2))
    expect(cell()).toBe('B2')
  })

  it('are none by another button, or on a scroll bar', async () => {
    const { press, cell } = await shown([{ One: people }])
    press(...inCell(2, 2), { button: 2 })
    press(505, 100)
    press(100, 305)
    expect(cell()).toBe('A1')
  })
})

describe('cells chosen by key', () => {
  it('are the next one seen, scrolled into sight, as far as anything is in the sheet', async () => {
    const rows = Array.from({ length: 80 }, (_, row) => [`Row ${row + 1}`, row])
    const { key, cell, parts } = await shown([{ One: rows }, { One: { hiddenRows: [2] } }])
    expect(key('ArrowRight')).toBe(true)
    expect(cell()).toBe('B1')
    key('ArrowDown')
    expect(cell()).toBe('B3')
    key('ArrowDown', { shiftKey: true })
    expect(cell()).toBe('B3:B4')
    for (let at = 0; at < 9; at += 1) key('PageDown')
    expect(cell()).toBe('B80')
    key('ArrowDown')
    expect(cell()).toBe('B80')
    await waitFor(() => parts.root.scrollTop > 0)
    key('Home', { ctrlKey: true })
    expect(cell()).toBe('A1')
    await waitFor(() => parts.root.scrollTop === 0)
  })

  it('leave alone what isn’t the grid’s: leaving it by Tab, words being written, a letter', async () => {
    const { key, cell } = await shown([{ One: people }])
    expect([key('Tab'), key('ArrowDown', { altKey: true }), key('ArrowDown', { isComposing: true }), key('x')]).toEqual([
      false,
      false,
      false,
      false,
    ])
    expect(cell()).toBe('A1')
  })

  it('are the one the viewer chooses, as a search does', async () => {
    const { grid, cell, parts } = await shown([{ One: people }])
    grid.select({ row: 99, col: 0 })
    expect(cell()).toBe('A100')
    await waitFor(() => parts.root.scrollTop === 100 * 20 - 280)
    // One already in sight moves nothing.
    grid.select({ row: 98, col: 0 })
    await waitFor(() => cell() === 'A99')
    expect(parts.root.scrollTop).toBe(100 * 20 - 280)
  })
})

describe('cells copied', () => {
  it('are the ones chosen, as they show', async () => {
    const { key, point, events } = await shown([{ One: people }])
    point('pointerdown', ...inCell(1, 0))
    point('pointermove', ...inCell(2, 1))
    point('pointerup', ...inCell(2, 1))
    expect(key('c', { metaKey: true })).toBe(true)
    await waitFor(() => events.onCopy.mock.calls.length > 0)
    expect(events.onCopy.mock.lastCall?.[0].trim().split(/\r?\n/)).toEqual(['Ada\t36', 'Grace\t85'])
  })

  it('are a whole column only as far as anything is in it', async () => {
    const { key, press, events } = await shown([{ One: people }])
    press(70, 8)
    key('C', { ctrlKey: true })
    await waitFor(() => events.onCopy.mock.calls.length > 0)
    expect(events.onCopy.mock.lastCall?.[0].trim().split(/\r?\n/)).toEqual(['Name', 'Ada', 'Grace'])
  })

  it('are none, and it says so, where there are too many, or the workbook closed', async () => {
    const { key, press, events, book } = await shown([
      { One: [['first'], ...Array.from({ length: 3 }, () => [])] },
      { One: { merged: ['A1:B200000'] } },
    ])
    press(5, 5)
    key('c', { ctrlKey: true })
    expect(events.onTrouble.mock.calls).toEqual([['too-many']])
    press(20, 30)
    book.close()
    key('ArrowRight')
    key('c', { ctrlKey: true })
    await waitFor(() => events.onTrouble.mock.calls.length > 1)
    expect(events.onTrouble.mock.lastCall).toEqual(['uncopied'])
    expect(events.onCopy).not.toHaveBeenCalled()
  })
})

describe('a link in a cell', () => {
  const linked: Parameters<typeof xlsx> = [
    { One: [['Site', 'Sheet', 'Here', 'File', 'Wide'], ...Array.from({ length: 100 }, () => ['x'])], Two: [['there']] },
    {
      One: {
        links: { A1: 'https://example.com/a', B1: '#Two!B3', C1: '#One!A90', D1: 'file:///etc/passwd', E1: 'https://example.com/wide' },
        merged: ['E1:F2'],
      },
    },
  ]

  it('leads out of Althar, to another sheet, or to a cell of this one', async () => {
    const { press, events, cell, parts } = await shown(linked)
    press(...inCell(0, 0))
    expect(events.onLink.mock.calls).toEqual([['https://example.com/a']])
    press(...inCell(0, 1))
    expect(events.onSheet.mock.calls).toEqual([['Two', { row: 2, col: 1 }]])
    press(...inCell(0, 2))
    expect(cell()).toBe('A90')
    await waitFor(() => parts.root.scrollTop > 0)
    expect(events.onLink).toHaveBeenCalledTimes(1)
  })

  it('is followed from anywhere in a merged cell', async () => {
    const { press, events } = await shown(linked)
    press(...inCell(1, 5))
    expect(events.onLink.mock.calls).toEqual([['https://example.com/wide']])
  })

  it('is not followed where the host wouldn’t open it, nor by a drag, Shift or a header', async () => {
    const { press, point, events } = await shown(linked)
    press(...inCell(0, 3))
    press(...inCell(0, 0), { shiftKey: true })
    press(20, 30)
    point('pointerdown', ...inCell(0, 0))
    point('pointerup', ...inCell(0, 1))
    point('pointerdown', ...inCell(0, 0))
    point('lostpointercapture', ...inCell(0, 0))
    point('pointerup', ...inCell(0, 0))
    expect(events.onLink).not.toHaveBeenCalled()
    expect(events.onSheet).not.toHaveBeenCalled()
  })
})

it('hears nothing more once it is closed', async () => {
  const { grid, key, press, cell, events, parts } = await shown([{ One: people }])
  grid.close()
  key('ArrowDown')
  press(...inCell(2, 2))
  parts.root.scrollTo({ left: 0, top: 4000 })
  expect(cell()).toBe('A1')
  expect(events.onTrouble).not.toHaveBeenCalled()
})
