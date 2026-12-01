import { useId } from 'react'

import { device } from '../../foundations/device'
import { Icon } from '../../foundations/Icon/Icon'
import { BrandMark } from '../../foundations/Marks/Marks'
import { cx } from '../../lib/cx'
import type { RootProps } from '../../lib/props'
import { below, Heading, type HeadingLevel } from '../../primitives/Heading/Heading'
import { Switch } from '../../primitives/Switch/Switch'
import {
  type AgentsWhy,
  fewerOf,
  fewerWords,
  type LoadAgents,
  type LoadGlance,
  type LoadPoint,
  type LoadRow,
  type LoadWorker,
  percent,
  type WorkerLook,
  type WorkerState,
} from './load'
import s from './LoadPeek.module.css'

/*
 * What the load meter opens to: how hard this computer works, at more
 * length. Up to the last two minutes of CPU as a line, with Althar's work's
 * part under it, beginning where the readings do; CPU and memory as figures, each with Althar's part; what macOS
 * says of memory; its agents beside them, how many are at work of the number
 * it runs at once, fewer for now and why while it is under load, and what
 * waits; the home's workers, where it has any, each where it stands; each
 * piece of Althar's work here, most first, across every project, and what the
 * rest of the computer's apps use; and a switch that takes the meter out of
 * the bar. Cobalt is always Althar's work, as it is wherever work in motion
 * shows; the rest is ink. The readings alone (`LoadReadings`) are Settings ›
 * Computers' too, for the home.
 */

export interface LoadPeekText {
  /** The computer, as the peek titles it. */
  machine: string
  cpu: string
  memory: string
  percent: (percent: number) => string
  memoryFigure: (used: string, total: string) => string
  /** Althar's work's part, under a bar. */
  work: (percent: number) => string
  agents: string
  /** How many are at work, of the number. */
  agentsFigure: (busy: number, configured: number) => string
  /** Fewer may work for now, and until when. */
  fewer: (atOnce: number, why: AgentsWhy) => string
  /** Tasks waiting for an agent. */
  waiting: (n: number) => string
  /** Of those at work, the ones on the home's workers rather than here. */
  onWorkers: (n: number) => string
  running: string
  /** Over what runs here, where the home's workers are listed above it. */
  runningOn: (machine: string) => string
  workers: string
  /** Where a worker stands, at its row's end. */
  workerState: Record<WorkerState, string>
  /** A worker's agents at work, of how many it takes at once. */
  workerAgents: (running: number, atOnce: number) => string
  /** Offline, and since when. */
  workerAway: (since: string) => string
  /** Its CPU and memory, as figures in its row. */
  workerCpu: (percent: number) => string
  workerMemory: (percent: number) => string
  processes: (n: number) => string
  otherApps: string
  nothingRuns: string
  /** The ends of the trace. */
  ago: string
  now: string
  show: string
  showNote: string
}

export const loadPeekText: LoadPeekText = {
  machine: device.This,
  cpu: 'CPU',
  memory: 'Memory',
  percent: (p) => `${p}%`,
  memoryFigure: (used, total) => `${used} of ${total}`,
  work: (p) => `Althar’s work ${p}%`,
  agents: 'Agents',
  agentsFigure: (busy, configured) => `${busy} of ${configured}`,
  fewer: fewerWords,
  waiting: (n) => (n === 1 ? '1 task waiting' : `${n} tasks waiting`),
  onWorkers: (n) => (n === 1 ? '1 more on a worker' : `${n} more on workers`),
  running: 'Running',
  runningOn: (machine) => `Running on ${machine}`,
  workers: 'Workers',
  workerState: { working: 'At work', free: 'Free', full: 'Full', offline: 'Offline' },
  workerAgents: (running, atOnce) => `${running} of ${atOnce}`,
  workerAway: (since) => `Offline ${since}`,
  workerCpu: (p) => `CPU ${p}%`,
  workerMemory: (p) => `Mem ${p}%`,
  processes: (n) => (n === 1 ? '1 process' : `${n} processes`),
  otherApps: 'Other apps',
  nothingRuns: 'Nothing running',
  ago: '2 min ago',
  now: 'now',
  show: 'Show in the bar',
  showNote: 'Settings brings it back.',
}

const clamp = (n: number) => Math.min(1, Math.max(0, n))

/** A share of the whole as a bar: Althar's part in cobalt, the rest in ink. Decoration: the words beside it say the numbers. */
function SplitBar({ total, ours }: { total: number; ours: number }) {
  const all = clamp(total)
  const mine = Math.min(all, clamp(ours))
  return (
    <span className={s.bar} aria-hidden="true">
      <i className={s.ours} style={{ width: `${mine * 100}%` }} />
      <i className={s.rest} style={{ width: `${(all - mine) * 100}%` }} />
    </span>
  )
}

