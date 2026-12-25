import type { Mark } from '../../composer/MarkUp/marks'

/*
 * What a person marked on the refunds page's screenshot (SHOT_BEFORE, 1440 × 900) for the stories of the mark-up editor
 * and the composer: two pins, one with a note, a box round the error and an arrow to the amounts.
 */
export const MARKS: ReadonlyArray<Mark> = [
  { id: 'pin-1', kind: 'pin', x: 0.42, y: 0.605, note: 'This message says nothing: name the refused refund' },
  { id: 'box-1', kind: 'box', x: 0.04, y: 0.55, width: 0.92, height: 0.1 },
  { id: 'pin-2', kind: 'pin', x: 0.88, y: 0.3, note: 'Make this match 1' },
  { id: 'arrow-1', kind: 'arrow', x: 0.7, y: 0.14, toX: 0.88, toY: 0.27 },
]
