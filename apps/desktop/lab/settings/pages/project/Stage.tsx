import { useQuery } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { type CSSProperties, type PointerEvent, type ReactNode, useRef, useState } from 'react'

import type { BoardTask, ProjectSummary } from '@althar/contracts'
import { Brand, BrandMark, Icon, ProjectMark, Room } from '@althar/ui/foundations'
import { Tooltip } from '@althar/ui/primitives'

import { reads } from '../../../../src/renderer/data/reads'
import { useServices } from '../../../../src/renderer/data/Services'
import { type Header, useHeader } from '../../state'
import type { Ink } from './inks'
import type { Section } from './ProjectBody'
import { type Day, storyOf, WEEKS } from './story'
import st from './stage.module.css'

/*
 * The head of a project's General in Modules: its mark, name and colour, and around them something of the project's
 * life, each idea its own way. Poster, the mark alone on a stage lit by its colour. Figures, what it is doing in four
 * modules to press. Pulse, half a year of merged work in its colour, a square a day. Orbit, its agents at work going
 * round the mark, its repositories further out. Pass, the project as a Wallet pass that tilts under the pointer, its
 * barcode drawn from what merged. What's at work and its repositories are the window's own reads; its past, made up
 * (story.ts).
 */

export interface StageProps {
  readonly projectId: string
  readonly seed: string
  readonly ink: Ink
  readonly kept: string
  /** The name, editable, drawn as the idea wants it. */
  readonly name: (className: string | undefined) => ReactNode
  readonly project: ProjectSummary | null
  readonly repositories: ReadonlyArray<{ readonly id: string; readonly name: string }>
  readonly onSection: (section: Section) => void
}

const MONTH = new Intl.DateTimeFormat('en-GB', { month: 'long', year: 'numeric' })
const SHORT_MONTH = new Intl.DateTimeFormat('en-GB', { month: 'short' })
const DAY_NAME = new Intl.DateTimeFormat('en-GB', { weekday: 'short', day: 'numeric', month: 'short' })

const markStyle = (ink: Ink) => ({ '--mark-ink': ink.hex }) as CSSProperties
const brandOf = (lead: string | null): Brand => (Object.values(Brand).includes(lead as Brand) ? (lead as Brand) : Brand.ClaudeCode)

/** The tasks at work now, from the board. */
function useAtWork(projectId: string): ReadonlyArray<BoardTask> {
  const { client } = useServices()
  const board = useQuery(reads(client).board(projectId))
  return (board.data?.tasks ?? []).filter((one) => one.phase === 'running' && (one as { scratch?: boolean }).scratch !== true)
}

function AgentDisc({ task, size = 26 }: { task: BoardTask; size?: number }) {
  return (
    <Tooltip label={task.title}>
      <span className={st.agent} style={{ width: size, height: size }}>
        <BrandMark brand={brandOf(task.lead)} size={Math.round(size * 0.55)} />
      </span>
    </Tooltip>
  )
}

/* ---- 1 · Poster ------------------------------------------------------------------------------------------------ */

function Poster({ seed, ink, kept, name }: StageProps) {
  return (
    <div className={st.poster}>
      <ProjectMark seed={seed} ink={kept as never} size={96} style={markStyle(ink)} className={st.posterMark} />
      {name(st.posterName)}
      <span className={st.quiet}>{ink.name}</span>
    </div>
  )
}

/* ---- 2 · Figures ----------------------------------------------------------------------------------------------- */

function Figure({ value, what, children, onPress }: { value: ReactNode; what: string; children?: ReactNode; onPress: () => void }) {
  return (
    <button type="button" className={st.figure} onClick={onPress}>
      <span className={st.figureTop}>
        <span className={st.figureValue}>{value}</span>
        {children}
      </span>
      <span className={st.figureWhat}>{what}</span>
    </button>
  )
}

