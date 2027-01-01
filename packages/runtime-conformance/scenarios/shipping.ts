import type { Put, Scenario } from '../src/index'
import { holds, lets, pushing, stoppedAs } from './resuming'
import { at, atWork, commits, folders, models, ran, reached, started } from './pushes'

const worktree = '$worktrees/api/retry-checkout/api'
const task = { taskId: '$task.id' }
export const goes = (far: 'push' | 'ready' | 'merge') => ({ ...task, route: { review: false, far } })

/** The run its lead made of the task, over, with a plan of its lead's step alone that ends in a draft. */
export const planned: ReadonlyArray<Put> = ran.map((put) => {
  if (put.into !== 'runs') return put
  const steps = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }]
  return { ...put, row: { ...put.row, parameters: { steps, reason: null, end: 'draft' } } }
})
/** A task with its pull request open, #1, and nothing that waits. */
export const opened: Scenario['steps'] = [
  // Its commits go up as they were made, so the host can be told of one before Althar pushes it.
  { call: 'SetCoAuthor', with: { on: false } },
  ...atWork,
  { byHand: [...started, reached, ...commits('a.txt', 'one')] },
  models,
  { beside: planned },
  { call: 'OpenChange', with: task },
]
/** A commit that waits for Ship, which the host says #`number` is at from now on, as it is once it is pushed. */
export const waits = (file: string, text: string, number: number): Scenario['steps'] => [
  { byHand: commits(file, text) },
  { commitAt: worktree, keep: text },
  { host: [{ act: 'push', number, head: `$${text}` }] },
]
/** The host has the task's branch on main, and Althar has seen it merge. */
const merged = (number: number): Scenario['steps'] => [
  { byHand: [{ git: ['push', '-q', '$made.kestrel', 'HEAD:main'], at: worktree }] },
  { host: [{ act: 'merge', number }] },
  { call: 'RefreshTask', with: task },
]
/** How its check stands at the commit kept as `to`: said of the head a pull request opened with, so its head comes after. */
export const checks = (number: number, state: 'running' | 'passed', to: string) =>
  ({
    host: [
      { act: 'checks', number, checks: [{ name: 'build', state }] },
      { act: 'push', number, head: `$${to}` },
    ],
  }) as const
const sweep = { do: 'advance', ms: 30_000 } as const
const soon = { do: 'advance', ms: 1_000 } as const
const minute = { do: 'advance', ms: 60_000 } as const
const tells = (body: string) => ({ call: 'Send', with: { threadId: '$task.threadId', body, disposition: 'after_current' } }) as const

/** A turn Althar's own words began, over: what was committed in it is its lead's, not the person's by hand. */
const turned: ReadonlyArray<Put> = [
  {
    into: 'provider_sessions',
    row: {
      id: `sess_${'1'.repeat(32)}`,
      project_id: '$project.id',
      thread_id: '$task.threadId',
      agent_id: 'codex',
      state: 'completed',
      started_at: at,
      ended_at: at,
    },
  },
  {
    into: 'turn_deliveries',
    row: {
      id: `turn_${'1'.repeat(32)}`,
      project_id: '$project.id',
      thread_id: '$task.threadId',
      provider_session_id: `sess_${'1'.repeat(32)}`,
      controller_generation: 1,
      state: 'completed',
      requested_at: at,
      delivered_at: at,
      ended_at: at,
    },
  },
]
/** The project's rules leave every push to the person, then push what its leads commit on their own again. */
const pushesAgain: Scenario['steps'] = [
  { call: 'SetProjectRules', with: { projectId: '$project.id', pushCommits: false } },
  { call: 'SetProjectRules', with: { projectId: '$project.id', pushCommits: true } },
  soon,
]

/** What a Ship does and says, its host asked for what and how often: not when, beside it, what listens to the host looks. */
const does = [
  'record_events',
  'runs',
  'node_attempts',
  'thread_items',
  'mutation_receipts',
  'repository_changes',
  'attention_requests',
  'decisions',
  'tasks',
]
export const compared = ['answers', 'disk', ...does.map((table) => `database › ${table} `)]

