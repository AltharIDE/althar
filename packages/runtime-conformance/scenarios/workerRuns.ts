import type { Scenario } from '../src/index'

/*
 * What the person does with a task that works on a worker, with no agent: a run and a terminal in the task's folder there, opened there
 * for it as the task's lead's start would open it, its setup and all; its files read there; and its work brought back and pushed.
 */

export const BOOKS = '$books.id'
const AT = '2026-11-30T09:00:00.000Z'
const GO = 'until [ -e go ]; do sleep 0.05; done\n'
export const books = {
  books: {},
  'books/ledger': {
    git: 'committed',
    files: {
      Procfile: 'web: sh serve.sh\n',
      '.gitignore': 'go\n',
      // It serves one page there, where only its worker reaches it.
      'serve.sh': `echo "ready on http://0.0.0.0:4124/"\n${GO}echo "told to end"\nexit 3\n`,
    },
  },
} as const

/** What answers there, on a port the worker's computer gives it: a page, two that send elsewhere, and, asked for no page, what it heard said back. */
const SERVES = `const server = require('node:net').createServer((socket) => {
  const at = 'http://127.0.0.1:' + server.address().port
  const sends = (head, body = '') => socket.end(['HTTP/1.1 ' + head, 'content-length: ' + body.length, '', body].join('\\r\\n'))
  socket.on('error', () => {})
  socket.on('data', (data) => {
    const said = String(data)
    if (said.startsWith('GET /moved ')) sends('302 Found\\r\\nlocation: ' + at + '/there?page=2#end')
    else if (said.startsWith('GET /away ')) sends('302 Found\\r\\nlocation: https://away.invalid/')
    else if (said.startsWith('GET ')) sends('200 OK\\r\\ncontent-type: text/html', '<p>Books</p>')
    else if (said.startsWith('HEAD ')) sends('204 No Content')
    else socket.write('heard ' + said)
  })
})
server.listen(0, '127.0.0.1', () => console.log('ready on http://127.0.0.1:' + server.address().port + '/'))
`
const serving = {
  books: {},
  'books/ledger': { git: 'committed', files: { Procfile: 'web: node serve.cjs\n', 'serve.cjs': SERVES } },
} as const
const page = (path: string, method: 'GET' | 'HEAD' = 'GET') =>
  ({ call: 'ReadLaunchPreview', with: { projectId: '$books.id', id: '$run.id', path, method } }) as const
const sent = (words: string) => Buffer.from(words).toString('base64')
const writes = (data: string) => ({ call: 'WriteLaunchPreviewSocket', with: { socket: '$socket', data } }) as const

/** A task placed on the worker, as an accepted plan places it. */
const placed = (
  digit: string,
  taskId: '$task.id' | '$other.id',
  parameters: Readonly<Record<string, unknown>> = { steps: [], here: true, workerId: '$added.workerId' },
) =>
  ({
    into: 'task_plans',
    row: {
      id: `plan_${digit.repeat(32)}`,
      project_id: BOOKS,
      task_id: taskId,
      workflow_version_id: `wver_${'5'.repeat(32)}`,
      parameters: { reason: null, end: null, ...parameters },
      proposed_by_actor_id: { lastOf: 'actors' },
      state: 'accepted',
      proposed_at: AT,
      decided_at: AT,
    },
  }) as const

/** The books' project, and a worker that works on it, its agents and the models each has there as said: codex alone, on any, unless. */
export const withWorker = (runs: true | Readonly<Record<string, ReadonlyArray<string>>> = true): Scenario['steps'] => [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, keep: 'added' },
  { worker: 'box', does: { granted: '$added' } },
  { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: [BOOKS] } },
  { worker: 'box', does: { connects: {}, works: runs } },
]

