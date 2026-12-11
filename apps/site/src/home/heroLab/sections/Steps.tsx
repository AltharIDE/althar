import { type CSSProperties } from 'react'

import { cx } from '../../../lib/cx'
import { Iso, type IsoKind } from './Iso'
import x from './Steps.module.css'

/*
 * PROTOTYPE (heroLab): what the review's graph shows, said in three steps
 * under it, as picked (round twenty's Drawn, round twenty-three's Ground):
 * each step an isometric drawing as tiles (Iso), its name and one short line
 * under it, the three drawings standing on one ground, as the features'
 * drawings stand in their frames, and a light under the step at work going
 * along it as the graph keeps time. On a phone, a step a row, each joined to
 * the last by a short wire down between them, lit as it's reached.
 */

const STEPS: { kind: IsoKind; title: string; line: string; from: number; to: number }[] = [
  { kind: 'review', title: 'Another lab reviews it', line: 'GPT or Gemini reads Claude’s work, and Claude reads theirs.', from: 4, to: 7 },
  { kind: 'loop', title: 'Fixed until it’s clean', line: 'Every finding settled, then reviewed again.', from: 7, to: 12 },
  { kind: 'yours', title: 'Then it reaches you', line: 'A pull request, its checks passed.', from: 12, to: 14 },
]

const stateOf = (step: (typeof STEPS)[number], at: number) => (at >= step.to ? 'done' : at >= step.from ? 'now' : 'next')

/** How far along the three the graph has got: the step at work, the last once done, none before it starts. */
const reachOf = (at: number) => {
  const now = STEPS.findIndex((s) => stateOf(s, at) === 'now')
  return now !== -1 ? now : at >= STEPS[2]!.to ? 2 : -1
}

/** `at`: the beat the graph is on. */
export function Steps({ at, className }: { at: number; className?: string }) {
  const reach = reachOf(at)
  return (
    <div className={cx(x.linked, className)} style={{ '--reach': reach } as CSSProperties}>
      <span className={x.ground} aria-hidden="true">
        <i className={x.pool} data-on={reach >= 0 || undefined} />
      </span>
      <ul className={x.drawn}>
        {STEPS.map((s, n) => (
          <li key={s.title} data-reached={(n > 0 && at >= s.from) || undefined}>
            <div className={x.frame} data-on={stateOf(s, at) === 'now' || undefined}>
              <Iso kind={s.kind} on={stateOf(s, at) === 'now'} className={x.iso} />
            </div>
            <b>{s.title}</b>
            <span>{s.line}</span>
          </li>
        ))}
      </ul>
    </div>
  )
}
