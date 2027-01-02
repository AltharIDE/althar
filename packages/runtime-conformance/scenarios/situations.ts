import type { Scenario } from '../src/index'
import { models } from './pushes'
import { type Step, works } from './turns'

/*
 * What Althar tells a lead of the work around it, each once: that a task it started ended without reaching it, and that another
 * running task changes the files it changes.
 */

const lead = { key: 'implement', agentId: 'codex', model: null, skipped: false } as const
const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n', 'two.ts': 'export {}\n' } } } as const

const during = (step: Step): Step => ({ ...step, during: true }) as Step
const starts = (title: string, keep: string): Step => ({
  call: 'StartTask',
  with: { projectId: '$books.id', title, steps: [lead], repositories: ['ledger'] },
  keep,
  during: true,
})
const open: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]
const child = (title: string) => ({ call: 'start_task', input: { title, repositories: ['ledger'], lead: { agent: 'codex' } } }) as const
const aWhile: Step = { do: 'advance', ms: 30_000 }

/** It stays in its turn: what it is told meanwhile waits on its thread, which the store has once. */
const atWork = { steered: 'takes' } as const

export const situations: ReadonlyArray<Scenario> = [
  {
    name: 'a lead told once of a task it started that the person stopped',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [child('Name the months'), { say: 'One started.' }, atWork],
        [{ say: 'Months it is.' }, atWork],
      ],
    },
    leftAtWork: true,
    steps: [
      ...open,
      models,
      starts('Split the ledger', 'task'),
      during(aWhile),
      during(aWhile),
      during({ call: 'GetBoard', with: { projectId: '$books.id' }, keep: 'board' }),
      during({ call: 'AbandonTask', with: { taskId: '$board.tasks.1.taskId' } }),
      during(aWhile),
      during(aWhile),
      during({ call: 'GetThread', with: { threadId: '$task.threadId' } }),
    ],
  },
  {
    name: 'two leads that change one file, each told once of the other’s work',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [{ leaves: 'one.ts' }, { say: 'Changed it.' }, atWork],
        [{ leaves: 'one.ts' }, { leaves: 'two.ts' }, { run: 'touch rounded.txt' }, { say: 'So did I.' }, atWork],
      ],
    },
    leftAtWork: true,
    steps: [
      ...open,
      starts('Round the amounts', 'task'),
      works,
      starts('Count the amounts', 'other'),
      works,
      works,
      during({ call: 'GetThread', with: { threadId: '$task.threadId' } }),
      during({ call: 'GetThread', with: { threadId: '$other.threadId' } }),
    ],
  },
  {
    name: 'a lead that couldn’t be told of a task it started that the person stopped: it is told once it can be, and only once',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [child('Name the months'), { say: 'One started.' }, atWork],
        [{ say: 'Months it is.' }, atWork],
      ],
    },
    leftAtWork: true,
    steps: [
      ...open,
      models,
      starts('Split the ledger', 'task'),
      during(aWhile),
      during(aWhile),
      during({ call: 'GetBoard', with: { projectId: '$books.id' }, keep: 'board' }),
      during({ beside: [{ refuses: 'INSERT', of: 'user_inputs', when: "NEW.body LIKE 'News from Althar%'" }] }),
      during({ call: 'AbandonTask', with: { taskId: '$board.tasks.1.taskId' } }),
      during(aWhile),
      during({ call: 'GetThread', with: { threadId: '$task.threadId' } }),
      during({ beside: [{ takes: 'user_inputs' }] }),
      during(aWhile),
      during(aWhile),
      during({ call: 'GetThread', with: { threadId: '$task.threadId' } }),
    ],
  },
]
