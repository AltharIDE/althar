import { Icon, ProjectMark } from '@althar/ui/foundations'
import { SinceRow } from '@althar/ui/home'
import { Heading, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { NOW } from '../../world'
import { LATER, WORK } from '../extra'
import { Frame, Needs, Section } from '../Frame'
import { PROJECT_REFS } from '../projects'
import s from './Day.module.css'

/*
 * D · The day: the home as today's page, read top to bottom. Its title is the day. What needs you comes first, as
 * today; then what's at work now, a line each, with its step and how long; then what's due later (an automation's
 * run, a hold that ends, a task waiting for another to merge); then what happened earlier, every line open, with its
 * time down the left. One column, in the order the day goes; the projects beside it as today.
 */

const day = new Date(NOW)
const weekday = day.toLocaleDateString('en-GB', { weekday: 'long' })
const date = day.toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })
const clockAgo = (minutes: number) =>
  new Date(NOW - minutes * 60_000).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit', hour12: false })

export function Day({ props }: { props: HomeProps }) {
  const refOf = (id: string) => PROJECT_REFS.find((one) => one.seed === id)!
  return (
    <Frame props={props}>
      <header className={s.title}>
        <Heading level={1} className={s.day}>
          {weekday}
        </Heading>
        <span className={s.date}>{date}</span>
      </header>
      <Needs needs={props.needs ?? []} />
      {props.needs?.length === 0 && <p className={s.calm}>Nothing needs you.</p>}
      <Section title="At work">
        <ul className={s.rows}>
          {props.running.map((run) => {
            const work = WORK[run.id]
            return (
              <li key={run.id} className={s.row}>
                <span className={s.time}>{work === undefined ? '' : clockAgo(work.since)}</span>
                <ProjectMark seed={run.project.seed} ink={run.project.ink} size={16} />
                <button type="button" className={s.what}>
                  {run.title}
                </button>
                <span className={s.detail}>
                  {work?.step ?? 'Running'}
                  {work?.where === undefined ? '' : ` on ${work.where}`}
                </span>
                <span className={s.for}>
                  <LiveDot />
                </span>
              </li>
            )
          })}
        </ul>
      </Section>
      <Section title="Later">
        <ul className={s.rows}>
          {LATER.map((one) => {
            const project = refOf(one.project)
            return (
              <li key={one.id} className={s.row}>
                <span className={s.time}>{one.at}</span>
                <ProjectMark seed={project.seed} ink={project.ink} size={16} />
                <span className={s.whatQuiet}>{one.what}</span>
                <span className={s.detail}>
                  <Icon name={one.icon} size={12} />
                  {one.detail}
                </span>
              </li>
            )
          })}
        </ul>
      </Section>
      <Section title="Earlier">
        <ul className={s.events}>
          {props.since.map(({ id, at, ...event }) => (
            <li key={id} className={s.event}>
              <span className={s.time}>{at.replace(/^since /, '')}</span>
              <SinceRow {...event} at="" className={s.since} {...(props.onOpenEvent ? { onOpen: () => props.onOpenEvent?.(id) } : {})} />
            </li>
          ))}
        </ul>
      </Section>
    </Frame>
  )
}
