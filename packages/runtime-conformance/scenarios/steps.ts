import type { Scenario } from '../src/index'
import { coordinator, goesBy, opened, said, works, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

const codex = { key: 'implement', agentId: 'codex', model: null, skipped: false } as const

const BOOKS = '$listed.projects.1.id'

const listed: Step = { call: 'ListProjects', keep: 'listed' }

/** A task started, kept under a name. */
interface Started {
  readonly keep?: string
  readonly by?: typeof lead | typeof codex
  readonly in?: string
}

const started = (title: string, given: Started = {}): Step => ({
  call: 'StartTask',
  with: { projectId: BOOKS, title, steps: [given.by ?? lead], repositories: [given.in ?? 'ledger'] },
  keep: given.keep ?? 'task',
})

/** As `started`, its lead at work from then on. */
const under = (title: string, given: Started = {}): Step => ({
  call: 'StartTask',
  with: { projectId: BOOKS, title, steps: [given.by ?? lead], repositories: [given.in ?? 'ledger'], description: 'As the ledger does it.' },
  keep: given.keep ?? 'task',
  during: true,
})

/** The plan made last, in Local. */
const inLocal: Step = { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } }

/** A turn that waits for words in it, so its agent is at work until the scenario ends or says something. */
const reading = [{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }] as const

const thread = (kept: string): Step => ({ call: 'GetThread', with: { threadId: `$${kept}.threadId` }, during: true })
const board: Step = { call: 'GetBoard', with: { projectId: BOOKS }, during: true }
const home: Step = { call: 'GetHome', during: true }
const places: Step = { call: 'GetPlaces', during: true }

/** The task, its thread and what is at work. */
const looked: ReadonlyArray<Step> = [thread('task'), board, home, places]

/** Where search says it stands. */
const searched: ReadonlyArray<Step> = [
  { call: 'SearchTasks', with: { text: 'round amounts' }, during: true },
  { call: 'GetSearchDocuments', with: { search: { text: 'round amounts', kinds: ['task'] } }, during: true },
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

/** A task's run at its steps, each as its agent starts, works and ends. */
export const steps: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s lead started on its step, at work in its worktree',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [listed, under('Round the amounts'), { watch: ['$task.threadId'], during: true }, works, ...looked, ...searched],
  },
  {
    name: 'two tasks where one agent works at once: the second’s lead starts as there is a place for it',
    seed: 'opened',
    turns: { lead: [reading, reading] },
    leftAtWork: true,
    steps: [
      listed,
      { call: 'SetAgentsAtOnce', with: { count: 1 } },
      under('Round the amounts', { keep: 'one' }),
      works,
      under('Sort the entries', { keep: 'two', in: 'reports' }),
      works,
      thread('two'),
      places,
      { call: 'SetAgentsAtOnce', with: { count: 2 }, during: true },
      works,
      thread('two'),
      board,
      places,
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
      thread('task'),
      board,
    ],
  },
  {
    name: 'a task whose agent is out of usage as it starts: another stands in for its lead',
    seed: 'opened',
    turns: { coordinator: outOfUsage, lead: [reading] },
    leftAtWork: true,
    steps: [...spent, under('Round the amounts', { by: codex }), works, ...looked],
  },
  {
    name: 'a task whose agent is out of usage as it starts, where the project waits: started on it all the same',
    seed: 'opened',
    turns: { coordinator: outOfUsage, lead: [reading] },
    leftAtWork: true,
    steps: [
      ...spent,
      { call: 'SetUsageLimit', with: { projectId: BOOKS, policy: 'wait' } },
      under('Round the amounts', { by: codex }),
      works,
      ...looked,
    ],
  },
  {
    name: 'two tasks in Local: the first’s lead works there, and the second’s waits for the checkout',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      listed,
      { online: false },
      started('Round the amounts', { keep: 'one' }),
      inLocal,
      { do: 'advance', ms: 1_000 },
      started('Sort the entries'),
      inLocal,
      { online: true, during: true },
      works,
      thread('one'),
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
