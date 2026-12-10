import { type CSSProperties, useState } from 'react'

import { Icon, ProjectMark } from '@althar/ui/foundations'
import { Button, LiveDot } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, MIN, NOW } from '../../world'
import { AHEAD, clockOf, DAY, type DayTask, LOOKED } from '../day'
import { Ground } from '../drawn/Drawing'
import { refOf, workOf } from '../drawn/work'
import s from './Ruler.module.css'

/*
 * L · Ruler: the day on a ruler, as the site draws an automation. Each task is a lane under it, its steps the
 * segments of its line, the one at work running up to now with its point of light; the hours since you looked are
 * shaded, and what's ahead is dashed past now. At each lane's end, where it stands, and the call, answered there.
 */

const FROM = 9 * 60
const TO = 23 * 60
const clockMinutes = (minutesAgo: number) => {
  const at = new Date(NOW - minutesAgo * MIN)
  return at.getHours() * 60 + at.getMinutes() + at.getSeconds() / 60
}
/** Where a time stands along the ruler, as a share of its width. */
const x = (minutesAgo: number) => `${(((clockMinutes(minutesAgo) - FROM) / (TO - FROM)) * 100).toFixed(3)}%`
const span = (from: number, to: number) => ({ left: x(from), width: `calc(${x(to)} - ${x(from)})` }) as CSSProperties
const HOURS = Array.from({ length: (TO - FROM) / 60 + 1 }, (_, i) => FROM / 60 + i)

type Publish = 'asks' | 'allowed' | 'denied'

function Lane({ task, publish, merging }: { task: DayTask; publish: Publish; merging: boolean }) {
  const ref = refOf(task.project)
  const end = task.end ?? 0
  const late = clockMinutes(task.start) > FROM + (TO - FROM) * 0.42
  const waits = task.state === 'waiting' && publish === 'asks'
  return (
    <div className={s.lane}>
      <span
        className={s.laneTitle}
        data-side={late ? 'end' : 'start'}
        style={late ? { right: `calc(100% - ${x(end)} + 2px)` } : { left: x(task.start) }}
      >
        <ProjectMark seed={ref.seed} ink={ref.ink} size={13} />
        <span className={s.laneText}>{task.title}</span>
      </span>
      {task.steps.map((step, i) => {
        const to = step.to ?? 0
        const now = step.to === undefined
        return (
          <span key={`${step.name}${i}`} className={s.step} data-now={now || undefined} style={span(step.from, to)} title={step.name} />
        )
      })}
      {task.state === 'running' && <span className={s.tip} style={{ left: x(0) }} />}
      {task.state === 'waiting' &&
        (waits ? (
          <>
            <span className={s.waiting} style={span(task.steps.at(-1)!.to!, 0)} />
            <span className={s.callAt} style={{ left: x(task.steps.at(-1)!.to!) }} />
          </>
        ) : publish === 'allowed' ? (
          <>
            <span className={s.step} data-now style={span(task.steps.at(-1)!.to!, 0)} />
            <span className={s.tip} style={{ left: x(0) }} />
          </>
        ) : null)}
      {task.state === 'ready' && (
        <>
          <span className={s.readyLine} style={span(task.steps.at(-1)!.to!, 0)} />
          <span className={s.readyAt} style={{ left: x(task.steps.at(-1)!.to!) }}>
            <Icon name="check" size={9} />
          </span>
          {merging && <span className={s.tip} style={{ left: x(0) }} />}
        </>
      )}
      {task.state === 'merged' && <span className={s.mergedAt} style={{ left: x(end) }} />}
    </div>
  )
}

