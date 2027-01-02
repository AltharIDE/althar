import type { Scenario } from '../src/index'
import { reports } from './finishing'
import { goesBy, type Step, works } from './turns'

const project = '$listed.projects.1.id'

/** A task started on the ledger by the person, its lead at work from then on. */
const started = (title: string, keep: string): Step => ({
  call: 'StartTask',
  with: {
    projectId: project,
    title,
    steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
    repositories: ['ledger'],
  },
  keep,
  during: true,
})

/** Said to a task's lead while one is at work: into its turn, which ends for it, or after it. */
const tells = (kept: string, body: string, disposition: 'after_current' | 'interrupt_and_continue' = 'interrupt_and_continue'): Step => ({
  call: 'Send',
  with: { threadId: `$${kept}.threadId`, body, disposition },
  during: true,
})

/** A turn that changes a file without committing it, looks at what it has twice, as Althar does then, and waits for words. */
const changes = (file: string) => [{ leaves: file }, { run: 'git status' }, { run: 'git status' }, { steered: 'takes' }] as const
const waits = [{ say: 'Going on.' }, { steered: 'takes' }] as const

/** A task the first one's lead started, as one its `start_task` makes is, and renamed, so its card is said with whose it is. */
const child = (title: string, keep: string): ReadonlyArray<Step> => [
  { call: 'CreateTask', with: { projectId: project, title: 'Untitled', repositories: ['ledger'] }, keep },
  { beside: [{ last: 'tasks', set: { parent_task_id: '$one.id' } }] },
  { call: 'RenameTask', with: { taskId: `$${keep}.id`, title } },
]

/** Althar looks at what ended, and its news is a turn of the lead's, which ends. */
const told: ReadonlyArray<Step> = [goesBy, goesBy, goesBy]

/** What a lead hears of the work around its own: another task changing its files, and the end of one it started. */
export const around: ReadonlyArray<Scenario> = [
  {
    name: 'two leads at work that change the same file, each told of the other once, and one that changes another told nothing',
    seed: 'opened',
    turns: { lead: [changes('years.md'), changes('months.md'), changes('months.md')] },
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      started('Name the years', 'three'),
      works,
      started('Name the months', 'one'),
      works,
      started('Spell the months', 'two'),
      works,
      // Leads wait for words already, so what the last one does is waited for in the record.
      { recorded: { last: 'user_inputs', says: { state: 'noted' } }, during: true },
    ],
    compared: ['answers', 'disk', ...['record_events', 'user_inputs', 'thread_items', 'tasks'].map((table) => `database › ${table} `)],
    leftAtWork: true,
  },
  {
    name: 'a lead between turns whose files another changes: told only once it is in a turn again, and by no turn of its own',
    seed: 'opened',
    turns: { lead: [[{ leaves: 'months.md' }, { run: 'git status' }, { say: 'Which of them?' }], changes('months.md'), waits] },
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      started('Name the months', 'one'),
      works,
      started('Spell the months', 'two'),
      works,
      tells('one', 'All of them.', 'after_current'),
      works,
    ],
    leftAtWork: true,
  },
  {
    name: 'a lead told once of each task it started that ended without a change, or that the person stopped',
    seed: 'opened',
    turns: {
      lead: [
        [{ commit: 'ledger.txt', message: 'Split the ledger' }, reports(), { say: 'Two started.' }],
        [{ say: 'Without the days, then.' }],
        [{ say: 'Nor the weeks.' }],
      ],
    },
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { ...started('Split the ledger', 'one'), during: undefined } as Step,
      goesBy,
      ...child('Name the days', 'two'),
      ...child('Name the weeks', 'three'),
      { call: 'AbandonTask', with: { taskId: '$two.id' } },
      ...told,
      // As one whose work went no further is settled.
      { beside: [{ last: 'tasks', set: { state: 'done', settled_at: '2026-12-01T09:00:00.000Z' } }] },
      ...told,
      { call: 'GetThread', with: { threadId: '$one.threadId' } },
    ],
  },
]
