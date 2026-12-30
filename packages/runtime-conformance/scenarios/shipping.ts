import type { Put, Scenario } from '../src/index'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'

const worktree = '$worktrees/api/retry-checkout/api'
const task = { taskId: '$task.id' }
const goes = (far: 'push' | 'ready' | 'merge') => ({ ...task, route: { review: false, far } })

/** The run its lead made of the task, over, with a plan of its lead's step alone that ends in a draft. */
const planned: ReadonlyArray<Put> = ran.map((put) => {
  if (put.into !== 'runs') return put
  const steps = [{ key: 'implement', agentId: 'codex', model: null, skipped: false }]
  return { ...put, row: { ...put.row, parameters: { steps, reason: null, end: 'draft' } } }
})
/** A task with its pull request open, #1, and nothing that waits. */
const opened: Scenario['steps'] = [
  // Its commits go up as they were made, so the host can be told of one before Althar pushes it.
  { call: 'SetCoAuthor', with: { on: false } },
  ...atWork,
  { byHand: [...started, reached, ...commits('a.txt', 'one')] },
  models,
  { beside: planned },
  { call: 'OpenChange', with: task },
]
/** A commit that waits for Ship, which the host says #`number` is at from now on, as it is once it is pushed. */
const waits = (file: string, text: string, number: number): Scenario['steps'] => [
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
/** How its check stands at the commit kept as `at`: said of the head a pull request opened with, so its head comes after. */
const checks = (number: number, state: 'running' | 'passed', at: string) =>
  ({
    host: [
      { act: 'checks', number, checks: [{ name: 'build', state }] },
      { act: 'push', number, head: `$${at}` },
    ],
  }) as const
const sweep = { do: 'advance', ms: 30_000 } as const
const soon = { do: 'advance', ms: 1_000 } as const
const thread = { call: 'GetThread', with: { threadId: '$task.threadId' } } as const

/** What a Ship does and says, its host asked for what and how often: not when, beside it, what listens to the host looks. */
const does = [
  'runs',
  'node_attempts',
  'thread_items',
  'mutation_receipts',
  'repository_changes',
  'attention_requests',
  'decisions',
  'tasks',
]
const compared = ['disk', ...does.map((table) => `database › ${table} `)]

/** Ship, how far it goes, and what a person says of one that is under way or couldn't go up. */
export const shipping: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s later commits shipped to its open pull request, and to the next one after it merged, and refused where nothing waits',
    seed: 'fresh',
    folders,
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
      thread,
      sweep,
    ],
  },
  {
    name: 'a Ship as far as merged: turned back while its checks run, carried on after a restart, merged once green',
    seed: 'fresh',
    folders,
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
      thread,
    ],
  },
  {
    name: 'a Ship its host refused, tried again, and gone on without',
    seed: 'fresh',
    folders,
    steps: [
      ...opened,
      ...merged(1),
      { byHand: commits('b.txt', 'two') },
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected', message: 'No.' }] },
      { call: 'Ship', with: goes('push') },
      soon,
      { call: 'Ship', with: goes('push'), refused: true },
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'wait' } }, refused: true },
      { call: 'AnswerStuck', with: { attentionId: 'attn_missing', answer: { kind: 'abandon' } }, refused: true },
      { host: [{ act: 'fail', method: 'openChange', reason: 'rejected', message: 'Not yet.' }] },
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'retry', agentId: 'codex' } } },
      soon,
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'abandon' } } },
      soon,
      thread,
    ],
  },
  {
    name: 'a pull request merged now with what waits here, at the head the person saw',
    seed: 'fresh',
    folders,
    steps: [
      ...opened,
      { byHand: commits('b.txt', 'two') },
      { commitAt: worktree, keep: 'two' },
      { call: 'Merge', with: { ...task, head: 'head-1', how: 'now', bypassQueue: true }, refused: true },
      { host: [{ act: 'push', number: 1, head: '$two' }] },
      { call: 'RefreshTask', with: task },
      { call: 'Merge', with: { ...task, head: '$two', how: 'now' } },
      soon,
      thread,
    ],
  },
]