/** A task placed on it, or as its plan says, in the ledger unless. */
export const placedAs = (
  parameters?: Readonly<Record<string, unknown>>,
  repositories: ReadonlyArray<string> = ['ledger'],
): Scenario['steps'] => [
  { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories }, keep: 'task' },
  {
    beside: [
      { into: 'workflow_definitions', row: { id: `wdef_${'5'.repeat(32)}`, name: 'by hand', created_at: AT } },
      {
        into: 'workflow_versions',
        row: {
          id: `wver_${'5'.repeat(32)}`,
          definition_id: `wdef_${'5'.repeat(32)}`,
          version: 1,
          content_hash: '5'.repeat(64),
          definition: {},
          created_at: AT,
        },
      },
      placed('5', '$task.id', parameters),
    ],
  },
]

/** The books' project with a task in these repositories placed on a worker that does the work, as an accepted plan places it. */
export const placedIn = (repositories: ReadonlyArray<string>): Scenario['steps'] => [...withWorker(), ...placedAs(undefined, repositories)]

/** With the task in the one repository. */
export const onWorker = placedIn(['ledger'])

export const LAUNCHES = { call: 'ListLaunches', with: { projectId: BOOKS } } as const
export const THREAD = { call: 'GetThread', with: { threadId: '$task.threadId' } } as const
export const RUN = { projectId: BOOKS, taskId: '$task.id', threadId: '$task.threadId' } as const
const FIRST = 'term_first001'
const TASK = { projectId: BOOKS, taskId: '$task.id' } as const
const PIECE = { call: 'ReadFilePiece', with: { threadId: '$task.threadId', path: 'amount.txt', offset: 0, length: 100 } } as const
const PLAN = '$last.plan'
export const leads = (agentId: 'codex' | 'claude-code', model: string | null = null) =>
  ({ key: 'implement', agentId, model, skipped: false }) as const
/** A task of the books started on the worker by its plan. */
const startsThere = (agentId: 'codex' | 'claude-code', more: Readonly<Record<string, unknown>> = {}, model: string | null = null) =>
  ({
    call: 'StartTask',
    with: {
      projectId: BOOKS,
      title: 'Round it',
      steps: [leads(agentId, model)],
      repositories: ['ledger'],
      workerId: '$added.workerId',
      ...more,
    },
  }) as const
/** As `startsThere`, its lead at work from then on. */
export const startedThere = (agentId: 'codex' | 'claude-code') => ({ ...startsThere(agentId), keep: 'task', during: true }) as const
/** The same on this computer. */
export const startsHere = {
  call: 'StartTask',
  with: { projectId: BOOKS, title: 'Round it', steps: [leads('codex')], repositories: ['ledger'] },
  keep: 'task',
} as const
/** Time goes by a few seconds at a time, so what each end leads to is under way before the next. */
export const goesOn = Array.from({ length: 6 }, () => ({ do: 'advance', ms: 5_000, during: true }) as const)
export const lookedAt = [
  { ...THREAD, during: true },
  { call: 'GetBoard', with: { projectId: BOOKS }, during: true },
  { call: 'GetHome', during: true },
] as const
const WORKTREE = '$worktrees/books/round-it/ledger'

