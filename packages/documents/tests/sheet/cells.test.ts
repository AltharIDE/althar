// What merged cells do to a selection is tested by T3 Code's own tests of this code (MIT): credits/t3code.txt.
import { selectionAt, selectionKeyReducer, type CellRange, type Selection } from '@betteroffice/xlsx/headless'
import { describe, expect, it } from 'vite-plus/test'

import {
  anchorRange,
  columnName,
  coverMerges,
  extendSelection,
  isSignedNumberDisplay,
  lastCell,
  parseRange,
  parseSpans,
  selectCell,
  settleMerges,
  skipHidden,
  type Span,
} from '../../src/sheet/cells'
import { columnDigitWidth } from '../../src/sheet/sizing'
import { bufferedViewport, cachedViewport, retainCachedViewport } from '../../src/sheet/viewport'

const cell = (row: number, col: number) => ({ row, col })
const box = (top: number, left: number, bottom: number, right: number) => ({ top, left, bottom, right })
const nothingHidden = { rows: [], columns: [] }

describe('how cells are named', () => {
  it('names a column by its letters', () => {
    expect([0, 25, 26, 701, 702, lastCell.col].map(columnName)).toEqual(['A', 'Z', 'AA', 'ZZ', 'AAA', 'XFD'])
  })

  it('reads a cell or a range, whichever corner comes first', () => {
    expect(parseRange('B2')).toEqual(box(1, 1, 1, 1))
    expect(parseRange('$F$20:a1')).toEqual(box(0, 0, 19, 5))
    expect(parseRange('XFD1048576')).toEqual(box(lastCell.row, lastCell.col, lastCell.row, lastCell.col))
    for (const none of ['', 'A', '12', 'A0', 'A1:', 'XFE1', 'A1048577', 'ABCD1', 'A1:B']) expect(parseRange(none), none).toBeUndefined()
  })

  it('reads where a chart or a merged cell stands, and nothing where it says no cells', () => {
    expect(anchorRange({ kind: 'range', a1: 'A1:B2' } as never)).toEqual([box(0, 0, 1, 1)])
    expect(anchorRange({ kind: 'cell', a1: 'C3' } as never)).toEqual([box(2, 2, 2, 2)])
    expect(anchorRange({ kind: 'cell', a1: '?' } as never)).toEqual([])
    expect(anchorRange({ kind: 'sheet' } as never)).toEqual([])
  })

  it('reads runs of rows and columns nobody sees', () => {
    expect(parseSpans(['5:7', '9', '0:2', 'x', '7:5'], 'rows')).toEqual([
      { start: 4, end: 6 },
      { start: 8, end: 8 },
    ])
    expect(parseSpans(['C:D', 'AA', '1:2', 'ABCD'], 'columns')).toEqual([
      { start: 2, end: 3 },
      { start: 26, end: 26 },
    ])
  })
})

it('knows a signed number from words that start with a sign', () => {
  for (const number of ['-5', '+12.50 %', '-€1,234', '-1.5E+10']) expect(isSignedNumberDisplay(number), number).toBe(true)
  for (const words of ['5', '-A1', '+cmd|calc', '-', '- see note', '=1']) expect(isSignedNumberDisplay(words), words).toBe(false)
})

describe('a selection over merged cells', () => {
  it('grows until it holds every one it touches, however they touch each other', () => {
    expect(coverMerges(box(0, 0, 0, 0), [])).toEqual(box(0, 0, 0, 0))
    expect(coverMerges(box(0, 0, 0, 1), [box(0, 1, 2, 3), box(8, 8, 9, 9)])).toEqual(box(0, 0, 2, 3))
    // A stair of them, each reached only through the one before, in no order.
    const stair = Array.from({ length: 12 }, (_, at) => box(at, at, at + 1, at + 1))
    for (const merges of [stair, stair.toReversed(), [...stair.slice(6), ...stair.slice(0, 6)]])
      expect(coverMerges(box(0, 0, 0, 0), merges)).toEqual(box(0, 0, 12, 12))
    expect(coverMerges(box(12, 12, 12, 12), stair)).toEqual(box(0, 0, 12, 12))
  })
})