/**
 * The CPU over the last readings, right to left from now: all of it as a line, Althar's part as cobalt under it.
 * Fewer readings than there is room for begin part way along, at a dot, the room before them left empty.
 */
function Trace({ points, slots, width, height }: { points: readonly LoadPoint[]; slots: number; width: number; height: number }) {
  const pad = 1.5
  // The readings fill the room from the right, at now; fewer than it has room for start part way.
  const from = Math.max(0, slots - points.length)
  const x = (i: number) => (((from + i) / Math.max(1, slots - 1)) * width).toFixed(1)
  const y = (v: number) => (pad + (1 - clamp(v)) * (height - pad * 2)).toFixed(1)
  const line = points.map((p, i) => `${i === 0 ? 'M' : 'L'}${x(i)} ${y(p.cpu)}`).join('')
  const area = `M${x(0)} ${y(0)}${points.map((p, i) => `L${x(i)} ${y(p.work)}`).join('')}L${x(points.length - 1)} ${y(0)}Z`
  return (
    <svg className={s.spark} width={width} height={height} viewBox={`0 0 ${width} ${height}`} aria-hidden="true">
      {points.length > 1 && (
        <>
          <path d={area} className={s.sparkOurs} />
          <path d={line} className={s.sparkLine} />
        </>
      )}
      {/* Where the trace begins, when it has fewer readings than room: nothing is drawn before it, not a line at nothing. */}
      {points.length > 0 && from > 0 && <circle cx={x(0)} cy={y(points[0]?.cpu ?? 0)} r={2} className={s.sparkStart} />}
    </svg>
  )
}

function Figure({ name, figure, total, ours, work }: { name: string; figure: string; total: number; ours: number | null; work: string }) {
  return (
    <div className={s.row}>
      <span className={s.name}>{name}</span>
      <span className={s.figure}>{figure}</span>
      <SplitBar total={total} ours={ours ?? 0} />
      {ours !== null && ours > 0 && (
        <span className={s.work}>
          <i className={s.key} aria-hidden="true" />
          {work}
        </span>
      )}
    </div>
  )
}

/**
 * The agents beside CPU and memory, in their form: how many work of the number, all of them Althar's; under it, how many
 * more run on the home's workers (the number counts only this computer's), fewer for now and why, and what waits.
 */
function Agents({ agents, t }: { agents: LoadAgents; t: LoadPeekText }) {
  const share = agents.busy / Math.max(1, agents.configured)
  const fewer = fewerOf(agents)
  const away = agents.onWorkers ?? 0
  return (
    <div className={s.row}>
      <span className={s.name}>{t.agents}</span>
      <span className={s.figure}>{t.agentsFigure(agents.busy, agents.configured)}</span>
      <SplitBar total={share} ours={share} />
      {away > 0 && <span className={s.work}>{t.onWorkers(away)}</span>}
      {fewer !== null && <span className={s.work}>{t.fewer(fewer.atOnce, fewer.why)}</span>}
      {agents.waiting > 0 && <span className={s.work}>{t.waiting(agents.waiting)}</span>}
    </div>
  )
}

function Row({ row, t }: { row: LoadRow; t: LoadPeekText }) {
  return (
    <>
      {row.mark !== undefined && <BrandMark brand={row.mark} size={13} className={s.mark} />}
      <span className={s.words}>
        <span className={s.title}>{row.title}</span>
        <span className={s.meta}>
          {[row.project, row.agent, t.processes(row.processes)].filter((part) => part !== undefined).join(' · ')}
        </span>
      </span>
      <span className={s.figures}>
        <span className={s.figure}>{t.percent(percent(row.cpu))}</span>
        <span className={s.held}>{row.memory}</span>
      </span>
    </>
  )
}

export interface LoadReadingsProps {
  load: LoadGlance
  agents?: LoadAgents | null | undefined
  /** How many readings the trace has room for; as many as there are, unless given. */
  slots?: number | undefined
  /** The trace's width, in px, where it is drawn at a size; laid along, it takes its column's. */
  width?: number | undefined
  /** Laid along a row, the trace and then a column a figure, as Settings › Computers has the home; else one under another. */
  along?: boolean | undefined
  text?: Partial<LoadPeekText> | undefined
  className?: string | undefined
}

