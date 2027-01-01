import type { Scenario } from '../src/index'
import { books as plain } from './canvases'
import { goesBy, type Step } from './turns'
import { BOOKS, books as served, withWorker } from './workerRuns'

const THREAD = '$books.coordinatorThreadId'
const LEDGER = '$made.books/ledger'

const open: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]
const says = (body: string): Step => ({ call: 'Send', with: { threadId: THREAD, body, disposition: 'after_current' } })

/** A project whose code has names of parts, and plain ones. */
const named = {
  books: {},
  'books/ledger': {
    git: 'committed',
    files: {
      'src/RefundLedger.ts':
        'export class RefundLedger {\n  idempotency_key = MAX_RETRIES\n  useEffect() { return this.idempotency_key }\n}\nconst a-b = plain\n',
      'src/charges-api.ts': 'export const settleCharge = () => handleCharge()\n',
      'test/RefundLedger.ts': 'export {}\n',
      'notes.md': '# Notes\n',
    },
  },
} as const

const drafts = { call: 'draft_task', input: { title: 'Name the months', repositories: ['ledger'] } } as const
const boards: ReadonlyArray<Step> = [
  { call: 'GetBoard', with: { projectId: '$books.id' } },
  { call: 'GetCoordinator', with: { projectId: '$books.id' } },
]

const NAMES = ['src/RefundLedger.ts', 'RefundLedger.ts', 'charges-api.ts:1', 'notes.md', 'RefundLedger', 'nowhere.ts', '../notes.md', '']

/** The code its words name, and the files of it a window opens: now, and as they were. */
const code: ReadonlyArray<Step> = [
  {
    call: 'FindCode',
    with: {
      threadId: THREAD,
      messages: [{ itemId: '$said.items.2.id', names: NAMES }, { itemId: 'item_missing', names: ['notes.md'] }, { names: ['notes.md'] }],
    },
  },
  ...[{}, { commit: '$first' }, { line: 2 }].map(
    (more) => ({ call: 'ReadCode', with: { threadId: THREAD, path: 'notes.md', ...more } }) as Step,
  ),
  { call: 'ReadCode', with: { threadId: THREAD, path: 'notes.md', image: true }, refused: true },
  { call: 'ReadCode', with: { threadId: THREAD, path: 'nowhere.ts' }, refused: true },
  { call: 'ReadCode', with: { threadId: THREAD, path: '../notes.md' }, refused: true },
]

const board: Step = { call: 'GetBoard', with: { projectId: BOOKS }, keep: 'board', during: true }
/** The plan of the board's task at this place. */
const plan = (call: 'PlacePlan' | 'ChangePlan', at: string, more: Readonly<Record<string, unknown>>) =>
  ({ call, with: { planId: `$board.tasks.${at}.plan.id`, ...more }, during: true }) as Step
const led = (agentId: string) => ({ key: 'implement', agentId, model: null, skipped: false })
const onto = (at: string, workerId: string | null) => plan('PlacePlan', at, { workerId })

