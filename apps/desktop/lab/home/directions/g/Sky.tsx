import { type CSSProperties, useState } from 'react'

import { Brand, BrandMark, Light, ProjectMark } from '@althar/ui/foundations'
import { Button, Heading } from '@althar/ui/primitives'
import type { HomeProps } from '@althar/ui/screens'

import { ALTHAR, FIELD, MERIDIAN } from '../../world'
import { DAY, type DayTask, EARLIER, modelOf } from '../day'
import { PROJECT_REFS } from '../projects'
import s from './Sky.module.css'

/*
 * G · Sky: everything at once, as a night sky. Each project is a constellation, its tasks its stars: what an agent is
 * at now burns cobalt and twinkles, what needs you is violet with a ring and its call beside it, answered there; what
 * merged today is a bright white star and what settled before it fainter, the older the fainter. A star that moved
 * since you looked trails a tail. Althar's light stands on the horizon. A quiet project is a dim constellation.
 * In light, the same sky as a printed star chart.
 */

type Kind = 'needs' | 'running' | 'today' | 'earlier'
interface Star {
  readonly key: string
  readonly x: number
  readonly y: number
  readonly kind: Kind
  readonly title: string
  readonly task?: DayTask
  /** For an earlier one: how many days ago, which dims it. */
  readonly days?: number
}

/** Where a project's stars stand, in the chart's 1000 × 620, most important first, and where its name goes. */
const FIGURES: Record<string, { readonly name: readonly [number, number]; readonly slots: ReadonlyArray<readonly [number, number]> }> = {
  [ALTHAR]: {
    name: [92, 468],
    slots: [
      [452, 226],
      [318, 286],
      [196, 352],
      [362, 432],
      [262, 206],
      [528, 318],
      [150, 262],
      [104, 410],
      [250, 446],
      [486, 420],
      [580, 236],
      [212, 300],
      [372, 160],
    ],
  },
  [MERIDIAN]: {
    name: [676, 470],
    slots: [
      [858, 300],
      [728, 372],
      [782, 248],
      [672, 296],
      [918, 392],
      [818, 430],
    ],
  },
  [FIELD]: {
    name: [596, 168],
    slots: [
      [610, 76],
      [664, 52],
      [726, 88],
      [672, 122],
    ],
  },
}

/** Which of its project's places each of today's tasks has: the calls' the brightest, then what's at work. */
const SLOT: Record<string, number> = {
  't_load-popover': 0,
  't_worker-fetches': 1,
  't_compaction-tokens': 2,
  't_window-chrome': 3,
  't_worker-connects': 4,
  't_host-bump': 5,
  't_sdk-release': 0,
  't_refund-limiter': 1,
  't_webhook-secret': 2,
}

/** Where a call's card stands from its star, in the chart's units, and where on the card its line meets it. */
const CALL_AT: Record<string, { readonly dx: number; readonly dy: number; readonly meet: readonly [number, number] }> = {
  [ALTHAR]: { dx: -236, dy: -232, meet: [200, 128] },
  [MERIDIAN]: { dx: -20, dy: -190, meet: [30, 128] },
}

const doing: Record<string, string> = {
  Implement: 'Implementing',
  Review: 'Reviewing',
  Fix: 'Fixing what review found',
  Prototype: 'Prototyping',
}

/** The tree that joins a constellation's stars with the shortest lines, as a figure is drawn. */
const figureOf = (stars: ReadonlyArray<Star>) => {
  const edges: Array<readonly [Star, Star]> = []
  if (stars.length === 0) return edges
  const inside = new Set([stars[0]!])
  while (inside.size < stars.length) {
    let best: readonly [Star, Star] | null = null
    let length = Infinity
    for (const a of inside)
      for (const b of stars) {
        if (inside.has(b)) continue
        const d = Math.hypot(a.x - b.x, a.y - b.y)
        if (d < length) {
          length = d
          best = [a, b]
        }
      }
    edges.push(best!)
    inside.add(best![1])
  }
  return edges
}

/** The 4-pointed spark of a bright star, `r` long. */
const spark = (r: number) => `M0 ${-r} Q0 0 ${r} 0 Q0 0 0 ${r} Q0 0 ${-r} 0 Q0 0 0 ${-r} Z`

