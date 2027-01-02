import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import { goesBy, type Step, works } from './turns'

const worktree = '$worktrees/api/retry-checkout/api'
const thread = '$task.threadId'
const task = { taskId: '$task.id' }

const looked: ReadonlyArray<Step> = [
  { call: 'GetBoard', with: { projectId: '$project.id' } },
  { call: 'GetThread', with: { threadId: thread } },
]

/** The task's project has its lead resolve what conflicts, or no longer does. */
const resolves = (on: boolean): Step => ({ call: 'SetProjectRules', with: { projectId: '$project.id', resolveConflicts: on } })

/** Main says something else where the task did, here, and on its host where `there`. */
const mainSays = (text: string, there = false): Step => ({
  byHand: [
    { write: '$made.api/README.md', text: `${text}\n` },
    { git: ['commit', '-qam', text], at: '$made.api' },
    ...(there ? [{ git: ['push', '-q', 'origin', 'main'], at: '$made.api' } satisfies ByHand] : []),
  ],
})

/** A lead at rest on a task that has committed what it was asked for, its project leaving conflicts to the person. */
const atRest: ReadonlyArray<Step> = [
  // Its commits are as git makes them, whoever it was that did.
  { call: 'SetCoAuthor', with: { on: false } },
  ...atWork,
  { byHand: [...started, reached, ...commits('README.md', '# api, retried')] },
  models,
  { beside: ran },
  { call: 'StartSession', with: { threadId: thread, agentId: 'codex' } },
  goesBy,
]

const merges = { ...task, heads: [{ repository: 'api', head: '$head' }] }
const ready = [{ say: 'Ready.' }] as const

/** Looks at a pull request go on beside its lead's turns, each written before or after: what is asked, pushed and kept of it. */
const kept = [
  'conflict_resolutions',
  'thread_items',
  'user_inputs',
  'folders',
  'repository_changes',
  'external_links',
  'tasks',
  'attention_requests',
]
const compared = ['answers', 'disk', ...kept.map((table) => `database › ${table} `)]

/** What a task's branch conflicts with, its lead's to resolve on its own. */
export const resolving: ReadonlyArray<Scenario> = [
  {
    name: 'a conflict with main here, its lead’s as its project says so, then one it can’t resolve, asked once more and left to the person',
    seed: 'fresh',
    folders,
    turns: {
      lead: [ready, [{ merge: 'main' }, { say: 'Merged.' }], [{ say: 'I can’t.' }], [{ say: 'I still can’t.' }], [{ merge: 'main' }]],
    },
    steps: [
      ...atRest,
      mainSays('# api, limited'),
      resolves(true),
      goesBy,
      ...looked,
      mainSays('# api, limited twice'),
      { do: 'advance', ms: 120_000 },
      goesBy,
      goesBy,
      ...looked,
      // What it was given back for hasn't moved: turned on again, the task's lead isn't asked again.
      { call: 'SetTaskResolveConflicts', with: { ...task, resolveConflicts: false } },
      { call: 'SetTaskResolveConflicts', with: { ...task, resolveConflicts: true } },
      ...looked,
      { call: 'ResolveConflictsNow', with: task },
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a merge here that conflicts, its lead’s to resolve, who is stopped as it does',
    seed: 'fresh',
    folders,
    turns: { lead: [ready, [{ say: 'Merging.' }, { steered: 'takes' }]] },
    steps: [
      ...atRest,
      resolves(true),
      mainSays('# api, limited'),
      { commitAt: worktree, keep: 'head' },
      { call: 'MergeHere', with: merges, refused: true },
      works,
      { call: 'MergeHere', with: merges, refused: true, during: true },
      { call: 'GetBoard', with: { projectId: '$project.id' }, during: true },
      { call: 'StopSession', with: { threadId: thread } },
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a pull request that conflicts, the merge its lead made pushed, and what its checks then found fixed and pushed too',
    seed: 'fresh',
    folders,
    compared,
    turns: {
      lead: [ready, [{ merge: 'origin/main' }, { say: 'Merged.' }], [{ commit: 'fixed.txt', message: 'Fix' }, { say: 'Fixed.' }]],
    },
    steps: [
      ...atRest,
      { call: 'OpenChange', with: task },
      // The host is told where each push left the branch, as its own copy of the repository isn't what it answers from.
      { commitAt: worktree, keep: 'opened' },
      { host: [{ act: 'push', number: 1, head: '$opened' }] },
      { call: 'RefreshTask', with: task },
      mainSays('# api, limited', true),
      { host: [{ act: 'conflict', number: 1, yes: true }] },
      resolves(true),
      goesBy,
      { call: 'RefreshTask', with: task },
      { commitAt: worktree, keep: 'merge' },
      ...looked,
      {
        host: [
          { act: 'checks', number: 1, checks: [{ name: 'verify', state: 'failed' }] },
          { act: 'push', number: 1, head: '$merge' },
        ],
      },
      { call: 'RefreshTask', with: task },
      { do: 'advance', ms: 240_000 },
      { call: 'RefreshTask', with: task },
      // The host has the fix as it is pushed, and runs its checks afresh on it.
      { host: [{ act: 'checks', number: 1, checks: [{ name: 'verify', state: 'running' }] }] },
      goesBy,
      { call: 'RefreshTask', with: task },
      { commitAt: worktree, keep: 'fix' },
      ...looked,
      {
        host: [
          { act: 'checks', number: 1, checks: [{ name: 'verify', state: 'passed' }] },
          { act: 'push', number: 1, head: '$fix' },
        ],
      },
      { call: 'RefreshTask', with: task },
      ...looked,
    ],
  },
  {
    name: 'a pull request someone else pushed to, which its lead is told once to bring in, and again as they push once more',
    seed: 'fresh',
    folders,
    compared,
    turns: { lead: [ready, [{ say: 'I will.' }], [{ say: 'Again.' }]] },
    steps: [
      ...atRest,
      { call: 'OpenChange', with: task },
      ...[1, 2].flatMap((time): ReadonlyArray<Step> => [
        {
          byHand: [
            { git: ['fetch', '-q', '$made.kestrel', 'althar/retry-checkout'], at: '$made.api' },
            { git: ['switch', '-q', '--detach', 'FETCH_HEAD'], at: '$made.api' },
            { write: '$made.api/theirs.txt', text: `${time}\n` },
            { git: ['add', '-A'], at: '$made.api' },
            { git: ['commit', '-q', '-m', `Theirs ${time}`], at: '$made.api' },
            { git: ['push', '-q', '$made.kestrel', 'HEAD:althar/retry-checkout'], at: '$made.api' },
          ],
        },
        { commitAt: '$made.api', keep: `theirs${time}` },
        { host: [{ act: 'push', number: 1, head: `$theirs${time}` }] },
        { call: 'RefreshTask', with: task },
        goesBy,
        { call: 'RefreshTask', with: task },
        ...looked,
      ]),
    ],
  },
  {
    name: 'a conflict put to its lead but for one write: nothing is said of it until it can be, and it is asked once',
    seed: 'fresh',
    folders,
    compared,
    turns: { lead: [ready, [{ merge: 'main' }, { say: 'Merged.' }]] },
    steps: [
      ...atRest,
      mainSays('# api, limited'),
      { beside: [{ refuses: 'INSERT', of: 'thread_items', when: `NEW.content LIKE '%conflicts with%'` }] },
      resolves(true),
      { call: 'ResolveConflictsNow', with: task },
      ...looked,
      { beside: [{ takes: 'thread_items' }] },
      { call: 'ResolveConflictsNow', with: task },
      goesBy,
      ...looked,
    ],
  },
]
