import type { Scenario } from '../src/index'

/** The books' project, of one repository: a server that goes on. */
const BOOKS = '$books.id'
const books = {
  books: {},
  'books/ledger': {
    git: 'committed',
    files: { Procfile: 'web: sh serve.sh\n', 'serve.sh': 'echo "ready on http://0.0.0.0:4123/"\nexec sleep 600\n' },
  },
} as const
const opened: Scenario['steps'] = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
]
const FIRST = 'term_first001'
const SECOND = 'term_second01'
const MISSING = 'term_missing1'
const size = { cols: 90, rows: 30 } as const

/**
 * Once the shell first asks for something, as it does in one character and a space, it is given a prompt that counts, `go1> `,
 * so what comes next is typed only as it asks, and one line's echo never lands in the middle of another's answer.
 */
const counted = (id: string): Scenario['steps'] => [
  { call: 'AttachTerminal', with: { id }, until: ' ' },
  { call: 'WriteTerminal', with: { id, data: `n=0; PS1='g''o$((n+=1))> '\r` } },
  { call: 'AttachTerminal', with: { id }, until: 'go1> ' },
]

/** The person's own terminals: a shell each, on the workspace's computer. */
export const terminals: ReadonlyArray<Scenario> = [
  {
    name: 'a terminal opened, typed in from two windows, sized, busy, and ended badly',
    seed: 'opened',
    folders: books,
    steps: [
      ...opened,
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: null, ...size }, command: 'open' },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: null, ...size }, command: 'open' },
      // Asked for again by its id, it is the one there, whatever else is said of it.
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: null, cols: 20, rows: 10 }, as: 'device' },
      ...counted(FIRST),
      {
        call: 'WriteTerminal',
        with: { id: FIRST, data: 'stty size; pwd; echo "$TERM $COLORTERM $TERM_PROGRAM ${ALTHAR_PROFILE-none}"\r' },
      },
      { call: 'AttachTerminal', with: { id: FIRST }, until: 'go2> ', as: 'device' },
      { call: 'ResizeTerminal', with: { id: FIRST, cols: 101, rows: 41 }, as: 'device' },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'stty size; echo "é ✓"\r' }, as: 'device' },
      { call: 'AttachTerminal', with: { id: FIRST }, until: 'go3> ' },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      // What runs in front of the shell is read every second, of the computer's own time.
      { call: 'WriteTerminal', with: { id: FIRST, data: "echo b''egins; cat\r" } },
      { call: 'AttachTerminal', with: { id: FIRST }, until: 'begins' },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'said\r' } },
      // Once as it is typed, and once by what runs, which is in front by then.
      { call: 'AttachTerminal', with: { id: FIRST }, until: 'said\r\nsaid' },
      { call: 'ListTerminals', with: { projectId: BOOKS }, as: 'device', until: '"busy":true' },
      { call: 'WriteTerminal', with: { id: FIRST, data: '\u0004' } },
      { call: 'AttachTerminal', with: { id: FIRST }, until: 'go4> ' },
      { call: 'ListTerminals', with: { projectId: BOOKS }, until: '"busy":false' },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'exit 3\r' } },
      // To its end, which says how; and again, as it stays to say so.
      { call: 'AttachTerminal', with: { id: FIRST } },
      { call: 'AttachTerminal', with: { id: FIRST }, as: 'device' },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'echo nobody\r' } },
      { call: 'ResizeTerminal', with: { id: FIRST, ...size } },
      { call: 'CloseTerminal', with: { id: FIRST }, command: 'close', as: 'device' },
      { call: 'CloseTerminal', with: { id: FIRST }, command: 'close', as: 'device' },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'AttachTerminal', with: { id: FIRST }, refused: true },
    ],
  },
  {
    name: 'terminals beside a run and in a task’s own folder, which close with their folder and their project',
    seed: 'opened',
    folders: books,
    steps: [
      ...opened,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Round it', repositories: ['ledger'] }, keep: 'task' },
      { call: 'RunProject', with: { projectId: BOOKS, taskId: null, threadId: null }, keep: 'run' },
      { call: 'ReadLaunchOutput', with: { id: '$run.id' }, until: 'ready on' },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: null, launchId: '$run.id', ...size } },
      { call: 'OpenTerminal', with: { id: SECOND, projectId: BOOKS, taskId: '$task.id', ...size }, as: 'device' },
      ...counted(SECOND),
      // In a task's own worktree its shell knows the stack the task's setup would start.
      { call: 'WriteTerminal', with: { id: SECOND, data: 'pwd; echo "${COMPOSE_PROJECT_NAME:+told}"\r' } },
      { call: 'AttachTerminal', with: { id: SECOND }, until: 'go2> ' },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      // A task's settling leaves the person's terminal, and its folder's going closes it.
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'RemoveTaskFolder', with: { taskId: '$task.id', seen: null } },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'RemoveProject', with: { projectId: BOOKS } },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'AttachTerminal', with: { id: FIRST }, refused: true },
    ],
  },
  {
    name: 'terminals that aren’t there, can’t open, or went with the runtime',
    seed: 'opened',
    folders: books,
    steps: [
      ...opened,
      { call: 'AttachTerminal', with: { id: MISSING }, refused: true },
      { call: 'WriteTerminal', with: { id: MISSING, data: 'x' }, refused: true },
      { call: 'ResizeTerminal', with: { id: MISSING, ...size }, refused: true },
      { call: 'CloseTerminal', with: { id: MISSING } },
      { call: 'ListTerminals', with: { projectId: 'proj_missing' } },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: 'proj_missing', taskId: null, ...size }, refused: true },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: 'task_missing', ...size }, refused: true },
      // A run nobody knows any more: the project's repository. One that ends well is gone, as in an editor.
      { call: 'OpenTerminal', with: { id: SECOND, projectId: BOOKS, taskId: null, launchId: 'proc_missing', ...size } },
      ...counted(SECOND),
      { call: 'WriteTerminal', with: { id: SECOND, data: 'exit\r' } },
      { call: 'ListTerminals', with: { projectId: BOOKS }, until: '[]' },
      { call: 'AttachTerminal', with: { id: SECOND }, refused: true },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: null, ...size } },
      ...counted(FIRST),
      { relaunch: 'crash' },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'AttachTerminal', with: { id: FIRST }, refused: true },
      { call: 'OpenTerminal', with: { id: FIRST, projectId: BOOKS, taskId: null, ...size } },
      ...counted(FIRST),
      { relaunch: 'quit' },
      { call: 'ListTerminals', with: { projectId: BOOKS } },
      { call: 'WriteTerminal', with: { id: FIRST, data: 'x' }, refused: true },
    ],
  },
]