describe('selectCell', () => {
  it('is the merged cell reached by stepping off hidden rows or columns', () => {
    const c5e5 = box(4, 2, 4, 4)
    const rows3to4 = { rows: [{ start: 2, end: 3 }], columns: [] }
    expect(selectCell(cell(2, 3), [c5e5], rows3to4)).toEqual(selectionAt(cell(4, 2)))
    expect(selectCell(cell(2, 3), [box(2, 3, 3, 4), c5e5], rows3to4)).toEqual(selectionAt(cell(4, 2)))
    expect(
      selectCell(cell(lastCell.row, 3), [box(lastCell.row - 3, 2, lastCell.row - 2, 4)], {
        rows: [{ start: lastCell.row - 1, end: lastCell.row }],
        columns: [],
      }),
    ).toEqual(selectionAt(cell(lastCell.row - 3, 2)))
  })

  it('is the nearest seen before it where nothing after it is, and itself where nothing is at all', () => {
    const end = {
      rows: [
        { start: 5, end: 7 },
        { start: 8, end: lastCell.row },
      ],
      columns: [],
    }
    expect(selectCell(cell(6, 0), [], end)).toEqual(selectionAt(cell(4, 0)))
    expect(selectCell(cell(9, 0), [], { rows: [{ start: 0, end: lastCell.row }], columns: [] })).toEqual(selectionAt(cell(9, 0)))
  })
})

const press = (
  start: Selection,
  keys: ReadonlyArray<string>,
  merges: ReadonlyArray<CellRange>,
  {
    shiftKey = true,
    ctrlKey = false,
    used,
    hidden = nothingHidden,
  }: {
    readonly shiftKey?: boolean
    readonly ctrlKey?: boolean
    readonly used?: { readonly bottom: number; readonly right: number }
    readonly hidden?: { readonly rows: ReadonlyArray<Span>; readonly columns: ReadonlyArray<Span> }
  } = {},
) =>
  keys.reduce((selection, key) => {
    const action = selectionKeyReducer(
      selection,
      { key, shiftKey, ctrlKey, metaKey: false },
      {
        rows: Math.max((used?.bottom ?? lastCell.row) + 1, selection.focus.row + 1),
        cols: Math.max((used?.right ?? lastCell.col) + 1, selection.focus.col + 1),
        rowsPerPage: 10,
      },
    )
    if (action.type !== 'move') throw new Error(`expected a move for ${key}`)
    const settled = settleMerges(selection, action.selection, merges, hidden, !ctrlKey)
    return skipHidden(selection.focus, settled, hidden, merges)
  }, start)

