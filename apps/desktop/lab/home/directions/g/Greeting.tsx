import { type ReactNode, useState } from 'react'

import { ProjectMark } from '@althar/ui/foundations'
import { LinkButton, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, FIELD, MERIDIAN, NOW } from '../../world'
import { clockOf, DAY, LOOKED } from '../day'
import { PROJECT_REFS } from '../projects'
import s from './Greeting.module.css'

/*
 * G · Greeting: the home says where things stand in a few sentences, set large, as a person would tell you. What
 * waits on you is in them, with the one word that answers it; what's at work and what's next follow. Under a rule,
 * each project with what its agents are at. Ink on paper; violet only where you're asked something.
 */

const refOf = (id: string) => PROJECT_REFS.find((one) => one.seed === id)!
const hour = new Date(NOW).getHours()
const HELLO = hour >= 5 && hour < 12 ? 'Good morning' : hour >= 12 && hour < 18 ? 'Good afternoon' : 'Good evening'
const DATE = new Date(NOW).toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long' })

function Project({ id, children }: { id: string; children?: ReactNode }) {
  const ref = refOf(id)
  return (
    <span className={s.chip}>
      <ProjectMark seed={ref.seed} ink={ref.ink} size={22} className={s.chipMark} />
      {children ?? ref.name}
    </span>
  )
}

const doing: Record<string, string> = {
  Implement: 'implementing',
  Review: 'in review',
  Fix: 'fixing what review found',
  Prototype: 'prototyping',
}

export function Greeting({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const [publish, setPublish] = useState<'asks' | 'allowed' | 'denied'>('asks')
  const [merge, setMerge] = useState(false)
  const quiet = (props.needs?.length ?? 0) === 0
  const running = DAY.filter((task) => task.state === 'running')

  return (
    <div className={s.page}>
      <article className={s.column}>
        <p className={s.date}>{DATE}</p>
        <h1 className={s.hello}>{HELLO}.</h1>
        <div className={s.prose}>
          {quiet ? (
            <p>Nothing needs you.</p>
          ) : (
            <>
              <p>
                <Project id={MERIDIAN} /> is ready to publish SDK 2.3, and waits for your word on{' '}
                <code className={s.code}>npm publish</code>.{' '}
                {publish === 'asks' ? (
                  <>
                    <LinkButton className={s.ask} onClick={() => setPublish('allowed')}>
                      Allow it
                    </LinkButton>{' '}
                    <span className={s.or}>or</span>{' '}
                    <LinkButton className={s.quietAsk} onClick={() => setPublish('denied')}>
                      not now
                    </LinkButton>
                    .
                  </>
                ) : (
                  <span className={s.said}>{publish === 'allowed' ? 'Allowed; it’s publishing.' : 'Held back.'}</span>
                )}
              </p>
              <p>
                In <Project id={ALTHAR} />, the load popover passed all seven checks and its review, and is ready to merge as{' '}
                <button type="button" className={s.pr} onClick={() => onTask('th_load-popover')}>
                  #1497
                </button>
                .{' '}
                {merge ? (
                  <span className={s.said}>Merging.</span>
                ) : (
                  <LinkButton className={s.ask} onClick={() => setMerge(true)}>
                    Merge it
                  </LinkButton>
                )}
              </p>
            </>
          )}
          <p className={s.rest}>
            {running.length === 4 ? 'Four' : running.length} agents are at work, and the nightly dependency check runs at {clockOf(-36)}.
            Since you looked at {clockOf(LOOKED)}, one review found two things to fix and one task moved to Codex at Claude Code’s limit.
          </p>
        </div>

        <ul className={s.projects}>
          {[ALTHAR, MERIDIAN, FIELD].map((id) => {
            const ref = refOf(id)
            const work = running.filter((task) => task.project === id)
            return (
              <li key={id} className={s.project}>
                <ProjectMark seed={ref.seed} ink={ref.ink} size={36} running={work.length > 0} />
                <span className={s.projectName}>{ref.name}</span>
                {work.length === 0 ? (
                  <span className={s.still}>Quiet since Saturday</span>
                ) : (
                  <ul className={s.work}>
                    {work.map((task) => (
                      <li key={task.id}>
                        <button type="button" className={s.task} onClick={() => onTask(task.threadId)}>
                          <LiveDot />
                          <span className={s.taskTitle}>{task.title}</span>
                        </button>
                        <span className={s.step}>{doing[task.steps.at(-1)!.name] ?? ''}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </li>
            )
          })}
        </ul>
      </article>
    </div>
  )
}
