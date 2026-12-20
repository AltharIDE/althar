import { Segmented } from '@althar/ui/primitives'
import { type CSSProperties, useEffect, useRef, useState } from 'react'

import type { DirectionProps } from '../LabReview.tsx'
import { Hunk, inlineCode } from '../parts/Hunk.tsx'
import { startAt } from '../state.ts'
import { FLOW } from '../story.ts'
import s from './Flow.module.css'

/*
 * C · The flow. The change as what happens when it runs: one round of the
 * checks watcher, step by step, as a sequence between who takes part (the
 * timer, the watcher, GitHub, the link snapshots, FollowUps, the lead, the
 * window). Before draws the poll it replaced, for the same story. A step
 * picked opens beside it the lines that do it, only those; J and K go
 * through the steps.
 */

type Side = 'before' | 'after'

export function Flow({ keys }: DirectionProps) {
  const [side, setSide] = useState<Side>('after')
  const [on, setOn] = useState(startAt('tick'))
  const code = useRef<HTMLDivElement>(null)
  const { lanes, steps } = FLOW[side]
  const at = Math.max(
    0,
    steps.findIndex((one) => one.id === on),
  )
  const step = steps[at]!
  keys.current = (event) => {
    const by = event.key === 'j' ? 1 : event.key === 'k' ? -1 : 0
    if (by === 0) return false
    const next = steps[at + by]
    if (next !== undefined) setOn(next.id)
    return true
  }
  useEffect(() => {
    code.current?.scrollTo({ top: 0 })
  }, [on, side])
  const lane = (id: string) => lanes.findIndex((one) => one.id === id)

  return (
    <div className={s.view}>
      <section className={s.flow} aria-label="What a round does">
        <div className={s.tools}>
          <Segmented<Side>
            label="Show"
            value={side}
            onChange={(next) => {
              setSide(next)
              if (!FLOW[next].steps.some((one) => one.id === on)) setOn(FLOW[next].steps[0]!.id)
            }}
            options={[
              { value: 'before', label: 'Before' },
              { value: 'after', label: 'After' },
            ]}
          />
          <span className={s.lede}>
            {side === 'after' ? 'One round, every 45 seconds, for each host' : 'Every minute, for each open pull request'}
          </span>
        </div>
        <div className={s.sequence} style={{ '--lanes': lanes.length } as CSSProperties}>
          {lanes.map((one, index) => (
            <div key={`life-${one.id}`} className={s.life} style={{ gridColumn: index + 1, gridRow: `1 / span ${steps.length + 1}` }} />
          ))}
          {lanes.map((one, index) => (
            <div key={one.id} className={s.lane} style={{ gridColumn: index + 1 }} data-moved={one.moved}>
              <span className={s.laneName}>{one.name}</span>
              {one.moved === 'added' && <span className={s.laneMark}>New</span>}
              {one.moved === 'removed' && <span className={s.laneMark}>Taken out</span>}
            </div>
          ))}
          {steps.map((one, index) => {
            const from = lane(one.from)
            const to = lane(one.to)
            const left = Math.min(from, to)
            const span = Math.abs(to - from) + 1
            return (
              <button
                key={`${side}-${one.id}`}
                type="button"
                className={s.step}
                style={{ gridColumn: `${left + 1} / span ${span}`, gridRow: index + 2, '--span': span } as CSSProperties}
                aria-current={one.id === step.id || undefined}
                data-back={to < from || undefined}
                onClick={() => setOn(one.id)}
              >
                <span className={s.says}>
                  <span className={s.n}>{index + 1}</span>
                  {one.says}
                </span>
                <span className={s.arrow} />
              </button>
            )
          })}
        </div>
      </section>
      <section className={s.code} ref={code} aria-label={step.says}>
        <header className={s.stepHead}>
          <span className={s.kicker}>
            Step {at + 1} of {steps.length}
          </span>
          <h2 className={s.title}>{step.says}</h2>
          <p className={s.more}>{inlineCode(step.more)}</p>
        </header>
        <div className={s.hunks}>
          {step.code.map((excerpt, index) => {
            const before = step.code[index - 1]
            const same = before !== undefined && before.hunk.split('#')[0] === excerpt.hunk.split('#')[0]
            return <Hunk key={`${side}-${step.id}-${index}`} excerpt={excerpt} showPath={!same} caption={excerpt.from === undefined} />
          })}
        </div>
      </section>
    </div>
  )
}