describe('keys pressed among merged cells', () => {
  const a1c1e1g1 = [box(0, 0, 0, 2), box(0, 4, 0, 6)]

  it('extend a range past them, and shrink it back', () => {
    const toD1 = press(selectionAt(cell(0, 0)), ['ArrowRight'], a1c1e1g1)
    expect(toD1).toEqual({ anchor: cell(0, 0), focus: cell(0, 3) })
    const toH1 = press(toD1, ['ArrowRight', 'ArrowRight'], a1c1e1g1)
    expect(toH1).toEqual({ anchor: cell(0, 0), focus: cell(0, 7) })
    expect(press(toH1, ['ArrowLeft', 'ArrowLeft'], a1c1e1g1)).toEqual(toD1)
    expect(press(toD1, ['ArrowLeft'], a1c1e1g1)).toEqual(selectionAt(cell(0, 0)))
    expect(press({ anchor: cell(0, 0), focus: cell(0, 2) }, ['ArrowLeft'], a1c1e1g1)).toEqual(selectionAt(cell(0, 0)))

    const b2d3 = [box(1, 1, 2, 3)]
    const toE4 = press(selectionAt(cell(1, 1)), ['ArrowRight', 'ArrowDown'], b2d3)
    expect(toE4).toEqual({ anchor: cell(1, 1), focus: cell(3, 4) })
    expect(press(toE4, ['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowLeft'], b2d3)).toEqual({
      anchor: cell(1, 1),
      focus: cell(1, 0),
    })
  })

  it('shrink a range out of a chain of them it does not start in', () => {
    const chain = [box(0, 2, 0, 4), box(1, 3, 1, 5)]
    expect(press({ anchor: cell(0, 0), focus: cell(1, 5) }, ['ArrowLeft'], chain)).toEqual({ anchor: cell(0, 0), focus: cell(1, 1) })
    const c1e1 = [box(0, 2, 0, 4)]
    const used = { bottom: 1, right: 4 }
    const toE1 = press(selectionAt(cell(1, 3)), ['ArrowUp'], c1e1, { used })
    const jumped = press(toE1, ['ArrowRight'], c1e1, { used, ctrlKey: true })
    expect(press(jumped, ['ArrowLeft'], c1e1, { used })).toEqual({ anchor: cell(1, 3), focus: cell(0, 3) })
  })

  it('step past one and the hidden column after it', () => {
    const hidden = { rows: [], columns: [{ start: 3, end: 3 }] }
    expect(press(selectionAt(cell(0, 0)), ['ArrowRight'], [box(0, 0, 0, 2)], { hidden })).toEqual({ anchor: cell(0, 0), focus: cell(0, 4) })
  })

  it('keep a range that cannot step past one at the sheet’s edge', () => {
    const start = selectionAt(cell(0, lastCell.col - 2))
    expect(press(start, ['ArrowRight'], [box(0, lastCell.col - 2, 0, lastCell.col)])).toEqual(start)
  })

  it('leave one however the range got into it', () => {
    const toE1 = { anchor: cell(0, 0), focus: cell(0, 4) }
    expect(press(toE1, ['ArrowRight'], a1c1e1g1, { shiftKey: false })).toEqual(selectionAt(cell(0, 7)))
    const b1d1 = [box(0, 1, 0, 3)]
    const b1 = selectionAt(cell(0, 1))
    const dragged = extendSelection(b1, cell(0, 2), b1d1)
    expect(dragged).toEqual(b1)
    expect(press(dragged, ['ArrowLeft'], b1d1, { shiftKey: false })).toEqual(selectionAt(cell(0, 0)))
    expect(press(dragged, ['ArrowLeft'], b1d1)).toEqual({ anchor: cell(0, 1), focus: cell(0, 0) })
    expect(extendSelection(b1, cell(0, 4), b1d1)).toEqual({ anchor: cell(0, 1), focus: cell(0, 4) })
  })

  it('jump with Ctrl as the engine does', () => {
    const table = { used: { bottom: 19, right: 4 }, ctrlKey: true }
    const title = [box(0, 0, 0, 4)]
    const columnA = press(selectionAt(cell(0, 0)), ['ArrowDown'], title, table)
    expect(press(columnA, ['ArrowRight'], title, table)).toEqual({ anchor: cell(0, 0), focus: cell(19, 4) })
    const b1e1 = [box(0, 1, 0, 4)]
    const toB1 = press(selectionAt(cell(0, 0)), ['ArrowRight'], b1e1)
    expect(press(toB1, ['ArrowRight'], b1e1, { ...table, shiftKey: false })).toEqual(selectionAt(cell(0, 1)))
  })
})

