import { type ReactNode, useState } from 'react'

import { Icon, ProjectMark } from '@althar/ui/foundations'
import { Button, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, MERIDIAN, NOW } from '../../world'
import { clockOf, DAY, LOOKED, modelOf } from '../day'
import { PROJECT_REFS } from '../projects'
import s from './Spread.module.css'

/*
 * J · Spread: the day as two facing pages. On the left, what happened since you looked, a line each with its time,
 * and what merged today. On the right, tonight: what waits on you, answered there; what's at work; what's due later.
 * Ink on paper, a gutter between, the date at the foot.
 */

const refOf = (id: string) => PROJECT_REFS.find((one) => one.seed === id)!
const WEEKDAY = new Date(NOW).toLocaleDateString('en-GB', { weekday: 'long' })
const DATE = new Date(NOW).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })
const HOUR = new Date(NOW).getHours()
/** The right page is the rest of the day: this morning, this afternoon, tonight. */
const REST = HOUR < 12 ? 'This morning' : HOUR < 18 ? 'This afternoon' : 'Tonight'

/** What happened since the person looked, newest first: what, to which task, when. */
const HAPPENED = [
  { at: 38, project: ALTHAR, what: 'Pull request #1497 opened', task: 'The load popover shows workers at a glance' },
  { at: 52, project: ALTHAR, what: 'Review passed, nothing to fix', task: 'The load popover shows workers at a glance' },
  { at: 80, project: null, what: 'Your rules answered 14 asks', task: null },
  { at: 95, project: ALTHAR, what: 'Implemented; review began on studio', task: 'A worker fetches, reviews and pushes a task’s code' },
  { at: 130, project: MERIDIAN, what: 'Review found 2 things to fix', task: 'Refunds go through the rate limiter' },
  { at: 160, project: ALTHAR, what: 'Moved to Codex at Claude Code’s limit', task: 'Every compaction line says its token counts' },
]

const doing: Record<string, string> = {
  Implement: 'Implementing',
  Review: 'Reviewing',
  Fix: 'Fixing',
  Prototype: 'Prototyping',
}

function Mark({ id }: { id: string | null }) {
  if (id === null) return <Icon name="check" size={14} className={s.rule} />
  const ref = refOf(id)
  return <ProjectMark seed={ref.seed} ink={ref.ink} size={16} />
}

function Part({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className={s.part}>
      <h3 className={s.partHead}>{title}</h3>
      {children}
    </section>
  )
}

export function Spread({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const [publish, setPublish] = useState<'asks' | 'allowed' | 'denied'>('asks')
  const [merge, setMerge] = useState(false)
  const quiet = (props.needs?.length ?? 0) === 0
  const running = DAY.filter((task) => task.state === 'running')
  const merged = DAY.filter((task) => task.state === 'merged').sort((a, b) => a.end! - b.end!)

  return (
    <div className={s.desk}>
      <div className={s.book}>
        <section className={s.left} aria-labelledby="spread-since">
          <header className={s.pageHead}>
            <h2 id="spread-since" className={s.pageTitle}>
              Since you looked
            </h2>
            <span className={s.span}>
              {clockOf(LOOKED)} to {clockOf(0)}
            </span>
          </header>
          <ol className={s.lines}>
            {HAPPENED.map((one) => (
              <li key={one.at} className={s.line}>
                <span className={s.time}>{clockOf(one.at)}</span>
                <Mark id={one.project} />
                <span className={s.words}>
                  <span className={s.what}>{one.what}</span>
                  {one.task !== null && <span className={s.task}>{one.task}</span>}
                </span>
              </li>
            ))}
          </ol>
          <Part title="Merged today">
            <ol className={s.lines}>
              {merged.map((task) => (
                <li key={task.id} className={s.line}>
                  <span className={s.time}>{clockOf(task.end!)}</span>
                  <Mark id={task.project} />
                  <span className={s.words}>
                    <span className={s.what}>
                      <span className={s.number}>#{task.number}</span> {task.title}
                    </span>
                  </span>
                </li>
              ))}
            </ol>
          </Part>
          <footer className={s.foot}>{WEEKDAY}</footer>
        </section>

        <section className={s.right} aria-labelledby="spread-tonight">
          <header className={s.pageHead}>
            <h2 id="spread-tonight" className={s.pageTitle}>
              {REST}
            </h2>
          </header>
          <Part title="Waits on you">
            {quiet ? (
              <p className={s.none}>Nothing.</p>
            ) : (
              <ul className={s.lines}>
                <li className={s.row}>
                  <Mark id={MERIDIAN} />
                  <span className={s.words}>
                    <button type="button" className={s.what} onClick={() => onTask('th_sdk-release')}>
                      Run <code className={s.code}>npm publish</code>
                    </button>
                    <span className={s.task}>Release the SDK 2.3</span>
                  </span>
                  <span className={s.acts}>
                    {publish === 'asks' ? (
                      <>
                        <Button size="small" onClick={() => setPublish('denied')}>
                          Deny
                        </Button>
                        <Button size="small" variant="signal" onClick={() => setPublish('allowed')}>
                          Allow once
                        </Button>
                      </>
                    ) : (
                      <span className={s.said}>{publish === 'allowed' ? 'Allowed' : 'Denied'}</span>
                    )}
                  </span>
                </li>
                <li className={s.row}>
                  <Mark id={ALTHAR} />
                  <span className={s.words}>
                    <button type="button" className={s.what} onClick={() => onTask('th_load-popover')}>
                      The load popover shows workers at a glance
                    </button>
                    <span className={s.task}>#1497, all 7 checks passed</span>
                  </span>
                  <span className={s.acts}>
                    {merge ? (
                      <span className={s.said}>Merging</span>
                    ) : (
                      <Button size="small" variant="signal" onClick={() => setMerge(true)}>
                        Accept and merge
                      </Button>
                    )}
                  </span>
                </li>
              </ul>
            )}
          </Part>
          <Part title="At work">
            <ul className={s.lines}>
              {running.map((task) => {
                const step = task.steps.at(-1)!
                return (
                  <li key={task.id} className={s.row}>
                    <Mark id={task.project} />
                    <span className={s.words}>
                      <button type="button" className={s.what} onClick={() => onTask(task.threadId)}>
                        {task.title}
                      </button>
                      <span className={s.task}>
                        <LiveDot className={s.dot} />
                        {doing[step.name] ?? step.name}, {task.where === undefined ? modelOf(step.agent) : `on ${task.where}`}
                      </span>
                    </span>
                  </li>
                )
              })}
            </ul>
          </Part>
          <Part title="Later">
            <ul className={s.lines}>
              <li className={s.row}>
                <Mark id={ALTHAR} />
                <span className={s.what}>Nightly dependency check</span>
                <span className={s.time}>{clockOf(-36)}</span>
              </li>
              <li className={s.row}>
                <Mark id={ALTHAR} />
                <span className={s.what}>Release notes for 0.11</span>
                <span className={s.after}>Once #1497 merges</span>
              </li>
            </ul>
          </Part>
          <footer className={s.foot}>{DATE}</footer>
        </section>
      </div>
    </div>
  )
}
