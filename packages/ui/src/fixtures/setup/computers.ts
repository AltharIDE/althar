import type { LoadWorker } from '../../chrome/LoadMeter/load'
import { Brand } from '../../foundations/brands/brands'
import type { CloudUse } from '../../setup/Computers/Cloud'
import type { ComputerWorker } from '../../setup/Computers/Computers'
import type { WorkerReachView } from '../../setup/Computers/WorkerReachStrip'

/*
 * The workspace's workers on a Tuesday afternoon: a build box at work on two of
 * the six tasks it takes at once, a spare one free, one out of disk space, and one that
 * hasn't connected since the weekend. And Althar Cloud's use this month, for
 * when a workspace has it. Every number is made up, and the same on every run.
 */

const codex = { name: 'Codex', mark: Brand.Codex }
const claude = { name: 'Claude Code', mark: Brand.ClaudeCode }

export const WORKER_AT_WORK: ComputerWorker = {
  id: 'wrk_3f9a2c51d0e84b7a9c6e2f1a0b3c3f9a',
  name: 'Linux worker 3c3f9a',
  kind: 'Linux · arm64 · 16 cores',
  state: 'working',
  tasks: [
    { id: 'task_418', title: 'Repair token refresh on privilege change', project: 'Kestrel' },
    { id: 'task_421', title: 'Sidebar row shows a worker’s load', project: 'Halyard' },
  ],
  atOnce: { count: 6, own: false, machine: { count: 6, memory: 64, cores: 16 } },
  memoryFree: '41.2 GB',
  diskFree: '186 GB',
  agents: [claude, codex],
  projects: ['Kestrel', 'Halyard'],
}

export const WORKER_FREE: ComputerWorker = {
  id: 'wrk_8b21d07e4c9f4a5b8e3d2c1b0a98b21d',
  name: 'Linux worker 98b21d',
  kind: 'Linux · x64 · 8 cores',
  state: 'free',
  tasks: [],
  atOnce: { count: 3, own: false, machine: { count: 3, memory: 16, cores: 8 } },
  memoryFree: '12.4 GB',
  diskFree: '74 GB',
  agents: [codex],
  projects: ['Kestrel'],
}

export const WORKER_FULL: ComputerWorker = {
  id: 'wrk_51c0aa2e7d8b4f3c9a1e6d5b4c3e51c0',
  name: 'Linux worker 3e51c0',
  kind: 'Linux · x64 · 4 cores',
  state: 'full',
  tasks: [],
  memoryFree: '6.1 GB',
  diskFree: '0 MB',
  agents: [claude],
  projects: ['Tessera'],
}

export const WORKER_OFFLINE: ComputerWorker = {
  id: 'wrk_c47e19b2a6d54e8f9b0c3a2d1e0fc47e',
  name: 'Linux worker 0fc47e',
  kind: null,
  state: 'offline',
  tasks: [],
  memoryFree: null,
  diskFree: null,
  agents: [],
  projects: ['Halyard'],
}

/** What a worker on another network, without Tailscale, found of its way back to This Mac, over SSH. */
export const REACH_OTHER_NETWORK: WorkerReachView = {
  title: 'hermes-box has never reached This Mac',
  line: 'It’s on another network, 10.0.4.x, without Tailscale.',
  ways: [
    {
      title: 'Install Tailscale on hermes-box',
      body: 'Signed in to the same tailnet as This Mac, which is on it already, at 100.88.12.7.',
      command: 'curl -fsSL https://tailscale.com/install.sh | sh && sudo tailscale up',
    },
    { title: 'Or put it on This Mac’s network', body: '192.168.1.x, where This Mac is at 192.168.1.24.' },
  ],
  tried: [
    { address: '192.168.1.24:6770', via: 'Local network', said: 'No answer', answered: false },
    { address: '100.88.12.7:6770', via: 'Tailscale', said: 'hermes-box isn’t on Tailscale', answered: false },
    { address: 'studio-mbp.local:6770', via: 'Its name', said: 'Name not found', answered: false },
  ],
  note: 'Checked at 11:32',
}

