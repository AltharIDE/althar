import { Brand } from '@althar/ui/foundations'

import { ALTHAR, FIELD, MERIDIAN } from '../../world'
import { type Agent, DAY, type DayTask, modelOf } from '../day'
import { PROJECT_REFS } from '../projects'
import type { StepMark } from './Drawing'

/*
 * What K–N draw, from the lab's day (day.ts): each task at work with its whole plan, the step it's at, and how it
 * stands, said the way its card says it.
 */

export const refOf = (id: string) => PROJECT_REFS.find((one) => one.seed === id)!

/** Each task's whole plan and the step it's at (the index into it). */
const PLANS: Readonly<Record<string, { readonly plan: ReadonlyArray<string>; readonly at: number }>> = {
  't_load-popover': { plan: ['Plan', 'Implement', 'Review', 'Publish'], at: 4 },
  't_worker-fetches': { plan: ['Implement', 'Review', 'Publish'], at: 1 },
  't_compaction-tokens': { plan: ['Implement', 'Review', 'Publish'], at: 0 },
  't_window-chrome': { plan: ['Prototype'], at: 0 },
  't_refund-limiter': { plan: ['Implement', 'Review', 'Fix', 'Publish'], at: 2 },
  't_sdk-release': { plan: ['Changelog', 'Build', 'Publish'], at: 2 },
}

const DOING: Readonly<Record<string, string>> = {
  Implement: 'Implementing',
  Review: 'Reviewing',
  Fix: 'Fixing what review found',
  Prototype: 'Prototyping',
}

export const brandOf = (agent: Agent) => (agent === 'codex' ? Brand.Codex : Brand.ClaudeCode)

export interface Work {
  readonly task: DayTask
  readonly steps: ReadonlyArray<StepMark>
  /** Of its plan: the step it's at, counted from one, and how many. */
  readonly at: number
  readonly of: number
  /** What its agent is doing, in a few words. */
  readonly doing: string
  readonly agent: Agent
  /** Its lead's model, and where it works when that isn't this Mac. */
  readonly lead: string
}

export const workOf = (task: DayTask): Work => {
  const { plan, at } = PLANS[task.id] ?? { plan: task.steps.map((one) => one.name), at: task.steps.length }
  const step = task.steps.at(-1)!
  const waits = task.state === 'waiting'
  return {
    task,
    steps: plan.map((name, i) => ({
      name,
      state: i < at ? 'done' : i === at ? (waits ? 'waits' : task.state === 'running' ? 'now' : 'done') : 'ahead',
    })),
    at: Math.min(at + 1, plan.length),
    of: plan.length,
    doing: DOING[step.name] ?? step.name,
    agent: step.agent,
    lead: task.where === undefined ? modelOf(step.agent) : `${modelOf(step.agent)} on ${task.where}`,
  }
}

/** What's on each project's line now: what waits on you and what's ready first, then what's at work. */
const ORDER = { waiting: 0, ready: 1, running: 2, merged: 3 } as const
export const ACTIVE = (project: string) =>
  DAY.filter((task) => task.project === project && task.state !== 'merged')
    .sort((a, b) => ORDER[a.state] - ORDER[b.state] || a.start - b.start)
    .map(workOf)

export const MERGED = DAY.filter((task) => task.state === 'merged').sort((a, b) => b.end! - a.end!)

export const PROJECT_LINES = [ALTHAR, MERIDIAN, FIELD] as const
