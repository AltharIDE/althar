import type { ReactNode, RefObject } from 'react'

import { cx } from '../../lib/dom/cx'
import type { PickedRange } from '../Commands/picks'
import s from './PickedWords.module.css'

/*
 * The words written, drawn over the field letter for letter, with each pick in them (a skill after `/`, and later a file
 * after `@`) as a chip: the field's own text goes clear under it, and its caret and selection stay the field's. A chip is
 * only drawn, its letters where the field has them, so it never moves a word: its padding is a ring that takes no room.
 */

export interface PickedWordsProps {
  /** What is written, whole. */
  value: string
  /** Where the picks are in it, in order, none overlapping. */
  ranges: readonly PickedRange[]
  /** The box, set as the field is: its font, padding and wrapping, which the composer gives it. */
  className?: string
  ref?: RefObject<HTMLDivElement | null>
}

export function PickedWords({ value, ranges, className, ref }: PickedWordsProps) {
  const parts: ReactNode[] = []
  let at = 0
  for (const range of ranges) {
    if (range.start > at) parts.push(value.slice(at, range.start))
    parts.push(
      <span key={range.start} className={s.chip}>
        {value.slice(range.start, range.end)}
      </span>,
    )
    at = range.end
  }
  parts.push(value.slice(at))
  return (
    <div ref={ref} dir="auto" className={cx(s.words, className)} aria-hidden="true">
      {parts}
      {/* a last empty line, as the field keeps one after a line break, is as tall here */}
      {value.endsWith('\n') ? ' ' : null}
    </div>
  )
}