function Figures({ projectId, seed, ink, kept, name, project, repositories, onSection }: StageProps) {
  const navigate = useNavigate()
  const atWork = useAtWork(projectId)
  const story = storyOf(projectId)
  const toBoard = () => void navigate({ to: '/projects/$projectId', params: { projectId }, search: { room: Room.Board } as never })
  const yours = project?.yours ?? 0
  const recent = story.weeks.slice(-12)
  const most = Math.max(1, ...recent)
  return (
    <div className={st.figures}>
      <div className={st.figuresHead}>
        <ProjectMark seed={seed} ink={kept as never} size={64} style={markStyle(ink)} className={st.posterMark} />
        <div className={st.figuresWords}>
          {name(st.leftName)}
          <span className={st.quiet}>
            {ink.name} · since {MONTH.format(story.since)}
          </span>
        </div>
      </div>
      <div className={st.figureRow}>
        <Figure value={atWork.length} what="at work" onPress={toBoard}>
          <span className={st.agents}>
            {atWork.slice(0, 4).map((one) => (
              <AgentDisc key={one.taskId} task={one} size={22} />
            ))}
          </span>
        </Figure>
        <Figure value={yours} what={yours === 1 ? 'needs you' : 'need you'} onPress={toBoard}>
          {yours > 0 && <span className={st.yours} />}
        </Figure>
        <Figure value={story.lastMonth} what="merged in 30 days" onPress={toBoard}>
          <span className={st.spark} aria-hidden="true">
            {recent.map((week, index) => (
              <i key={index} style={{ height: `${Math.max(8, (week / most) * 100)}%` }} />
            ))}
          </span>
        </Figure>
        <Figure
          value={repositories.length}
          what={repositories.length === 1 ? 'repository' : 'repositories'}
          onPress={() => onSection('code')}
        >
          <span className={st.folders} aria-hidden="true">
            {repositories.slice(0, 4).map((one) => (
              <span key={one.id} className={st.folder}>
                <Icon name="folder" size={10} />
              </span>
            ))}
          </span>
        </Figure>
      </div>
    </div>
  )
}

/* ---- 3 · Pulse ------------------------------------------------------------------------------------------------- */

const levelOf = (merged: number) => (merged === 0 ? 0 : merged <= 1 ? 1 : merged <= 3 ? 2 : merged <= 5 ? 3 : 4)
const saying = (day: Day) => `${DAY_NAME.format(day.at)} · ${day.merged === 0 ? 'nothing merged' : `${day.merged} merged`}`

function Pulse({ projectId, seed, ink, kept, name }: StageProps) {
  const story = storyOf(projectId)
  const [pointed, setPointed] = useState<Day | null>(null)
  // A month's name over the week it starts in.
  const months = Array.from({ length: WEEKS }, (_, week) => {
    const days = story.days.slice(week * 7, week * 7 + 7)
    const starts = days.find((one) => one.at.getDate() === 1)
    return starts === undefined ? null : SHORT_MONTH.format(starts.at)
  })
  const point = (event: PointerEvent<HTMLDivElement>) => {
    const at = (event.target as HTMLElement).dataset.day
    setPointed(at === undefined ? null : (story.days[Number(at)] ?? null))
  }
  return (
    <div className={st.pulse}>
      <div className={st.pulseWho}>
        <ProjectMark seed={seed} ink={kept as never} size={72} style={markStyle(ink)} className={st.posterMark} />
        {name(st.leftName)}
        <span className={st.quiet}>
          {story.merged} merged since {SHORT_MONTH.format(story.days[0]!.at)}
        </span>
      </div>
      <div className={st.pulseChart}>
        <div className={st.pulseMonths} aria-hidden="true">
          {months.map((month, week) => (
            <span key={week}>{month}</span>
          ))}
        </div>
        <div
          className={st.pulseGrid}
          style={{ '--stage': ink.hex } as CSSProperties}
          role="img"
          aria-label={`${story.merged} tasks merged in ${WEEKS} weeks`}
          onPointerOver={point}
          onPointerLeave={() => setPointed(null)}
        >
          {story.days.map((day, index) => (
            <i key={index} data-day={index} data-level={levelOf(day.merged)} style={{ '--week': Math.floor(index / 7) } as CSSProperties} />
          ))}
        </div>
        <span className={st.pulseSays}>{pointed === null ? `Busiest: ${saying(story.best)}` : saying(pointed)}</span>
      </div>
    </div>
  )
}

/* ---- 4 · Orbit ------------------------------------------------------------------------------------------------- */

