import type { Scenario } from '../src/scenario/scenario'

/*
 * The person's other computers that run tasks: a worker joined by its key or a one-time code, come in, listed with what it says
 * of itself, given projects and a number of its own, asked to update, and removed.
 */

/** What a worker says of itself where it can run a project's tasks. */
const FIT = {
  capabilities: [
    { projectId: '*', providerId: 'codex', workspaceSets: true },
    { projectId: '*', providerId: 'claude' },
  ],
  signedIn: ['codex'],
  capacity: { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 12_000, freeDiskMib: 90_000, totalMemoryMib: 32_000 },
  readiness: {
    sandboxStarts: true,
    tools: [{ name: 'git', version: '2.43.0' }],
    models: [{ providerId: 'codex', models: [{ id: 'gpt-made-up', name: 'Made Up' }] }],
    agents: [
      { providerId: 'codex', starts: true },
      { providerId: 'claude', starts: false, problem: 'It isn’t signed in.' },
    ],
  },
  // Nothing brings it to another release here.
  updatesOnRequest: false,
} as const

const NOBODY = `wrk_${'0'.repeat(32)}`
const WORKERS = { call: 'GetWorkers' } as const
const LISTED = { call: 'ListProjectWorkers', with: { projectId: '$listed.projects.0.id' } } as const

