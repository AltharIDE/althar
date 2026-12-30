import type { Scenario } from '../src/index'
import { coordinator, goesBy, opened, said, works, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

const BOOKS = '$listed.projects.1.id'

const listed: Step = { call: 'ListProjects', keep: 'listed' }

const started = (title: string, more: Readonly<Record<string, unknown>> = {}, keep = 'task'): Step => ({
  call: 'StartTask',
  with: { projectId: BOOKS, title, steps: [lead], repositories: ['ledger'], ...more },
  keep,
})

/** A turn that waits for words in it, so its agent is at work until the scenario ends or says something. */
const reading = [{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }] as const

const during = (call: string, more: Readonly<Record<string, unknown>> = {}): Step => ({ call, with: more, during: true })

/** The task, its thread and what is at work. */
const looked: ReadonlyArray<Step> = [
  during('GetThread', { threadId: '$task.threadId' }),
  during('GetBoard', { projectId: BOOKS }),
  during('GetHome'),
  during('GetPlaces'),
]

/** Its coordinator's agent runs out of usage in its second turn. */
const outOfUsage = [[{ say: 'Here.' }], [{ fail: 'usage-limit' }]] as const

const spent: ReadonlyArray<Step> = [
  ...opened,
  { call: 'StartSession', with: { threadId: coordinator, agentId: 'codex' } },
  said('Are you there?'),
  goesBy,
  said('What are amounts in?'),
  goesBy,
]

const startedByCodex: Step = {
  ...started('Round the amounts', { steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }] }),
  during: true,
}

/** A task's run at its steps, each as its agent starts, works and ends. */
export const steps: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s lead started on its step, at work in its worktree',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      listed,
      { ...started('Round the amounts', { description: 'To the cent.' }), during: true },
      { watch: ['$task.threadId'], during: true },
      works,
      during('GetThread', { threadId: '$task.threadId' }),
      during('GetBoard', { projectId: BOOKS }),
      during('GetHome'),
      during('GetPlaces'),
    ],
  },
  {
    name: 'two tasks where one agent works at once: the second’s lead starts as there is a place for it',
    seed: 'opened',
    turns: { lead: [reading, reading] },
    leftAtWork: true,
    steps: [
      listed,
      { call: 'SetAgentsAtOnce', with: { count: 1 } },
      { ...started('Round the amounts', {}, 'one'), during: true },
      works,
      { ...started('Sort the entries', { repositories: ['reports'] }, 'two'), during: true },
      works,
      during('GetThread', { threadId: '$two.threadId' }),
      during('GetPlaces'),
      { call: 'SetAgentsAtOnce', with: { count: 2 }, during: true },
      works,
      during('GetThread', { threadId: '$two.threadId' }),
      during('GetBoard', { projectId: BOOKS }),
      during('GetPlaces'),
    ],
  },
  {
    name: 'a task whose agent is turned off by the time it starts',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      listed,
      { online: false },
      started('Round the amounts'),
      { call: 'SetAgentOff', with: { agentId: 'claude-code', off: true } },
      { online: true, during: true },
      works,
      during('GetThread', { threadId: '$task.threadId' }),
      during('GetBoard', { projectId: BOOKS }),
    ],
  },
  {
    name: 'a task whose agent is out of usage as it starts: another stands in for its lead',
    seed: 'opened',
    turns: { coordinator: outOfUsage, lead: [reading] },
    leftAtWork: true,
    steps: [...spent, startedByCodex, works, ...looked],
  },
  {
    name: 'a task whose agent is out of usage as it starts, where the project waits: started on it all the same',
    seed: 'opened',
    turns: { coordinator: outOfUsage, lead: [reading] },
    leftAtWork: true,
    steps: [...spent, { call: 'SetUsageLimit', with: { projectId: BOOKS, policy: 'wait' } }, startedByCodex, works, ...looked],
  },
  {
    name: 'two tasks in Local: the first’s lead works there, and the second’s waits for the checkout',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      listed,
      { online: false },
      started('Round the amounts', {}, 'one'),
      { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } },
      { do: 'advance', ms: 1_000 },
      started('Sort the entries'),
      { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } },
      { online: true, during: true },
      works,
      during('GetThread', { threadId: '$one.threadId' }),
      ...looked,
    ],
  },
  {
    name: 'a task whose lead has no agent to start on: the person’s to say',
    seed: 'opened',
    steps: [
      listed,
      { online: false },
      started('Round the amounts'),
      { call: 'SetAgentOff', with: { agentId: 'claude-code', off: true } },
      { call: 'SetAgentOff', with: { agentId: 'codex', off: true } },
      { online: true },
      ...looked,
    ],
  },
]
