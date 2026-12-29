import type { Scenario } from '../src/index'

/** The books' project, of three repositories: a server that goes on, one that fails, and one whose default branch can’t run. */
const BOOKS = '$books.id'
const three = {
  books: {},
  'books/ledger': {
    git: 'committed',
    files: { Procfile: 'web: sh serve.sh\n', 'serve.sh': 'echo "ready on http://0.0.0.0:4123/"\nexec sleep 600\n' },
  },
  'books/reports': {
    git: 'committed',
    files: { Procfile: 'web: sh fail.sh\n', 'fail.sh': 'echo "Reading"\necho "Error: no amounts"\necho "Bye"\nexit 3\n' },
  },
  // Only the person's own checkout says how it runs, not its default branch.
  'books/words': { git: 'committed', files: { 'one.txt': 'one\n' }, after: { Procfile: 'web: echo one\n' } },
} as const
/** The same, each saying nothing until the person writes `go` beside it: what a run says is then heard in the step it is let go in. */
const GO = 'until [ -e go ]; do sleep 0.05; done\n'
const gated = {
  ...three,
  'books/ledger': {
    git: 'committed',
    files: { ...three['books/ledger'].files, '.gitignore': 'go\n', 'serve.sh': `${GO}${three['books/ledger'].files['serve.sh']}` },
  },
  'books/reports': {
    git: 'committed',
    files: { ...three['books/reports'].files, '.gitignore': 'go\n', 'fail.sh': `${GO}${three['books/reports'].files['fail.sh']}` },
  },
} as const
const TASK = '$worktrees/books/round-it'
/** A run nobody started, and a preview's connection nobody opened. */
const NONE = `proc_${'0'.repeat(32)}`
const SOCKET = `pvs_${'0'.repeat(32)}`
const opened: Scenario['steps'] = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]