/** Added over SSH, and has never connected: it can't reach its home, which its view says why of. */
export const WORKER_NEVER: ComputerWorker = {
  id: 'wrk_aa123578b8724b209ffa0f8562e0afc4',
  name: 'hermes-box',
  kind: null,
  state: 'offline',
  tasks: [],
  memoryFree: null,
  diskFree: null,
  agents: [],
  projects: [],
  managed: true,
  reachable: true,
  away: { never: true, line: 'Can’t reach This Mac', reach: REACH_OTHER_NETWORK },
}

/**
 * Set up by its home, Claude Code signed in there, but its check couldn't start it: its only agent, so it takes no task
 * until it's signed in again, or its check finds it starts.
 */
export const WORKER_NOT_READY: ComputerWorker = {
  id: 'wrk_6d2e91f0b7a34c58a1d9e0f2b3c46d2e',
  name: 'hermes-box',
  kind: 'Linux · x64 · 8 cores',
  state: 'unready',
  tasks: [],
  atOnce: { count: 3, own: false, machine: { count: 3, memory: 16, cores: 8 } },
  memoryFree: '13.8 GB',
  diskFree: '91 GB',
  agents: [{ id: 'claude-code', ...claude, signedIn: true, started: false, problem: 'Invalid API key · Please run /login' }],
  projects: ['Meridian'],
  managed: true,
  reachable: true,
}

export const WORKERS = [WORKER_AT_WORK, WORKER_FREE, WORKER_FULL, WORKER_OFFLINE]

/** The same workers, as the load popover lists them. */
export const LOAD_WORKERS: LoadWorker[] = [
  { id: WORKER_AT_WORK.id, name: WORKER_AT_WORK.name, state: 'working', agents: { running: 2, atOnce: 6 }, cpu: 0.46, memory: 0.52 },
  { id: WORKER_FREE.id, name: WORKER_FREE.name, state: 'free', agents: { running: 0, atOnce: 4 }, cpu: 0.03, memory: 0.18 },
  { id: WORKER_OFFLINE.id, name: WORKER_OFFLINE.name, state: 'offline', agents: { running: 0, atOnce: 4 }, away: '12m ago' },
  {
    id: WORKER_NOT_READY.id,
    name: WORKER_NOT_READY.name,
    state: 'unready',
    agents: { running: 0, atOnce: 2 },
    why: 'Claude Code couldn’t start',
  },
]

/** A worker with all its places taken, its CPU near its whole. */
export const LOAD_WORKER_FULL: LoadWorker = {
  id: 'wkr_full',
  name: 'build-box',
  state: 'working',
  agents: { running: 4, atOnce: 4 },
  cpu: 0.93,
  memory: 0.84,
}

const NOVEMBER = { days: 30, today: 22, name: 'November', first: '1 Nov', last: '30 Nov', next: '1 December' }

/** How a month's spend falls on its days: little at weekends, today so far. */
const SHAPE = [0.1, 0.8, 1.1, 0.9, 1.3, 0.7, 0.2, 0.1, 1.0, 1.4, 1.2, 0.8, 1.1, 0.3, 0.1, 0.9, 1.6, 1.3, 1.0, 1.2, 0.2, 0.15]
const dailyOf = (spent: number) => {
  const sum = SHAPE.reduce((n, one) => n + one, 0)
  return SHAPE.map((one) => (spent * one) / sum)
}

/** A workspace's use of Althar Cloud this month: two tasks running there, well under its $40. */
export const CLOUD_USE: CloudUse = {
  spent: 12.4,
  limit: 40,
  hours: 29.5,
  tasks: 23,
  daily: dailyOf(12.4),
  running: [
    { id: 'task_flaky', title: 'Find the flaky checkout test', project: 'Halyard', mark: Brand.Codex, time: '14 min' },
    { id: 'task_docs', title: 'Write the API docs for webhooks', project: 'Kestrel', mark: Brand.ClaudeCode, time: '6 min' },
  ],
  auto: true,
  rate: '$0.42 an hour a task',
  month: NOVEMBER,
}

/** At its limit: nothing new starts there, so tasks wait for a worker. */
export const CLOUD_AT_LIMIT: CloudUse = { ...CLOUD_USE, spent: 40, hours: 95.2, tasks: 71, daily: dailyOf(40), running: [] }
