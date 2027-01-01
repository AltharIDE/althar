import type { Scenario } from '../src/index'
import { goesBy, type Step } from './turns'
import { placedIn } from './workerRuns'

/*
 * A canvas given to a task's lead on a worker: its files go into the task's folder there, beside the workspace's copy.
 */

const BOOKS = '$books.id'
const ledger = { git: 'committed', files: { 'one.ts': 'export {}\n' } } as const
const THREAD = { call: 'GetThread', with: { threadId: '$task.threadId' } } as const
const done = { say: 'Done.' } as const

/** Written in the coordinator's copy, which it then publishes from. */
const drawn = (files: Readonly<Record<string, string>>): Step => ({
  byHand: Object.entries(files).map(([path, text]) => ({
    write: `$worktrees/books/.coordinator/.althar/canvases/flow/${path}`,
    text,
  })),
})

const asks = (body: string): ReadonlyArray<Step> => [
  { call: 'Send', with: { threadId: '$books.coordinatorThreadId', body, disposition: 'after_current' } },
  goesBy,
]

const there = (relativePath: string): Step => ({ call: 'ReadWorkerFile', with: { projectId: BOOKS, taskId: '$task.id', relativePath } })

const turns = {
  coordinator: [
    [{ call: 'canvas_list', input: {} }, done],
    [{ call: 'canvas_publish', input: { name: 'flow', entry: 'flow.md' } }, done],
    [{ call: 'canvas_publish', input: { name: 'flow', note: 'Tighter' } }, done],
  ],
  lead: [
    [{ call: 'canvas_get', input: { name: 'flow' } }, { call: 'canvas_get', input: { name: 'flow' } }, { say: 'It is here.' }],
    // Made on the first version, with a second since: that one is put in its folder, here and there.
    [{ call: 'canvas_publish', input: { name: 'flow' }, refused: true }, { say: 'It is the second.' }],
  ],
} as const

const steps = (repositories: ReadonlyArray<string>, looks: ReadonlyArray<Step>): Scenario['steps'] => [
  // Placed once the canvas is published: the lead's start then reads its task's card with the plan written beside the runtimes.
  ...placedIn(repositories).slice(0, -1),
  ...asks('What is drawn?'),
  drawn({ 'flow.md': '# The flow\n', 'deep/more.md': 'More\n' }),
  ...asks('Publish it.'),
  ...placedIn(repositories).slice(-1),
  { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
  { ...THREAD, until: 'It is here.' },
  { do: 'advance', ms: 60_000 },
  { worker: 'box', does: 'holds' },
  ...looks,
  drawn({ 'flow.md': '# The flow, tighter\n', 'second.md': 'The second\n' }),
  ...asks('Publish it again.'),
  { call: 'Send', with: { threadId: '$task.threadId', body: 'Publish it.', disposition: 'after_current' } },
  { do: 'advance', ms: 60_000, during: true },
  { ...THREAD, until: 'It is the second.' },
  { do: 'advance', ms: 60_000 },
  { worker: 'box', does: 'holds' },
  ...looks,
  { call: 'StopSession', with: { threadId: '$task.threadId' } },
  THREAD,
]

export const workerCanvases: ReadonlyArray<Scenario> = [
  {
    name: 'a canvas a lead on a worker gets, and a later version set down as it publishes, in its folder there too',
    seed: 'opened',
    folders: { books: {}, 'books/ledger': ledger },
    turns,
    steps: steps(['ledger'], [there('.althar/canvases/flow/flow.md')]),
  },
  {
    name: 'a canvas a lead of two repositories on a worker gets, above them in its folder there',
    seed: 'opened',
    folders: { books: {}, 'books/ledger': ledger, 'books/web': ledger },
    turns,
    steps: steps(['ledger', 'web'], []),
  },
]
