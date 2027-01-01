import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'

const worktree = '$worktrees/api/retry-checkout/api'
const RELEASE = 'release/0.8'

export const points = (toward: string | null, taskId = '$task.id') => ({ call: 'WorkToward', with: { taskId, toward } }) as const
/** How the thread and the board say it went. */
const looked: Scenario['steps'] = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
]

/** A release branch in the person's clone, further than main by a commit that says `text` in the README. */
export const release = (text: string): ReadonlyArray<ByHand> => [
  { git: ['switch', '-q', '-c', RELEASE], at: '$made.api' },
  { write: '$made.api/README.md', text },
  { git: ['commit', '-q', '-am', 'Start the release'], at: '$made.api' },
  { git: ['switch', '-q', 'main'], at: '$made.api' },
]

/** A task whose branch has a pull request open, the harness's host with the release branch the person has. */
const pulled: Scenario['steps'] = [
  ...atWork,
  models,
  {
    byHand: [
      reached,
      ...started,
      ...release('# api, 0.8\n'),
      { git: ['push', '-q', '$made.kestrel', RELEASE], at: '$made.api' },
      ...commits('a.txt', 'one'),
    ],
  },
  { beside: ran },
  { call: 'OpenChange', with: { taskId: '$task.id' } },
  ...looked,
  { call: 'RefreshTask', with: { taskId: '$task.id' } },
]

/** A file of a name git quotes where it lists it plainly, which the release branch and the task's both make. */
const CAFE = 'café “menu”.md'
const both: ReadonlyArray<ByHand> = [
  { git: ['switch', '-q', RELEASE], at: '$made.api' },
  { write: `$made.api/${CAFE}`, text: 'theirs\n' },
  { git: ['add', '-A'], at: '$made.api' },
  { git: ['commit', '-q', '-m', 'The menu'], at: '$made.api' },
  { git: ['push', '-q', '$made.kestrel', RELEASE], at: '$made.api' },
  { git: ['switch', '-q', 'main'], at: '$made.api' },
  ...commits(CAFE, 'ours'),
]

/** A task pointed at another branch once it is at work: its own commits go with it. */
export const towards: ReadonlyArray<Scenario> = [
  {
    name: 'a task moved to work toward a release branch and back, nothing of it pushed, its commits rebased',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...release('# api, 0.8\n'), ...commits('a.txt', 'one'), ...commits('b.txt', 'two')] },
      { ...points(null, 'task_missing'), refused: true },
      { ...points('not a name'), refused: true },
      points('nowhere/at-all'),
      ...looked,
      { ...points(RELEASE), command: 'the release' },
      { ...points(RELEASE), command: 'the release' },
      ...looked,
      points(`refs/heads/${RELEASE}`),
      // What isn't committed goes in first, as a work in progress.
      { byHand: [{ write: `${worktree}/left.txt`, text: 'left\n' }] },
      points(null),
      ...looked,
      // Taken off its branch, it stays as it is.
      { byHand: [{ git: ['switch', '-q', '--detach'], at: worktree }] },
      points(RELEASE),
      ...looked,
    ],
  },
  {
    name: 'a task’s commits that conflict with the branch it is moved to, which its lead is told of',
    seed: 'fresh',
    folders,
    steps: [...atWork, { byHand: [...release('# api, 0.8\n'), ...commits('README.md', '# api, rounded')] }, points(RELEASE), ...looked],
  },
  {
    name: 'a task with a pull request open moved to a release branch, on a fresh branch with a pull request of its own',
    seed: 'fresh',
    folders,
    steps: [...pulled, points(RELEASE), ...looked, { call: 'RefreshTask', with: { taskId: '$task.id' } }],
  },
  {
    name: 'a task with a pull request open whose commits conflict with the branch asked for, which stays where it was',
    seed: 'fresh',
    folders,
    // The host is asked about its pull request beside the move: whether the window reads the project again once or twice is no
    // part of what either does.
    compared: ['answers', 'database', 'disk'],
    steps: [
      ...pulled,
      {
        byHand: [
          { git: ['switch', '-q', '-c', 'other'], at: '$made.api' },
          { write: '$made.api/a.txt', text: 'other\n' },
          { git: ['add', '-A'], at: '$made.api' },
          { git: ['commit', '-q', '-m', 'Another'], at: '$made.api' },
          { git: ['switch', '-q', 'main'], at: '$made.api' },
        ],
      },
      points('other'),
      ...looked,
    ],
  },
  {
    name: 'a task’s file of an accented name that conflicts where it is moved to, rebased: said by its name',
    seed: 'fresh',
    folders,
    steps: [...atWork, { byHand: [...release('# api, 0.8\n'), ...both] }, points(RELEASE), ...looked],
  },
  {
    name: 'a pull request’s file of an accented name that conflicts where its task is moved to: said by its name',
    seed: 'fresh',
    folders,
    steps: [...pulled, { byHand: both }, points(RELEASE), ...looked],
  },
]
