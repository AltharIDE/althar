import { ProjectInk } from '../../foundations/ProjectMark/drawing'

/*
 * What the head of a project's General draws, worked out from what it is given: half a year of its merged work as a
 * grid, a square a day and a column a week, Monday at the top, the last column ending today; and the order its inks
 * go round the strip under it.
 */

/** How many weeks the grid shows: this one and the 25 before it. */
export const PULSE_WEEKS = 26

/** How many tasks merged on a day, as the project's pulse is read: only the days some merged on. */
export interface PulseDay {
  /** `YYYY-MM-DD`, the workspace's day. */
  readonly day: string
  readonly merged: number
}

/** A square of the grid: its day, and how many merged on it, null while that isn't known. */
export interface PulseCell {
  readonly at: Date
  readonly merged: number | null
  /** 0 for none (or not known), up to 4 for the most. */
  readonly level: 0 | 1 | 2 | 3 | 4
}

export interface PulseGrid {
  /** Every day from the first column's Monday to today, oldest first. */
  readonly cells: ReadonlyArray<PulseCell>
  /** Each week, by its Monday (`YYYY-MM-DD`), with the first of the month that falls in it, if one does. */
  readonly weeks: ReadonlyArray<{ readonly monday: string; readonly month: Date | null }>
  /** What merged on the grid's days, null while that isn't known. */
  readonly total: number | null
  /** The day the most merged on, the first of them; null where none did or it isn't known. */
  readonly busiest: PulseCell | null
}

/** A day as the workspace keeps it, `YYYY-MM-DD`, in this computer's time. */
export const dayOf = (at: Date) =>
  `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, '0')}-${String(at.getDate()).padStart(2, '0')}`

/** How dark a day's square is: none, one, two or three, four or five, more. */
export const levelOf = (merged: number): PulseCell['level'] => {
  if (merged <= 0) return 0
  if (merged === 1) return 1
  if (merged <= 3) return 2
  if (merged <= 5) return 3
  return 4
}

/** The grid ending `today`, its squares filled from `days`, or left empty while they are `null`. */
export const pulseGrid = (days: ReadonlyArray<PulseDay> | null, today: Date): PulseGrid => {
  const end = new Date(today.getFullYear(), today.getMonth(), today.getDate())
  // Days back to this week's Monday, then 25 whole weeks before it.
  const intoWeek = (end.getDay() + 6) % 7
  const count = (PULSE_WEEKS - 1) * 7 + intoWeek + 1
  const merged = new Map(days?.map((one) => [one.day, one.merged]))
  const cells = Array.from({ length: count }, (_, index): PulseCell => {
    // By the calendar, not by adding hours, so a change of the clocks doesn't skip or repeat a day.
    const at = new Date(end.getFullYear(), end.getMonth(), end.getDate() - (count - 1 - index))
    const known = days === null ? null : (merged.get(dayOf(at)) ?? 0)
    return { at, merged: known, level: levelOf(known ?? 0) }
  })
  const weeks = Array.from({ length: PULSE_WEEKS }, (_, week) => {
    const seven = cells.slice(week * 7, week * 7 + 7)
    return { monday: dayOf(seven[0]?.at ?? end), month: seven.find((one) => one.at.getDate() === 1)?.at ?? null }
  })
  if (days === null) return { cells, weeks, total: null, busiest: null }
  const total = cells.reduce((sum, one) => sum + (one.merged ?? 0), 0)
  const busiest = cells.reduce<PulseCell | null>((best, one) => ((one.merged ?? 0) > (best?.merged ?? 0) ? one : best), null)
  return { cells, weeks, total, busiest }
}

/** Where the count says it starts: when the project was made, or the grid's first day where it was made before that. */
export const countedFrom = (grid: PulseGrid, made: Date | null): Date => {
  const first = grid.cells[0]?.at ?? new Date()
  return made !== null && made > first ? made : first
}

/** The inks round the strip, by hue: from rose through the earths and greens to the blues and plum, and round to rose. */
export const INK_WHEEL: readonly ProjectInk[] = [
  ProjectInk.Rose,
  ProjectInk.Brick,
  ProjectInk.Clay,
  ProjectInk.Umber,
  ProjectInk.Sand,
  ProjectInk.Ochre,
  ProjectInk.Olive,
  ProjectInk.Moss,
  ProjectInk.Teal,
  ProjectInk.Slate,
  ProjectInk.Indigo,
  ProjectInk.Plum,
]
