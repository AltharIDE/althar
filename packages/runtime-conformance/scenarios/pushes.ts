import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import type { Put } from '../src/scenario/tables'

const token = 'made-up-for-a-test'
export const folders = {
  api: { git: 'committed', files: { 'README.md': '# api\n' }, remotes: { origin: 'https://github.test/kestrel/api.git' } },
  // What the harness's GitHub keeps of it: where a push there goes.
  kestrel: { git: 'started' },
} as const
/** The same, with the repository's own instructions for its reviewers. */
export const instructed = {
  ...folders,
  api: { ...folders.api, files: { ...folders.api.files, 'REVIEW.md': 'Every migration needs a down step.\n' } },
} as const
export const at = '2026-12-01T09:00:00.000Z'
const worktree = '$worktrees/api/retry-checkout/api'

/** The person's own git reaches it too. */
export const reached = { git: ['remote', 'set-url', '--push', 'origin', '$made.kestrel'], at: '$made.api' }
/**
 * A commit made in the task's worktree, or in another folder where that is said, of a file that says `text`: of a date of its own, written and committed, where that is
 * said, or in place of the last one.
 */
export const commits = (
  file: string,
  text: string,
  { dated, amend, at = worktree }: { readonly dated?: string; readonly amend?: true; readonly at?: string } = {},
): ReadonlyArray<ByHand> => [
  { write: `${at}/${file}`, text: `${text}\n` },
  { git: ['add', '-A'], at },
  { git: ['commit', '-q', ...(amend ? ['--amend'] : []), '-m', text], at, ...(dated === undefined ? {} : { dated }) },
]

/** A project with a task at work in a worktree of its own. */
export const atWork: Scenario['steps'] = [
  { watch: [] },
  { call: 'ConnectToken', with: { product: 'github', token }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'SetProjectRules', with: { projectId: '$project.id', expectedRevision: 1, resolveConflicts: false } },
  { call: 'CreateTask', with: { projectId: '$project.id', title: 'Retry checkout', repositories: ['api'] }, keep: 'task' },
  { watch: ['$task.threadId'] },
]

