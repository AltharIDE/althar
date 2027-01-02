import type { Put, Scenario } from '../src/index'

const path = ['kestrel', 'api']
export const folders = {
  api: { git: 'committed', files: { 'README.md': '# api\n' }, remotes: { origin: 'https://github.test/kestrel/api.git' } },
} as const

/** The task's pull request `n` on the harness's GitHub, followed as if Althar had opened it. */
export const follows = (n: number): Put => {
  const url = `https://github.test/kestrel/api/pull/${n}`
  const at = `2026-12-01T09:00:0${n}.000Z`
  const words = { noun: 'pull request', short: 'PR', prefix: '#' }
  const stands = { number: n, title: 'Retry checkout', url, state: 'open', draft: false, headSha: `head-${n}` }
  const snapshot = { ...stands, additions: 1, deletions: 0, changedFiles: 1, repository: path, words, checks: null, target: 'main' }
  const on = { project_id: '$project.id', task_id: '$task.id', connection_id: '$connection.id', product: 'github', kind: 'change' }
  const named = { external_id: String(n), ref: `kestrel/api#${n}`, key: `#${n}`, url }
  const kept = { snapshot: { ...snapshot, conflicts: null }, state: 'open', listening: 1, created_at: at, updated_at: at }
  return { into: 'external_links', row: { id: `xlink_${String(n).repeat(32)}`, ...on, ...named, ...kept } }
}

const its = (n: number, press: string) => ({ taskId: '$task.id', url: `https://github.test/kestrel/api/pull/${n}`, press })
export const merges = (n: number, press: string, head = `head-${n}`) =>
  ({ call: 'MergeWhenGreen', with: { ...its(n, press), head } }) as const
export const leaves = (n: number, press: string) => ({ call: 'LeaveMergeLine', with: its(n, press) }) as const
/** Half the time between two turns: a press begins the line's anew, so its turns and those that listen to the host take turns. */
export const half = { do: 'advance', ms: 15_000 } as const
export const sweeps = [half, half] as const
export const checks = (n: number, state: 'running' | 'passed' | 'failed') =>
  ({ host: [{ act: 'checks', number: n, checks: [{ name: 'build', state }] }] }) as const

/** A task with two pull requests into main, their checks running. */
export const two = [
  { watch: [] },
  { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
  {
    host: [
      { act: 'open', path, title: 'Retry checkout', author: 'sam' },
      { act: 'open', path, title: 'Send receipts', author: 'sam' },
      { act: 'checks', number: 1, checks: [{ name: 'build', state: 'running' }] },
      { act: 'checks', number: 2, checks: [{ name: 'build', state: 'running' }] },
    ],
  },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false, pushCommits: false } },
  { call: 'CreateTask', with: { projectId: '$project.id', title: 'Retry checkout' }, keep: 'task' },
  { watch: ['$task.threadId'] },
  { beside: [follows(1), follows(2)] },
  ...sweeps,
  half,
] satisfies Scenario['steps']

/** Merge when checks pass, and Don't merge, on pull requests of a task's on the harness's GitHub. */
export const mergeLine: ReadonlyArray<Scenario> = [
  {
    name: 'a merge waiting for its checks: refused where it moved on, sent back red, taken back, and merged once green',
    seed: 'fresh',
    folders,
    steps: [
      ...two,
      { ...merges(1, 'stale', 'f'.repeat(40)), refused: true },
      { ...merges(3, 'nobody’s'), refused: true },
      { ...leaves(3, 'nobody’s'), refused: true },
      merges(1, 'one'),
      ...sweeps,
      checks(1, 'failed'),
      ...sweeps,
      ...sweeps,
      checks(1, 'running'),
      merges(1, 'two'),
      ...sweeps,
      leaves(1, 'three'),
      ...sweeps,
      checks(1, 'passed'),
      ...sweeps,
      merges(1, 'four'),
      { do: 'advance', ms: 10_000 },
    ],
  },
  {
    name: 'a merge waiting put in its branch’s queue once green, and taken out of it again as the person says',
    seed: 'fresh',
    folders,
    steps: [
      ...two,
      { host: [{ act: 'queues' }] },
      merges(1, 'one'),
      ...sweeps,
      checks(1, 'passed'),
      ...sweeps,
      leaves(1, 'two'),
      ...sweeps,
      merges(1, 'three'),
      ...sweeps,
      { host: [{ act: 'merge', number: 1 }] },
      ...sweeps,
      { do: 'advance', ms: 10_000 },
    ],
  },
]
