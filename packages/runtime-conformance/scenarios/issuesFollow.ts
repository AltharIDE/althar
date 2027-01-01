import type { Scenario } from '../src/index'
import { commits, folders, models, ran, reached, started } from './pushes'

const worktree = '$worktrees/api/retry-checkout/api'
const task = { taskId: '$task.id' }
const soon = { do: 'advance', ms: 2_000 } as const

/** A task made from three issues of the harness's GitHub, one done in part, with a commit that waits for its pull request. */
const fromIssues: Scenario['steps'] = [
  { call: 'SetCoAuthor', with: { on: false } },
  { watch: [] },
  { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  {
    host: [
      { act: 'issue', ref: 'kestrel/api#13', title: 'Receipts have no tax' },
      { act: 'issue', ref: 'kestrel/api#14', title: 'Receipts are late' },
    ],
  },
  {
    call: 'CreateTask',
    with: { projectId: '$project.id', title: 'Retry checkout', repositories: ['api'], issue: '#12', issues: ['#13', '#14'] },
    keep: 'task',
  },
  { watch: ['$project.coordinatorThreadId', '$task.threadId'] },
  { call: 'SetTaskIssuePart', with: { ...task, partOf: true, issue: '#13' } },
]
/** The host has the task's branch on main, and Althar sees it merge. */
const merged: Scenario['steps'] = [
  { byHand: [{ git: ['push', '-q', '$made.kestrel', 'HEAD:main'], at: worktree }] },
  { host: [{ act: 'merge', number: 1 }] },
  { call: 'RefreshTask', with: task },
  soon,
]
const looked: Scenario['steps'] = [
  { call: 'GetCoordinator', with: { projectId: '$project.id' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
]

export const issuesFollow: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s issues as its pull request merges: each closed, said to the coordinator, and one it did part of told what landed',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    steps: [
      ...fromIssues,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      soon,
      ...merged,
      ...looked,
    ],
  },
  {
    name: 'a task’s issues as its pull request merges where issues are moved by hand: only the one it did part of is told',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    steps: [
      ...fromIssues,
      { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 2, moveIssues: false } },
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      soon,
      ...merged,
      ...looked,
    ],
  },
]