/** How hard a computer works, as the peek reads it: the trace, then CPU, memory and its agents. */
export function LoadReadings({ load, agents, slots, width = 276, along = false, text, className }: LoadReadingsProps) {
  const t = { ...loadPeekText, ...text }
  return (
    <div className={cx(s.readings, along && s.along, className)}>
      <div className={s.trace}>
        <Trace points={load.history} slots={slots ?? load.history.length} width={width} height={40} />
        <span className={s.axis} aria-hidden="true">
          <span>{t.ago}</span>
          <span>{t.now}</span>
        </span>
      </div>
      <div className={s.machine}>
        <Figure
          name={t.cpu}
          figure={t.percent(percent(load.cpu))}
          total={load.cpu}
          ours={load.work}
          work={t.work(percent(load.work ?? 0))}
        />
        <Figure
          name={t.memory}
          figure={t.memoryFigure(load.memoryUsed, load.memoryTotal)}
          total={load.memory}
          ours={load.workMemory}
          work={t.work(percent(load.workMemory ?? 0))}
        />
        {agents != null && <Agents agents={agents} t={t} />}
      </div>
    </div>
  )
}

/** Where a worker stands, said at its row's end; offline or full, in the danger colour. As the row was. */
const troubled = (state: WorkerState) => state === 'offline' || state === 'full'

/** The row as it was: its task under its name, where it stands at its end. */
function TaskRow({ worker, t }: { worker: LoadWorker; t: LoadPeekText }) {
  return (
    <>
      <Icon name="worker" size={13} className={s.mark} />
      <span className={s.words}>
        <span className={s.title}>{worker.name}</span>
        {worker.detail !== undefined && <span className={s.meta}>{worker.detail}</span>}
      </span>
      <span className={cx(s.figure, s.standing, troubled(worker.state) && s.troubled)}>{t.workerState[worker.state]}</span>
    </>
  )
}

/** Where a worker stands, in a few words at its row's end: offline and since when, free, or its agents of its number. */
function standingOf(worker: LoadWorker, t: LoadPeekText) {
  if (worker.state === 'offline') return worker.away === undefined ? t.workerState.offline : t.workerAway(worker.away)
  const agents = worker.agents
  if (agents === undefined) return t.workerState[worker.state]
  if (agents.running === 0) return worker.state === 'full' ? t.workerState.full : t.workerState.free
  return t.workerAgents(agents.running, agents.atOnce)
}

/** A place for each agent it takes at once, those at work filled; past a dozen, one bar. Decoration: the words say it. */
function Places({ running, atOnce }: { running: number; atOnce: number }) {
  if (atOnce > 12) {
    const share = clamp(running / Math.max(1, atOnce))
    return (
      <span className={cx(s.bar, s.placesBar)} aria-hidden="true">
        <i className={s.ours} style={{ width: `${share * 100}%` }} />
      </span>
    )
  }
  return (
    <span className={s.places} aria-hidden="true">
      {Array.from({ length: atOnce }, (_, i) => (
        <i key={i} className={cx(s.place, i < running && s.placeTaken)} />
      ))}
    </span>
  )
}

/** A small meter, its share filled: a worker's CPU or memory, its number in its label. */
function Meter({ name, share }: { name: string; share: number }) {
  return (
    <span className={s.meter} role="img" aria-label={name} title={name}>
      <span className={s.meterName}>{name.split(' ')[0]}</span>
      <span className={s.meterTrack}>
        <i className={s.meterFill} style={{ width: `${clamp(share) * 100}%` }} />
      </span>
    </span>
  )
}

/** A worker, on one line: its name, and its load as the look has it. Never one task: it runs as many as its number. */
function WorkerRow({ worker, look, t }: { worker: LoadWorker; look: WorkerLook; t: LoadPeekText }) {
  if (look === 'task') return <TaskRow worker={worker} t={t} />
  const off = worker.state === 'offline'
  const standing = <span className={cx(s.figure, s.standing, off && s.away)}>{standingOf(worker, t)}</span>
  const agents = worker.agents
  return (
    <>
      <Icon name="worker" size={13} className={cx(s.mark, s.markLine)} />
      <span className={cx(s.words, s.line)}>
        <span className={cx(s.title, off && s.away)}>{worker.name}</span>
        {look === 'places' && !off && agents !== undefined && <Places running={agents.running} atOnce={agents.atOnce} />}
      </span>
      {look === 'usage' && !off ? (
        <span className={s.usage}>
          {standing}
          {worker.cpu !== undefined && <span className={s.usageFigure}>{t.workerCpu(percent(worker.cpu))}</span>}
          {worker.memory !== undefined && <span className={s.usageFigure}>{t.workerMemory(percent(worker.memory))}</span>}
        </span>
      ) : look === 'meters' && !off ? (
        <span className={s.usage}>
          {worker.cpu !== undefined && <Meter name={t.workerCpu(percent(worker.cpu))} share={worker.cpu} />}
          {worker.memory !== undefined && <Meter name={t.workerMemory(percent(worker.memory))} share={worker.memory} />}
          {standing}
        </span>
      ) : (
        standing
      )}
    </>
  )
}

