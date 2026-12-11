import { type PointerEvent, useId, useState } from 'react'

import type { ProjectInk } from '../../foundations/ProjectMark/drawing'
import { ProjectMark } from '../../foundations/ProjectMark/ProjectMark'
import { cssVars } from '../../lib/dom/cssVars'
import { cx } from '../../lib/dom/cx'
import type { RootProps } from '../../lib/dom/props'
import { Field, FieldError } from '../../primitives/Field/Field'
import { inkSwatchesText } from '../../primitives/InkSwatches/InkSwatches'
import { Problem } from '../../primitives/Problem/Problem'
import { InkStrip, type InkStripText } from './InkStrip'
import { countedFrom, dayOf, PULSE_WEEKS, type PulseDay, pulseGrid } from './pulse'
import s from './ProjectPulse.module.css'

/*
 * The head of a project's General: its mark and its name, changed in place, and its pulse, half a year of its merged
 * work in its colour, a square a day and a column a week, the busiest day said under it until another is pointed at;
 * under them, its inks as a strip that turns under a notch (InkStrip). An ink pointed at shows on the stage and the
 * mark before it is chosen; a new one glides in, the squares and the stage's light with it, and after a roll the mark
 * gives a small spring as it lands. Until the pulse is read, or where it couldn't be, the squares are drawn empty and
 * nothing is counted. Each change goes out at once; the consumer shows it, and says when one didn't hold.
 */

