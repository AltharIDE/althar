import type { Scenario } from '../src/index'
import { goesBy, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** A repository that runs by its Procfile, cloned from another here, with a branch, a tag and a pull request there. */
const MADE = {
  origin: {
    git: 'committed',
    files: {
      Procfile: 'web: sh serve.sh\n',
      'serve.sh': 'echo "ready on http://localhost:4123/"\nexec sleep 600\n',
      'one.ts': 'export {}\n',
    },
    branches: ['next', 'feature/round'],
  },
  books: {},
  'books/ledger': {
    git: 'committed',
    files: {
      Procfile: 'web: sh serve.sh\n',
      'serve.sh': 'echo "ready on http://localhost:4123/"\nexec sleep 600\n',
      '.gitignore': '.env\n',
    },
    remotes: { origin: 'nowhere' },
    after: { '.env': 'NAME=made-up-for-a-test\n' },
  },
} as const

const there: Step = {
  byHand: [
    { git: ['remote', 'set-url', 'origin', '$made.origin'], at: '$made.books/ledger' },
    { git: ['tag', 'v1'], at: '$made.origin' },
    { git: ['update-ref', 'refs/pull/12/head', 'refs/heads/next'], at: '$made.origin' },
  ],
}

const books: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]

const started = (title: string, keep = 'task'): Step => ({
  call: 'StartTask',
  with: { projectId: '$books.id', title, steps: [lead], repositories: ['ledger'] },
  keep,
  during: true,
})

/** The board's coordinator told something. */
const asks = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$board.projects.0.coordinatorThreadId', body, disposition: 'after_current' },
})

const refused = { refused: true } as const
const waits = { steered: 'takes' } as const

/** What agents do in the folders they work in: get them ready, run what is there, and have the code host's refs fetched. */
export const worktreeTools: ReadonlyArray<Scenario> = [
  {
    name: 'a lead that gets its worktree ready, and runs and stops what is in it',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'install_dependencies' },
          { call: 'install_dependencies', input: { repository: 'reports' }, ...refused },
          { call: 'stop_project' },
          { call: 'run_project', input: { task: 'round-it', branch: 'next' }, ...refused },
          { call: 'run_project', input: { task: 'no-such-task' }, ...refused },
          { call: 'run_project', input: { run: 'Docs' }, ...refused },
          { call: 'run_project', input: { repository: 'reports' }, ...refused },
          { call: 'keep_run', input: { name: '  ', command: 'make' }, ...refused },
          { call: 'keep_run', input: { name: 'Docs', command: null }, ...refused },
          { call: 'keep_run', input: { name: 'Docs', command: ' echo "no docs"; sleep 0.3; echo "none here" >&2; exit 3 ' } },
          { call: 'run_project' },
          { call: 'run_project', input: { run: ' docs ' } },
          { call: 'stop_project', input: { run: 'words' }, ...refused },
          { call: 'stop_project', input: { run: 'DOCS' } },
          { call: 'stop_project' },
          { call: 'stop_project', input: { task: 'no-such-task' }, ...refused },
          { call: 'set_run_command', input: { command: 'sh serve.sh', repository: 'reports' }, ...refused },
          { call: 'set_run_command', input: { command: ' sh serve.sh ', setup: ' echo ready to go; sleep 0.3; echo and said >&2 ' } },
          { call: 'install_dependencies' },
          { call: 'run_project' },
          { call: 'stop_project', input: { task: 'round-it' } },
          { call: 'keep_run', input: { name: 'docs', command: 'echo docs' } },
          { call: 'keep_run', input: { name: 'Docs', command: '' } },
          { call: 'set_run_command', input: { command: null } },
          // It has no pull request yet, whichever it names.
          { call: 'read_check_log', input: { check: 'unit', pull_request: 'ledger#3' }, ...refused },
          { call: 'rerun_check', input: { pull_request: 'ledger#3' }, ...refused },
          { call: 'edit_pull_request', input: { title: 'Round it', pull_request: 'ledger#3' }, ...refused },
          { say: 'It runs.' },
          waits,
        ],
      ],
    },
    leftAtWork: true,
    steps: [
      ...books,
      started('Round it'),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      { call: 'ListLaunches', with: { projectId: '$books.id' }, during: true },
      { call: 'GetRepositories', with: { projectId: '$books.id' }, during: true },
    ],
  },
  {
    name: 'a lead that records what its worktree needs, and has the code host’s refs fetched',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [
          { call: 'record_setup', input: { commands: [], copy: ['../outside'] }, ...refused },
          { call: 'record_setup', input: { commands: ['x'.repeat(2001)] }, ...refused },
          { call: 'record_setup', input: { commands: [], teardown: ['terraform destroy'] }, ...refused },
          { call: 'record_setup', input: { commands: [], repository: 'reports' }, ...refused },
          { call: 'record_setup', input: { commands: ['  ', 3] } },
          { call: 'fetch_from_remote', ...refused },
          { call: 'fetch_from_remote', input: { branch: 'next', tag: 'v1' }, ...refused },
          { call: 'fetch_from_remote', input: { branch: 'next', repository: 'reports' }, ...refused },
          { call: 'fetch_from_remote', input: { branch: '-next' }, ...refused },
          { call: 'fetch_from_remote', input: { branch: 'feature/square' }, ...refused },
          { call: 'fetch_from_remote', input: { branch: ' feature/round ' } },
          { call: 'fetch_from_remote', input: { tag: 'v1', repository: 'Ledger' } },
          { call: 'fetch_from_remote', input: { tag: 'v2' }, ...refused },
          { call: 'fetch_from_remote', input: { tag: '' }, ...refused },
          { call: 'fetch_from_remote', input: { pull_request: 12 } },
          { call: 'fetch_from_remote', input: { pull_request: '#13' }, ...refused },
          { call: 'fetch_from_remote', input: { pull_request: 'the last' }, ...refused },
          { say: 'All here.' },
          waits,
        ],
      ],
    },
    leftAtWork: true,
    steps: [
      there,
      ...books,
      started('Fetch it'),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      { call: 'GetRepositories', with: { projectId: '$books.id' }, during: true },
    ],
  },
  {
    name: 'a coordinator that sets its copies up, and runs the project, a branch and a pull request',
    seed: 'opened',
    folders: MADE,
    turns: {
      coordinator: [
        [
          { call: 'install_dependencies' },
          { call: 'set_run_command', input: { command: 'sh serve.sh', setup: 'echo ready' } },
          { call: 'install_dependencies', input: { repository: 'LEDGER' } },
          { call: 'install_dependencies', input: { repository: 'reports' }, ...refused },
          { call: 'run_project' },
          { call: 'run_project', input: { branch: 'next' } },
          { call: 'run_project', input: { pull_request: '#12' } },
          { call: 'run_project', input: { branch: 'feature/square' }, ...refused },
          { call: 'keep_run', input: { name: 'Words', command: 'echo words' } },
          { call: 'stop_project' },
          { call: 'stop_project' },
          { say: 'That is all of it.' },
        ],
      ],
    },
    steps: [
      there,
      ...books,
      { call: 'ListProjects', keep: 'board' },
      asks('Run it all.'),
      goesBy,
      { call: 'ListLaunches', with: { projectId: '$books.id' } },
    ],
  },
]