export type LoadPeekProps = RootProps<
  'div',
  {
    load: LoadGlance
    /** Its agents, as they stand; without them, CPU and memory alone. */
    agents?: LoadAgents | null
    /** The home's workers, each where it stands; none listed where it has none. */
    workers?: readonly LoadWorker[] | null
    /** Opens a worker from its row, by its id, where it is in Settings. Without it, the rows say, but aren't ways in. */
    onWorker?: (id: string) => void
    /** How a worker's row shows its load, while the directions are tried. */
    workerLook?: WorkerLook
    /** Opens a piece of work from its row, by its id. Without it, the rows say, but aren't ways in. */
    onOpen?: (id: string) => void
    /** Takes the meter out of the bar. Without it, there is no switch. */
    onHide?: () => void
    /** How many readings the trace has room for; it fills from the right, at now. As many as there are, unless given. */
    slots?: number
    headingLevel?: HeadingLevel
    text?: Partial<LoadPeekText>
  }
>

/** How hard this computer works, at length: the trace, the figures and its agents, each piece of Althar's work, and the switch. */
export function LoadPeek({
  load,
  agents,
  workers,
  onOpen,
  onWorker,
  workerLook = 'count',
  onHide,
  slots,
  headingLevel = 2,
  text,
  className,
  ...rest
}: LoadPeekProps) {
  const t = { ...loadPeekText, ...text }
  const id = useId()
  const { rows } = load
  const others = workers ?? []
  return (
    <div className={cx(s.peek, className)} {...rest}>
      <span className={s.head}>
        <Heading level={headingLevel} className={s.heading}>
          {t.machine}
        </Heading>
      </span>
      <LoadReadings load={load} agents={agents} slots={slots} text={text} />
      {others.length > 0 && (
        <section className={s.rows}>
          <span className={s.rowsHead}>
            <Heading level={below(headingLevel)} className={s.eyebrow}>
              {t.workers}
            </Heading>
          </span>
          <ul className={s.list}>
            {others.map((worker) => (
              <li key={worker.id}>
                {onWorker === undefined ? (
                  <div className={s.share}>
                    <WorkerRow worker={worker} look={workerLook} t={t} />
                  </div>
                ) : (
                  <button type="button" className={cx(s.share, s.way)} onClick={() => onWorker(worker.id)}>
                    <WorkerRow worker={worker} look={workerLook} t={t} />
                  </button>
                )}
              </li>
            ))}
          </ul>
        </section>
      )}
      {rows !== null && (
        <section className={s.rows}>
          <span className={s.rowsHead}>
            <Heading level={below(headingLevel)} className={s.eyebrow}>
              {others.length > 0 ? t.runningOn(t.machine) : t.running}
            </Heading>
            <span className={s.eyebrow}>{t.cpu}</span>
          </span>
          {rows.length === 0 ? (
            <p className={s.none}>{t.nothingRuns}</p>
          ) : (
            <ul className={s.list}>
              {rows.map((row) => (
                <li key={row.id}>
                  {onOpen === undefined || row.opens === false ? (
                    <div className={s.share}>
                      <Row row={row} t={t} />
                    </div>
                  ) : (
                    <button type="button" className={cx(s.share, s.way)} onClick={() => onOpen(row.id)}>
                      <Row row={row} t={t} />
                    </button>
                  )}
                </li>
              ))}
            </ul>
          )}
          <span className={s.other}>
            <span>{t.otherApps}</span>
            <span className={s.figure}>{t.percent(percent(load.cpu - (load.work ?? 0)))}</span>
          </span>
        </section>
      )}
      {onHide !== undefined && (
        <div className={s.foot}>
          <span className={s.footWords}>
            <span id={`${id}-show`} className={s.footTitle}>
              {t.show}
            </span>
            <span id={`${id}-note`} className={s.footNote}>
              {t.showNote}
            </span>
          </span>
          <Switch
            checked
            onChange={(on) => {
              if (!on) onHide()
            }}
            labelledBy={`${id}-show`}
            describedBy={`${id}-note`}
          />
        </div>
      )}
    </div>
  )
}
