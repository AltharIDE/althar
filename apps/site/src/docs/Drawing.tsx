import { ProjectInk, ProjectMark } from '@althar/ui/foundations'

import { Agent } from '../content/agents'
import { cx } from '../lib/cx'
import { AgentMark } from '../shared/AgentMark'
import s from './Drawing.module.css'

/*
 * How a project, its coordinator and its tasks fit, in lines and words: you
 * tell the coordinator what you want, and it hands each task to a lead. A
 * line runs from you to the coordinator and branches to its tasks; the
 * project is a frame round them, its name on its edge. Violet is yours,
 * cobalt Althar's work, as on screen, and nothing else is coloured. Its
 * words are text, read in order; the figure's caption says what it shows.
 */

interface Task {
  title: string
  lead: { agent: Agent; name: string }
  /** Where it stands, in the words its header uses; yours when it waits on you. */
  stands: string
  yours?: true
}

const TASKS: readonly Task[] = [
  { title: 'Fix the VAT rate on EU invoice PDFs', lead: { agent: Agent.Claude, name: 'Opus 5' }, stands: 'Implementing' },
  { title: 'Fix the login redirect loop in Safari', lead: { agent: Agent.Codex, name: 'Codex' }, stands: 'Reviewing' },
  { title: 'Export invoices as CSV', lead: { agent: Agent.Claude, name: 'Sonnet 5' }, stands: 'Ready to accept', yours: true },
]

/** You, the coordinator in its project, and the tasks it hands out. */
export function HowItFits() {
  return (
    <div className={s.drawing}>
      <p className={s.you}>
        <span className={s.dot} />
        You
      </p>
      <p className={s.ask}>tell it what you want</p>

      <div className={s.project}>
        <p className={s.name}>
          <ProjectMark seed="meridian" ink={ProjectInk.Teal} size={15} />
          Meridian
        </p>

        <div className={s.coordinator}>
          <p className={s.who}>
            <span className={s.square} />
            Coordinator
          </p>
          <p className={s.what}>Plans the work, hands each task to a lead, and directs it. Writes no code.</p>
        </div>

        <ul className={s.tasks}>
          {TASKS.map((task) => (
            <li key={task.title}>
              <span className={s.title}>{task.title}</span>
              <span className={s.lead}>
                <AgentMark agent={task.lead.agent} size={12} />
                {task.lead.name} leads
              </span>
              <span className={cx(s.stands, task.yours && s.yours)}>{task.stands}</span>
            </li>
          ))}
        </ul>

        <p className={s.holds}>Its repositories, rules and notes</p>
      </div>
    </div>
  )
}

/*
 * The ways Althar can be set up, one row each, across three lanes: where you
 * look, the home, and where the agents work. A computer is a frame over the
 * lanes it takes, what it does in each lane set under it; several workers
 * are frames stacked. Under each row, whether its work goes on while your
 * computer sleeps: cobalt where it does. On a phone each row goes down the
 * page.
 */

const LANES = ['Where you look', 'The home', 'Where agents work'] as const

interface Computer {
  name: string
  /** The lanes it takes, first to last, counted from 1. */
  lanes: readonly [number, number]
  /** What it does in each lane it takes, in order. */
  does: readonly string[]
  several?: true
}

interface Setup {
  title: string
  says: string
  computers: readonly Computer[]
  /** Whether its work goes on while your computer sleeps. */
  awake: boolean
  sleeps: string
}

