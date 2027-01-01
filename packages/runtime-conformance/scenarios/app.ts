import type { Scenario } from '../src/index'
import type { Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** A project of the scenario's own, with a repository. */
const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const

const project: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]

/** What it told the app since the step before, once the record's last changes were read. */
const told: ReadonlyArray<Step> = [
  { do: 'advance', ms: 1_000, during: true },
  { app: 'told', during: true },
]

const task = (title: string, keep: string): Step => ({
  call: 'StartTask',
  with: { projectId: '$books.id', title, steps: [lead], repositories: ['ledger'] },
  keep,
  during: true,
})

/** What the app's main process asks of its runtime for itself, and what the runtime tells it unasked. */
export const app: ReadonlyArray<Scenario> = [
  {
    name: 'the app asks what a report needs, what its store names, and for the person’s own servers and skills',
    seed: 'waiting',
    folders: MADE,
    steps: [
      { app: { type: 'work' } },
      { app: { type: 'names' } },
      { app: { type: 'facts', threadId: null } },
      { app: { type: 'facts', threadId: 'thr_missing' } },
      { app: { type: 'own-servers' } },
      { app: { type: 'own-skills' } },
      { app: { type: 'settled-among', owners: [] } },
      { app: { type: 'settled-among', owners: ['task_00000000000000000000000000000000', 'thr_x', '../task_x'] } },
    ],
  },
  {
    name: 'the app is told of a project made, and of tasks as they start, end and are over, with what Quit would stop',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }]] },
    leftAtWork: true,
    steps: [
      ...project,
      ...told,
      { app: { type: 'work' }, during: true },
      task('Round the amounts', 'task'),
      ...told,
      { app: { type: 'work' }, during: true },
      { app: { type: 'facts', threadId: '$task.threadId' }, during: true },
      { app: { type: 'settled-among', owners: ['$task.id', '$books.id'] }, during: true },
      { call: 'AbandonTask', with: { taskId: '$task.id' }, during: true },
      ...told,
      { app: { type: 'settled-among', owners: ['$task.id', '$books.id'] }, during: true },
      { app: { type: 'work' }, during: true },
    ],
  },
  {
    name: 'the app is told of a task with no plan as the person starts it by writing to its lead, once, and not of one only opened',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading the ledger.' }], [{ say: 'Each is a cent.' }], [{ say: 'It holds.' }]] },
    steps: [
      ...project,
      { call: 'CreateTask', with: { projectId: '$books.id', title: 'Round the amounts', repositories: ['ledger'] }, keep: 'task' },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' } },
      ...told,
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Round each to a cent.', disposition: 'after_current' } },
      ...told,
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Does it hold?', disposition: 'after_current' } },
      ...told,
    ],
  },
]
