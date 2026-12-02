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