/** Ship, how far it goes, and what a person says of one that is under way or couldn't go up. */
export const shipping: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s later commits shipped to its open pull request, and to the next one after it merged, and refused where nothing waits',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    steps: [
      ...opened,
      { call: 'Ship', with: goes('push'), refused: true },
      ...waits('b.txt', 'two', 1),
      { call: 'Ship', with: goes('push') },
      soon,
      { call: 'Ship', with: goes('push'), refused: true },
      { call: 'RouteShip', with: goes('ready'), refused: true },
      ...waits('c.txt', 'three', 1),
      { call: 'Ship', with: goes('ready') },
      soon,
      ...merged(1),
      { byHand: commits('d.txt', 'four') },
      { call: 'Ship', with: { ...goes('push'), change: 'nobody’s' }, refused: true },
      { call: 'Ship', with: goes('push') },
      soon,
      sweep,
    ],
  },
  {
    name: 'a Ship as far as merged: turned back while its checks run, carried on after a restart, merged once green',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    steps: [
      ...opened,
      { host: [{ act: 'requires', checks: ['build'] }] },
      ...waits('b.txt', 'two', 1),
      checks(1, 'running', 'two'),
      { call: 'Ship', with: goes('merge') },
      soon,
      { call: 'RouteShip', with: goes('ready') },
      soon,
      ...waits('c.txt', 'three', 1),
      checks(1, 'running', 'three'),
      { call: 'Ship', with: goes('merge') },
      sweep,
      { relaunch: 'quit' },
      soon,
      checks(1, 'passed', 'three'),
      sweep,
    ],
  },
  {
    name: 'a Ship as far as merged, stopped as its push is refused, and stopped again as it pushes once more: nothing merges until it is carried on',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    steps: [
      // Before it is connected: the TypeScript has a host as it was then, and wouldn't see it say so later.
      { host: [{ act: 'requires', checks: ['build'] }] },
      ...opened,
      ...waits('b.txt', 'two', 1),
      checks(1, 'passed', 'two'),
      sweep,
      { byHand: [{ git: ['config', 'receive.hideRefs', 'refs/heads'], at: '$made.kestrel' }] },
      { call: 'Ship', with: goes('merge') },
      soon,
      { call: 'StopTask', with: task },
      holds,
      ...stoppedAs(pushing, lets),
      soon,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      sweep,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'ResumeTask', with: task },
      sweep,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a Ship its host refused, pressed afresh, tried again, and gone on without',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    steps: [
      ...opened,
      ...merged(1),
      { byHand: commits('b.txt', 'two') },
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected', message: 'No.' }] },
      { call: 'Ship', with: goes('push') },
      soon,
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected', message: 'Still no.' }] },
      { call: 'Ship', with: goes('push') },
      soon,
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'wait' } }, refused: true },
      { call: 'AnswerStuck', with: { attentionId: 'attn_missing', answer: { kind: 'abandon' } }, refused: true },
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected', message: 'Not yet.' }] },
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'retry', agentId: 'codex' } } },
      soon,
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'abandon' } } },
      soon,
    ],
  },
  {
    name: 'a pull request merged now with what waits here, at the head the person saw',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    steps: [
      ...opened,
      { commitAt: worktree, keep: 'one' },
      { byHand: commits('b.txt', 'two') },
      { commitAt: worktree, keep: 'two' },
      { call: 'Merge', with: { ...task, head: '$one', how: 'now', bypassQueue: true }, refused: true },
      { host: [{ act: 'push', number: 1, head: '$two' }] },
      { call: 'RefreshTask', with: task },
      { call: 'Merge', with: { ...task, head: '$two', how: 'now' } },
      soon,
    ],
  },
  {
    name: 'what a lead left goes up once its project’s rules push it, not over what someone else pushed nor with what the person committed by hand',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    steps: [
      ...opened,
      { beside: turned },
      ...waits('b.txt', 'two', 1),
      ...pushesAgain,
      ...pushesAgain,
      { byHand: [...commits('c.txt', 'three'), { git: ['push', '-q', '$made.kestrel', 'HEAD:althar/retry-checkout'], at: worktree }] },
      { byHand: commits('d.txt', 'four') },
      ...pushesAgain,
      { byHand: commits('e.txt', 'five', { dated: '2026-12-01T12:00:00Z' }) },
      ...pushesAgain,
      { call: 'Merge', with: { ...task, head: '$two' }, refused: true },
    ],
  },
  {
    name: 'what a lead commits in a turn the person’s words began, held for Ship as it ends, and a branch its folder was left on, a change of its own',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared: [...compared, 'database › folders ', 'database › turn_deliveries ', 'database › user_inputs '],
    turns: {
      lead: [[{ say: 'Ready.' }], [{ commit: 'b.txt', message: 'two' }, { say: 'Done.' }], [{ say: 'It is.' }], [{ say: 'Still.' }]],
    },
    steps: [
      ...opened,
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      tells('Retry twice.'),
      minute,
      { byHand: [{ git: ['switch', '-q', '-c', 'by-its-lead'], at: worktree }] },
      tells('Is it there?'),
      minute,
      { byHand: [{ git: ['switch', '-q', '--detach'], at: worktree }] },
      tells('And now?'),
      minute,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'what the person committed by hand, held for Ship as its lead’s next turn begins, before the lead commits on top of it',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared: [...compared, 'database › folders ', 'database › turn_deliveries '],
    turns: { lead: [[{ say: 'Ready.' }], [{ commit: 'b.txt', message: 'two' }, { say: 'Done.' }]] },
    steps: [
      ...opened,
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { byHand: commits('c.txt', 'mine', { dated: '2026-12-01T12:00:00Z' }) },
      tells('Retry twice.'),
      minute,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
]
