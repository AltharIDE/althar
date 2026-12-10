import { useLayoutEffect, useRef, useState } from 'react'

import { Brand, BrandMark, ProjectMark } from '@althar/ui/foundations'
import { Button, Heading } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { NOW } from '../../world'
import { AHEAD, clockOf, DAY, type DayTask, LOOKED, modelOf } from '../day'
import { PROJECT_REFS } from '../projects'
import s from './River.module.css'

/*
 * J · River: the day as each project's main and the tasks that branch off it. A task leaves main when it starts,
 * runs on its own line through its steps (each step its agent's, the finished ones in the project's ink) and flows
 * back into main when it merges. What an agent is at now ends at the now line in a cobalt head, and beyond it, in the
 * hours to come, what it's doing; what waits on you ends in violet, its call answered right there. What happened
 * while you were away is in the shaded hours since you looked. Ahead: an automation's run, and a task that starts once
 * another merges, drawn dashed until it does.
 */

/** The hours shown: up to this long before now, and this long after, which keeps at least FUTURE px for what's ahead. */
const BEFORE = 13.5 * 60
const AFTER = 4.75 * 60
const FUTURE = 290
const GUTTER = 176
const LANE = 40
const doing: Record<string, string> = {
  Implement: 'Implementing',
  Review: 'Reviewing',
  Fix: 'Fixing what review found',
  Prototype: 'Prototyping',
}

/** Lanes, so tasks that overlap in time never share one; a lane is free again once its task has merged. */
const lanesOf = (tasks: ReadonlyArray<DayTask>) => {
  const ends: number[] = []
  const lane = new Map<string, number>()
  for (const task of [...tasks].sort((a, b) => b.start - a.start)) {
    const free = ends.findIndex((end) => end > task.start + 30)
    const at = free === -1 ? ends.length : free
    ends[at] = task.end ?? -Infinity
    lane.set(task.id, at)
  }
  return { lane, count: ends.length }
}

const useWidth = () => {
  const box = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(1100)
  useLayoutEffect(() => {
    const element = box.current
    if (element === null) return
    const measure = () => setWidth(element.clientWidth)
    measure()
    const watch = new ResizeObserver(measure)
    watch.observe(element)
    return () => watch.disconnect()
  }, [])
  return { box, width }
}