export const workerRuns: ReadonlyArray<Scenario> = [
  {
    name: 'a task on a worker run there, stopped, and run again to its end',
    seed: 'opened',
    folders: books,
    steps: [
      ...onWorker,
      { call: 'RunProject', with: RUN, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { ...LAUNCHES, until: 'althar-preview' },
      { worker: 'box', does: 'holds' },
      THREAD,
      { call: 'GetWorkers' },
      { call: 'ReadLaunchPreview', with: { projectId: BOOKS, id: '$run.id', path: '/', method: 'GET' }, refused: true },
      { call: 'RunProject', with: RUN },
      { call: 'StopLaunch', with: { id: '$run.id' } },
      LAUNCHES,
      THREAD,
      { call: 'RunProject', with: RUN, keep: 'again' },
      { ...LAUNCHES, until: 'althar-preview' },
      // Its folder there goes on through a dropped connection, and so does what runs in it.
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      { worker: 'box', does: { connects: {}, works: true } },
      LAUNCHES,
      { call: 'StopLaunch', with: { id: '$again.id' } },
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      { call: 'RunProject', with: { ...RUN, threadId: null }, refused: true },
      THREAD,
    ],
  },
  {
    name: 'what a run on a worker serves there: its pages read, and a connection to it written to, closed, and let go of where nobody reads it',
    seed: 'opened',
    folders: serving,
    steps: [
      ...onWorker,
      { call: 'RunProject', with: RUN, keep: 'run' },
      { ...LAUNCHES, until: 'althar-preview' },
      page('/'),
      page('/', 'HEAD'),
      page('/moved'),
      // Never followed off the run's own address, nor asked for anything but a path of it.
      { ...page('/away'), refused: true },
      { ...page('//away.invalid/'), refused: true },
      { call: 'OpenLaunchPreviewSocket', with: { projectId: BOOKS, id: '$run.id' }, keep: 'socket' },
      writes(sent('hello')),
      // Its client's alone: neither another connection of the person's reads it (a stream has one of its own here), nor another client.
      { call: 'ReadLaunchPreviewSocket', with: { socket: '$socket' }, refused: true },
      { ...writes(sent('hello')), as: 'device', refused: true },
      // Only what is whole goes.
      { ...writes('aGVsbG8'), refused: true },
      writes(sent('hello')),
      { call: 'CloseLaunchPreviewSocket', with: { socket: '$socket' } },
      { ...writes(sent('hello')), refused: true },
      // One nobody reads is let go of a few seconds on.
      { call: 'OpenLaunchPreviewSocket', with: { projectId: BOOKS, id: '$run.id' }, keep: 'unread' },
      { do: 'advance', ms: 4_000 },
      { ...writes(sent('hello')), with: { socket: '$unread', data: sent('hello') } },
      { do: 'advance', ms: 1_000 },
      { ...writes(sent('hello')), with: { socket: '$unread', data: sent('hello') }, refused: true },
      { call: 'StopLaunch', with: { id: '$run.id' } },
      { ...page('/'), refused: true },
      { call: 'OpenLaunchPreviewSocket', with: { projectId: BOOKS, id: '$run.id' }, refused: true },
    ],
  },
  {
    name: 'a worker that started again with work nobody had brought back, which the task finds there as it runs again',
    seed: 'opened',
    folders: books,
    steps: [
      ...onWorker,
      { call: 'RunProject', with: RUN, keep: 'run' },
      { ...LAUNCHES, until: 'althar-preview' },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      // What ran there is gone with it; its folder isn't.
      { worker: 'box', does: 'restarts' },
      { call: 'GetWorkers', until: '"connected":false' },
      { worker: 'box', does: { connects: {}, works: true } },
      { call: 'GetWorkers', until: '"connected":true' },
      LAUNCHES,
      THREAD,
      { call: 'RunProject', with: RUN, keep: 'again' },
      { ...LAUNCHES, until: 'althar-preview' },
      { worker: 'box', does: 'holds' },
      THREAD,
      { call: 'PushFromWorker', with: { taskId: '$task.id' } },
      THREAD,
      { call: 'StopLaunch', with: { id: '$again.id' } },
    ],
  },
  {
    name: 'a task’s folder on a worker set up as its repository says, whose run ends while the worker is away',
    seed: 'opened',
    // When its worker's end of it is heard, and so the step it is heard in, is a matter of time.
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    steps: [
      ...onWorker,
      { call: 'GetRepositories', with: { projectId: BOOKS }, keep: 'listed' },
      {
        call: 'SetRepository',
        with: {
          projectId: BOOKS,
          repositoryId: '$listed.0.id',
          setup: { copy: [], commands: ['echo up'], teardown: ['echo down'] },
        },
      },
      { call: 'RunProject', with: RUN, keep: 'run' },
      { ...LAUNCHES, until: 'althar-preview' },
      THREAD,
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      { worker: 'box', does: { commits: { go: '', 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      { worker: 'box', does: { connects: {}, works: true } },
      // Told to end while nobody heard: how it ended is said as its worker is back.
      { ...LAUNCHES, until: '"code":3' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'told to end' },
      THREAD,
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      THREAD,
    ],
  },
  {
    name: 'a terminal in a task’s folder on its worker',
    seed: 'opened',
    folders: books,
    steps: [
      ...onWorker,
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: '$task.id', cols: 90, rows: 30 } },
      // Its prompt, which ends in a space whoever runs it.
      { call: 'AttachTerminal', with: { id: FIRST }, until: ' ' },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'stty size; ls; echo d""one\r' } },
      { call: 'AttachTerminal', with: { id: FIRST }, until: 'done' },
      { call: 'ListTerminals', with: { projectId: BOOKS }, until: '"title":"sh"' },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'exit 3\r' } },
      { call: 'AttachTerminal', with: { id: FIRST } },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'CloseTerminal', with: { id: FIRST } },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
    ],
  },
  {
    name: 'a task’s work on its worker read, brought back, copied for another device, and its branch pushed',
    seed: 'opened',
    folders: { ...books, kestrel: { git: 'started' } },
    steps: [
      ...onWorker,
      { byHand: [{ git: ['remote', 'add', 'origin', '$made.kestrel'], at: '$made.books/ledger' }] },
      { call: 'RunProject', with: RUN, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      { call: 'ReadWorkerFile', with: { ...TASK, relativePath: 'amount.txt' } },
      { call: 'ReadWorkerFile', with: { ...TASK, relativePath: 'nowhere.txt' }, refused: true },
      { call: 'ReadWorkerFile', with: { ...TASK, relativePath: '../amount.txt' }, refused: true },
      { call: 'ReadWorkerFile', with: { ...TASK, folderId: `ws_${'9'.repeat(32)}`, relativePath: 'amount.txt' }, refused: true },
      PIECE,
      { call: 'ReadFilePiece', with: { threadId: '$task.threadId', path: 'nowhere.txt', offset: 0, length: 100 }, refused: true },
      // The copy here has nothing of it until it is asked for.
      { call: 'PrepareWorkerSnapshot', with: { ...TASK, source: 'home_copy' }, keep: 'before' },
      { call: 'PushFromWorker', with: { taskId: '$task.id' } },
      THREAD,
      { commitAt: WORKTREE, keep: 'head' },
      { call: 'PushFromWorker', with: { taskId: '$task.id' } },
      { call: 'PrepareWorkerSnapshot', with: { ...TASK, source: 'worker' }, keep: 'copy' },
      { call: 'PrepareWorkerSnapshot', with: { ...TASK, source: 'worker' }, refused: true },
      { call: 'ReadWorkerSnapshotChunk', with: { id: '$copy.id', folderId: '$copy.repositories.0.folderId', offset: 0 } },
      {
        call: 'ReadWorkerSnapshotChunk',
        with: { id: '$copy.id', folderId: '$copy.repositories.0.folderId', offset: 99_999_999 },
        refused: true,
      },
      { call: 'ReleaseWorkerSnapshot', with: { id: '$copy.id' } },
      { call: 'ReadWorkerSnapshotChunk', with: { id: '$copy.id', folderId: '$copy.repositories.0.folderId', offset: 0 }, refused: true },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'ledger', head: '$head' }] } },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded twice\n' }, words: 'Round each amount twice' } },
      { call: 'StopLaunch', with: { id: '$run.id' } },
      // Nothing of the task open there, what is read is the copy here, which is all of its work.
      { call: 'ReadWorkerFile', with: { ...TASK, relativePath: 'amount.txt' } },
      { call: 'ReadWorkerFile', with: { ...TASK, relativePath: 'nowhere.txt' }, refused: true },
      PIECE,
      THREAD,
    ],
  },
  {
    name: 'a task on a worker that can’t work Local, abandoned while its worker is away, and its folder here removed',
    seed: 'opened',
    folders: books,
    steps: [
      ...onWorker,
      { call: 'MoveTask', with: { taskId: '$task.id', to: 'checkout' }, refused: true },
      { call: 'RunProject', with: RUN, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { worker: 'box', does: { commits: { 'amount.txt': 'rounded\n' }, words: 'Round each amount' } },
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      { call: 'GetTaskFolders' },
      { call: 'RemoveTaskFolder', with: { taskId: '$task.id', seen: null } },
      THREAD,
    ],
  },
  {
    name: 'a task’s lead on its worker, which commits there, calls Althar’s tools from there, and is said to again',
    seed: 'opened',
    folders: books,
    turns: {
      lead: [
        [
          { commit: 'amount.txt', message: 'Round each amount' },
          { call: 'read_errands', input: {} },
          { call: 'record_setup', input: { commands: ['echo ready'], copy: ['.env'] } },
          { say: 'Each amount is rounded.' },
        ],
        [{ say: 'It is.' }],
      ],
    },
    steps: [
      ...onWorker,
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { ...THREAD, until: 'Each amount is rounded.' },
      { do: 'advance', ms: 60_000 },
      { worker: 'box', does: 'holds' },
      { call: 'GetWorkers' },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Is it?', disposition: 'after_current' } },
      { do: 'advance', ms: 60_000, during: true },
      { ...THREAD, until: 'It is.' },
      { do: 'advance', ms: 60_000 },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
      THREAD,
      { call: 'GetWorkers' },
    ],
  },
  {
    name: 'a lead that waits for its worker to connect, stopped as it waits, and started once it is back, and quit on',
    seed: 'opened',
    // The TypeScript settles with the start still behind the answer, so when the feed says of it is a matter of time.
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }]] },
    steps: [
      ...onWorker,
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { do: 'advance', ms: 4_000, during: true },
      { ...THREAD, until: 'to connect again', during: true },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
      { ...THREAD, until: 'Stopped while it waited' },
      { worker: 'box', does: { connects: {}, works: true } },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { ...THREAD, until: 'Rounding.' },
      { do: 'advance', ms: 60_000 },
      THREAD,
    ],
  },
  {
    name: 'a lead whose worker runs as many tasks as it may, which waits its turn, stopped, and again until one is done',
    seed: 'opened',
    // When a card is read again beside what else goes on is a matter of time: each is compared as it is asked for.
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }, { steered: 'takes' }], [{ say: 'Counting.' }]] },
    steps: [
      ...onWorker,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Count it', repositories: ['ledger'] }, keep: 'other' },
      { beside: [placed('6', '$other.id')] },
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: '$added.workerId', count: 1 } },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' }, during: true },
      { ...THREAD, until: 'Rounding.', during: true },
      { call: 'StartSession', with: { threadId: '$other.threadId', agentId: 'codex', model: 'small' }, during: true },
      { call: 'GetThread', with: { threadId: '$other.threadId' }, during: true },
      { call: 'GetHome', during: true },
      { call: 'StopSession', with: { threadId: '$other.threadId' }, during: true },
      { call: 'GetThread', with: { threadId: '$other.threadId' }, during: true },
      { call: 'StartSession', with: { threadId: '$other.threadId', agentId: 'codex' }, during: true },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
      { do: 'advance', ms: 60_000 },
      { call: 'GetThread', with: { threadId: '$other.threadId' }, until: 'Counting.' },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { do: 'advance', ms: 60_000 },
      { call: 'StopSession', with: { threadId: '$other.threadId' } },
    ],
  },
  {
    name: 'a merge here that conflicts, resolved by its lead on its worker, where what it merges is brought first',
    seed: 'opened',
    folders: books,
    turns: {
      lead: [
        [{ commit: 'Procfile', message: 'Serve it twice' }, { say: 'Served twice.' }],
        [{ merge: 'main' }, { say: 'Both are served.' }],
      ],
    },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      ...onWorker,
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { ...THREAD, until: 'Served twice.' },
      { do: 'advance', ms: 60_000 },
      { call: 'PushFromWorker', with: { taskId: '$task.id' } },
      { commitAt: WORKTREE, keep: 'head' },
      {
        byHand: [
          { write: '$made.books/ledger/Procfile', text: 'web: sh serve.sh --once\n' },
          { git: ['commit', '-qam', 'Serve it once'], at: '$made.books/ledger' },
        ],
      },
      {
        beside: [
          {
            into: 'runs',
            row: {
              id: `run_${'5'.repeat(32)}`,
              project_id: BOOKS,
              task_id: '$task.id',
              workflow_version_id: `wver_${'5'.repeat(32)}`,
              policy_id: { lastOf: 'policies' },
              state: 'succeeded',
              created_at: AT,
              ended_at: AT,
            },
          },
        ],
      },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'ledger', head: '$head' }] }, refused: true },
      { do: 'advance', ms: 60_000, during: true },
      { ...THREAD, until: 'Both are served.' },
      { do: 'advance', ms: 60_000 },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      THREAD,
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a lead its worker can’t start, asked for and picked, and one of the models it has there',
    seed: 'opened',
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }], [{ say: 'And counting.' }]] },
    steps: [
      ...withWorker({ codex: ['small', 'medium'] }),
      ...placedAs(),
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' }, refused: true },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex', model: 'large' }, refused: true },
      THREAD,
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex', model: 'small' } },
      { ...THREAD, until: 'Rounding.' },
      { do: 'advance', ms: 60_000 },
      { call: 'SetModel', with: { threadId: '$task.threadId', model: 'large' }, refused: true },
      { call: 'SetAgent', with: { threadId: '$task.threadId', agentId: 'claude-code' }, refused: true },
      { call: 'SwitchAgent', with: { threadId: '$task.threadId', agentId: 'claude-code' }, refused: true },
      { call: 'SetEffort', with: { threadId: '$task.threadId', effort: 'high' } },
      { do: 'advance', ms: 60_000 },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'And count them.', disposition: 'after_current' } },
      { do: 'advance', ms: 60_000, during: true },
      { ...THREAD, until: 'And counting.' },
      { do: 'advance', ms: 60_000 },
      THREAD,
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a lead out of usage on its worker: the other agent there takes its step',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: {
      lead: [
        [{ say: 'Reading.' }, { fail: 'usage-limit' }],
        [{ say: 'Rounding.' }, { steered: 'takes' }],
      ],
    },
    leftAtWork: true,
    steps: [
      ...withWorker({ codex: [], 'claude-code': [] }),
      startedThere('codex'),
      { ...THREAD, until: 'takes the work over', during: true },
      ...goesOn,
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
    ],
  },
  {
    name: 'a lead out of usage on a worker with no other agent: its step waits, is handed to nobody it lacks, and goes on at the reset',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: {
      lead: [
        [{ say: 'Reading.' }, { fail: 'usage-limit' }],
        [{ say: 'Rounding.' }, { steered: 'takes' }],
      ],
    },
    leftAtWork: true,
    steps: [
      ...withWorker(),
      startedThere('codex'),
      { ...THREAD, until: 'limit', during: true },
      { do: 'advance', ms: 5_000, during: true },
      ...lookedAt,
      { call: 'HandOverHeld', with: { taskId: '$task.id', agentId: 'claude-code' }, refused: true, during: true },
      { do: 'advance', ms: 61 * 60_000, during: true },
      // Its agent there speaks in a time of its own, so the clock moves once alone.
      { do: 'advance', ms: 30_000, during: true },
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
    ],
  },
  {
    name: 'a task started on a worker whose one agent is out of usage already: its step waits for the reset, and then asks the person',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { coordinator: [[{ fail: 'usage-limit' }]], lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...withWorker(),
      { call: 'StartSession', with: { threadId: '$books.coordinatorThreadId', agentId: 'codex' } },
      { call: 'Send', with: { threadId: '$books.coordinatorThreadId', body: 'Are you there?', disposition: 'after_current' } },
      { do: 'advance', ms: 60_000, during: true },
      startedThere('codex'),
      { do: 'advance', ms: 5_000, during: true },
      ...lookedAt,
      { do: 'advance', ms: 61 * 60_000, during: true },
      // Its agent there speaks in a time of its own, so the clock moves once alone.
      { do: 'advance', ms: 30_000, during: true },
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
    ],
  },
  {
    name: 'a task started on a worker whose one agent has next to nothing of its plan left: its step waits for the reset, saying why there',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      { call: 'Status', with: {}, keep: 'status' },
      {
        beside: [
          {
            into: 'plan_usage_readings',
            row: {
              account_id: '$status.agents.1.accounts.0.id',
              agent_id: 'codex',
              source: 'agent',
              windows: [{ kind: 'weekly', usedPercent: 98, resetsAt: '2026-12-01T10:00:00.000Z' }],
              observed_at: '2026-12-01T09:00:00.000Z',
            },
          },
        ],
      },
      // Read as Althar opens.
      { relaunch: 'quit' },
      ...withWorker(),
      startedThere('codex'),
      { do: 'advance', ms: 5_000, during: true },
      ...lookedAt,
      { do: 'advance', ms: 61 * 60_000, during: true },
      // Its agent there speaks in a time of its own, so the clock moves once alone.
      { do: 'advance', ms: 30_000, during: true },
      ...lookedAt,
    ],
  },
  {
    name: 'tasks started on a worker that can’t take them, and one it can, by any free one',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...withWorker({ codex: ['small'] }),
      { ...startsThere('claude-code'), refused: true },
      { ...startsThere('claude-code', { workerId: 'auto' }), refused: true },
      { ...startsThere('codex', { chat: true }), refused: true },
      { ...startsThere('codex', { repositories: ['No such one'] }), refused: true },
      // Made, and its plan held, as its model is looked at as it starts.
      { ...startsThere('codex', {}, 'large'), refused: true },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { ...startedThere('codex'), with: { ...startsThere('codex').with, workerId: 'auto' } },
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
    ],
  },
  {
    name: 'a plan placed on a worker while it is held, its latest place kept, and started there',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...withWorker({ codex: ['small'] }),
      { online: false },
      startsHere,
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'PlacePlan', with: { planId: PLAN, workerId: 'auto', chosenAt: 2 } },
      ...lookedAt,
      { call: 'PlacePlan', with: { planId: PLAN, workerId: null, chosenAt: 1 } },
      { call: 'PlacePlan', with: { planId: PLAN, workerId: '$added.workerId', chosenAt: 3 } },
      { call: 'ChangePlan', with: { planId: PLAN, steps: [leads('claude-code')] } },
      ...lookedAt,
      { call: 'StartPlan', with: { planId: PLAN }, refused: true },
      { call: 'ChangePlan', with: { planId: PLAN, steps: [leads('codex')] } },
      { call: 'StartPlan', with: { planId: PLAN }, during: true },
      ...lookedAt,
      { online: true, during: true },
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
      { call: 'PlacePlan', with: { planId: PLAN, workerId: null }, refused: true, during: true },
    ],
  },
  {
    name: 'a task that waits here to start, placed on a worker, where it starts',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    turns: { lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...withWorker({ codex: ['small'] }),
      { online: false },
      startsHere,
      ...lookedAt,
      { call: 'PlacePlan', with: { planId: PLAN, workerId: `wrk_${'0'.repeat(32)}` }, refused: true },
      { call: 'PlacePlan', with: { planId: PLAN, workerId: '$added.workerId' }, during: true },
      ...lookedAt,
      { online: true, during: true },
      { ...THREAD, until: 'Rounding.', during: true },
      ...lookedAt,
      { call: 'GetWorkers', during: true },
    ],
  },
]
