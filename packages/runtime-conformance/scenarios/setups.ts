import type { Scenario } from '../src/index'

const BOOKS = '$books.id'
/** One repository, with ignored files only the person's checkout has. */
const ledger = {
  books: {},
  'books/ledger': {
    git: 'committed',
    files: { '.gitignore': '.env\nconfig/\nmade.txt\n', 'src/one.ts': 'export {}\n' },
    after: { '.env': 'NAME=one\n', 'config/local.json': '{}\n', 'config/deep/a b.txt': 'a\n' },
  },
} as const
const opened: Scenario['steps'] = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { call: 'GetRepositories', with: { projectId: BOOKS }, keep: 'all' },
]
const REPOSITORY = { projectId: BOOKS, repositoryId: '$all.0.id' }
/** Where a teardown says it ran, beside the person's checkout, with the stack it was given. */
const went = (word: string) => `echo "${word} $COMPOSE_PROJECT_NAME" >> "$(git rev-parse --path-format=absolute --git-common-dir)/went"`
const ENDED = '"timedOut":false'

/** What Althar runs in a task's folder as it is made and as it goes. */
export const setups: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s folder set up as its repository’s setup says, and torn down as it goes',
    seed: 'opened',
    folders: ledger,
    steps: [
      ...opened,
      {
        call: 'SetRepository',
        with: {
          ...REPOSITORY,
          setup: {
            copy: ['.env', 'config', 'src/one.ts'],
            commands: ['echo "$COMPOSE_PROJECT_NAME" > made.txt', 'echo ready; echo "and said" >&2'],
            teardown: ['cat made.txt', went('down')],
          },
        },
      },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger'] }, keep: 'rounded' },
      { call: 'GetThread', with: { threadId: '$rounded.threadId' }, until: ENDED },
      { byHand: [{ git: ['status', '--porcelain', '--ignored'], at: '$worktrees/books/round-it/ledger' }] },
      { call: 'AbandonTask', with: { taskId: '$rounded.id' } },
      { call: 'RemoveTaskFolder', with: { taskId: '$rounded.id', seen: null } },
      { call: 'GetThread', with: { threadId: '$rounded.threadId' } },
      // Back, it is set up again, as the repository says now.
      {
        call: 'SetRepository',
        with: { ...REPOSITORY, setup: { copy: ['config/deep'], commands: [], teardown: ['echo "network in use"; exit 3'] } },
      },
      { call: 'ReopenTask', with: { taskId: '$rounded.id' } },
      { call: 'GetThread', with: { threadId: '$rounded.threadId' }, until: '"last":"Copied config/deep"' },
      { do: 'advance', ms: 1000 },
      { call: 'AbandonTask', with: { taskId: '$rounded.id' } },
      { call: 'RemoveTaskFolder', with: { taskId: '$rounded.id', seen: null } },
      { call: 'GetThread', with: { threadId: '$rounded.threadId' } },
    ],
  },
  {
    name: 'a task’s folder whose setup fails, or needs nothing, torn down as its task moves to Local',
    seed: 'opened',
    folders: ledger,
    steps: [
      ...opened,
      {
        call: 'SetRepository',
        with: {
          ...REPOSITORY,
          setup: { copy: ['gone.txt'], commands: ['echo one', 'echo two; exit 3', 'echo never'], teardown: [went('down')] },
        },
      },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Fail it', repositories: ['ledger'] }, keep: 'failed' },
      { call: 'GetThread', with: { threadId: '$failed.threadId' }, until: ENDED },
      { call: 'MoveTask', with: { taskId: '$failed.id', to: 'checkout' } },
      { call: 'GetThread', with: { threadId: '$failed.threadId' } },
      { call: 'SetRepository', with: { ...REPOSITORY, setup: { copy: [], commands: [], teardown: [] } } },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Nothing to it', repositories: ['ledger'] }, keep: 'nothing' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: '$nothing.id', threadId: null }, refused: true },
      { call: 'GetThread', with: { threadId: '$nothing.threadId' } },
      // An aside’s copy is never set up, until it becomes a task.
      { call: 'ShelveTask', with: { taskId: '$nothing.id', shelf: 'scratch' } },
      { call: 'GetTaskFolders' },
    ],
  },
]
