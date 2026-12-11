import type { CSSProperties } from 'react'

import { cx } from '../../../lib/cx'
import { Iso, type IsoKind, type IsoStyle } from './Iso'
import x from './Steps.module.css'

/*
 * PROTOTYPE (heroLab): what the review's graph shows, said in three steps
 * under it or beside its words, four ways, the lab's bar picking one (1 to
 * 4). 1, Words: as it was, three columns of a name and two lines. 2, Drawn:
 * each step an isometric drawing in print (Iso), framed as the features'
 * drawings are, its name and one short line under it. 3, In step: the
 * names on a rail under the graph, each lit while the graph is at it, its
 * part of the rail filling as it goes. 4, Beside: the drawings stacked down
 * beside the heading, a name and a line by each, and nothing under the
 * graph. Where the graph keeps time (its beat), the step it's at is lit.
 * The drawings in the style the bar has on (Iso's, J to N).
 */

export type StepsLook = '1' | '2' | '3' | '4'

const STEPS: { kind: IsoKind; title: string; line: string; body: string; from: number; to: number }[] = [
  {
    kind: 'review',
    title: 'Another lab reviews it',
    line: 'GPT or Gemini reads Claude’s work, and Claude reads theirs.',
    body: 'Claude’s work is read by GPT or Gemini, theirs by Claude, or any of it by an open model.',
    from: 4,
    to: 7,
  },
  {
    kind: 'loop',
    title: 'Fixed until it’s clean',
    line: 'Every finding settled, then reviewed again.',
    body: 'The lead settles every finding, then the review goes round again, your criteria in hand.',
    from: 7,
    to: 12,
  },
  {
    kind: 'yours',
    title: 'Then it reaches you',
    line: 'A pull request, its checks passed.',
    body: 'A pull request with its checks passed, each finding kept at its line with what was done.',
    from: 12,
    to: 14,
  },
]

/** How long a beat is on the graph's clock, so a step's part of the rail fills in the time the graph spends on it. */
const BEAT = 780

const stateOf = (step: (typeof STEPS)[number], at: number) => (at >= step.to ? 'done' : at >= step.from ? 'now' : 'next')

/** `at`: the beat the graph is on; `drawn`: the style of the drawings. */
export function Steps({ look, at, drawn, className }: { look: StepsLook; at: number; drawn: IsoStyle; className?: string }) {
  if (look === '1')
    return (
      <ul className={cx(x.words, className)}>
        {STEPS.map((s) => (
          <li key={s.title}>
            <b>{s.title}</b>
            <span>{s.body}</span>
          </li>
        ))}
      </ul>
    )
  if (look === '2')
    return (
      <ul className={cx(x.drawn, className)}>
        {STEPS.map((s) => (
          <li key={s.title}>
            <div className={x.frame} data-on={stateOf(s, at) === 'now' || undefined}>
              <Iso kind={s.kind} look={drawn} on={stateOf(s, at) === 'now'} className={x.iso} />
            </div>
            <b>{s.title}</b>
            <span>{s.line}</span>
          </li>
        ))}
      </ul>
    )
  if (look === '3')
    return (
      <ol className={cx(x.rail, className)}>
        {STEPS.map((s, i) => {
          const state = stateOf(s, at)
          return (
            <li key={s.title} data-state={state} style={{ '--d': `${(s.to - s.from) * BEAT}ms` } as CSSProperties}>
              <span className={x.track}>
                <i />
              </span>
              <span className={x.no}>{String(i + 1).padStart(2, '0')}</span>
              <b>{s.title}</b>
              <span className={x.line}>{s.line}</span>
            </li>
          )
        })}
      </ol>
    )
  return (
    <ol className={cx(x.beside, className)}>
      {STEPS.map((s) => (
        <li key={s.title} data-on={stateOf(s, at) === 'now' || undefined}>
          <Iso kind={s.kind} look={drawn} on={stateOf(s, at) === 'now'} className={x.small} />
          <span className={x.words2}>
            <b>{s.title}</b>
            <span>{s.line}</span>
          </span>
        </li>
      ))}
    </ol>
  )
}
