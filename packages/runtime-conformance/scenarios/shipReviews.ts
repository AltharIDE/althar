import type { Put, Scenario } from '../src/index'
import { goesOn, looked } from './finishing'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import { finds, fixed, half, passes, settles } from './reviewing'
import { reading, unadmitted } from './reviewsCut'
import { compared as shipped } from './shipping'

const task = { taskId: '$task.id' }
const worktree = '$worktrees/api/retry-checkout/api'
const ships = (far: 'push' | 'ready') => ({ call: 'Ship', with: { ...task, route: { review: true, far } }, during: true }) as const

/** The run its lead made of the task, over, with its reviewer: who reads a Ship, too. */
const planned: ReadonlyArray<Put> = ran.map((put) => {
  if (put.into !== 'runs') return put
  const steps = [
    { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
    { key: 'review', agentId: 'codex', model: null, skipped: false },
  ]
  return { ...put, row: { ...put.row, parameters: { steps, reason: null, end: 'draft' } } }
})
/** A task with its pull request open, #1, and a commit more that waits for Ship, which the host has once it is pushed. */
const waiting: Scenario['steps'] = [
  { call: 'SetCoAuthor', with: { on: false } },
  ...atWork,
  { byHand: [...started, reached, ...commits('a.txt', 'one')] },
  models,
  { beside: planned },
  { call: 'OpenChange', with: task },
  { byHand: commits('one.ts', 'two') },
  { commitAt: worktree, keep: 'two' },
  { host: [{ act: 'push', number: 1, head: '$two' }] },
]
/** All that `shipping` holds but when what listens to the host saw a change's state. */
const compared = shipped.filter((table) => !table.includes('repository_changes'))

/** A Ship whose work its reviewer reads before it goes up. */
export const shipReviews: ReadonlyArray<Scenario> = [
  {
    name: 'a Ship its reviewer passes, which then goes up',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    turns: { reviewer: [passes('It retries once, as it says.')] },
    steps: [...waiting, ships('ready'), ...goesOn(6), ...looked],
  },
  {
    name: 'a Ship its reviewer found something in: its lead settles it, and what it fixed goes up with the rest',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    turns: { lead: [settles('one.ts', [fixed])], reviewer: [finds(half)] },
    steps: [...waiting, ships('push'), ...goesOn(10), ...looked],
  },
  {
    name: 'a Ship whose review is turned off as it reads: it stops, and the Ship goes up',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    turns: { reviewer: [reading] },
    steps: [
      ...waiting,
      ships('push'),
      ...goesOn(1),
      { call: 'RouteShip', with: { ...task, route: { review: false, far: 'push' } }, during: true },
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a Ship its reviewer passed that its host refused, its commit written again since: tried again, it is a Ship afresh, read again',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    turns: { reviewer: [passes('It retries once, as it says.'), passes('The rest holds too.')] },
    steps: [
      ...waiting,
      { byHand: [{ git: ['config', 'receive.hideRefs', 'refs/heads'], at: '$made.kestrel' }] },
      ships('push'),
      ...goesOn(6),
      { byHand: [...commits('one.ts', 'three', { amend: true }), { git: ['config', '--unset', 'receive.hideRefs'], at: '$made.kestrel' }] },
      { commitAt: worktree, keep: 'three' },
      { host: [{ act: 'push', number: 1, head: '$three' }] },
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'retry', agentId: 'claude-code' } }, during: true },
      ...goesOn(8),
      ...looked,
    ],
  },
  {
    name: 'a Ship whose review couldn’t be: the person is asked, and it is read and goes up as they try again',
    seed: 'fresh',
    folders,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    compared,
    turns: { reviewer: [passes('It retries once, as it says.')] },
    steps: [
      ...waiting,
      { beside: [unadmitted('review')] },
      ships('push'),
      ...goesOn(2),
      ...looked,
      { beside: [{ takes: 'node_attempts' }] },
      { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'retry', agentId: 'codex' } }, during: true },
      ...goesOn(6),
      ...looked,
    ],
  },
]
