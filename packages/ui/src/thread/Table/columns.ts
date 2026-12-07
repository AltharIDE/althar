import type { ColumnAlign } from './Table'

/*
 * How a table of data's columns are laid out, from its head and the rows
 * read so far: each as wide as its longest value, within bounds, so it keeps
 * that width as more rows come; and numbers to the right, where every value
 * a column holds is one, lined up by digit.
 */

/** A number as a table of data writes one: signed, grouped by commas, with a fraction, an exponent, a currency or a percent. */
const NUMBER = /^[-+]?[$€£¥]?(?:\d{1,3}(?:,\d{3})+|\d+)?(?:\.\d+)?(?:[eE][-+]?\d+)?%?$/

/** Whether a value reads as a number. */
export const isNumber = (value: string) => /\d/.test(value) && NUMBER.test(value.trim())

export interface Columns {
  /** Each column's width, in characters. */
  readonly widths: readonly number[]
  /** How each sits: numbers to the right. */
  readonly align: readonly (ColumnAlign | null)[]
}

/**
 * The columns of a table with this head and these rows, as many as its widest row has: each as wide as its longest
 * value in characters, at least `least` and at most `most`.
 */
export const columnsOf = (
  head: readonly string[],
  rows: readonly (readonly string[])[],
  { least = 4, most = 40 }: { readonly least?: number; readonly most?: number } = {},
): Columns => {
  const count = rows.reduce((widest, row) => Math.max(widest, row.length), head.length)
  const widths: Array<number> = []
  const align: Array<ColumnAlign | null> = []
  for (let j = 0; j < count; j += 1) {
    let longest = head[j]?.length ?? 0
    let numbers = 0
    let words = 0
    for (const row of rows) {
      const value = row[j] ?? ''
      longest = Math.max(longest, value.length)
      if (value.trim() === '') continue
      if (isNumber(value)) numbers += 1
      else words += 1
    }
    const figures = numbers > 0 && words === 0
    // Numbers to the right have their figures set each as wide as the widest, a little more than a character: one more.
    widths.push(Math.min(most, Math.max(least, longest + (figures ? 1 : 0))))
    align.push(figures ? 'right' : null)
  }
  return { widths, align }
}
