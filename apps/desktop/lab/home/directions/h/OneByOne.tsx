import { type ReactNode, useState } from 'react'

import { Icon, ProjectMark } from '@althar/ui/foundations'
import { Button, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, MERIDIAN } from '../../world'
import { NOW } from '../../world'
import { DAY } from '../day'
import { PROJECT_REFS } from '../projects'
import s from './OneByOne.module.css'

/*
 * H · One at a time: what needs you, one card at a time, in the middle of the page, with room round it. The next
 * ones stand behind it, their edges showing. Answer it and it lifts away and the next comes forward; once there's
 * none, the card says so and holds what's at work instead. Nothing else on the page but a line of what the agents
 * are at.
 */

const refOf = (id: string) => PROJECT_REFS.find((one) => one.seed === id)!

interface Ask {
  readonly id: string
  readonly project: string
  readonly kind: string
  readonly title: string
  readonly body: ReactNode
  readonly yes: string
  readonly no?: string
  readonly threadId: string
}

const ASKS: ReadonlyArray<Ask> = [
  {
    id: 'publish',
    project: MERIDIAN,
    kind: 'Permission',
    title: 'Publish SDK 2.3 to npm',
    body: (
      <>
        <p>The changelog is written and the build passed. Publishing always asks first.</p>
        <code className={s.command}>
          <span className={s.prompt}>$</span> npm publish --access public
        </code>
      </>
    ),
    yes: 'Allow once',
    no: 'Deny',
    threadId: 'th_sdk-release',
  },
  {
    id: 'merge',
    project: ALTHAR,
    kind: 'Ready to accept',
    title: 'The load popover shows workers at a glance',
    body: (
      <dl className={s.facts}>
        <dt>Pull request</dt>
        <dd>#1497, +412 −96 in 9 files</dd>
        <dt>Checks</dt>
        <dd>All 7 passed</dd>
        <dt>Review</dt>
        <dd>Passed, nothing to fix</dd>
      </dl>
    ),
    yes: 'Accept and merge',
    threadId: 'th_load-popover',
  },
]

const doing: Record<string, string> = {
  Implement: 'Implementing',
  Review: 'Reviewing',
  Fix: 'Fixing what review found',
  Prototype: 'Prototyping',
}

/** Above the last card, the day it is: the card says nothing needs you. */
const TODAY = new Date(NOW).toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' })

export function OneByOne({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const [answered, setAnswered] = useState<ReadonlyArray<string>>([])
  const quiet = (props.needs?.length ?? 0) === 0
  const asks = quiet ? [] : ASKS
  const left = asks.filter((ask) => !answered.includes(ask.id))
  const running = DAY.filter((task) => task.state === 'running')
  const answer = (id: string) => setAnswered((was) => [...was, id])

  return (
    <div className={s.page}>
      <div className={s.middle}>
        <p className={s.count}>{left.length === 0 ? TODAY : left.length === 1 ? '1 thing needs you' : `${left.length} things need you`}</p>
        <div className={s.stack}>
          {asks.map((ask) => {
            const gone = answered.includes(ask.id)
            const place = left.indexOf(ask)
            const project = refOf(ask.project)
            return (
              <article
                key={ask.id}
                className={s.card}
                data-place={gone ? 'gone' : place}
                aria-hidden={place !== 0 || undefined}
                inert={place !== 0 || undefined}
              >
                <header className={s.cardHead}>
                  <ProjectMark seed={project.seed} ink={project.ink} size={20} />
                  <span className={s.project}>{project.name}</span>
                  <span className={s.of}>
                    {asks.indexOf(ask) + 1} of {asks.length}
                  </span>
                </header>
                <span className={s.kind}>{ask.kind}</span>
                <h1 className={s.title}>
                  <button type="button" onClick={() => onTask(ask.threadId)}>
                    {ask.title}
                  </button>
                </h1>
                <div className={s.body}>{ask.body}</div>
                <footer className={s.acts}>
                  {ask.no !== undefined && <Button onClick={() => answer(ask.id)}>{ask.no}</Button>}
                  <Button variant="signal" onClick={() => answer(ask.id)}>
                    {ask.yes}
                  </Button>
                </footer>
              </article>
            )
          })}
          <article className={s.card} data-place={left.length} data-rest>
            <span className={s.done}>
              <Icon name="check" size={18} />
            </span>
            <h1 className={s.title}>Nothing needs you</h1>
            <ul className={s.agents}>
              {running.map((task) => {
                const step = task.steps.at(-1)!
                return (
                  <li key={task.id}>
                    <LiveDot />
                    <button type="button" className={s.agentTask} onClick={() => onTask(task.threadId)}>
                      {task.title}
                    </button>
                    <span className={s.agentStep}>{doing[step.name] ?? step.name}</span>
                  </li>
                )
              })}
            </ul>
          </article>
        </div>
        {left.length > 0 && (
          <p className={s.beneath}>
            <LiveDot /> {running.length} agents at work in althar and meridian
          </p>
        )}
      </div>
    </div>
  )
}
