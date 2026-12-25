import { memo, type ReactNode } from 'react'

import { type Words, words } from '@althar/words'

import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import s from './Table.module.css'

export type TableText = Words['kit']['thread']['table']

export const tableText: TableText = words.kit.thread.table

export type TableProps = RootProps<
  'div',
  {
    head: readonly ReactNode[]
    rows: readonly (readonly ReactNode[])[]
    caption?: string
    /** The first cell of each row names it, and is set in mono. On by default. */
    rowHeaders?: boolean
    /** How each column's values sit, as markdown says: left, center or right. */
    align?: readonly (ColumnAlign | null)[]
    /** Cells wrap rather than keep to one line: for sentences in cells, as agents write. */
    wrap?: boolean
    /** Rows of words in what is said, with no box around them: for a table in a message. */
    flat?: boolean
    /**
     * Each column's width, in characters, for rows of data: the columns keep it as rows come, and a value too long for
     * its column is cut short with …, whole on hover.
     */
    widths?: readonly number[]
    /** The columns share the width there is, each in proportion to its width, rather than keep theirs: for a small preview. */
    fit?: boolean
    /** It fills its box and scrolls both ways, its head in sight: for a long table, as the side panel shows one. */
    fill?: boolean
    text?: Partial<TableText>
  }
>

export type ColumnAlign = 'left' | 'center' | 'right'

/** A small table the agent wrote: results, a comparison. It scrolls sideways rather than squeezing. */
export function Table({
  head,
  rows,
  caption,
  rowHeaders = true,
  align = NONE,
  wrap = false,
  flat = false,
  widths,
  fit = false,
  fill = false,
  text,
  className,
  ...rest
}: TableProps) {
  const t = { ...tableText, ...text }
  return (
    <div
      className={cx(s.wrap, flat && s.flat, fill && s.fill, className)}
      tabIndex={0}
      role="region"
      aria-label={caption ?? t.label}
      {...rest}
    >
      <table className={cx(s.table, wrap && s.wraps, widths && s.fixed)} style={widths && !fit ? { width: widthOf(widths) } : undefined}>
        {caption && <caption className={s.caption}>{caption}</caption>}
        {widths && (
          <colgroup>
            {widths.map((w, j) => (
              <col key={j} style={{ width: fit ? shareOf(widths, w) : widthOf([w]) }} />
            ))}
          </colgroup>
        )}
        <thead>
          <tr>
            {head.map((h, i) => (
              <th key={i} scope="col" style={sits(align, i)} title={whole(widths, h, i)}>
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <Row key={i} cells={r} rowHeaders={rowHeaders} align={align} widths={widths} />
          ))}
        </tbody>
      </table>
    </div>
  )
}

const NONE: readonly (ColumnAlign | null)[] = []

/** How a column's values sit, where it says: to the right, their figures each as wide, so numbers line up by digit. */
const sits = (align: readonly (ColumnAlign | null)[], j: number) => {
  const a = align[j]
  return a === undefined || a === null ? undefined : a === 'right' ? { textAlign: a, fontVariantNumeric: 'tabular-nums' } : { textAlign: a }
}

/** A value cut short to its column's width, whole, for its hover; where it is words. */
const whole = (widths: readonly number[] | undefined, c: ReactNode, j: number) =>
  widths !== undefined && typeof c === 'string' && c.length > (widths[j] ?? 0) ? c : undefined

/**
 * A row, drawn again only when it changes: a long table that grows as more rows come draws only those. Of columns of
 * data, it has a cell for each column, empty past its own.
 */
const Row = memo(function Row({
  cells,
  rowHeaders,
  align,
  widths,
}: {
  cells: readonly ReactNode[]
  rowHeaders: boolean
  align: readonly (ColumnAlign | null)[]
  widths: readonly number[] | undefined
}) {
  const all = widths !== undefined && cells.length < widths.length ? [...cells, ...widths.slice(cells.length).map(() => '')] : cells
  return (
    <tr>
      {all.map((c, j) =>
        rowHeaders && j === 0 ? (
          <th key={j} scope="row" className={s.first} style={sits(align, j)} title={whole(widths, c, j)}>
            {c}
          </th>
        ) : (
          <td key={j} style={sits(align, j)} title={whole(widths, c, j)}>
            {c}
          </td>
        ),
      )}
    </tr>
  )
})

const sum = (widths: readonly number[]) => widths.reduce((all, w) => all + w, 0)

/** How wide columns of these widths are, in characters, each with its cell's room either side. */
const widthOf = (widths: readonly number[]) => `calc(${sum(widths)}ch + ${widths.length * 24}px)`

/** A cell's room either side, 24 pixels, in characters, near enough. */
const ROOM = 3

/** A column's share of the width there is, by its width and its cell's room among all of them. */
const shareOf = (widths: readonly number[], w: number) =>
  `${(((w + ROOM) / Math.max(1, sum(widths) + ROOM * widths.length)) * 100).toFixed(2)}%`