/** What Althar runs of a project itself, with no agent. */
export const runs: ReadonlyArray<Scenario> = [
  {
    name: 'a project run from its default branch, then stopped',
    seed: 'opened',
    folders: three,
    steps: [
      ...opened,
      { call: 'ListLaunches', with: { projectId: BOOKS } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger' }, command: 'run', keep: 'run' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger' }, command: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: 'localhost:4123' },
      // One here is opened where it answers, not through Althar.
      { call: 'ReadLaunchPreview', with: { projectId: BOOKS, id: '$run.id', path: '/', method: 'HEAD' }, refused: true },
      { call: 'OpenLaunchPreviewSocket', with: { projectId: BOOKS, id: '$run.id' }, refused: true },
      // Asked for again, it is the one going, which two would want the port of.
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'Ledger' }, as: 'device' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null } },
      { call: 'ClearLaunch', with: { id: '$run.id' } },
      { call: 'ListLaunches', with: { projectId: BOOKS } },
      { call: 'StopLaunch', with: { id: '$run.id' }, command: 'stop', as: 'device' },
      { call: 'StopLaunch', with: { id: '$run.id' }, command: 'stop', as: 'device' },
      { call: 'StopLaunch', with: { id: '$run.id' } },
      { call: 'ListLaunches', with: { projectId: BOOKS } },
      // What it printed is there to read a while longer.
      { call: 'ReadLaunchOutput', with: { id: '$run.id' } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger' }, keep: 'again' },
      { call: 'ReadLaunchOutput', with: { id: '$again.id' }, until: 'ready on' },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: 'localhost:4123' },
      // One that ended is off the list as the next is asked for, which can’t start: its default branch says nothing of how.
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'reports' } },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: '"code":3' },
      { byHand: [{ git: ['rm', '-q', '--cached', 'Procfile'], at: '$made.books/reports' }] },
      { byHand: [{ git: ['commit', '-q', '-m', 'Nothing to run'], at: '$made.books/reports' }] },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'reports' }, refused: true },
      { call: 'ListLaunches', with: { projectId: BOOKS } },
      { call: 'StopLaunch', with: { id: '$again.id' } },
    ],
  },
  {
    name: 'a project that can’t run as it is asked',
    seed: 'opened',
    folders: three,
    steps: [
      ...opened,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger'] }, keep: 'task' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'web' }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'words' }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, runnableId: 'run_missing' }, refused: true },
      { call: 'RunProject', with: { projectId: 'proj_missing', taskId: null, threadId: null }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: 'task_missing', threadId: null }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: null, repository: 'reports' }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: null, branch: 'next' }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, branch: 'next' }, refused: true },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger', branch: 'next' }, refused: true },
      {
        call: 'RunProject',
        with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger', pullRequest: '12' },
        refused: true,
      },
      { call: 'StopLaunch', with: { id: 'proc_missing' } },
      { call: 'ClearLaunch', with: { id: 'proc_missing' } },
      { call: 'ReadLaunchOutput', with: { id: 'proc_missing' }, refused: true },
      { call: 'ListLaunches', with: { projectId: 'proj_missing' } },
      // Only what runs on a worker has a preview, and only what one opened is read, written or ended.
      { call: 'ReadLaunchPreview', with: { projectId: BOOKS, id: NONE, path: '/', method: 'GET' }, refused: true },
      { call: 'OpenLaunchPreviewSocket', with: { projectId: BOOKS, id: NONE }, refused: true },
      { call: 'ReadLaunchPreviewSocket', with: { socket: SOCKET }, refused: true },
      { call: 'WriteLaunchPreviewSocket', with: { socket: SOCKET, data: 'YWJj' }, refused: true },
      { call: 'WriteLaunchPreviewSocket', with: { socket: SOCKET, data: 'YWJj' }, refused: true, as: 'device' },
      { call: 'CloseLaunchPreviewSocket', with: { socket: SOCKET } },
      { call: 'GetRunnableRefs', with: { projectId: BOOKS } },
      { call: 'RemoveProject', with: { projectId: BOOKS } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger' }, refused: true },
    ],
  },
  {
    name: 'more to run beside a project’s own way, several at once',
    seed: 'opened',
    folders: three,
    steps: [
      ...opened,
      {
        call: 'KeepRunnable',
        with: {
          projectId: BOOKS,
          name: 'Words',
          // What its process keeps on record says nothing of the key.
          command: `SHOP_API_KEY=made-up; echo "said $PWD" | sed "s|.*/||"; echo "at http://localhost:6006/words."; exec sleep 600`,
          repository: 'words',
        },
        keep: 'words',
      },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, runnableId: '$words.id' }, keep: 'said' },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: '"url":"http://localhost:6006' },
      { call: 'ReadLaunchOutput', with: { id: '$said.id' } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, repository: 'ledger' } },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: 'localhost:4123' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, runnableId: '$words.id' }, as: 'device' },
      {
        call: 'RunProject',
        with: { projectId: BOOKS, taskId: null, threadId: null, runnableId: '$words.id', repository: 'ledger', branch: 'next' },
        refused: true,
      },
      {
        call: 'RunProject',
        with: { projectId: BOOKS, taskId: null, threadId: null, runnableId: 'rnbl_missing', branch: 'next' },
        refused: true,
      },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger'] }, keep: 'task' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: null, runnableId: '$words.id' }, refused: true },
      // Its worktree deleted by hand comes back, and it runs there.
      { byHand: [{ erase: '$worktrees/books/round-it/ledger' }] },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: null }, keep: 'back' },
      { call: 'ReadLaunchOutput', with: { id: '$back.id' }, until: 'ready on' },
      { call: 'StopLaunch', with: { id: '$back.id' } },
      { call: 'DropRunnable', with: { projectId: BOOKS, id: '$words.id' } },
      { call: 'ListLaunches', with: { projectId: BOOKS } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null, runnableId: '$words.id' }, refused: true },
      { call: 'RemoveProject', with: { projectId: BOOKS } },
      { call: 'ListLaunches', with: { projectId: BOOKS } },
    ],
  },
  {
    name: 'a task run from its worktree, with its cards',
    seed: 'opened',
    folders: gated,
    steps: [
      ...opened,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger', 'reports'] }, keep: 'task' },
      { watch: ['$task.threadId'] },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'thread' },
      {
        call: 'RunProject',
        with: { projectId: BOOKS, taskId: '$task.id', threadId: '$task.threadId', runnableId: '$thread.task.runnables.0.id' },
        keep: 'serves',
      },
      { byHand: [{ write: `${TASK}/ledger/go`, text: '' }] },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: 'localhost:4123' },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      {
        call: 'RunProject',
        with: { projectId: BOOKS, taskId: '$task.id', threadId: '$task.threadId', repository: 'reports' },
        keep: 'fails',
      },
      { byHand: [{ write: `${TASK}/reports/go`, text: '' }] },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: '"code":3' },
      { call: 'ReadLaunchOutput', with: { id: '$fails.id' } },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      // One ended is run again, beside what it printed.
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: null, repository: 'reports' }, keep: 'more' },
      { call: 'ReadLaunchOutput', with: { id: '$more.id' }, until: 'Bye' },
      { call: 'ClearLaunch', with: { id: '$fails.id' }, command: 'clear' },
      { call: 'ClearLaunch', with: { id: '$fails.id' }, command: 'clear' },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: '"code":3' },
      { call: 'StopLaunch', with: { id: '$serves.id' } },
      { byHand: [{ erase: `${TASK}/ledger/go` }] },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: '$task.threadId', repository: 'ledger' } },
      { byHand: [{ write: `${TASK}/ledger/go`, text: '' }] },
      { call: 'ListLaunches', with: { projectId: BOOKS }, until: 'localhost:4123' },
      // What runs from it goes with it.
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      { call: 'ListLaunches', with: { projectId: BOOKS } },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$task.id', threadId: null, repository: 'ledger' } },
    ],
  },
  {
    name: 'a branch run in a copy of its own',
    seed: 'opened',
    folders: {
      origin: {
        git: 'committed',
        files: { Procfile: 'web: sh serve.sh\n', 'serve.sh': 'echo "ready on http://localhost:4123/"\nexec sleep 600\n' },
        branches: ['next', 'feature/round'],
      },
      'cloned here': {
        git: 'committed',
        files: { Procfile: 'web: sh serve.sh\n', 'serve.sh': 'echo "from the default branch"\nexec sleep 600\n' },
        remotes: { origin: '$made.origin' },
      },
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.cloned here' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'clone' },
      { call: 'GetRunnableRefs', with: { projectId: '$clone.id' } },
      { byHand: [{ git: ['remote', 'set-url', 'origin', '$made.origin'], at: '$made.cloned here' }] },
      { call: 'GetRunnableRefs', with: { projectId: '$clone.id' } },
      { call: 'GetRunnableRefs', with: { projectId: '$clone.id', text: 'round' } },
      { call: 'RunProject', with: { projectId: '$clone.id', taskId: null, threadId: null, branch: 'nowhere' }, refused: true },
      { call: 'RunProject', with: { projectId: '$clone.id', taskId: null, threadId: null, branch: 'feature/round' }, keep: 'round' },
      { call: 'ListLaunches', with: { projectId: '$clone.id' }, until: 'localhost:4123' },
      { call: 'RunProject', with: { projectId: '$clone.id', taskId: null, threadId: null, branch: 'next' }, keep: 'next' },
      { call: 'ReadLaunchOutput', with: { id: '$next.id' }, until: 'ready on' },
      { call: 'RunProject', with: { projectId: '$clone.id', taskId: null, threadId: null, branch: 'feature/round' } },
      { call: 'StopLaunch', with: { id: '$round.id' } },
      { call: 'ListLaunches', with: { projectId: '$clone.id' }, until: 'localhost:4123' },
    ],
  },
]
