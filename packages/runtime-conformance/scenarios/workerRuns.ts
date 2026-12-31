import type { Scenario } from '../src/index'

/*
 * What the person runs of a task that works on a worker, with no agent: a run and a terminal in the task's folder there, opened there
 * for it as the task's lead's start would open it, its setup and all.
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
      { call: 'AttachTerminal', with: { id: FIRST }, until: '# ' },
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
]