const SETUPS: readonly Setup[] = [
  {
    title: 'Everything on this computer',
    says: 'Where everyone starts, with nothing to set up.',
    computers: [{ name: 'This computer', lanes: [1, 3], does: ['The window', 'Its home', 'Agents, in worktrees'] }],
    awake: false,
    sleeps: 'Work stops while it sleeps',
  },
  {
    title: 'This computer, with workers',
    says: 'Tasks run on Linux machines of yours, and your computer stays free.',
    computers: [
      { name: 'This computer', lanes: [1, 2], does: ['The window', 'Its home'] },
      { name: 'Workers', lanes: [3, 3], does: ['Leads, setup, dev servers'], several: true },
    ],
    awake: false,
    sleeps: 'Workers stop too while it sleeps',
  },
  {
    title: 'A home on a server',
    says: 'A server that stays on runs the work, and you look in from anywhere.',
    computers: [
      { name: 'Your computer', lanes: [1, 1], does: ['A window on it'] },
      { name: 'A server', lanes: [2, 3], does: ['Its home', 'Agents, in worktrees'] },
    ],
    awake: true,
    sleeps: 'Work carries on while your computer sleeps',
  },
  {
    title: 'A home on a server, with workers',
    says: 'The most room: a home that stays on, and tasks spread over workers.',
    computers: [
      { name: 'Your computer', lanes: [1, 1], does: ['A window on it'] },
      { name: 'A server', lanes: [2, 2], does: ['Its home'] },
      { name: 'Workers', lanes: [3, 3], does: ['Leads, setup, dev servers'], several: true },
    ],
    awake: true,
    sleeps: 'Work carries on while your computer sleeps',
  },
]

/** The setups, side by side: where you look, the home, and where agents work, in each. */
export function Setups() {
  return (
    <div className={s.setups}>
      <ol className={s.lanes} aria-hidden="true">
        {LANES.map((lane) => (
          <li key={lane}>{lane}</li>
        ))}
      </ol>
      {SETUPS.map((setup) => (
        <section key={setup.title} className={s.setup}>
          <p className={s.setupHead}>
            <b>{setup.title}</b>
            {setup.says}
          </p>
          <div className={s.row}>
            {setup.computers.map((computer) => (
              <div
                key={computer.name}
                className={cx(s.computer, computer.several && s.several)}
                style={{ gridColumn: `${computer.lanes[0]} / ${computer.lanes[1] + 1}` }}
              >
                <p className={s.computerName}>{computer.name}</p>
                <ul style={{ gridTemplateColumns: `repeat(${computer.does.length}, minmax(0, 1fr))` }}>
                  {computer.does.map((line) => (
                    <li key={line} className={cx(line.includes('home') && s.homePart)}>
                      {line}
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
          <p className={cx(s.sleeps, setup.awake && s.awake)}>{setup.sleeps}</p>
        </section>
      ))}
    </div>
  )
}

/*
 * A task on a worker, from the home to your code host, as a sequence: a line
 * down from each of the three, and what passes between them in order, an
 * arrow each, with what one of them does by itself on its own line. The home
 * is in the middle, marked as the window marks Althar's work.
 */

const PLACES = ['A worker', 'The home', 'Your code host'] as const

type Beat = { from: number; to: number; says: string } | { at: number; does: string }

const TRIP: readonly Beat[] = [
  { from: 2, to: 1, says: 'The task’s code, as a git bundle' },
  { at: 1, does: 'The lead works: setup, runs, dev servers' },
  { from: 1, to: 2, says: 'Its work, every few seconds' },
  { at: 2, does: 'The review, by another maker’s model' },
  { from: 2, to: 3, says: 'The push and the pull request' },
]

/** One task's round trip: sent to a worker, worked there, back to the home, reviewed, and out to the code host. */
export function Trip() {
  return (
    <div className={s.trip}>
      <ol className={s.places}>
        {PLACES.map((place, i) => (
          <li key={place} className={cx(i === 1 && s.homePlace)}>
            {i === 1 && <span className={s.square} />}
            {place}
          </li>
        ))}
      </ol>
      <ol className={s.beats}>
        {TRIP.map((beat, n) =>
          'at' in beat ? (
            <li key={n} className={s.does} style={{ '--at': beat.at } as React.CSSProperties}>
              <span>{beat.does}</span>
            </li>
          ) : (
            <li
              key={n}
              className={cx(s.says, beat.to < beat.from && s.leftward)}
              style={{ '--from': Math.min(beat.from, beat.to), '--to': Math.max(beat.from, beat.to) } as React.CSSProperties}
            >
              <span>{beat.says}</span>
            </li>
          ),
        )}
      </ol>
    </div>
  )
}
