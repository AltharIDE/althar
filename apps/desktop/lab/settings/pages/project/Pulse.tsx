import { type CSSProperties, type PointerEvent, type ReactNode, useState } from 'react'

import { ProjectMark } from '@althar/ui/foundations'

import type { Ink } from './inks'
import { type Day, storyOf, WEEKS } from './story'
import p from './pulse.module.css'

/*
 * The head of a project's General in Modules: its mark and name, and its pulse, half a year of merged work in its
 * colour, a square a day, a column a week, the busiest day under it until another is pointed at. A new colour glides in,
 * the squares and the stage's light with it, and the mark gives a small spring as it lands. What merged and when the
 * project began are made up (story.ts): no read a client can make keeps them yet.
 */

const SHORT_MONTH = new Intl.DateTimeFormat('en-GB', { month: 'short' })
const DAY_NAME = new Intl.DateTimeFormat('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })

const levelOf = (merged: number) => (merged === 0 ? 0 : merged <= 1 ? 1 : merged <= 3 ? 2 : merged <= 5 ? 3 : 4)
const saying = (day: Day) => `${DAY_NAME.format(day.at)} · ${day.merged === 0 ? 'nothing merged' : `${day.merged} merged`}`

export function Pulse({
  projectId,
  ink,
  kept,
  landed,
  name,
}: {
  projectId: string
  ink: Ink
  kept: string
  /** How many times a colour has landed by a roll: each lands with a spring. */
  landed: number
  /** The name, editable. */
  name: (className: string | undefined) => ReactNode
}) {
  const story = storyOf(projectId)
  const [pointed, setPointed] = useState<Day | null>(null)
  // A month's name over the week it starts in.
  const months = Array.from({ length: WEEKS }, (_, week) => {
    const starts = story.days.slice(week * 7, week * 7 + 7).find((one) => one.at.getDate() === 1)
    return starts === undefined ? null : SHORT_MONTH.format(starts.at)
  })
  const point = (event: PointerEvent<HTMLDivElement>) => {
    const at = (event.target as HTMLElement).dataset.day
    setPointed(at === undefined ? null : (story.days[Number(at)] ?? null))
  }
  return (
    <div className={p.stage} style={{ '--stage': ink.hex } as CSSProperties}>
      <div className={p.who}>
        <ProjectMark
          seed={projectId}
          ink={kept as never}
          size={72}
          style={{ '--mark-ink': ink.hex } as CSSProperties}
          className={p.mark}
          data-landed={landed === 0 ? undefined : landed % 2 === 0 ? 'even' : 'odd'}
        />
        {name(p.name)}
        <span className={p.quiet}>
          {story.merged} merged since {SHORT_MONTH.format(story.days[0]!.at)}
        </span>
      </div>
      <div className={p.chart}>
        <div className={p.months} aria-hidden="true">
          {months.map((month, week) => (
            <span key={week}>{month}</span>
          ))}
        </div>
        <div
          className={p.grid}
          role="img"
          aria-label={`${story.merged} tasks merged in ${WEEKS} weeks`}
          onPointerOver={point}
          onPointerLeave={() => setPointed(null)}
        >
          {story.days.map((day, index) => (
            <i key={index} data-day={index} data-level={levelOf(day.merged)} style={{ '--week': Math.floor(index / 7) } as CSSProperties} />
          ))}
        </div>
        <span className={p.says}>{pointed === null ? `Busiest: ${saying(story.best)}` : saying(pointed)}</span>
      </div>
    </div>
  )
}
