import { Icon, ProjectInk, ProjectMark } from '@althar/ui/foundations'

import { Agent } from '../content/agents'
import { cx } from '../lib/cx'
import { AgentMark } from '../shared/AgentMark'
import s from './Drawing.module.css'

/*
 * How a project, its coordinator and its tasks fit, drawn in the page's own
 * type and the kit's marks, so it stays sharp and reads at the column's
 * size: you tell the coordinator what you want; it plans tasks and hands
 * each to a lead; what needs you comes back. Cobalt is Althar's work, violet
 * a person's call, as on screen. Its words are text, read in order, the
 * figure's caption saying what it shows. On a phone the tasks go down the page.
 */

const STEPS = ['Implement', 'Review', 'Pull request'] as const

interface Task {
  n: number
  title: string
  lead: { agent: Agent; name: string }
  reviewer: { agent: Agent; name: string }
  /** The step under way, or every step done and the change waiting on you. */
  at: number | 'ready'
}

const TASKS: readonly Task[] = [
  {
    n: 432,
    title: 'Fix the VAT rate on EU invoice PDFs',
    lead: { agent: Agent.Claude, name: 'Opus 5' },
    reviewer: { agent: Agent.Codex, name: 'Codex' },
    at: 0,
  },
  {
    n: 418,
    title: 'Fix the login redirect loop in Safari',
    lead: { agent: Agent.Codex, name: 'Codex' },
    reviewer: { agent: Agent.Claude, name: 'Opus 5' },
    at: 1,
  },
  {
    n: 429,
    title: 'Export invoices as CSV',
    lead: { agent: Agent.Claude, name: 'Sonnet 5' },
    reviewer: { agent: Agent.Codex, name: 'Codex' },
    at: 'ready',
  },
]

function TaskCard({ task }: { task: Task }) {
  const ready = task.at === 'ready'
  return (
    <li className={cx(s.task, ready && s.ready)}>
      <p className={s.taskHead}>
        <span className={s.stands}>{ready ? 'Ready to accept' : STEPS[task.at as number]}</span>
        <span className={s.n}>Task {task.n}</span>
      </p>
      <b className={s.taskTitle}>{task.title}</b>
      <ol className={s.steps}>
        {STEPS.map((step, i) => (
          <li key={step} className={cx(ready || i < (task.at as number) ? s.done : i === task.at ? s.now : undefined)}>
            <span className={s.bar} />
            <span className={s.stepName}>{step === 'Pull request' ? 'PR' : step}</span>
          </li>
        ))}
      </ol>
      <dl className={s.who}>
        <dt>Lead</dt>
        <dd>
          <AgentMark agent={task.lead.agent} size={12} />
          {task.lead.name}
        </dd>
        <dt>Review</dt>
        <dd>
          <AgentMark agent={task.reviewer.agent} size={12} />
          {task.reviewer.name}
        </dd>
      </dl>
      <p className={s.branch}>
        <Icon name="branch" size={12} />
        Its own branch
      </p>
    </li>
  )
}

/** You, the project with its coordinator, the tasks it hands out, and what comes back to you. */
export function HowItFits() {
  return (
    <div className={s.sheet}>
      <p className={s.you}>
        <span className={s.youMark}>
          <Icon name="hand" size={14} />
        </span>
        You
      </p>
      <p className={s.wire}>
        <span>Tell it what you want</span>
      </p>

      <div className={s.project}>
        <div className={s.projectHead}>
          <span className={s.kicker}>Project</span>
          <span className={s.projectName}>
            <ProjectMark seed="meridian" ink={ProjectInk.Teal} size={18} />
            Meridian
          </span>
          <ul className={s.holds}>
            <li>
              <Icon name="branch" size={12} />2 repositories
            </li>
            <li>
              <Icon name="lock" size={12} />
              Rules
            </li>
            <li>
              <Icon name="quote" size={12} />
              Notes
            </li>
          </ul>
        </div>

        <div className={s.coordinator}>
          <p className={s.coordinatorHead}>
            <span className={s.square} />
            <b>Coordinator</b>
            <span className={s.on}>
              <AgentMark agent={Agent.Claude} size={12} />
              Opus 5
            </span>
          </p>
          <ul className={s.does}>
            <li>Knows the code, the rules and the notes</li>
            <li>Plans each task and picks its lead</li>
            <li>Directs the leads, and writes no code</li>
          </ul>
        </div>

        <p className={s.fan}>
          <span>Plans · hands out · directs</span>
        </p>
        <ul className={s.tasks}>
          {TASKS.map((task) => (
            <TaskCard key={task.n} task={task} />
          ))}
        </ul>

        <p className={s.needsYou}>
          <span className={s.dot} />
          <b>Needs you</b>
          <span>A call to answer, or a change to accept, comes back to you</span>
        </p>
      </div>
    </div>
  )
}
