import { type ReactNode, type RefObject, useRef, useState } from 'react'

import { Agent } from '../../content/agents'
import { AgentMark } from '../../shared/AgentMark'
import { Roles } from './Roles'
import { ROUND, Screen, useChapters, type View } from './Screen'
import { Stage } from './Stage'
import s from './Stage.module.css'

/*
 * PROTOTYPE (heroLab), round two, B, "Roles": the line names the agents with
 * their marks in it; under the window a sentence, "Built for designers,
 * engineers and design engineers.", each a word you press. Designers see a
 * canvas drawn, engineers a task planned, built, reviewed and merged, and
 * design engineers both, one after the other.
 */

type Who = 'designers' | 'engineers' | 'both'

const ROLES = [
  { id: 'designers', name: 'designers', line: 'Ask for a page, and the lead draws it on a canvas, a new version for each comment.' },
  { id: 'engineers', name: 'engineers', line: 'Ask, and the coordinator plans it: one agent builds it, another reviews it, you merge.' },
  { id: 'both', name: 'design engineers', line: 'Draw it on a canvas, then build it, in the same window.' },
] as const

const SHOWS: Record<Who, readonly View[]> = { designers: ['canvas'], engineers: ['project'], both: ['canvas', 'project'] }

const length = (one: View) => ROUND[one]

/** An agent named in the line, its mark before its name. */
function Named({ agent, name }: { agent: Agent; name: string }) {
  return (
    <span className={s.named}>
      <AgentMark agent={agent} size={15} />
      {name}
    </span>
  )
}

/** The views a role's chapters turn through, started over each time the role is chosen. */
function Shown({ views, box }: { views: readonly View[]; box: RefObject<HTMLDivElement | null> }) {
  const { on, turn } = useChapters(box, views, length)
  return <Screen key={turn} view={on} />
}

export function HeroB({ nav }: { nav?: ReactNode }) {
  const box = useRef<HTMLDivElement>(null)
  const [who, setWho] = useState<Who>('engineers')
  return (
    <div ref={box}>
      <Stage
        nav={nav}
        line={
          <>
            A free, open-source desktop IDE for <Named agent={Agent.Claude} name="Claude Code" />,{' '}
            <Named agent={Agent.Codex} name="Codex" />, <Named agent={Agent.Qwen} name="Qwen Code" /> and every other agent you use.
          </>
        }
        view={<Shown key={who} views={SHOWS[who]} box={box} />}
        under={<Roles items={ROLES} on={who} onPick={setWho} />}
      />
    </div>
  )
}
