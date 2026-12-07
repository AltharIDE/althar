import { describe, expect, it } from 'vitest'

import { columnsOf, isNumber } from '../../../src/thread/Table/columns'

describe('isNumber', () => {
  it('reads numbers as a table of data writes them', () => {
    for (const one of ['14', '-3', '+2.5', '1,204.50', '$1,204.50', '€12', '12%', '1e-9', '.5', ' 42 '])
      expect(isNumber(one), one).toBe(true)
  })

  it('reads no other values as numbers', () => {
    for (const one of ['', '-', '$', '2026-11-02', '12:30', '1,2', 'v2', 'N/A', '0x1F', '12 KB']) expect(isNumber(one), one).toBe(false)
  })
})

describe('columnsOf', () => {
  it('makes each column as wide as its longest value, within bounds', () => {
    const { widths } = columnsOf(
      ['id', 'reason'],
      [
        ['1', 'requested_by_customer'],
        ['2', 'x'.repeat(90)],
      ],
      { least: 4, most: 40 },
    )
    expect(widths).toEqual([4, 40])
  })

  it('puts a column to the right only where every value it holds is a number, blanks aside', () => {
    const { align } = columnsOf(
      ['day', 'amount', 'refunds', 'note'],
      [
        ['2026-11-02', '$1,204.50', '14', ''],
        ['2026-11-03', '$880.00', 'none', ''],
        ['2026-11-04', '', '2', ''],
      ],
    )
    expect(align).toEqual([null, 'right', null, null])
  })

  it('gives a column of numbers a character more than its longest, for figures set each as wide as the widest', () => {
    const { widths } = columnsOf(['n', 'name'], [['1234567', 'Ada Lovelace']], { least: 4, most: 40 })
    expect(widths).toEqual([8, 12])
  })

  it('has as many columns as its widest row, past its head', () => {
    const { widths, align } = columnsOf(['a'], [['1', 'two', '3']])
    expect(widths).toHaveLength(3)
    expect(align).toEqual(['right', null, 'right'])
  })
})