/** What a window reads less often, or says of itself. */
export const windows: ReadonlyArray<Scenario> = [
  {
    name: 'the code a coordinator’s words name, what its command printed, and its items one by one',
    seed: 'opened',
    folders: named,
    turns: {
      coordinator: [
        [
          { run: 'git log --oneline', prints: 'a1b2c3d Ledger\n\u001b[32mok\u001b[39m\nno end' },
          { say: 'See `src/RefundLedger.ts`, `charges-api.ts:1` and `notes.md`.' },
        ],
      ],
    },
    steps: [
      ...open,
      { commitAt: LEDGER, keep: 'first' },
      { call: 'SayPresence', with: { threadId: THREAD } },
      says('Where are refunds?'),
      goesBy,
      { call: 'GetCoordinator', with: { projectId: BOOKS }, keep: 'said' },
      { call: 'GetThreadItem', with: { threadId: THREAD, itemId: '$said.items.0.id' } },
      { call: 'GetThreadItem', with: { threadId: THREAD, itemId: '$said.items.1.id' } },
      { call: 'GetThreadItems', with: { threadId: THREAD, itemIds: ['$said.items.2.id', 'item_missing', '$said.items.0.id'] } },
      { call: 'GetThreadItems', with: { threadId: THREAD, itemIds: [] } },
      { call: 'ReadOutput', with: { threadId: THREAD, itemId: '$said.items.1.id' } },
      { call: 'ReadOutput', with: { threadId: THREAD, itemId: '$said.items.0.id' }, refused: true },
      ...code,
      { call: 'ReadCode', with: { threadId: THREAD, path: 'src/RefundLedger.ts', line: 400 } },
      {
        byHand: [
          { write: `${LEDGER}/notes.md`, text: '# Notes\n\nRefunds are in cents.\n' },
          { git: ['mv', 'src/RefundLedger.ts', 'src/Refunds.ts'], at: LEDGER },
          { git: ['add', '.'], at: LEDGER },
          { git: ['commit', '-qm', 'Refunds'], at: LEDGER },
        ],
      },
      goesBy,
      ...code,
      // It has another name now; as it was, it is there.
      { call: 'ReadCode', with: { threadId: THREAD, path: 'src/RefundLedger.ts' }, refused: true },
      { call: 'ReadCode', with: { threadId: THREAD, path: 'src/RefundLedger.ts', commit: '$first' } },
      { call: 'GetVocabulary', with: { projectId: BOOKS } },
      { call: 'SayPresence', with: { projectId: BOOKS } },
      { call: 'SayPresence', with: {} },
    ],
  },
  {
    name: 'a project whose task works Local, removed and brought back: the checkout is the person’s again, and the task is as it was',
    seed: 'opened',
    folders: plain,
    steps: [
      ...open,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger'] }, keep: 'task' },
      { call: 'MoveTask', with: { taskId: '$task.id', to: 'checkout' } },
      { call: 'GetRepositories', with: { projectId: BOOKS } },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'RemoveProject', with: { projectId: BOOKS } },
      { call: 'ListProjects' },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'again' },
      { call: 'OpenProject', with: { grant: '$again.grant' }, keep: 'back' },
      { call: 'GetBoard', with: { projectId: '$back.id' } },
      { call: 'GetRepositories', with: { projectId: '$back.id' } },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetCoordinator', with: { projectId: '$back.id' } },
    ],
  },
  {
    name: 'a project that is a folder inside its repository: its words are that folder’s, and a repository nested in its task’s worktree isn’t its work',
    seed: 'opened',
    folders: {
      mono: {
        git: 'committed',
        files: {
          'packages/refunds/ledger.ts': 'export const settleRefundLedger = (refundBatch: number) => refundBatch\n',
          'packages/refunds/blob.ts': 'ex\u0000makeBlob',
          'packages/charges/charge.ts': 'export const captureChargeIntent = () => 1\n',
        },
      },
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.mono/packages/refunds' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      { call: 'GetRepositories', with: { projectId: BOOKS }, keep: 'all' },
      { call: 'GetVocabulary', with: { projectId: BOOKS } },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it' }, keep: 'task' },
      { call: 'PlaceInTask', with: { taskId: '$task.id' }, keep: 'place' },
      {
        byHand: [
          { write: '$worktrees/refunds/round-it/mono/packages/refunds/more.ts', text: 'export {}\n' },
          { write: '$worktrees/refunds/round-it/mono/packages/charges/more.ts', text: 'export {}\n' },
          { write: '$worktrees/refunds/round-it/mono/vendor/theirs/one.ts', text: 'export {}\n' },
          { git: ['init', '-q'], at: '$worktrees/refunds/round-it/mono/vendor/theirs' },
        ],
      },
      { call: 'GetThread', with: { threadId: '$task.threadId', fresh: true } },
      { call: 'GetFileDiff', with: { taskId: '$task.id', path: 'packages/refunds/more.ts', untouched: false }, either: true },
      { call: 'GetFileDiff', with: { taskId: '$task.id', path: 'vendor/theirs/one.ts', untouched: false }, either: true },
      { call: 'GetSearchFiles', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'plans that count down, each put on a worker, off it, and on it again as it changes, and started there as their time comes',
    seed: 'opened',
    // When a card is read again beside what else goes on is a matter of time: each is compared as it is asked for.
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: served,
    turns: {
      coordinator: [
        [
          ...['Round it', 'Count it'].flatMap((title) => [
            { call: 'draft_task', input: { title, repositories: ['ledger'] } },
            { call: 'propose_plan', input: { task: title.toLowerCase().replace(' ', '-'), lead: { agent: 'codex' } } },
          ]),
          { say: 'Both are planned.' },
        ],
      ],
      lead: [[{ say: 'Rounding.' }, { steered: 'takes' }], [{ say: 'Counting.' }]],
    },
    leftAtWork: true,
    steps: [
      ...withWorker(),
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: '$added.workerId', count: 1 } },
      says('Plan both.'),
      { do: 'advance', ms: 5_000, during: true },
      board,
      onto('0', null),
      onto('0', '$added.workerId'),
      onto('0', 'auto'),
      onto('0', '$added.workerId'),
      onto('1', '$added.workerId'),
      // One it can't work on: held, until it can again.
      plan('ChangePlan', '1', { steps: [led('claude-code')] }),
      board,
      plan('ChangePlan', '1', { steps: [led('codex')] }),
      board,
      { call: 'StartPlan', with: { planId: '$board.tasks.1.plan.id', workerId: '$added.workerId' }, during: true },
      board,
      { do: 'advance', ms: 30_000, during: true },
      board,
      ...['0', '1'].map((at) => ({ call: 'GetThread', with: { threadId: `$board.tasks.${at}.threadId` }, during: true }) as Step),
      { call: 'GetWorkers', during: true },
    ],
  },
  {
    name: 'a task drafted whose plan never comes: drafting while the turn that made it goes on, and the person’s once it was stopped and its moment is over',
    seed: 'opened',
    folders: plain,
    turns: {
      coordinator: [[drafts, { say: 'Drafted.' }, { steered: 'takes' }]],
    },
    steps: [
      ...open,
      { watch: [THREAD] },
      says('Draft the months.'),
      { do: 'advance', ms: 60_000, during: true },
      { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
      { call: 'Interrupt', with: { threadId: THREAD } },
      goesBy,
      ...boards,
      { do: 'advance', ms: 5 * 60_000 },
      ...boards,
    ],
  },
  {
    name: 'a task drafted with no plan as Althar crashes, which the next launch says is the person’s as its moment is over',
    seed: 'opened',
    folders: plain,
    turns: { coordinator: [[drafts, { say: 'Drafted.' }], [{ say: 'I have no plan for it yet.' }]] },
    steps: [
      ...open,
      { watch: [THREAD] },
      says('Draft the months.'),
      goesBy,
      { relaunch: 'crash' },
      { watch: [THREAD] },
      ...boards,
      { do: 'advance', ms: 5 * 60_000 },
      ...boards,
    ],
  },
  {
    name: 'a repository given a remote while Althar was closed, which the next launch records unasked',
    seed: 'opened',
    folders: plain,
    steps: [
      ...open,
      { byHand: [{ git: ['remote', 'add', 'origin', 'https://git.example.test/kestrel/ledger.git'], at: LEDGER }] },
      { relaunch: 'quit' },
      goesBy,
      { call: 'GetCoordinator', with: { projectId: '$books.id' } },
    ],
  },
]
