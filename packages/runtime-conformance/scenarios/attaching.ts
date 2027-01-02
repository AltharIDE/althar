import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { atWork, commits, folders, started } from './pushes'

const path = ['kestrel', 'api']
const worktree = '$worktrees/api/retry-checkout/api'
const task = { taskId: '$task.id' }
const link = (number: number) => `https://github.test/kestrel/api/pull/${number}`
const attaches = (pullRequest: string, start?: boolean) => ({ ...task, pullRequest, ...(start === undefined ? {} : { start }) })

/** Someone's branch on the harness's GitHub, a commit ahead of main, made beside the person's own work. */
export const theirs = (branch: string): ReadonlyArray<ByHand> => [
  { git: ['checkout', '-q', '-b', branch], at: '$made.api' },
  { write: '$made.api/theirs.txt', text: 'theirs\n' },
  { git: ['add', '-A'], at: '$made.api' },
  { git: ['commit', '-q', '-m', 'Theirs'], at: '$made.api' },
  { git: ['push', '-q', '$made.kestrel', branch], at: '$made.api' },
]
const back: ReadonlyArray<ByHand> = [{ git: ['checkout', '-q', 'main'], at: '$made.api' }]
/** Its pull request there, open at the commit it has. */
export const opens = (source: string, more: { readonly state?: 'closed' } = {}): Scenario['steps'] => [
  { commitAt: '$made.api', keep: 'theirs' },
  { host: [{ act: 'open', path, title: 'Retry checkout', author: 'sam', source, headSha: '$theirs', ...more }] },
  { byHand: back },
]

/** What says how attaching stands: the task's own branch is where git has it, and its card and thread say so. */
export const compared = [
  'answers',
  'disk',
  ...['external_links', 'repository_changes', 'change_sets', 'thread_items', 'tasks', 'folders'].map((table) => `database › ${table} `),
]

/** A task attached to a pull request someone else opened (AttachPullRequest). */
export const attaching: ReadonlyArray<Scenario> = [
  {
    name: 'a task attached to a pull request it asked about first, its own commit kept on top, then to one already its own, and refused for one that isn’t there',
    seed: 'fresh',
    folders,
    compared,
    steps: [
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      { call: 'AttachPullRequest', with: attaches('not a number'), refused: true },
      { call: 'AttachPullRequest', with: attaches('#9'), refused: true },
      { call: 'AttachPullRequest', with: attaches('https://github.test/kestrel/other/pull/1'), refused: true },
      { byHand: commits('mine.txt', 'mine') },
      { call: 'AttachPullRequest', with: attaches('#1') },
      { call: 'AttachPullRequest', with: attaches(link(1), true) },
      { do: 'advance', ms: 1_000 },
      { call: 'AttachPullRequest', with: attaches('1') },
      { do: 'advance', ms: 30_000 },
    ],
  },
  {
    name: 'a task with nothing of its own started again from a pull request, one closed, one from its own branch and one another task follows refused',
    seed: 'fresh',
    folders,
    compared,
    steps: [
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      { byHand: theirs('sam/later') },
      ...opens('sam/later', { state: 'closed' }),
      { call: 'AttachPullRequest', with: attaches('#2', true), refused: true },
      { byHand: [{ write: `${worktree}/loose.txt`, text: 'not committed\n' }] },
      { call: 'AttachPullRequest', with: attaches('#1', true), refused: true },
      { byHand: [{ git: ['clean', '-fdq'], at: worktree }] },
      { call: 'AttachPullRequest', with: attaches('#1') },
      { call: 'AttachPullRequest', with: attaches('#1', true) },
      { do: 'advance', ms: 1_000 },
      { call: 'CreateTask', with: { projectId: '$project.id', title: 'Another', repositories: ['api'] }, keep: 'other' },
      { call: 'AttachPullRequest', with: { taskId: '$other.id', pullRequest: '#1', start: true }, refused: true },
    ],
  },
]
