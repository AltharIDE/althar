import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { at, atWork, commits, folders, models, ran, reached, started } from './pushes'

const digits = '2'.repeat(32)
export const task = { taskId: '$task.id' }
export const url = 'https://github.test/kestrel/api/pull/2'
/** What the change above's pull request is on the harness's GitHub: into the first change's branch. */
const opens = { act: 'open', path: ['kestrel', 'api'], title: 'Send receipts', author: 'sam', source: 'althar/receipts' } as const

/** The task's second change, stacked on its first, with its pull request: as its lead and Ship would have left it, its folder gone. */
const above = (into: string): ReadonlyArray<Put> => {
  const under = { project_id: '$project.id', created_at: at }
  const words = { noun: 'pull request', short: 'PR', prefix: '#' }
  const lines = { additions: 1, deletions: 0, changedFiles: 1 }
  const stands = { number: 2, title: 'Send receipts', url, state: 'open', draft: false, headSha: 'head-2', ...lines }
  const snapshot = { ...stands, repository: opens.path, words, checks: null, target: into, conflicts: null }
  const on = { task_id: '$task.id', connection_id: '$connection.id', product: 'github', kind: 'change' }
  const named = { external_id: '2', ref: 'kestrel/api#2', key: '#2', url }
  const work = { task_id: '$task.id', binding_id: { lastOf: 'repository_bindings' }, device_id: { lastOf: 'devices' }, access: 'read' }
  const place = { path: '/nowhere', base_ref: 'origin/main', branch: opens.source, toward: into, state: 'ready' }
  const change = { change_set_id: `chg_${digits}`, binding_id: { lastOf: 'repository_bindings' }, folder_id: `ws_${digits}` }
  const opened = { branch: opens.source, pull_request_url: url, pull_request_state: 'ready', updated_at: at }
  return [
    { into: 'folders', row: { id: `ws_${digits}`, ...under, ...work, ...place } },
    { into: 'change_sets', row: { id: `chg_${digits}`, ...under, task_id: '$task.id', state: 'published' } },
    { into: 'repository_changes', row: { id: `rchg_${digits}`, ...under, ...change, ...opened } },
    {
      into: 'external_links',
      row: { id: `xlink_${digits}`, ...under, ...on, ...named, snapshot, state: 'open', listening: 1, updated_at: at },
    },
  ]
}

const into = 'althar/retry-checkout'

/** A task with a pull request, and another stacked on it. */
export const stacked: Scenario['steps'] = [
  ...atWork,
  // What a lead left on its branch is the person's to push: what Althar does before a merge comes with sessions.
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 2, resolveConflicts: false, pushCommits: false } },
  { byHand: started },
  { byHand: [reached, ...commits('a.txt', 'one')] },
  models,
  { beside: ran },
  { call: 'OpenChange', with: task },
  { call: 'MarkReady', with: task },
  { host: [{ ...opens, target: into }] },
  { beside: above(into) },
  { call: 'RefreshTask', with: task },
]

/** One of a task's pull requests stacked on another, merged. */
export const stacks: ReadonlyArray<Scenario> = [
  {
    name: 'a stack merged from the bottom, the one above into main once the one below has merged',
    seed: 'fresh',
    folders,
    steps: [...stacked, { call: 'Merge', with: { ...task, head: 'head-2', url } }, { do: 'advance', ms: 30_000 }],
  },
  {
    name: 'a pull request its host won’t point on from the one below that merged, not merged there by Althar and not done merged there by hand',
    seed: 'fresh',
    folders,
    steps: [
      ...stacked,
      { host: [{ act: 'fail', method: 'editChange', reason: 'forbidden' }] },
      { call: 'Merge', with: { ...task, head: 'head-2', url }, refused: true },
      { call: 'Merge', with: { ...task, head: 'head-2', url }, refused: true },
      { do: 'advance', ms: 30_000 },
      { host: [{ act: 'merge', number: 2 }] },
      { do: 'advance', ms: 30_000 },
      { call: 'RefreshTask', with: task },
    ],
  },
]