/** Agents' models are known, as they are once anyone looked: what names the reviewer of a change opened. */
export const models: Scenario['steps'][number] = { call: 'GetModels' }
/** The run its lead would have made of the task, over: what it committed is the person's to open. */
export const ran: ReadonlyArray<Put> = [
  { into: 'workflow_definitions', row: { id: `wdef_${'1'.repeat(32)}`, name: 'by hand', created_at: at } },
  {
    into: 'workflow_versions',
    row: {
      id: `wver_${'1'.repeat(32)}`,
      definition_id: `wdef_${'1'.repeat(32)}`,
      version: 1,
      content_hash: '1'.repeat(64),
      definition: {},
      created_at: at,
    },
  },
  {
    into: 'runs',
    row: {
      id: `run_${'1'.repeat(32)}`,
      project_id: '$project.id',
      task_id: '$task.id',
      workflow_version_id: `wver_${'1'.repeat(32)}`,
      policy_id: { lastOf: 'policies' },
      state: 'succeeded',
      created_at: at,
      ended_at: at,
    },
  },
]
const task = { taskId: '$task.id' }
/** A Ship an earlier Althar left under way on the task: at its review, which waits to begin where `waits`, or with no step yet. */
const stranded = (id: string, waits: boolean): ReadonlyArray<Put> => {
  const [projectId, digits] = ['$project.id', id.repeat(32)]
  const under = { project_id: projectId }
  const review: ReadonlyArray<Put> = [
    {
      into: 'nodes',
      row: {
        ...under,
        id: `node_${digits}`,
        execution_id: `wexe_${digits}`,
        node_key: 'review',
        type: 'agent',
        added_in_revision: 1,
        state: 'pending',
        created_at: at,
      },
    },
    {
      into: 'node_attempts',
      row: {
        ...under,
        id: `natt_${digits}`,
        node_id: `node_${digits}`,
        attempt_number: 1,
        run_attempt_id: `ratt_${digits}`,
        controller_generation: 1,
        state: 'held',
        hold_reason: 'machine_busy',
        output: { place: { how: 'start' }, since: at },
        admitted_at: at,
      },
    },
  ]
  return [
    {
      into: 'runs',
      row: {
        ...under,
        id: `run_${digits}`,
        task_id: '$task.id',
        workflow_version_id: `wver_${'1'.repeat(32)}`,
        policy_id: { lastOf: 'policies' },
        state: 'running',
        parameters: { steps: [{ key: 'implement', skipped: true }, { key: 'review' }, { key: 'publish' }], ships: { from: {}, heads: {} } },
        created_at: at,
      },
    },
    {
      into: 'run_attempts',
      row: {
        ...under,
        id: `ratt_${digits}`,
        run_id: `run_${digits}`,
        attempt_number: 1,
        device_id: { lastOf: 'devices' },
        controller_instance_id: { lastOf: 'runtime_instances' },
        state: 'active',
        started_at: at,
      },
    },
    {
      into: 'workflow_executions',
      row: {
        ...under,
        id: `wexe_${digits}`,
        run_id: `run_${digits}`,
        workflow_version_id: `wver_${'1'.repeat(32)}`,
        state: 'running',
        created_at: at,
      },
    },
    ...(waits ? review : []),
  ]
}
/** The harness's GitHub has main as the person's folder does. */
export const started: ReadonlyArray<ByHand> = [
  { git: ['config', 'receive.denyCurrentBranch', 'ignore'], at: '$made.kestrel' },
  { git: ['push', '-q', '$made.kestrel', 'main'], at: '$made.api' },
]
/** A worktree beside the task's first, on a branch of its own from main, and its row, as its lead's tool starts a change. */
export const beside = (folder: string) => `$worktrees/api/retry-checkout/${folder}`
export const change = (folder: string): ReadonlyArray<ByHand> => [
  { git: ['worktree', 'add', '-q', '-b', `althar/${folder}`, beside(folder), 'main'], at: '$made.api' },
]
export const changeRow = (id: string, name: string): Put => ({
  into: 'folders',
  row: {
    id: `ws_${id.repeat(32)}`,
    project_id: '$project.id',
    task_id: '$task.id',
    binding_id: { lastOf: 'repository_bindings' },
    device_id: { lastOf: 'devices' },
    access: 'write',
    path: beside(name.toLowerCase()),
    base_ref: 'main',
    branch: `althar/${name.toLowerCase()}`,
    state: 'ready',
    created_at: at,
    branched_at: at,
    name,
  },
})
/** The harness's GitHub has the task's branch on main, and Althar has seen it merge. */
export const merged = (number: number): Scenario['steps'] => [
  { byHand: [{ git: ['push', '-q', '$made.kestrel', 'HEAD:main'], at: worktree }] },
  { host: [{ act: 'merge', number }] },
  { call: 'RefreshTask', with: task },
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
      { byHand: commits('b.txt', 'two, again', { amend: true }) },
      { commitAt: worktree, keep: 'two' },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$two' }] } },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$two' }] } },
      { byHand: commits('c.txt', 'three', { amend: true }) },
      { commitAt: worktree, keep: 'three' },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$three' }] }, refused: true },
    ],
  },
  {
    name: 'a task’s branch with no pull request, its remote asked where it is as the person looks, never pushed and then pushed elsewhere',
    seed: 'fresh',
    folders,
    // Not the fresh reads' own answers: the remote is asked beside them, and may say before they are over or after.
    compared: ['answers › 9 ', 'answers › 11 ', 'answers › 15 ', 'database'],
    steps: [
      ...atWork,
      { byHand: commits('a.txt', 'one') },
      // Read as it is known here, then as the remote says it: that it has no such branch.
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetThread', with: { threadId: '$task.threadId', fresh: true } },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      // Pushed with nothing here to note it, then one more commit.
      { byHand: [{ git: ['push', '-q', '$made.kestrel', 'HEAD:refs/heads/althar/retry-checkout'], at: worktree }] },
      { byHand: commits('b.txt', 'two') },
      { call: 'GetThread', with: { threadId: '$task.threadId', fresh: true } },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task’s pull request opened once, pushed to, and the next one opened after it merged with only what came after',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: started },
      { call: 'OpenChange', with: task, refused: true },
      { byHand: [reached, ...commits('a.txt', 'one'), { write: `${worktree}/notes.txt`, text: 'not committed\n' }] },
      { call: 'OpenChange', with: task, refused: true },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      { call: 'OpenChange', with: task, refused: true },
      { call: 'MarkReady', with: task },
      { byHand: commits('b.txt', 'two') },
      { commitAt: worktree, keep: 'two' },
      { call: 'Push', with: { taskId: '$task.id', head: '$two' } },
      ...merged(1),
      { call: 'OpenChange', with: task, refused: true },
      { byHand: commits('c.txt', 'three') },
      { byHand: [{ write: `${worktree}/c.txt`, text: 'not committed\n' }] },
      { call: 'OpenChange', with: task, refused: true },
      { byHand: [{ git: ['checkout', '-q', '--', 'c.txt'], at: worktree }] },
      { call: 'OpenChange', with: task },
      { call: 'OpenChange', with: task, refused: true },
      { do: 'advance', ms: 30_000 },
    ],
  },
  {
    name: 'commits after a task’s pull request merged, left out: the task is done, and its next pull request has none of them',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: started },
      { byHand: [reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'LeaveOutCommits', with: task },
      { call: 'OpenChange', with: task },
      { call: 'MarkReady', with: task },
      ...merged(1),
      { byHand: commits('b.txt', 'two') },
      { call: 'LeaveOutCommits', with: task },
      { call: 'LeaveOutCommits', with: task },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'OpenChange', with: task, refused: true },
      { byHand: commits('c.txt', 'three') },
      { call: 'OpenChange', with: task },
      { byHand: commits('d.txt', 'four') },
      { call: 'LeaveOutCommits', with: { taskId: 'task_missing' }, refused: true },
      { do: 'advance', ms: 30_000 },
    ],
  },
  {
    name: 'a change of a task’s kept together with its first, and another dropped, what it hadn’t committed committed first',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, ...commits('a.txt', 'one'), ...change('docs'), ...change('sizes')] },
      { beside: [changeRow('2', 'Docs'), changeRow('3', 'Sizes')] },
      { call: 'JoinChanges', with: { ...task, change: 'Nowhere' }, refused: true },
      { call: 'JoinChanges', with: { ...task, change: 'Docs', into: 'Nowhere' }, refused: true },
      { byHand: [{ write: `${beside('docs')}/docs.md`, text: 'how\n' }] },
      { call: 'JoinChanges', with: { ...task, change: 'Docs' }, refused: true },
      {
        byHand: [
          { git: ['add', '-A'], at: beside('docs') },
          { git: ['commit', '-q', '-m', 'docs'], at: beside('docs') },
        ],
      },
      { call: 'JoinChanges', with: { ...task, change: 'docs' } },
      { byHand: [{ write: `${beside('sizes')}/sizes.txt`, text: 'tall\n' }] },
      { call: 'DropChange', with: { ...task, change: 'Nowhere' }, refused: true },
      { call: 'DropChange', with: { ...task, change: 'althar/sizes' } },
      { call: 'DropChange', with: { ...task, change: 'althar/retry-checkout' }, refused: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task’s branch merged into main here at the head the person saw, never over what they have there, and pushed after',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached] },
      {
        byHand: [
          { git: ['fetch', '-q', '$made.kestrel', 'main:refs/remotes/origin/main'], at: '$made.api' },
          { git: ['branch', '-q', '--set-upstream-to=origin/main', 'main'], at: '$made.api' },
        ],
      },
      { byHand: [...commits('a.txt', 'one'), ...commits('README.md', '# api, retried')] },
      { commitAt: worktree, keep: 'one' },
      // Nothing of the task's is on main yet to push.
      { call: 'PushHere', with: task },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'web', head: '$one' }] }, refused: true },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '0'.repeat(40) }] }, refused: true },
      // The person has a change of their own to a file it changes, and a file where it puts one.
      { byHand: [{ write: '$made.api/README.md', text: '# mine\n' }] },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] }, refused: true },
      {
        byHand: [
          { git: ['checkout', '-q', '--', 'README.md'], at: '$made.api' },
          { write: '$made.api/a.txt', text: 'mine\n' },
        ],
      },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] }, refused: true },
      { byHand: [{ git: ['clean', '-q', '-f'], at: '$made.api' }] },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] } },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] }, refused: true },
      // Where the person saw main isn't where it is.
      { call: 'PushHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '0'.repeat(40) }] }, refused: true },
      { call: 'PushHere', with: task },
    ],
  },
  {
    name: 'a task’s branch that conflicts with main here, merged with a merge commit once its lead has settled it',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: commits('README.md', '# api, retried') },
      { commitAt: worktree, keep: 'one' },
      {
        byHand: [
          { write: '$made.api/README.md', text: '# api, limited\n' },
          { git: ['commit', '-qam', 'Limit'], at: '$made.api' },
        ],
      },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] }, refused: true },
      { byHand: [{ git: ['merge', '-q', '-X', 'ours', '--no-edit', 'main'], at: worktree }] },
      { byHand: [{ git: ['commit', '-q', '--allow-empty', '-m', 'Main went on'], at: '$made.api' }] },
      { commitAt: worktree, keep: 'two' },
      { call: 'MergeHere', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$two' }] } },
    ],
  },
  {
    name: 'a Ship left waiting on a merged task, and one cut short before its first step, ended as Althar starts with nothing sent',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      ...merged(1),
      { byHand: commits('b.txt', 'two') },
      { beside: stranded('2', true) },
      { relaunch: 'quit' },
      { beside: stranded('3', false) },
      { relaunch: 'crash' },
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task’s folder on a branch looked at, which never goes up as the task’s, and its own sent with no tag beside it',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      { commitAt: worktree, keep: 'one' },
      models,
      { beside: ran },
      { byHand: [{ git: ['checkout', '-q', '-b', 'fix-login'], at: worktree }, ...commits('theirs.txt', 'theirs')] },
      { call: 'OpenChange', with: task, refused: true },
      { call: 'PushBranch', with: { taskId: '$task.id', heads: [{ repository: 'api', head: '$one' }] }, refused: true },
      { byHand: [{ git: ['checkout', '-q', '--detach'], at: worktree }] },
      { call: 'OpenChange', with: task, refused: true },
      {
        byHand: [
          { git: ['checkout', '-q', 'althar/retry-checkout'], at: worktree },
          { git: ['config', 'push.followTags', 'true'], at: worktree },
          { git: ['tag', '-a', 'mine', '-m', 'Mine alone'], at: worktree },
        ],
      },
      { call: 'OpenChange', with: task },
      { byHand: [{ git: ['checkout', '-q', 'fix-login'], at: worktree }] },
      { commitAt: worktree, keep: 'theirs' },
      { call: 'Push', with: { taskId: '$task.id', head: '$theirs' }, refused: true },
      { byHand: [{ git: ['checkout', '-q', 'althar/retry-checkout'], at: worktree }] },
      { call: 'Merge', with: { taskId: '$task.id', head: '$theirs' }, refused: true },
      { call: 'Merge', with: { taskId: '$task.id', head: '$one' } },
      { do: 'advance', ms: 30_000 },
    ],
  },
  {
    name: 'a task’s pull request the host refused, opened at the next press, closed, and opened again from what came after',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected' }] },
      { call: 'OpenChange', with: task, refused: true },
      { call: 'OpenChange', with: task },
      { call: 'ClosePullRequest', with: { taskId: '$task.id', url: 'https://github.test/kestrel/api/pull/1', deleteBranch: false } },
      { call: 'OpenChange', with: task, refused: true },
      { byHand: commits('b.txt', 'two') },
      { call: 'OpenChange', with: task },
      { do: 'advance', ms: 30_000 },
    ],
  },
  {
    name: 'a task’s pull request rewritten since it was pushed, replaced as the person saw it, and one with someone else’s commit',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: task },
      { commitAt: worktree, keep: 'one' },
      { byHand: commits('a.txt', 'one, again', { amend: true }) },
      { commitAt: worktree, keep: 'again' },
      { call: 'Push', with: { taskId: '$task.id', head: '$again' }, refused: true },
      { call: 'ReplacePullRequest', with: { taskId: '$task.id', head: '$again', replaces: '$again' }, refused: true },
      { call: 'ReplacePullRequest', with: { taskId: '$task.id', head: '$again', replaces: '$one' } },
      { call: 'ReplacePullRequest', with: { taskId: '$task.id', head: '$again', replaces: '$one' } },
      // Someone else's commit on its branch, made in the person's own folder.
      {
        byHand: [
          { git: ['fetch', '-q', '$made.kestrel', 'althar/retry-checkout'], at: '$made.api' },
          { git: ['checkout', '-q', 'FETCH_HEAD'], at: '$made.api' },
          { write: '$made.api/theirs.txt', text: 'theirs\n' },
          { git: ['add', '-A'], at: '$made.api' },
          { git: ['commit', '-q', '-m', 'theirs'], at: '$made.api' },
          { git: ['push', '-q', '$made.kestrel', 'HEAD:althar/retry-checkout'], at: '$made.api' },
          { git: ['checkout', '-q', 'main'], at: '$made.api' },
        ],
      },
      { byHand: commits('b.txt', 'two') },
      { commitAt: worktree, keep: 'two' },
      { call: 'Push', with: { taskId: '$task.id', head: '$two' }, refused: true },
      { call: 'MergeNote', with: task },
      { do: 'advance', ms: 30_000 },
    ],
  },
]
