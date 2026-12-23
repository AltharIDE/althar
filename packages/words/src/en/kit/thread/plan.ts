/* @althar/ui/thread: plans, graphs and the steps of work. */

import { formats } from '../../../formats'

const { number } = formats('en-GB')

/** A step's state, as a task's graph names it. */
type NodeState = 'done' | 'now' | 'next' | 'added' | 'stopped' | 'waiting' | 'held' | 'proposed'

/** A task's steps in a row. */
interface GraphStripText {
  /** Each node's state, for assistive technology. */
  state: Record<NodeState, string>
  label: string
}

const graphStrip: GraphStripText = {
  state: {
    done: 'done',
    now: 'running',
    next: 'next',
    added: 'added',
    stopped: 'stopped',
    waiting: 'waits on you',
    held: 'waits for an agent',
    proposed: 'waits for your say',
  },
  label: 'The task’s steps',
}

/** A change to a task's graph that applied without asking. */
interface GraphChangedText {
  changed: string
  undone: string
  rev: (n: number) => string
  undo: string
  /** Seconds left to undo, beside Undo. Not part of its name, so the name holds still. */
  left: (seconds: number) => string
  detail: string
  byRule: (rule: string, project: string) => string
  /** The lead that proposed it, drawn in the sentence, and its reason. */
  byModel: <T>(model: T, why: string) => ReadonlyArray<T | string>
}

const graphChanged: GraphChangedText = {
  changed: 'Graph changed',
  undone: 'Graph change undone',
  rev: (n) => `rev ${number(n)}`,
  undo: 'Undo',
  left: (n) => `${number(n)}s`,
  detail: 'What changed',
  byRule: (rule, project) => `Added by ${project}’s rule: ${rule}`,
  byModel: (model, why) => ['Proposed by ', model, ' ', why],
}

/** A change to a task's graph that waits for you. */
interface GraphProposalText {
  kicker: string
  /** Who proposes it, drawn in the sentence. */
  proposes: <T>(model: T) => ReadonlyArray<T | string>
  needs: string
  budget: string
  apply: string
  keep: string
  said: Record<'apply' | 'keep', string>
  undo: string
}

const graphProposal: GraphProposalText = {
  kicker: 'Graph change needs your OK',
  proposes: (model) => [model, ' proposes'],
  needs: 'Needs',
  budget: 'Budget',
  apply: 'Apply change',
  keep: 'Keep the current graph',
  said: { apply: 'Graph change applied', keep: 'Kept the current graph' },
  undo: 'Undo',
}

/** A task's steps as a graph, a lane for each agent. */
interface StepGraphText {
  label: string
  /** The lead's lane, after its agent. */
  lead: string
  state: Record<NodeState, string>
  controls: string
  zoomIn: string
  zoomOut: string
  zoom: (percent: number) => string
  fit: string
  now: string
  nowTip: string
  /** Under what was said, on a marker that goes to it. */
  toSaid: string
  /** The markers, for assistive technology. */
  started: string
  /** What the canvas's keys do, for assistive technology. */
  keys: string
}

const stepGraph: StepGraphText = {
  label: 'The task’s steps',
  lead: 'lead',
  state: graphStrip.state,
  controls: 'Zoom',
  zoomIn: 'Zoom in',
  zoomOut: 'Zoom out',
  zoom: (percent) => `${number(percent)}%`,
  fit: 'Fit',
  now: 'Now',
  nowTip: 'Back to where the task stands',
  toSaid: 'Show it in the conversation',
  started: 'What started each part of the work',
  keys: 'Arrow keys move around, plus and minus zoom, 0 fits it all.',
}

/** The agent's own plan. */
interface PlanText {
  title: string
  progress: (done: number, total: number) => string
  updated: (when: string) => string
  /** Each entry's state, read after it. */
  state: Record<'done' | 'running' | 'queued', string>
}

const plan_: PlanText = {
  title: 'Plan',
  progress: (done, total) => `${number(done)} of ${number(total)}`,
  updated: (when) => `updated ${when}`,
  state: { done: 'done', running: 'in progress', queued: 'to do' },
}

export const plan = { graphStrip, graphChanged, graphProposal, stepGraph, plan: plan_ }
