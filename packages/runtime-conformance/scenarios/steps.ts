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

/** And moved to a worktree. */
const inWorktree: Step = { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'worktree' } }

/** A project of the scenario's own, for what the person does in its repository. */
const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const
const made: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]
const inBooks = (title: string, keep = 'task'): Step => ({
  call: 'StartTask',
  with: { projectId: '$books.id', title, steps: [lead], repositories: ['ledger'] },
  keep,
})
/** What is compared where a task starts beside what its start changes on the others' cards, told and logged in either order. */
const besideEachOther = [
  'answers',
  'agents',
  ...[
    'board_card_views',
    'events',
    'folders',
    'mutation_receipts',
    'node_attempts',
    'provider_sessions',
    'runs',
    'settings',
    'tasks',
    'thread_items',
    'threads',
    'turn_deliveries',
    'user_inputs',
  ].map((table) => `database › ${table} `),
]
const boardOf: Step = { call: 'GetBoard', with: { projectId: '$books.id' }, during: true }

/** A turn that waits for words in it, so its agent is at work until the scenario ends or says something. */
const reading = [{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }] as const

/** What the person says to the task. */
const tells = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$task.threadId', body, disposition: 'after_current' },
  during: true,
})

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
    name: 'words said to a task before its lead starts: it has them once, with its brief',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      listed,
      { online: false },
      started('Round the amounts'),
      tells('Keep the cents.'),
      tells('And the tax.'),
      thread('task'),
      { online: true, during: true },
      works,
      tells('Not the fees.'),
      ...looked,
    ],
  },
  {
    name: 'a task kept for later, written to: it is back, and its lead reads it',
    seed: 'opened',
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      listed,
      under('Round the amounts'),
      works,
      { call: 'KeepTaskForLater', with: { taskId: '$task.id' }, during: true },
      tells('Not the fees.'),
      ...looked,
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
    name: 'three tasks where memory is short and one agent works at once: what it holds back of the others says why, and one is started anyway',
    seed: 'opened',
    pressure: 'memory',
    recordInAnyOrder: true,
    compared: besideEachOther,
    turns: { lead: [reading, reading] },
    leftAtWork: true,
    steps: [
      listed,
      { call: 'SetAgentsAtOnce', with: { count: 2 } },
      under('Round the amounts', { keep: 'one' }),
      // An agent at work, the computer is asked how hard it works.
      works,
      { call: 'GetPlaces', during: true, until: '"why":"memory"' },
      under('Sort the entries', { keep: 'two', in: 'reports' }),
      under('Name the months', { keep: 'three' }),
      works,
      thread('two'),
      thread('three'),
      { ...board, until: '"held":"memory"' },
      places,
      { call: 'StartAnyway', with: { taskId: '$two.id' }, during: true },
      works,
      thread('two'),
      board,
      home,
      places,
      { call: 'StartAnyway', with: { taskId: '$two.id' }, during: true },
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
    name: 'a task in Local over what the person has not committed there: they are asked, and move it to a worktree',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...made,
      {
        byHand: [
          { write: '$made.books/ledger/one.ts', text: 'mine\n' },
          { write: '$made.books/ledger/notes/two.txt', text: 'mine\n' },
        ],
      },
      { online: false },
      inBooks('Round the amounts'),
      inLocal,
      { online: true },
      thread('task'),
      { online: false },
      inWorktree,
      { do: 'advance', ms: 5_000 },
      thread('task'),
      { online: true, during: true },
      works,
      thread('task'),
      boardOf,
    ],
  },
  {
    name: 'a task that took its checkout and is moved to a worktree while it waits to start: the checkout goes back',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [
      ...made,
      // The first has the checkout, and no agent to start on.
      { online: false },
      inBooks('Round the amounts', 'one'),
      inLocal,
      { call: 'SetAgentOff', with: { agentId: 'claude-code', off: true } },
      { call: 'SetAgentOff', with: { agentId: 'codex', off: true } },
      { online: true },
      { call: 'SetAgentOff', with: { agentId: 'claude-code', off: false } },
      { online: false },
      inBooks('Sort the entries'),
      inLocal,
      { online: true },
      thread('task'),
      // Its place given back as it waits for the checkout, it has that once the first moves out, and waits for a place again.
      { online: false },
      { call: 'MoveTask', with: { taskId: '$one.id', to: 'worktree' } },
      { do: 'advance', ms: 5_000 },
      thread('task'),
      { byHand: [{ write: '$made.books/ledger/one.ts', text: 'mine\n' }] },
      inWorktree,
      { do: 'advance', ms: 5_000 },
      thread('task'),
      { byHand: [{ git: ['checkout', '-q', '--', 'one.ts'], at: '$made.books/ledger' }] },
      { do: 'advance', ms: 5_000 },
      thread('task'),
      { online: true, during: true },
      works,
      thread('task'),
      boardOf,
    ],
  },
  {
    name: 'two tasks whose folder this computer won’t make as they start: the person is told why once',
    seed: 'opened',
    folders: MADE,
    steps: [
      ...made,
      { call: 'SetAgentsAtOnce', with: { count: 1 } },
      { online: false },
      inBooks('Round the amounts', 'one'),
      inLocal,
      inWorktree,
      { do: 'advance', ms: 1_000 },
      inBooks('Sort the entries'),
      inLocal,
      inWorktree,
      { byHand: [{ erase: '$worktrees/books' }, { write: '$worktrees/books', text: 'in the way\n' }] },
      // The first is asked about, and the second waits on what is found of it.
      { online: true },
      thread('one'),
      thread('task'),
      boardOf,
      home,
      places,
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