/** Bodies spaced round a ring, each kept upright as the ring turns. */
function Ring({
  radius,
  turn,
  reverse,
  children,
}: {
  radius: number
  turn: string
  reverse?: boolean
  children: ReadonlyArray<ReactNode>
}) {
  return (
    <div className={st.ring} style={{ '--r': `${radius}px`, '--turn': turn } as CSSProperties} data-reverse={reverse || undefined}>
      <div className={st.ringTurn}>
        {children.map((body, index) => (
          <div key={index} className={st.ringAt} style={{ '--a': `${(360 / children.length) * index + 24}deg` } as CSSProperties}>
            <div className={st.ringUpright}>
              <div className={st.ringFace}>{body}</div>
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}

function Orbit({ projectId, seed, ink, kept, name, repositories, project }: StageProps) {
  const atWork = useAtWork(projectId)
  const yours = project?.yours ?? 0
  return (
    <div className={st.orbit} style={{ '--stage': ink.hex } as CSSProperties}>
      <div className={st.orbitScene}>
        <div className={st.orbitWorld}>
          <Ring radius={210} turn="90s" reverse>
            {repositories.map((one) => (
              <Tooltip key={one.id} label={one.name}>
                <span className={st.moon}>
                  <Icon name="folder" size={11} />
                </span>
              </Tooltip>
            ))}
          </Ring>
          <Ring radius={128} turn="40s">
            {atWork.map((one) => (
              <AgentDisc key={one.taskId} task={one} size={30} />
            ))}
          </Ring>
          <ProjectMark seed={seed} ink={kept as never} size={84} style={markStyle(ink)} className={st.orbitMark} />
        </div>
      </div>
      {name(st.posterName)}
      <span className={st.quiet}>
        {atWork.length} at work{yours > 0 ? ` · ${yours} ${yours === 1 ? 'needs' : 'need'} you` : ''} · {repositories.length}{' '}
        {repositories.length === 1 ? 'repository' : 'repositories'}
      </span>
    </div>
  )
}

/* ---- 5 · Pass -------------------------------------------------------------------------------------------------- */

function Pass({ projectId, seed, ink, kept, name, repositories, project }: StageProps) {
  const card = useRef<HTMLDivElement>(null)
  const [tilt, setTilt] = useState<{ x: number; y: number } | null>(null)
  const atWork = useAtWork(projectId)
  const story = storyOf(projectId)
  const lean = (event: PointerEvent<HTMLDivElement>) => {
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const box = card.current?.getBoundingClientRect()
    if (box === undefined) return
    setTilt({ x: (event.clientX - box.left) / box.width - 0.5, y: (event.clientY - box.top) / box.height - 0.5 })
  }
  const field = (label: string, value: ReactNode, wide?: boolean) => (
    <span className={st.passField} data-wide={wide || undefined}>
      <span className={st.passLabel}>{label}</span>
      <span className={st.passValue}>{value}</span>
    </span>
  )
  return (
    <div className={st.passStage}>
      <div
        ref={card}
        className={st.pass}
        data-tilting={tilt !== null || undefined}
        style={
          {
            '--pass': ink.hex,
            '--rx': `${(tilt?.y ?? 0) * -8}deg`,
            '--ry': `${(tilt?.x ?? 0) * 10}deg`,
            '--shine-x': `${((tilt?.x ?? 0) + 0.5) * 100}%`,
            '--shine-y': `${((tilt?.y ?? 0) + 0.5) * 100}%`,
          } as CSSProperties
        }
        onPointerMove={lean}
        onPointerLeave={() => setTilt(null)}
      >
        <div className={st.passTop}>
          <span className={st.passTile}>
            <ProjectMark seed={seed} ink={kept as never} size={30} style={markStyle(ink)} />
          </span>
          {name(st.passName)}
          {field('Since', MONTH.format(story.since))}
        </div>
        <div className={st.passMiddle}>{field('Merged', story.merged.toLocaleString('en-GB'), true)}</div>
        <div className={st.passRow}>
          {field('At work', atWork.length)}
          {field('Needs you', project?.yours ?? 0)}
          {field('Repositories', repositories.length)}
          {field('Colour', ink.name)}
        </div>
        <div className={st.passCode} aria-hidden="true">
          {story.days.slice(-56).map((day, index) => (
            <i key={index} style={{ width: 1 + Math.min(day.merged, 4) }} />
          ))}
        </div>
        <span className={st.passShine} aria-hidden="true" />
      </div>
    </div>
  )
}

const IDEAS: Record<Header, (props: StageProps) => ReactNode> = {
  poster: Poster,
  figures: Figures,
  pulse: Pulse,
  orbit: Orbit,
  pass: Pass,
}

export function Stage(props: StageProps) {
  const header = useHeader()
  const Idea = IDEAS[header]
  return (
    <div className={st.stage} data-header={header} style={{ '--stage': props.ink.hex } as CSSProperties}>
      <Idea {...props} />
    </div>
  )
}
