import { Logo } from '@althar/ui/foundations'
import type { ReactNode } from 'react'

import { Agent, AGENTS } from '../../content/agents'
import { AgentMark } from '../../shared/AgentMark'
import { type Os, OsMark } from '../../shared/OsMark'
import f from './Foot.module.css'
import type { FootId } from './LabBar'

/*
 * PROTOTYPE (heroLab): the hero's foot, nearly without words, to break up the
 * words over it: the marks say it. 1, one row of marks, the agents then the
 * systems, a word over each group; 2, the agents as tiles, as their apps'
 * icons would stand; 3, the agents on an arc over Althar's mark; 4, none. Each
 * ends on a dashed ring with a plus: any agent that speaks the Agent Client
 * Protocol joins. A mark's name shows as you point at it, and is read out
 * always.
 */

/** The agents built in (content/agents.ts), the ones most people know first. */
const FIRST: readonly Agent[] = [
  Agent.Claude,
  Agent.Codex,
  Agent.Copilot,
  Agent.Antigravity,
  Agent.Qwen,
  Agent.Kimi,
  Agent.Mistral,
  Agent.Grok,
  Agent.Junie,
  Agent.OpenCode,
]
export const RUNS = [...AGENTS].sort((a, b) => FIRST.indexOf(a.id) - FIRST.indexOf(b.id))

const SYSTEMS: readonly { id: Os; name: string }[] = [
  { id: 'mac', name: 'macOS' },
  { id: 'linux', name: 'Linux' },
  { id: 'windows', name: 'Windows' },
]

const ANY = 'Any agent that speaks ACP'

/** Any agent that speaks ACP: a dashed ring with a plus where its mark would be. */
function AnyMark({ size }: { size: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true">
      <circle cx="12" cy="12" r="10.5" fill="none" stroke="currentColor" strokeWidth="1.2" strokeDasharray="2.4 2.2" />
      <path d="M12 7.5v9M7.5 12h9" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
    </svg>
  )
}

/** A mark with its name, shown as you point at it. */
function Named({ name, className, children }: { name: string; className?: string; children: ReactNode }) {
  return (
    <li className={className ? `${f.named} ${className}` : f.named}>
      {children}
      <span className={f.tip}>{name}</span>
    </li>
  )
}

/** 1: one row of marks, the agents and then the systems, a word over each. */
function Marks() {
  return (
    <div className={f.marks}>
      <div className={f.group}>
        <p className={f.label}>Works with</p>
        <ul className={f.row}>
          {RUNS.map((x) => (
            <Named key={x.id} name={x.name}>
              <AgentMark agent={x.id} size={24} />
            </Named>
          ))}
          <Named name={ANY} className={f.any}>
            <AnyMark size={24} />
          </Named>
        </ul>
      </div>
      <div className={f.group}>
        <p className={f.label}>Runs on</p>
        <ul className={f.row}>
          {SYSTEMS.map((x) => (
            <Named key={x.id} name={x.name}>
              <OsMark id={x.id} size={20} />
            </Named>
          ))}
        </ul>
      </div>
    </div>
  )
}

/** 2: the agents as tiles, as their apps' icons stand, the ring last; the systems apart at the end. */
function Tiles() {
  return (
    <div className={f.tiles}>
      <ul className={f.tileRow} aria-label="Works with">
        {RUNS.map((x) => (
          <Named key={x.id} name={x.name} className={f.tile}>
            <AgentMark agent={x.id} size={26} />
          </Named>
        ))}
        <Named name={ANY} className={`${f.tile} ${f.anyTile}`}>
          <AnyMark size={26} />
        </Named>
      </ul>
      <ul className={f.tileRow} aria-label="Runs on">
        {SYSTEMS.map((x) => (
          <Named key={x.id} name={x.name} className={`${f.tile} ${f.osTile}`}>
            <OsMark id={x.id} size={22} />
          </Named>
        ))}
      </ul>
    </div>
  )
}

/** Where each mark stands on the arc: in hundredths of the width across, and pixels down. */
const ARC = { across: 46, high: 200, centre: 236 }
const onArc = (i: number, of: number) => {
  const turn = Math.PI * (0.9 - (0.8 * i) / (of - 1))
  return { x: 50 + ARC.across * Math.cos(turn), y: ARC.centre - ARC.high * Math.sin(turn) }
}

/** 3: the agents on an arc, as the old first screen's orbits were, over Althar's mark. */
function Arc() {
  const all = [
    ...RUNS.map((x) => ({ key: x.id as string, name: x.name, mark: <AgentMark agent={x.id} size={20} /> })),
    { key: 'any', name: ANY, mark: <AnyMark size={20} /> },
  ]
  const ends = { from: onArc(0, all.length), to: onArc(all.length - 1, all.length) }
  return (
    <div className={f.arc}>
      <svg className={f.orbit} viewBox="0 0 100 200" preserveAspectRatio="none" aria-hidden="true">
        {/* From the first mark to the last, and no further. */}
        <path d={`M ${ends.from.x} ${ends.from.y} A ${ARC.across} ${ARC.high} 0 0 1 ${ends.to.x} ${ends.to.y}`} />
      </svg>
      <ul aria-label="Works with">
        {all.map((x, i) => {
          const at = onArc(i, all.length)
          return (
            <li key={x.key} className={x.key === 'any' ? `${f.planet} ${f.any}` : f.planet} style={{ left: `${at.x}%`, top: at.y }}>
              {x.mark}
              <span className={f.tip}>{x.name}</span>
            </li>
          )
        })}
      </ul>
      <div className={f.core}>
        <Logo size={30} />
        <p className={f.label}>{ANY}</p>
      </div>
    </div>
  )
}

export function Foot({ take }: { take: FootId }) {
  if (take === '1') return <Marks />
  if (take === '2') return <Tiles />
  if (take === '3') return <Arc />
  return null
}