export function River({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const { box, width } = useWidth()
  const [answered, setAnswered] = useState<Record<string, 'allowed' | 'denied' | 'merged'>>({})
  const quiet = (props.needs?.length ?? 0) === 0
  // A narrower window shows fewer hours past, never fewer ahead.
  const room = width - GUTTER - 16
  const before = Math.min(BEFORE, Math.max(240, ((room - FUTURE) * AFTER) / FUTURE))
  const x = (minutesAgo: number) => GUTTER + ((before - Math.min(minutesAgo, before)) / (before + AFTER)) * room
  const now = x(0)

  // Each project's band: its lanes over its main.
  const bands = []
  let top = 44
  for (const project of PROJECT_REFS) {
    const tasks = DAY.filter((task) => task.project === project.seed && (task.end ?? -Infinity) < before - 20).map((task) =>
      answered[task.id] === 'merged' ? { ...task, state: 'merged' as const, end: -12, number: task.number } : task,
    )
    const ahead = AHEAD.filter((one) => one.project === project.seed)
    const { lane, count } = lanesOf(tasks)
    const lanes = count + (ahead.some((one) => one.kind === 'after') ? 1 : 0)
    const height = tasks.length === 0 ? 54 : lanes * LANE + 46
    bands.push({ project, tasks, ahead, lane, lanes, top, main: top + height - 16, height })
    top += height + 18
  }
  const chartHeight = top + 8
  const hours = Array.from({ length: 24 }, (_, i) => i)
    .map((h) => {
      const at = new Date(NOW)
      at.setHours(h, 0, 0, 0)
      return { h, ago: (NOW - at.getTime()) / 60_000 }
    })
    .filter((one) => one.ago <= before && one.ago >= -AFTER)

  const stateOf = (task: DayTask) => {
    const said = answered[task.id]
    if (task.state === 'merged') return 'merged'
    if (task.state === 'running' || said === 'allowed') return 'running'
    if (quiet || said === 'denied') return 'held'
    return 'needs'
  }

  return (
    <div className={s.page}>
      <header className={s.head}>
        <Heading level={1} className={s.title}>
          {new Date(NOW).toLocaleDateString('en-GB', { weekday: 'long' })}
        </Heading>
        <span className={s.date}>{new Date(NOW).toLocaleDateString('en-GB', { day: 'numeric', month: 'long' })}</span>
        <ul className={s.key} aria-label="Key">
          <li>
            <i className={s.keyDone} /> Done, in the project’s ink
          </li>
          <li>
            <i className={s.keyLive} /> At work now
          </li>
          <li>
            <i className={s.keyYou} /> Waits on you
          </li>
          <li>
            <i className={s.keyAhead} /> Ahead
          </li>
        </ul>
      </header>
      <div className={s.chart} ref={box} style={{ height: chartHeight }}>
        <svg className={s.svg} width={width} height={chartHeight} aria-hidden="true">
          <defs>
            <radialGradient id="river-live">
              <stop offset="0" stopColor="var(--live)" stopOpacity="0.5" />
              <stop offset="1" stopColor="var(--live)" stopOpacity="0" />
            </radialGradient>
            <radialGradient id="river-signal">
              <stop offset="0" stopColor="var(--signal)" stopOpacity="0.45" />
              <stop offset="1" stopColor="var(--signal)" stopOpacity="0" />
            </radialGradient>
            <linearGradient id="river-ahead" x1="0" x2="1">
              <stop offset="0" stopColor="var(--n-2)" stopOpacity="0" />
              <stop offset="1" stopColor="var(--n-1)" stopOpacity="1" />
            </linearGradient>
          </defs>
          {/* The hours since you looked, shaded, and the hours to come */}
          <rect x={x(LOOKED)} y={22} width={now - x(LOOKED)} height={chartHeight - 22} className={s.since} />
          <rect x={now} y={22} width={width - now} height={chartHeight - 22} className={s.ahead} />
          <text x={x(LOOKED) + 8} y={38} className={s.sinceWord}>
            Since you looked
          </text>
          {hours.map(({ h, ago }) => (
            <g key={h}>
              <line x1={x(ago)} x2={x(ago)} y1={22} y2={chartHeight} className={s.hour} />
              {h % 2 === 0 && Math.abs(x(ago) - now) > 44 && (
                <text x={x(ago)} y={14} className={s.hourWord}>
                  {String(h).padStart(2, '0')}:00
                </text>
              )}
            </g>
          ))}

          {bands.map((band) => {
            const ink = `var(--project-${band.project.ink})`
            const laneY = (n: number) => band.main - 30 - n * LANE
            return (
              <g key={band.project.seed}>
                <line x1={GUTTER - 18} x2={width - 16} y1={band.main} y2={band.main} className={s.main} style={{ stroke: ink }} />
                <text x={GUTTER - 24} y={band.main + 4} className={s.mainWord}>
                  main
                </text>
                {band.tasks.map((task) => {
                  const y = laneY(band.lane.get(task.id) ?? 0)
                  const state = stateOf(task)
                  const x0 = x(task.start)
                  const x1 = task.end !== undefined ? x(task.end) : now
                  const bend = 18
                  // Begun before the hours shown: it comes in from the edge, already off main.
                  const path =
                    task.start >= before
                      ? `M${x0} ${y} L${x0 + bend} ${y}`
                      : `M${x0} ${band.main} C${x0 + bend} ${band.main} ${x0} ${y} ${x0 + bend} ${y}`
                  return (
                    <g key={task.id} className={s.task} data-state={state}>
                      <path d={path} className={s.branch} style={{ stroke: ink }} />
                      {task.steps.map((step, i) => {
                        const from = Math.max(x(step.from), x0 + bend)
                        const to = step.to === undefined ? x1 : x(step.to)
                        const current = step.to === undefined && state === 'running'
                        const next = task.steps[i + 1]
                        return (
                          <g key={i}>
                            <line
                              x1={from}
                              x2={Math.max(from, to - (task.end !== undefined && i === task.steps.length - 1 ? bend : 0))}
                              y1={y}
                              y2={y}
                              className={current ? s.stepLive : s.step}
                              style={current ? undefined : { stroke: ink }}
                            >
                              <title>
                                {step.name}, {modelOf(step.agent)}, {clockOf(step.from)}
                                {step.to === undefined ? '' : `–${clockOf(step.to)}`}
                              </title>
                            </line>
                            {i > 0 && <circle cx={from} cy={y} r={2.6} className={s.knot} style={{ stroke: ink }} />}
                            {next !== undefined && step.to !== undefined && next.from < step.to - 2 && (
                              <line x1={x(step.to)} x2={x(next.from)} y1={y} y2={y} className={s.wait} />
                            )}
                          </g>
                        )
                      })}
                      {state !== 'merged' && state !== 'running' && task.steps.at(-1)?.to !== undefined && (
                        <line x1={x(task.steps.at(-1)!.to!)} x2={now} y1={y} y2={y} className={s.waitYou} />
                      )}
                      {task.end !== undefined && (task.steps.at(-1)?.to ?? 0) > task.end + 20 && (
                        <line x1={x(task.steps.at(-1)!.to!)} x2={x1 - bend} y1={y} y2={y} className={s.step} style={{ stroke: ink }} />
                      )}
                      {task.end !== undefined && (
                        <>
                          <path
                            d={`M${x1 - bend} ${y} C${x1} ${y} ${x1 - bend} ${band.main} ${x1} ${band.main}`}
                            className={s.branch}
                            style={{ stroke: ink }}
                          />
                          <circle cx={x1} cy={band.main} r={4.5} className={s.merge} style={{ stroke: ink }} />
                          <text x={x1} y={band.main + 17} className={s.prWord}>
                            #{task.number}
                          </text>
                        </>
                      )}
                      {state === 'running' && (
                        <>
                          <circle cx={now} cy={y} r={15} fill="url(#river-live)" />
                          <circle cx={now} cy={y} r={5} className={s.headLive} />
                        </>
                      )}
                      {state === 'needs' && (
                        <>
                          <circle cx={now} cy={y} r={16} fill="url(#river-signal)" />
                          <circle cx={now} cy={y} r={9} className={s.headRing} />
                          <circle cx={now} cy={y} r={5} className={s.headYou} />
                        </>
                      )}
                      {state === 'held' && <circle cx={now} cy={y} r={4} className={s.headHeld} style={{ stroke: ink }} />}
                    </g>
                  )
                })}
                {band.ahead.map((one) => {
                  if (one.kind === 'automation') {
                    const ax = x(one.at!)
                    return (
                      <g key={one.id}>
                        <rect
                          x={ax - 5}
                          y={band.main - 5}
                          width={10}
                          height={10}
                          transform={`rotate(45 ${ax} ${band.main})`}
                          className={s.auto}
                        />
                        <text x={ax + 10} y={band.main + 17} className={s.aheadWord}>
                          {clockOf(one.at!)} {one.what}
                        </text>
                      </g>
                    )
                  }
                  const y = laneY(band.lanes - 1)
                  const after = band.tasks.find((task) => task.id === one.after)
                  const go = after?.end !== undefined ? x(after.end) + 12 : now + 46
                  const started = after?.end !== undefined
                  return (
                    <g key={one.id} data-started={started || undefined} className={s.task}>
                      <path
                        d={`M${go} ${band.main} C${go + 18} ${band.main} ${go} ${y} ${go + 18} ${y} L${width - 30} ${y}`}
                        className={started ? s.branchSoon : s.branchAhead}
                      />
                      {started && (
                        <>
                          <circle cx={go + 18} cy={y} r={13} fill="url(#river-live)" />
                          <circle cx={go + 18} cy={y} r={4.5} className={s.headLive} />
                        </>
                      )}
                    </g>
                  )
                })}
              </g>
            )
          })}
          <line x1={now} x2={now} y1={22} y2={chartHeight} className={s.now} />
          <rect x={now - 26} y={2} width={52} height={18} rx={9} className={s.nowChip} />
          <text x={now} y={15} className={s.nowWord}>
            {clockOf(0)}
          </text>
          <rect x={width - 48} y={0} width={48} height={chartHeight} fill="url(#river-ahead)" />
        </svg>

        {/* The words: each band's project, each task's name on its line, and beyond now what each is at */}
        {bands.map((band) => (
          <div key={band.project.seed} className={s.band} style={{ top: band.main - 12 }} data-quiet={band.tasks.length === 0 || undefined}>
            <ProjectMark seed={band.project.seed} ink={band.project.ink} size={18} />
            <span className={s.bandName}>{band.project.name}</span>
          </div>
        ))}
        {bands.map((band) =>
          band.tasks.length === 0 ? (
            <span key={`quiet-${band.project.seed}`} className={s.quiet} style={{ left: x(before * 0.5), top: band.main - 26 }}>
              Quiet since Saturday
            </span>
          ) : null,
        )}
        {bands.flatMap((band) =>
          band.tasks.map((task) => {
            const y = band.main - 30 - (band.lane.get(task.id) ?? 0) * LANE
            const x0 = x(task.start) + 24
            const x1 = task.end !== undefined ? x(task.end) - 24 : now - 14
            const state = stateOf(task)
            return (
              <button
                key={task.id}
                type="button"
                className={s.name}
                data-state={state}
                style={{ left: x0, top: y - 19, maxWidth: Math.max(40, x1 - x0) }}
                onClick={() => onTask(task.threadId)}
              >
                {task.title}
              </button>
            )
          }),
        )}
        {bands.flatMap((band) =>
          band.tasks.map((task) => {
            const y = band.main - 30 - (band.lane.get(task.id) ?? 0) * LANE
            const state = stateOf(task)
            const step = task.steps.at(-1)!
            if (state === 'running')
              return (
                <span key={`now-${task.id}`} className={s.doing} style={{ left: now + 16, top: y - 9 }}>
                  <BrandMark brand={step.agent === 'codex' ? Brand.Codex : Brand.ClaudeCode} size={12} />
                  {answered[task.id] === 'allowed' ? 'Publishing' : (doing[step.name] ?? step.name)}
                  <span className={s.doingWhere}>{task.where === undefined ? modelOf(step.agent) : `on ${task.where}`}</span>
                </span>
              )
            if (state !== 'needs') return null
            const permission = task.state === 'waiting'
            return (
              <div key={`call-${task.id}`} className={s.call} style={{ left: now + 18, top: y - 15 }}>
                {permission ? (
                  <>
                    <code className={s.command}>npm publish</code>
                    <Button size="small" onClick={() => setAnswered((was) => ({ ...was, [task.id]: 'denied' }))}>
                      Deny
                    </Button>
                    <Button size="small" variant="signal" onClick={() => setAnswered((was) => ({ ...was, [task.id]: 'allowed' }))}>
                      Allow once
                    </Button>
                  </>
                ) : (
                  <>
                    <span className={s.callWords}>#{task.number}, checks passed</span>
                    <Button size="small" variant="signal" onClick={() => setAnswered((was) => ({ ...was, [task.id]: 'merged' }))}>
                      Accept and merge
                    </Button>
                  </>
                )}
              </div>
            )
          }),
        )}
        {bands.flatMap((band) =>
          band.ahead
            .filter((one) => one.kind === 'after')
            .map((one) => {
              const y = band.main - 30 - (band.lanes - 1) * LANE
              const after = band.tasks.find((task) => task.id === one.after)
              const started = after?.end !== undefined
              const go = started ? x(after.end!) + 40 : now + 74
              return (
                <span
                  key={one.id}
                  className={s.aheadName}
                  data-started={started || undefined}
                  style={{ left: go, top: y - 19, maxWidth: width - go - 8 }}
                >
                  {one.what}
                  <span className={s.doingWhere}>{started ? 'Started' : 'After #1497'}</span>
                </span>
              )
            }),
        )}
      </div>
    </div>
  )
}
