import type { CSSProperties } from 'react'

import { Brand } from '../../src/foundations/brands/brands'
import { Icon } from '../../src/foundations/Icon/Icon'
import { BrandMark } from '../../src/foundations/Marks/Marks'
import { LiveDot } from '../../src/primitives/LiveDot/LiveDot'
import p from '../../src/screens/ComingNext/RoadmapPicture.module.css'
import s from './lab.module.css'
import { INVITE } from './signIn'

const nth = (i: number) => ({ '--i': i }) as CSSProperties
const PEOPLE = ['AP', 'MO', 'JS'] as const

/**
 * Teams and multiplayer: one project shared, its people and a hosted agent at work on it. Coming next's own picture of
 * a team, in its own styles, with this prototype's team and project in it.
 */
export function TeamPicture({ className = s.benefitFrame }: { className?: string }) {
  const project = INVITE.projects[0] ?? ''
  return (
    <div className={`${p.frame} ${className}`} aria-hidden="true">
      <div className={p.team}>
        <div className={p.teamHead}>
          <span className={p.projMark}>{project.charAt(0)}</span>
          <b>{project}</b>
          <span className={p.people}>
            {PEOPLE.map((who, i) => (
              <span key={who} className={p.face} style={nth(i)}>
                {who}
              </span>
            ))}
            <span className={`${p.face} ${p.hosted}`} style={nth(PEOPLE.length)}>
              <BrandMark brand={Brand.ClaudeCode} size={11} />
            </span>
          </span>
        </div>
        <ul className={p.teamTasks}>
          <li style={nth(0)}>
            <span className={p.owner}>AP</span>
            <span className={p.teamTask}>Partial refunds</span>
            <LiveDot />
          </li>
          <li style={nth(1)}>
            <span className={p.owner}>JS</span>
            <span className={p.teamTask}>Webhook retries</span>
            <span className={p.teamState}>Review</span>
          </li>
          <li style={nth(2)}>
            <span className={`${p.owner} ${p.hosted}`}>
              <BrandMark brand={Brand.ClaudeCode} size={10} />
            </span>
            <span className={p.teamTask}>Payout export</span>
            <span className={p.teamState}>
              <Icon name="globe" size={11} />
              Hosted
            </span>
          </li>
        </ul>
      </div>
    </div>
  )
}
