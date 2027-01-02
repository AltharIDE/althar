import type { Scenario } from '../src/index'
import { programs } from './tools'
import { BOOKS, books, leads, placedAs, THREAD, withWorker } from './workerRuns'

/*
 * What Althar's tools do for a task whose lead works on a worker, where its folder is the worker's own; and what an agent reads and
 * changes of the workers themselves.
 */

const COPIES = '$worktrees/books/.coordinator/.althar/canvases'
const CANVAS = '.althar/canvases/flow/flow.md'
const canvas = (tool: string, input: Readonly<Record<string, unknown>>) => ({ call: `canvas_${tool}`, input }) as const
const goesBy = { do: 'advance', ms: 60_000 } as const
const coordinates = (body: string) =>
  ({ call: 'Send', with: { threadId: '$books.coordinatorThreadId', body, disposition: 'after_current' } }) as const
/** The person's own servers, as their Claude Code keeps them: what signs them in there, and which team is theirs, stays on this computer. */
const SERVERS = `${JSON.stringify({ mcpServers: { docs: { type: 'stdio', command: 'docs-mcp', args: ['--key', 'a b'] }, linear: { type: 'http', url: '<tools>', headers: { Authorization: 'Bearer made-up-for-a-test', 'X-Team': 'books' } } } }, null, 2)}\n`
const section = 'althar/computers'
const read = { call: 'read_settings', input: { section } } as const
const sets = (workersAtOnce: Readonly<Record<string, number | null>>) =>
  ({ call: 'change_settings', input: { section, change: { workersAtOnce } } }) as const

/** A canvas of the coordinator's, which a lead on the worker gets, draws on there and publishes, and gets beside an edit of its own. */
const drawn = (repositories: ReadonlyArray<string>): Pick<Scenario, 'turns' | 'steps'> => ({
  turns: {
    coordinator: [[{ say: 'Hello.' }], [canvas('publish', { name: 'flow' }), { say: 'Drawn.' }]],
    lead: [
      [
        canvas('get', { name: 'flow' }),
        { leaves: CANVAS },
        canvas('publish', { name: 'flow', note: 'Rounder' }),
        { leaves: CANVAS },
        canvas('get', { name: 'flow', version: 1 }),
        canvas('publish', { name: 'flow', note: 'Rounder still' }),
        { say: 'Published.' },
      ],
    ],
  },
  steps: [
    ...withWorker(),
    coordinates('Hello.'),
    goesBy,
    { byHand: [{ write: `${COPIES}/flow/flow.md`, text: '# The flow\n' }] },
    coordinates('Publish it.'),
    goesBy,
    {
      call: 'StartTask',
      with: { projectId: BOOKS, title: 'Round it', steps: [leads('codex')], repositories, workerId: '$added.workerId' },
      keep: 'task',
      during: true,
    },
    { ...THREAD, until: 'Published.', during: true },
    { call: 'ListCanvases', with: { projectId: BOOKS }, keep: 'canvases', during: true },
    { call: 'GetCanvas', with: { canvasId: '$canvases.0.id' }, during: true },
    { call: 'ReadCanvasText', with: { canvasId: '$canvases.0.id', version: 3 }, during: true },
  ],
})

export const workerTools: ReadonlyArray<Scenario> = [
  {
    name: 'a canvas a lead on a worker gets, draws on there and publishes',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: books,
    ...drawn(['ledger']),
  },
  {
    name: 'a canvas above the two repositories of a lead on a worker, which it gets, draws on there and publishes',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    folders: { ...books, 'books/web': { git: 'committed', files: { 'index.html': '<p>Books</p>\n' } } },
    ...drawn(['ledger', 'web']),
  },
  {
    name: 'the workers as an agent reads them in the settings, and how many agents work at once on one, as it changes that',
    seed: 'opened',
    folders: books,
    turns: {
      coordinator: [
        [read, { say: 'None yet.' }],
        [read, sets({ '$added.workerId': 2 }), { ...sets({ wrk_elsewhere: 2 }), refused: true }, read, { say: 'Two at once.' }],
        [read, { say: 'It is away.' }],
      ],
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      coordinates('What runs where?'),
      goesBy,
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, keep: 'added' },
      { worker: 'box', does: { granted: '$added' } },
      { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: [BOOKS] } },
      { worker: 'box', does: { connects: {}, works: true } },
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: '$added.workerId', count: 4 } },
      coordinates('Two at once there.'),
      goesBy,
      { call: 'GetWorkers' },
      { worker: 'box', does: 'leaves' },
      { call: 'GetWorkers', until: '"connected":false' },
      coordinates('And now?'),
      goesBy,
    ],
  },
  {
    name: 'the person’s own servers as a lead on a worker is given them: one at an address, which it calls through here, and one on a command, which its worker is too old for',
    seed: 'opened',
    compared: ['answers', 'agents', 'database', 'disk'],
    // In the file their agent keeps them in, so no agent installed on this computer is asked to write them.
    folders: { ...books, ...programs, '~': { files: { '.claude.json': SERVERS } } },
    turns: { lead: [[{ call: 'notes', input: { about: 'rounding' }, of: 'linear' }, { say: 'Rounding.' }]] },
    steps: [
      ...withWorker({ 'claude-code': [] }),
      ...placedAs(),
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' } },
      { ...THREAD, until: 'Rounding.' },
      goesBy,
      THREAD,
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
    ],
  },
]
