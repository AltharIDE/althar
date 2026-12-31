import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'

type Steps = Scenario['steps']

const worktree = '$worktrees/api/retry-checkout/api'
const task = { taskId: '$task.id' }

/** The task at work, in a project that has its lead resolve what conflicts, as each does until the person says otherwise. */
const working: Steps = atWork.filter((step) => !('call' in step && step.call === 'SetProjectRules'))

/** What says why a conflict isn't its lead's: the task's card, and its thread. */
const looked: Steps = [
  { call: 'GetBoard', with: { projectId: '$project.id' } },
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
]

/** Stopped, its conflicts are the person's until they say so. */
const stopped: Steps[number] = { beside: [...ran, { last: 'runs', set: { state: 'suspended', ended_at: null } }] }

const inApi = (text: string): ReadonlyArray<ByHand> => [
  { write: '$made.api/README.md', text: `${text}\n` },
  { git: ['commit', '-qam', text], at: '$made.api' },
]

/** The branch takes main in, keeping what it has. */
const settles = (main: string): Steps[number] => ({
  byHand: [{ git: ['merge', '-q', '-X', 'ours', '--no-edit', main], at: worktree }],
})

/** What a task's branch conflicts with, looked for by merging it here, and why its lead isn't asked. */
export const conflicts: ReadonlyArray<Scenario> = [
  {
    name: 'a branch that conflicts with main here, found as the person looks and every few turns, until it merges cleanly',
    seed: 'fresh',
    folders,
    steps: [
      ...working,
      { byHand: commits('README.md', '# api, retried') },
      { call: 'LookForConflicts', with: { projectId: '$project.id' } },
      { byHand: inApi('# api, limited') },
      { call: 'ResolveConflictsNow', with: task },
      ...looked,
      stopped,
      { call: 'LookForConflicts', with: { projectId: '$project.id' } },
      ...looked,
      // Main is called something else, so there's nothing to merge it with.
      { byHand: [{ git: ['branch', '-m', 'main', 'trunk'], at: '$made.api' }] },
      { do: 'advance', ms: 120_000 },
      ...looked,
      { byHand: [{ git: ['branch', '-m', 'trunk', 'main'], at: '$made.api' }] },
      settles('main'),
      { call: 'ResolveConflictsNow', with: task },
      ...looked,
      { call: 'ResolveConflictsNow', with: { taskId: 'task_gone' } },
      { call: 'LookForConflicts', with: { projectId: 'proj_gone' } },
    ],
  },
  {
    name: 'a pull request whose main moved on its host, which says nothing of it, found to conflict here',
    seed: 'fresh',
    folders,
    steps: [
      ...working,
      { byHand: [...started, reached, ...commits('README.md', '# api, retried')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      ...looked,
      { beside: [{ last: 'runs', set: { state: 'suspended', ended_at: null } }] },
      { byHand: [...inApi('# api, limited'), { git: ['push', '-q', 'origin', 'main'], at: '$made.api' }] },
      { do: 'advance', ms: 120_000 },
      ...looked,
      { call: 'SetTaskResolveConflicts', with: { ...task, resolveConflicts: false } },
      { call: 'LookForConflicts', with: { projectId: '$project.id' } },
      ...looked,
      settles('main'),
      { call: 'ResolveConflictsNow', with: task },
      ...looked,
    ],
  },
]