export const workers: ReadonlyArray<Scenario> = [
  {
    name: 'a workspace with no workers yet, and what it refuses of them',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      WORKERS,
      LISTED,
      { call: 'RemoveWorker', with: { workerId: NOBODY }, refused: true },
      { call: 'UpdateWorker', with: { workerId: NOBODY }, refused: true },
      { call: 'CancelWorkerUpdate', with: { workerId: NOBODY }, refused: true },
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: NOBODY, count: 2 }, refused: true },
      { call: 'SetWorkerProjects', with: { workerId: NOBODY, projectIds: [`proj_${'0'.repeat(32)}`] }, refused: true },
      { call: 'CreateWorkerCode', with: { name: 'box' }, as: 'actor', refused: true },
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, as: 'actor', refused: true },
      WORKERS,
      // The first asked of one opens its port, whatever comes of it.
      { call: 'SetWorkerProjects', with: { workerId: NOBODY, projectIds: ['$listed.projects.0.id'] }, refused: true },
      WORKERS,
      { call: 'AddWorker', with: { publicKey: 'bWFkZS11cA', name: 'box' }, refused: true },
      { call: 'RemoveWorker', with: { workerId: NOBODY }, refused: true },
      { call: 'UpdateWorker', with: { workerId: NOBODY, anyway: true }, refused: true },
      { call: 'CancelWorkerUpdate', with: { workerId: NOBODY }, refused: true },
      WORKERS,
    ],
  },
  {
    name: 'a worker signed for by its key: connected, given projects and a number of its own, gone, and removed',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: ' box ', ssh: ' mara@box ' }, command: 'added', keep: 'added' },
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: ' box ', ssh: ' mara@box ' }, command: 'added' },
      WORKERS,
      { worker: 'box', does: { granted: '$added' } },
      { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: ['$listed.projects.0.id', '$listed.projects.0.id'] } },
      LISTED,
      { worker: 'box', does: { connects: FIT } },
      WORKERS,
      LISTED,
      { call: 'GetPlaces' },
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: '$added.workerId', count: 2 } },
      WORKERS,
      { call: 'SetWorkerAgentsAtOnce', with: { workerId: '$added.workerId', count: null } },
      { call: 'UpdateWorker', with: { workerId: '$added.workerId' }, refused: true },
      { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: [] } },
      LISTED,
      WORKERS,
      { worker: 'box', does: 'leaves' },
      { ...WORKERS, until: '"connected":false' },
      { worker: 'box', does: { connects: { ...FIT, signedIn: [] } } },
      { call: 'RemoveWorker', with: { workerId: '$added.workerId' } },
      { worker: 'box', does: 'heard' },
      WORKERS,
      { worker: 'box', does: { connects: FIT } },
      { call: 'RemoveWorker', with: { workerId: '$added.workerId' } },
      { relaunch: 'quit' },
      WORKERS,
      { app: 'told' },
    ],
  },
  {
    name: 'a worker that joins by a one-time code, and one that finds it spent or over',
    seed: 'opened',
    steps: [
      { call: 'CreateWorkerCode', with: { name: ' laptop ' }, keep: 'made' },
      WORKERS,
      { worker: 'laptop', does: { joins: '$made.code' } },
      WORKERS,
      // The same machine asks again, as where its answer was lost; another can't.
      { worker: 'laptop', does: { joins: '$made.code', named: 'another name' } },
      { worker: 'box', does: { joins: '$made.code' } },
      { worker: 'laptop', does: { connects: { version: 1, connectionId: '', sideBySide: false, updatesOnRequest: false } } },
      WORKERS,
      { call: 'CreateWorkerCode', with: { name: '' }, keep: 'next' },
      { do: 'advance', ms: 600_000 },
      { call: 'CreateWorkerCode', with: { name: 'box' }, keep: 'third' },
      { worker: 'box', does: { joins: '$third.code', named: ' the big one ' } },
      WORKERS,
      { relaunch: 'crash' },
      WORKERS,
    ],
  },
  {
    name: 'a worker brought to the workspace’s release as it connects, asked again, and one that speaks another protocol',
    seed: 'opened',
    steps: [
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, keep: 'added' },
      { worker: 'box', does: { granted: '$added' } },
      { call: 'UpdateWorker', with: { workerId: '$added.workerId' } },
      WORKERS,
      { call: 'CancelWorkerUpdate', with: { workerId: '$added.workerId' } },
      { call: 'CancelWorkerUpdate', with: { workerId: '$added.workerId' }, refused: true },
      WORKERS,
      { worker: 'box', does: { connects: {} } },
      WORKERS,
      { worker: 'box', does: 'heard' },
      { call: 'CancelWorkerUpdate', with: { workerId: '$added.workerId' }, refused: true },
      { worker: 'box', does: 'leaves' },
      { ...WORKERS, until: '"connected":false' },
      { worker: 'box', does: { connects: { version: 9 } } },
      { ...WORKERS, until: 'behind' },
    ],
  },
  {
    name: 'what a worker lacks of what a project’s files need, and whether it can fetch its code, each read behind its lists',
    folders: {
      api: {
        git: 'committed',
        files: {
          'package.json': JSON.stringify({ engines: { node: '^24.11.0' } }),
          'bun.lock': '',
          '.bun-version': '1.3.5\n',
          '.nvmrc': 'lts/*',
          'Cargo.toml': '',
        },
        remotes: { origin: 'git@github.com:kestrel/api.git' },
      },
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { call: 'AddWorker', with: { publicKey: '$worker.box', name: 'box' }, keep: 'added' },
      { worker: 'box', does: { granted: '$added' } },
      { call: 'SetWorkerProjects', with: { workerId: '$added.workerId', projectIds: ['$project.id'] } },
      { worker: 'box', does: { connects: { ...FIT, fetchesFromCodeHost: true }, cantFetch: 'Permission denied (publickey).' } },
      { call: 'ListProjectWorkers', with: { projectId: '$project.id' } },
      { call: 'ListProjectWorkers', with: { projectId: '$project.id' }, until: 'access' },
      WORKERS,
      { worker: 'box', does: 'heard' },
      // Signed in there since: a refusal stands for half a minute, and a list asks again behind it.
      { worker: 'box', does: { connects: { ...FIT, fetchesFromCodeHost: true } } },
      WORKERS,
      { do: 'advance', ms: 30_000 },
      WORKERS,
      { ...WORKERS, until: '"fetches":true' },
    ],
  },
]