const MONTH = new Intl.DateTimeFormat('en-GB', { month: 'short' })
const MONTH_YEAR = new Intl.DateTimeFormat('en-GB', { month: 'short', year: 'numeric' })
const DAY = new Intl.DateTimeFormat('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })

export interface ProjectPulseText extends InkStripText {
  name: string
  /** Enter pressed with the name cleared. */
  empty: string
  /** What merged in the grid's weeks, and since when: 48 merged since Jun. */
  merged: (count: number, since: string) => string
  /** When the count starts, as it says it: its month, and its year where that isn't this one. */
  since: (at: Date, today: Date) => string
  /** A month's name over the week it starts in. */
  month: (at: Date) => string
  /** A day pointed at: Fri 30 Oct · 8 merged. */
  day: (at: Date, merged: number) => string
  /** The busiest day, at rest. */
  busiest: (day: string) => string
  /** The grid as a picture's name: what merged in it, where that is known. */
  chart: (count: number | null, weeks: number) => string
}

export const projectPulseText: ProjectPulseText = {
  name: 'Name',
  empty: 'Give the project a name.',
  colour: 'Colour',
  inks: inkSwatchesText.inks,
  whose: inkSwatchesText.whose,
  before: 'The ink before',
  after: 'The ink after',
  surprise: 'Surprise me',
  merged: (count, since) => `${count} merged since ${since}`,
  since: (at, today) => (at.getFullYear() === today.getFullYear() ? MONTH : MONTH_YEAR).format(at),
  month: (at) => MONTH.format(at),
  day: (at, merged) => `${DAY.format(at)} · ${merged === 0 ? 'nothing merged' : `${merged} merged`}`,
  busiest: (day) => `Busiest: ${day}`,
  chart: (count, weeks) => (count === null ? `Merged work over ${weeks} weeks` : `${count} merged over ${weeks} weeks`),
}

export type ProjectPulseProps = RootProps<
  'div',
  {
    name: string
    /** What its mark is drawn from: what stays when it is renamed, such as its id. */
    seed: string
    ink: ProjectInk
    /** The other projects' names, by the ink each has. */
    taken?: Partial<Record<ProjectInk, string>>
    /** A new name, trimmed, and different from the one it has. */
    onRename: (name: string) => void
    /** An ink chosen: at once, a roll's as it starts. */
    onInk: (ink: ProjectInk) => void
    /** How many of its tasks merged each day they did, over the grid's weeks; null until read, or where it couldn't be. */
    days: ReadonlyArray<PulseDay> | null
    /** When the project was made: the count starts there where that is within the grid. */
    since?: Date | null | undefined
    /** The day the grid ends on: today, unless given. */
    today?: Date
    /** The day pointed at to begin with, `YYYY-MM-DD`. */
    defaultPointed?: string
    /** Why the last change didn't hold. */
    error?: string | undefined
    text?: Partial<ProjectPulseText>
  }
>

export function ProjectPulse({
  name,
  seed,
  ink,
  taken = {},
  onRename,
  onInk,
  days,
  since = null,
  today: given,
  defaultPointed,
  error,
  className,
  style,
  text,
  ...rest
}: ProjectPulseProps) {
  const t = { ...projectPulseText, ...text }
  const id = useId()
  const [today] = useState(() => given ?? new Date())
  const grid = pulseGrid(days, given ?? today)
  // The ink pointed at on the strip, and the one a roll set out from, held on the stage until it lands.
  const [pointed, setPointed] = useState<ProjectInk | null>(null)
  const [held, setHeld] = useState<ProjectInk | null>(null)
  const [landed, setLanded] = useState(0)
  const shown = pointed ?? held ?? ink
  const [day, setDay] = useState<number | null>(() => {
    const at = grid.cells.findIndex((cell) => dayOf(cell.at) === defaultPointed)
    return at === -1 ? null : at
  })
  // What is typed, until it is kept or put back; null while the field shows the name.
  const [draft, setDraft] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)

  /** Keeps what was typed: a new name goes out; one cleared stays to be fixed after Enter, and goes back when focus leaves. */
  const keep = (leaving: boolean) => {
    if (draft === null) return
    const trimmed = draft.trim()
    if (trimmed === '') {
      if (leaving) {
        setDraft(null)
        setProblem(null)
      } else setProblem(t.empty)
      return
    }
    setDraft(null)
    setProblem(null)
    if (trimmed !== name) onRename(trimmed)
  }

  const point = (event: PointerEvent<HTMLDivElement>) => {
    const at = event.target instanceof HTMLElement ? event.target.dataset.day : undefined
    setDay(at === undefined ? null : Number(at))
  }
  const pointedDay = day === null ? undefined : grid.cells[day]
  const says =
    pointedDay?.merged !== null && pointedDay !== undefined
      ? t.day(pointedDay.at, pointedDay.merged)
      : grid.busiest !== null && grid.busiest.merged !== null
        ? t.busiest(t.day(grid.busiest.at, grid.busiest.merged))
        : null

  return (
    <div
      className={cx(s.pulse, className)}
      style={{ ...cssVars({ '--pulse-stage': `var(--project-${shown})`, '--pulse-mark': `var(--mark-${shown})` }), ...style }}
      {...rest}
    >
      <div className={s.stage}>
        <div className={s.who}>
          <ProjectMark
            seed={seed}
            ink={ink}
            size={72}
            className={s.mark}
            style={cssVars({ '--mark-ink': 'var(--pulse-mark)' })}
            data-landed={landed === 0 ? undefined : landed % 2 === 1 ? 'odd' : 'even'}
          />
          <Field
            value={draft ?? name}
            aria-label={t.name}
            invalid={problem !== null}
            aria-describedby={problem === null ? undefined : `${id}-problem`}
            // Escape puts back what was typed before it closes anything; with nothing typed, it goes on out.
            {...(draft === null ? {} : { 'data-own-escape': '' })}
            className={s.name}
            onChange={(event) => {
              setDraft(event.target.value)
              setProblem(null)
            }}
            onKeyDown={(event) => {
              // Enter and Escape that finish or cancel what an input method is composing are its own.
              if (event.nativeEvent.isComposing) return
              if (event.key === 'Enter') {
                event.preventDefault()
                keep(false)
              } else if (event.key === 'Escape' && draft !== null) {
                setDraft(null)
                setProblem(null)
              }
            }}
            onBlur={() => keep(true)}
          />
          {problem !== null && <FieldError id={`${id}-problem`}>{problem}</FieldError>}
          {grid.total !== null && (
            <span className={s.count}>{t.merged(grid.total, t.since(countedFrom(grid, since), given ?? today))}</span>
          )}
        </div>
        <div className={s.chart}>
          <div className={s.months} aria-hidden="true">
            {grid.weeks.map((week) => (
              <span key={week.monday}>{week.month === null ? null : t.month(week.month)}</span>
            ))}
          </div>
          <div
            className={s.grid}
            role="img"
            aria-label={t.chart(grid.total, PULSE_WEEKS)}
            onPointerOver={point}
            onPointerLeave={() => setDay(null)}
          >
            {grid.cells.map((cell, index) => (
              <i key={dayOf(cell.at)} data-day={index} data-level={cell.level} style={cssVars({ '--week': Math.floor(index / 7) })} />
            ))}
          </div>
          <span className={s.says}>{says}</span>
        </div>
      </div>
      <InkStrip
        value={ink}
        taken={taken}
        onPick={onInk}
        onPoint={setPointed}
        onRoll={setHeld}
        onLand={() => {
          setHeld(null)
          setLanded((n) => n + 1)
        }}
        text={t}
      />
      {error !== undefined && error !== '' && (
        <Problem size="small" className={s.problem}>
          {error}
        </Problem>
      )}
    </div>
  )
}
