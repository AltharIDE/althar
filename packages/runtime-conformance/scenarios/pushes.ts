import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'

const token = 'made-up-for-a-test'
const folders = {
  api: { git: 'committed', files: { 'README.md': '# api\n' }, remotes: { origin: 'https://github.test/kestrel/api.git' } },
  // What the harness's GitHub keeps of it: where a push there goes.
  kestrel: { git: 'started' },
} as const
const worktree = '$worktrees/api/retry-checkout/api'

/** The person's own git reaches it too. */
const reached = { git: ['remote', 'set-url', '--push', 'origin', '$made.kestrel'], at: '$made.api' }
/** A commit made in the task's worktree, of a file that says `text`. */
const commits = (file: string, text: string, ...how: ReadonlyArray<string>): ReadonlyArray<ByHand> => [
  { write: `${worktree}/${file}`, text: `${text}\n` },
  { git: ['add', '-A'], at: worktree },
  { git: ['commit', '-q', ...how, '-m', text], at: worktree },
]

/** A project with a task at work in a worktree of its own. */
const atWork: Scenario['steps'] = [
  { watch: [] },
  { call: 'ConnectToken', with: { product: 'github', token }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  { call: 'CreateTask', with: { projectId: '$project.id', title: 'Retry checkout', repositories: ['api'] }, keep: 'task' },
  { watch: ['$task.threadId'] },
]

export const pushes: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s branch with no pull request pushed up to what the person saw',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [reached, ...commits('a.txt', 'one')] },
      { commitAt: worktree, keep: 'one' },
      { byHand: commits('b.txt', 'two') },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] } },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'web', head: '$one' }] }, refused: true },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '0'.repeat(40) }] }, refused: true },
      { byHand: commits('b.txt', 'two, again', '--amend') },
      { commitAt: worktree, keep: 'two' },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$two' }] } },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$two' }] } },
      { byHand: commits('c.txt', 'three', '--amend') },
      { commitAt: worktree, keep: 'three' },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$three' }] }, refused: true },
    ],
  },
]