describe('keys pressed among hidden rows and columns', () => {
  const hidden = { rows: [{ start: 2, end: 4 }], columns: [{ start: 0, end: 0 }] }

  it('skip them, the way they were going', () => {
    expect(press(selectionAt(cell(1, 1)), ['ArrowDown'], [], { shiftKey: false, hidden })).toEqual(selectionAt(cell(5, 1)))
    expect(press(selectionAt(cell(5, 1)), ['ArrowUp'], [], { shiftKey: false, hidden })).toEqual(selectionAt(cell(1, 1)))
    expect(press(selectionAt(cell(1, 1)), ['ArrowDown'], [], { hidden })).toEqual({ anchor: cell(1, 1), focus: cell(5, 1) })
  })

  it('stay where they were where nothing seen lies past them', () => {
    expect(press(selectionAt(cell(1, 1)), ['ArrowLeft'], [], { shiftKey: false, hidden })).toEqual(selectionAt(cell(1, 1)))
    const end = {
      rows: [
        { start: 6, end: 8 },
        { start: 9, end: lastCell.row },
      ],
      columns: [],
    }
    // A jump to the end of the sheet stops at the last row seen.
    expect(skipHidden(cell(1, 0), selectionAt(cell(lastCell.row, 0)), end, [])).toEqual(selectionAt(cell(5, 0)))
    expect(skipHidden(cell(5, 0), selectionAt(cell(lastCell.row, 0)), end, [])).toEqual(selectionAt(cell(5, 0)))
  })

  it('land on a merged cell past them by its first cell, and don’t leave one for a hidden part of it', () => {
    expect(skipHidden(cell(1, 1), selectionAt(cell(2, 1)), hidden, [box(5, 1, 6, 2)])).toEqual(selectionAt(cell(5, 1)))
    const end = { rows: [{ start: 3, end: lastCell.row }], columns: [] }
    expect(skipHidden(cell(1, 1), selectionAt(cell(4, 1)), end, [box(1, 1, 2, 1)])).toEqual(selectionAt(cell(1, 1)))
    const range = { anchor: cell(1, 1), focus: cell(4, 1) }
    expect(skipHidden(cell(0, 1), range, end, [box(1, 1, 2, 1)])).toEqual(selectionAt(cell(1, 1)))
  })
})

describe('a frame already painted', () => {
  it.each([
    { x: 150, y: 400, expected: { x: 150, y: 400 } },
    { x: 50, y: 100, expected: { x: 100, y: 300 } },
    { x: 500, y: 1000, expected: { x: 300, y: 700 } },
  ])('shows what it can of the place scrolled to, at $x, $y', ({ x, y, expected }) => {
    expect(cachedViewport({ x: 100, y: 300, width: 800, height: 1000 }, { x, y, width: 600, height: 600 })).toEqual(expected)
  })

  it.each([
    { painted: 0, incoming: 1000, current: 0, expected: true },
    { painted: 0, incoming: 1000, current: 1000, expected: false },
    { painted: 0, incoming: 1000, current: 2000, expected: false },
  ])('stays over one that comes for $incoming where the person is at $current: $expected', ({ painted, incoming, current, expected }) => {
    const size = { y: 0, width: 800, height: 800 }
    expect(retainCachedViewport({ ...size, x: painted }, { ...size, x: incoming }, { ...size, x: current, width: 400, height: 400 })).toBe(
      expected,
    )
  })

  it('is drawn with a margin round the screen, but never past the sheet’s start', () => {
    expect(bufferedViewport({ x: 1000, y: 1000, width: 400, height: 300 })).toEqual({ x: 900, y: 900, width: 600, height: 500 })
    expect(bufferedViewport({ x: 0, y: 10, width: 4000, height: 3000 })).toEqual({ x: 0, y: 0, width: 4128, height: 3266 })
  })
})

it('measures a digit as Excel does, in the fonts it knows and in any other', () => {
  expect(columnDigitWidth('Calibri', 11)).toBe(7)
  expect(columnDigitWidth(' Arial ', 10)).toBe(7)
  expect(columnDigitWidth('Courier New', 20)).toBe(16)
  expect(columnDigitWidth()).toBe(7)
  expect([columnDigitWidth('Calibri', 0), columnDigitWidth('Calibri', Number.NaN), columnDigitWidth('Calibri', 0.1)]).toEqual([7, 7, 1])
})