export function Ruler({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const quiet = (props.needs?.length ?? 0) === 0
  const [publish, setPublish] = useState<Publish>(quiet ? 'allowed' : 'asks')
  const [merging, setMerging] = useState(quiet)
  const tasks = [...DAY].sort((a, b) => b.start - a.start)
  const nightly = AHEAD.find((one) => one.id === 'nightly')!
  const nightlyAt = nightly.at ?? -36

  const status = (task: DayTask) => {
    const work = workOf(task)
    if (task.state === 'merged')
      return (
        <span className={s.quiet}>
          Merged at {clockOf(task.end!)} <span className={s.mono}>#{task.number}</span>
        </span>
      )
    if (task.state === 'ready')
      return merging ? (
        <span className={s.live}>
          <LiveDot /> Merging <span className={s.mono}>#{task.number}</span>
        </span>
      ) : (
        <span className={s.act}>
          <span className={s.ok}>Ready to accept</span>
          <Button size="small" variant="signal" onClick={() => setMerging(true)}>
            Merge #{task.number}
          </Button>
        </span>
      )
    if (task.state === 'waiting')
      return publish === 'asks' ? (
        <span className={s.act}>
          <span className={s.call}>
            Run <code className={s.code}>npm publish</code>?
          </span>
          <span className={s.buttons}>
            <Button size="small" onClick={() => setPublish('denied')}>
              Deny
            </Button>
            <Button size="small" variant="signal" onClick={() => setPublish('allowed')}>
              Allow once
            </Button>
          </span>
        </span>
      ) : publish === 'allowed' ? (
        <span className={s.live}>
          <LiveDot /> Publishing
        </span>
      ) : (
        <span className={s.quiet}>Publish denied</span>
      )
    return (
      <span className={s.live}>
        <LiveDot /> {work.doing}
        {task.where === undefined ? '' : ` on ${task.where}`}
        <span className={s.count}>
          {work.at}/{work.of}
        </span>
      </span>
    )
  }

  return (
    <Ground className={s.page}>
      <div className={s.sheet}>
        <header className={s.head}>
          <h2 className={s.title}>Today</h2>
          <p className={s.sub}>You looked at {clockOf(LOOKED)}</p>
        </header>

        <div className={s.grid}>
          <div className={s.ruler} aria-hidden="true">
            {HOURS.map((hour) => (
              <span key={hour} className={s.hour} style={{ left: `${(((hour * 60 - FROM) / (TO - FROM)) * 100).toFixed(3)}%` }}>
                <span className={s.hourLabel}>{String(hour).padStart(2, '0')}:00</span>
              </span>
            ))}
            {HOURS.slice(0, -1).flatMap((hour) =>
              [15, 30, 45].map((m) => (
                <span
                  key={`${hour}:${m}`}
                  className={s.tick}
                  style={{ left: `${(((hour * 60 + m - FROM) / (TO - FROM)) * 100).toFixed(3)}%` }}
                />
              )),
            )}
            <span className={s.bracket} style={span(LOOKED, 0)}>
              <span className={s.bracketLabel}>Since you looked</span>
            </span>
            <span className={s.ahead} style={{ left: x(nightlyAt) }} title={nightly.what} />
            <span className={s.nowPill} style={{ left: x(0) }}>
              {clockOf(0)}
            </span>
          </div>
          <span />

          <div className={s.field}>
            <span className={s.since} style={span(LOOKED, 0)} />
            <span className={s.nowLine} style={{ left: x(0) }} />
            <span className={s.nightlyLine} style={{ left: x(nightlyAt) }} />
          </div>

          {tasks.map((task) => (
            <div key={task.id} className={s.row} data-state={task.state}>
              <button type="button" className={s.laneButton} onClick={() => onTask(task.threadId)} aria-label={task.title}>
                <Lane task={task} publish={publish} merging={merging} />
              </button>
              <div className={s.status}>{status(task)}</div>
            </div>
          ))}

          <div className={s.row} data-state="ahead">
            <div className={s.lane}>
              <span className={s.laneTitle} data-side="end" style={{ right: `calc(100% - ${x(nightlyAt)} + 10px)` }}>
                <ProjectMark seed={refOf(ALTHAR).seed} ink={refOf(ALTHAR).ink} size={13} />
                <span className={s.laneText}>{nightly.what}</span>
              </span>
              <span className={s.planned} style={{ left: x(nightlyAt) }} />
            </div>
            <div className={s.status}>
              <span className={s.quiet}>
                At {clockOf(nightlyAt)} <span className={s.mono}>Weekdays</span>
              </span>
            </div>
          </div>
          <div className={s.row} data-state="ahead">
            <div className={s.lane}>
              <span className={s.laneTitle} data-side="end" style={{ right: 0 }}>
                <ProjectMark seed={refOf(ALTHAR).seed} ink={refOf(ALTHAR).ink} size={13} />
                <span className={s.laneText}>Release notes for 0.11</span>
              </span>
              <span className={s.dashed} style={span(-14, -108)} />
            </div>
            <div className={s.status}>
              <span className={s.quiet}>Once #1497 merges</span>
            </div>
          </div>
        </div>
      </div>
    </Ground>
  )
}
