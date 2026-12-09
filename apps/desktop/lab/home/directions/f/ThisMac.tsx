import { useState } from 'react'

import { Brand, BrandMark, Icon, ProjectMark } from '@althar/ui/foundations'
import { Button, Heading, LinkButton } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { MACHINE, ROOM, RUNS, WORK } from '../extra'
import { Frame, Needs, Section } from '../Frame'
import { PROJECT_REFS } from '../projects'
import s from './ThisMac.module.css'

/*
 * F · This Mac: the home is named for the computer, so it's about the computer. What needs you first, as today.
 * Then what works here: each agent at a task, with how much of this Mac it takes, and those on a worker apart; what
 * runs here that someone started (a dev server, Storybook, a lab), with its address, Open and Stop; and the room left,
 * with what Althar can give back, each a press. Rows, never tiles or charts but the one bar of the disk.
 */

const brandOf = (agent: string) => (agent === 'codex' ? Brand.Codex : Brand.ClaudeCode)

export function ThisMac({ props }: { props: HomeProps }) {
  const [stopped, setStopped] = useState<ReadonlySet<string>>(new Set())
  const [cleared, setCleared] = useState<ReadonlySet<string>>(new Set())
  const freed = ROOM.parts.filter((part) => cleared.has(part.id)).reduce((sum, part) => sum + part.gb, 0)
  const free = ROOM.free + freed
  const giveBack = ROOM.parts.filter((part) => !cleared.has(part.id)).reduce((sum, part) => sum + part.gb, 0)
  const here = props.running.filter((run) => WORK[run.id]?.where === undefined)
  const away = props.running.filter((run) => WORK[run.id]?.where !== undefined)
  const runs = RUNS.filter((run) => !stopped.has(run.id))
  const gone = RUNS.filter((run) => stopped.has(run.id))

  const workRow = (run: (typeof props.running)[number]) => {
    const work = WORK[run.id]
    return (
      <li key={run.id} className={s.row}>
        <BrandMark brand={brandOf(work?.agent ?? 'claude-code')} size={16} />
        <span className={s.words}>
          <span className={s.what}>{run.title}</span>
          <span className={s.sub}>
            <ProjectMark seed={run.project.seed} ink={run.project.ink} size={12} />
            {run.project.name}, {work?.model ?? ''}, {work?.step.toLowerCase() ?? 'running'}
          </span>
        </span>
        {work?.where === undefined && (
          <span className={s.load}>
            <span className={s.figure}>{work?.cpu ?? 0}%</span>
            <span className={s.unit}>CPU</span>
            <span className={s.figure}>{work?.mem ?? ''}</span>
          </span>
        )}
      </li>
    )
  }

  return (
    <Frame props={props}>
      <header className={s.title}>
        <Icon name="computer" size={26} className={s.glyph} />
        <span className={s.titleWords}>
          <Heading level={1} className={s.name}>
            {MACHINE.name}
          </Heading>
          <span className={s.facts}>
            {MACHINE.model}, {MACHINE.chip}, {MACHINE.memory}
          </span>
        </span>
      </header>
      <Needs needs={props.needs ?? []} />
      <Section title="At work here">
        <ul className={s.rows}>{here.map(workRow)}</ul>
        {away.length > 0 && (
          <>
            <p className={s.apart}>
              <Icon name="worker" size={12} /> On studio
            </p>
            <ul className={s.rows}>{away.map(workRow)}</ul>
          </>
        )}
      </Section>
      <Section title="Running">
        <ul className={s.rows}>
          {runs.map((run) => {
            const project = PROJECT_REFS.find((one) => one.seed === run.project)!
            return (
              <li key={run.id} className={s.row} data-hover-row>
                <Icon name="play" size={14} className={s.lead} />
                <span className={s.words}>
                  <span className={s.what}>
                    {run.name} <span className={s.address}>{run.address}</span>
                  </span>
                  <span className={s.sub}>
                    <ProjectMark seed={project.seed} ink={project.ink} size={12} />
                    {run.by === 'You' ? `${project.name}, started by you` : run.by}
                  </span>
                </span>
                <span className={s.since}>{run.since}</span>
                <span className={s.acts}>
                  <Button size="small" variant="quiet" trailingIcon="external">
                    Open
                  </Button>
                  <Button size="small" variant="quiet" icon="stop" onClick={() => setStopped((now) => new Set([...now, run.id]))}>
                    Stop
                  </Button>
                </span>
              </li>
            )
          })}
        </ul>
        {gone.length > 0 && (
          <p className={s.said}>
            Stopped {gone.map((one) => one.name).join(' and ')}. <LinkButton onClick={() => setStopped(new Set())}>Undo</LinkButton>
          </p>
        )}
      </Section>
      <Section
        title="Room"
        end={
          <span className={s.free}>
            {Math.round(free)} GB free of {ROOM.size} GB
          </span>
        }
      >
        <div className={s.disk} role="img" aria-label={`${Math.round(free)} GB free of ${ROOM.size} GB`}>
          <span className={s.used} style={{ width: `${((ROOM.size - free - giveBack) / ROOM.size) * 100}%` }} />
          <span className={s.back} style={{ width: `${(giveBack / ROOM.size) * 100}%` }} />
        </div>
        <ul className={s.rows}>
          {ROOM.parts.map((part) => (
            <li key={part.id} className={s.row}>
              <span className={s.swatch} data-cleared={cleared.has(part.id) || undefined} />
              <span className={s.words}>
                <span className={s.what}>{part.what}</span>
                {part.detail !== null && <span className={s.sub}>{part.detail}</span>}
              </span>
              <span className={s.size}>{part.gb} GB</span>
              {cleared.has(part.id) ? (
                <span className={s.done}>
                  <Icon name="check" size={12} /> Cleared
                </span>
              ) : (
                <Button size="small" className={s.clear} onClick={() => setCleared((now) => new Set([...now, part.id]))}>
                  Clear
                </Button>
              )}
            </li>
          ))}
        </ul>
      </Section>
    </Frame>
  )
}
