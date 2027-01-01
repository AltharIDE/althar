import type { Scenario } from '../src/index'

/*
 * What the person does with a task that works on a worker, with no agent: a run and a terminal in the task's folder there, opened there
 * for it as the task's lead's start would open it, its setup and all; its files read there; and its work brought back and pushed.
 */

const BOOKS = '$books.id'
const AT = '2026-11-30T09:00:00.000Z'
const GO = 'until [ -e go ]; do sleep 0.05; done\n'
const books = {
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

/** The books' project with a task of it placed on a worker that does the work, as an accepted plan places it. */
export const onWorker: Scenario['steps'] = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, keep: 'added' },
  { worker: 'box', does: { granted: '$added' } },
  { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: [BOOKS] } },
  { worker: 'box', does: { connects: {}, works: true } },
  { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger'] }, keep: 'task' },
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
      {
        into: 'task_plans',
        row: {
          id: `plan_${'5'.repeat(32)}`,
          project_id: BOOKS,
          task_id: '$task.id',
          workflow_version_id: `wver_${'5'.repeat(32)}`,
          parameters: { steps: [], reason: null, end: null, here: true, workerId: '$added.workerId' },
          proposed_by_actor_id: { lastOf: 'actors' },
          state: 'accepted',
          proposed_at: AT,
          decided_at: AT,
        },
      },
    ],
  },
]

const LAUNCHES = { call: 'ListLaunches', with: { projectId: BOOKS } } as const
const THREAD = { call: 'GetThread', with: { threadId: '$task.threadId' } } as const
const RUN = { projectId: BOOKS, taskId: '$task.id', threadId: '$task.threadId' } as const
const FIRST = 'term_first001'
const TASK = { projectId: BOOKS, taskId: '$task.id' } as const
const PIECE = { call: 'ReadFilePiece', with: { threadId: '$task.threadId', path: 'amount.txt', offset: 0, length: 100 } } as const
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
]