/** The same small unevenness every time, 0 to 1. */
const vary = (i: number) => {
  const v = Math.sin(i * 12.9898 + 4.1) * 43758.5453
  return v - Math.floor(v)
}

/** The faint stars behind, scattered the same way every time. */
const DUST = Array.from({ length: 220 }, (_, i) => ({
  x: vary(i) * 1600,
  y: vary(i + 400) * 1000,
  r: 0.4 + vary(i + 800) * 1.1,
  o: 0.2 + vary(i + 1200) * 0.6,
}))

const pct = (x: number, y: number): CSSProperties => ({ left: `${x / 10}%`, top: `${(y / 620) * 100}%` })

export function Sky({ props, onTask }: { props: HomeProps; onTask: (threadId: string) => void }) {
  const [answered, setAnswered] = useState<Record<string, 'allowed' | 'denied' | 'merging'>>({})
  const quiet = (props.needs?.length ?? 0) === 0

  const kindOf = (task: DayTask): Kind => {
    const said = answered[task.id]
    if (task.state === 'merged' || said === 'merging' || said === 'denied') return 'today'
    if (task.state === 'running' || said === 'allowed') return 'running'
    return 'needs'
  }
  const skies = PROJECT_REFS.map((project) => {
    const figure = FIGURES[project.seed]!
    // Each of today's tasks keeps its own star whatever it's at, so nothing moves as a call is answered; the earlier
    // ones fill the rest. At rest a call's task isn't on the home, so its star isn't drawn.
    const ours = DAY.filter((task) => task.project === project.seed)
    const today = ours
      .filter((task) => !(quiet && (task.state === 'waiting' || task.state === 'ready')))
      .map((task): Star => {
        const [x, y] = figure.slots[SLOT[task.id] ?? 0]!
        return { key: task.id, kind: kindOf(task), title: task.title, task, x, y }
      })
    const taken = new Set(ours.map((task) => SLOT[task.id]))
    const open = figure.slots.filter((_, i) => !taken.has(i))
    const before = (EARLIER[project.seed] ?? []).slice(0, open.length).map((one, i): Star => {
      const [x, y] = open[i]!
      return { key: `${project.seed}-${i}`, kind: 'earlier', title: one.title, days: one.days, x, y }
    })
    const stars = [...today, ...before]
    const working = stars.filter((star) => star.kind === 'running').length
    return { project, figure, stars, edges: figureOf(stars), working, quietProject: ours.length === 0 }
  })
  const all = skies.flatMap((sky) => sky.stars)
  const needs = all.filter((star) => star.kind === 'needs')
  const waiting = needs.length
  const projectsWaiting = [...new Set(needs.map((star) => star.task!.project))].map((id) => PROJECT_REFS.find((p) => p.seed === id)!.name)
  const moving = all.filter((star) => star.kind === 'running')

  return (
    <div className={s.sky}>
      <svg className={s.dust} viewBox="0 0 1600 1000" preserveAspectRatio="xMidYMid slice" aria-hidden="true">
        {[700, 860, 1020, 1180, 1340].map((r) => (
          <circle key={r} cx={800} cy={1560} r={r} className={s.grid} />
        ))}
        {[-48, -24, 0, 24, 48].map((angle) => (
          <line
            key={angle}
            x1={800}
            y1={1560}
            x2={800 + Math.sin((angle * Math.PI) / 180) * 1700}
            y2={1560 - Math.cos((angle * Math.PI) / 180) * 1700}
            className={s.grid}
          />
        ))}
        {DUST.map((dot, i) => (
          <circle key={i} cx={dot.x} cy={dot.y} r={dot.r} className={s.mote} style={{ opacity: dot.o }} />
        ))}
      </svg>
      <div className={s.horizon}>
        <Light height={0.8} />
      </div>

      <header className={s.head}>
        <Heading level={1} className={s.title}>
          {waiting === 0 ? 'Nothing needs you' : waiting === 1 ? '1 thing needs you' : `${waiting} things need you`}
        </Heading>
        <p className={s.where}>
          {waiting === 0
            ? `${moving.length} tasks moving in ${new Set(moving.map((star) => star.task!.project)).size} projects.`
            : `in ${projectsWaiting.join(' and ')}`}
        </p>
      </header>

      <div className={s.chart}>
        <svg className={s.lines} viewBox="0 0 1000 620" aria-hidden="true">
          <defs>
            <radialGradient id="sky-live">
              <stop offset="0" stopColor="var(--live)" stopOpacity="0.55" />
              <stop offset="1" stopColor="var(--live)" stopOpacity="0" />
            </radialGradient>
            <radialGradient id="sky-signal">
              <stop offset="0" stopColor="var(--signal)" stopOpacity="0.5" />
              <stop offset="1" stopColor="var(--signal)" stopOpacity="0" />
            </radialGradient>
            {all
              .filter((star) => star.task?.news !== undefined)
              .map((star) => (
                <linearGradient
                  key={star.key}
                  id={`trail-${star.key}`}
                  gradientUnits="userSpaceOnUse"
                  x1={star.x}
                  y1={star.y}
                  x2={star.x - 58}
                  y2={star.y + 30}
                >
                  <stop offset="0" stopColor={star.kind === 'needs' ? 'var(--signal)' : 'var(--live)'} stopOpacity="0.7" />
                  <stop offset="1" stopColor={star.kind === 'needs' ? 'var(--signal)' : 'var(--live)'} stopOpacity="0" />
                </linearGradient>
              ))}
          </defs>
          {skies.map(({ project, edges, quietProject }) =>
            edges.map(([a, b]) => (
              <line
                key={`${a.key}-${b.key}`}
                x1={a.x}
                y1={a.y}
                x2={b.x}
                y2={b.y}
                className={s.edge}
                style={{ stroke: `var(--project-${project.ink})`, opacity: quietProject ? 0.28 : 0.55 }}
              />
            )),
          )}
          {all
            .filter((star) => star.task?.news !== undefined)
            .map((star) => (
              <line
                key={`trail-${star.key}`}
                x1={star.x}
                y1={star.y}
                x2={star.x - 58}
                y2={star.y + 30}
                stroke={`url(#trail-${star.key})`}
                strokeWidth={3}
                strokeLinecap="round"
              />
            ))}
          {skies.map(({ project }) => {
            const star = needs.find((one) => one.task!.project === project.seed)
            const at = CALL_AT[project.seed]
            if (star === undefined || at === undefined) return null
            const toX = star.x + at.dx + at.meet[0]
            const toY = star.y + at.dy + at.meet[1]
            return <line key={`call-${star.key}`} x1={star.x} y1={star.y} x2={toX} y2={toY} className={s.leader} />
          })}
          {all.map((star, i) => (
            <g key={star.key} transform={`translate(${star.x} ${star.y})`} className={s.star} data-kind={star.kind}>
              <title>{star.title}</title>
              {star.kind === 'running' && (
                <>
                  <circle r={22} fill="url(#sky-live)" className={s.twinkle} style={{ animationDelay: `${-vary(i) * 3}s` }} />
                  <path d={spark(13)} className={s.sparkLive} />
                  <circle r={3.6} className={s.coreLive} />
                </>
              )}
              {star.kind === 'needs' && (
                <>
                  <circle r={26} fill="url(#sky-signal)" />
                  <circle r={12} className={s.ring} />
                  <circle r={19} className={s.ringOuter} />
                  <path d={spark(15)} className={s.sparkSignal} />
                  <circle r={4} className={s.coreSignal} />
                </>
              )}
              {star.kind === 'today' && (
                <>
                  <path d={spark(7)} className={s.sparkToday} />
                  <circle r={2.6} className={s.coreToday} />
                </>
              )}
              {star.kind === 'earlier' && <circle r={1.9} className={s.coreEarlier} style={{ opacity: 0.85 - (star.days ?? 0) * 0.05 }} />}
            </g>
          ))}
        </svg>

        {skies.map(({ project, figure, working, quietProject }) => (
          <div key={project.seed} className={s.name} style={pct(...figure.name)} data-quiet={quietProject || undefined}>
            <span className={s.nameRow}>
              <ProjectMark seed={project.seed} ink={project.ink} size={16} />
              <span className={s.nameWord} style={{ color: `var(--project-${project.ink})` }}>
                {project.name}
              </span>
            </span>
            <span className={s.nameNote}>{quietProject ? 'Quiet since Saturday' : working === 1 ? '1 at work' : `${working} at work`}</span>
          </div>
        ))}

        {all
          .filter((star) => star.kind === 'running' || (star.kind === 'today' && star.task !== undefined))
          .map((star) => {
            const task = star.task!
            const step = task.steps.at(-1)!
            const running = star.kind === 'running'
            const said = answered[task.id]
            return (
              <button
                key={star.key}
                type="button"
                className={s.label}
                data-kind={star.kind}
                data-side={star.x > 700 ? 'left' : 'right'}
                style={pct(star.x, star.y)}
                onClick={() => onTask(task.threadId)}
              >
                <span className={s.labelTitle}>{task.title}</span>
                <span className={s.labelSub}>
                  {running ? (
                    <>
                      <BrandMark brand={step.agent === 'codex' ? Brand.Codex : Brand.ClaudeCode} size={11} />
                      {said === 'allowed' ? 'Publishing' : (doing[step.name] ?? step.name)}
                      {task.where === undefined ? `, ${modelOf(step.agent)}` : ` on ${task.where}`}
                    </>
                  ) : said === 'merging' ? (
                    `Merging #${task.number}`
                  ) : said === 'denied' ? (
                    'Stopped at your word'
                  ) : (
                    `Merged, #${task.number}`
                  )}
                </span>
              </button>
            )
          })}

        {needs.map((star) => {
          const task = star.task!
          const at = CALL_AT[task.project]!
          const permission = task.state === 'waiting'
          return (
            <section
              key={star.key}
              className={s.call}
              style={{ ...pct(star.x + at.dx, star.y + at.dy), left: `min(${(star.x + at.dx) / 10}%, 100% - 240px)` }}
              aria-label={permission ? 'Run npm publish' : task.title}
            >
              <span className={s.callKind}>{permission ? 'Permission' : 'Ready to accept'}</span>
              <button type="button" className={s.callTitle} onClick={() => onTask(task.threadId)}>
                {permission ? 'Run npm publish' : task.title}
              </button>
              {permission ? (
                <code className={s.command}>npm publish --access public</code>
              ) : (
                <span className={s.callFacts}>#{task.number}, all 7 checks passed</span>
              )}
              <span className={s.callActs}>
                {permission && (
                  <Button size="small" onClick={() => setAnswered((was) => ({ ...was, [task.id]: 'denied' }))}>
                    Deny
                  </Button>
                )}
                <Button
                  size="small"
                  variant="signal"
                  onClick={() => setAnswered((was) => ({ ...was, [task.id]: permission ? 'allowed' : 'merging' }))}
                >
                  {permission ? 'Allow once' : 'Accept and merge'}
                </Button>
              </span>
            </section>
          )
        })}
      </div>

      <ul className={s.legend} aria-label="Key">
        <li>
          <svg viewBox="-8 -8 16 16" aria-hidden="true">
            <path d={spark(7)} className={s.sparkLive} />
          </svg>
          At work
        </li>
        <li>
          <svg viewBox="-8 -8 16 16" aria-hidden="true">
            <path d={spark(7)} className={s.sparkSignal} />
          </svg>
          Needs you
        </li>
        <li>
          <svg viewBox="-8 -8 16 16" aria-hidden="true">
            <path d={spark(5)} className={s.sparkToday} />
          </svg>
          Merged today
        </li>
        <li>
          <svg viewBox="-8 -8 16 16" aria-hidden="true">
            <circle r={1.9} className={s.coreEarlier} />
          </svg>
          Before
        </li>
        <li>
          <svg viewBox="-12 -8 24 16" aria-hidden="true">
            <line x1={10} y1={-3} x2={-10} y2={4} stroke="var(--live)" strokeWidth={2.4} strokeLinecap="round" opacity={0.6} />
          </svg>
          Moved since you looked
        </li>
      </ul>
    </div>
  )
}
