import { type ReactNode, useRef } from 'react'

import { AGENTS } from '../../content/agents'
import { cx } from '../../lib/cx'
import { AgentMark } from '../../shared/AgentMark'
import { Chapters } from './Chapters'
import { ROUND, Screen, useChapters, type View } from './Screen'
import { Stage } from './Stage'
import s from './Stage.module.css'
import { COPY } from './Title'

/*
 * PROTOTYPE (heroLab), round two, A, "Chapters": who it is for said once,
 * quietly, over the headline; the agents it runs as their marks among the
 * facts; and under the window two chapters, building and designing, turning
 * by themselves, a hairline filling over the one playing.
 */

const VIEWS = ['project', 'canvas'] as const satisfies readonly View[]
const CHAPTERS = [
  { id: 'project', name: 'Build', line: 'Ask the coordinator. One agent builds it, another reviews it, you merge.' },
  { id: 'canvas', name: 'Design', line: 'Ask for a page. The lead draws it on a canvas, a new version for each comment.' },
] as const

const length = (one: View) => ROUND[one]

export function HeroA({ nav }: { nav?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null)
  const { on, turn, turning, pick } = useChapters(box, VIEWS, length)
  return (
    <div ref={box}>
      <Stage
        nav={nav}
        kicker="For designers, engineers and design engineers"
        line={COPY.line}
        facts={
          <p className={s.fact}>
            <span className={s.label}>Agents</span>
            <span className={cx(s.value, s.agents)}>
              {AGENTS.map((x) => (
                <span key={x.id} title={x.name}>
                  <AgentMark agent={x.id} size={16} />
                </span>
              ))}
            </span>
          </p>
        }
        view={<Screen key={turn} view={on} />}
        under={<Chapters items={CHAPTERS} on={on} turn={turn} turning={turning} length={ROUND[on]} onPick={pick} />}
      />
    </div>
  )
}
