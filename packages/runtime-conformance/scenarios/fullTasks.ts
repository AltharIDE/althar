import type { Put, Scenario } from '../src/index'
import { at, atWork, commits, folders, merged, models, reached, started } from './pushes'
import { goesOn } from './finishing'
import { passes } from './reviewing'
import { compared as shipped, planned } from './shipping'
import { goesBy, type Step } from './turns'

const worktree = '$worktrees/api/retry-checkout/api'
const task = { taskId: '$task.id' }

const step = (key: 'implement' | 'review') => ({ key, agentId: 'codex', model: null, skipped: false }) as const
/** The plan of the task, a small change's, as an earlier plan call would have left it. */
const small = (id: string, reviewed: boolean): Put => ({
  into: 'task_plans',
  row: {
    id: `plan_${id.repeat(32)}`,
    project_id: '$project.id',
    task_id: '$task.id',
    workflow_version_id: `wver_${'1'.repeat(32)}`,
    parameters: { steps: [step('implement'), ...(reviewed ? [step('review')] : [])], reason: null, end: 'draft', smallChange: true },
    proposed_by_actor_id: { lastOf: 'actors' },
    state: 'accepted',
    proposed_at: at,
    starts_at: at,
    decided_at: at,
  },
})

const full = (more: { readonly refused?: true } = {}): Step => ({ call: 'MakeItAFullTask', with: task, ...more })
/** The task's pull request as the harness's GitHub has it: at the commit its worktree is at, there to fetch. */
const there = (number: number): ReadonlyArray<Step> => [
  { commitAt: worktree, keep: `head${number}` },
  { byHand: [{ git: ['push', '-q', '$made.kestrel', `HEAD:refs/pull/${number}/head`], at: worktree }] },
  { host: [{ act: 'push', number, head: `$head${number}` }] },
]
const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
]
const reads = [{ say: 'I read it: it holds.' }] as const

/** The run its lead made of the task, over, with a reviewer in its plan. */
const withReviewer: ReadonlyArray<Put> = planned.map((put) =>
  put.into === 'runs'
    ? { ...put, row: { ...put.row, parameters: { steps: [step('implement'), step('review')], reason: null, end: 'draft' } } }
    : put,
)

/** A small change made a full task: the review of its pull request started now, by the reviewer its plan names. */
export const fullTasks: ReadonlyArray<Scenario> = [
  {
    name: 'a small change made a full task: refused with no reviewer or nothing to read, then each of its pull requests reviewed once',
    seed: 'fresh',
    folders,
    turns: { lead: [reads, reads] },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: planned },
      full({ refused: true }),
      { beside: [small('1', false)] },
      full({ refused: true }),
      { beside: [small('2', true)] },
      full({ refused: true }),
      { call: 'OpenChange', with: task },
      // Its host has it at a commit nobody can fetch, until it is there.
      { host: [{ act: 'push', number: 1, head: 'a'.repeat(40) }] },
      full({ refused: true }),
      ...there(1),
      full(),
      goesBy,
      ...looked,
      full(),
      goesBy,
      ...looked,
      // The next one of the same task is another to read, though it merged by now.
      ...merged(1),
      { byHand: commits('b.txt', 'two') },
      { beside: [small('3', false)] },
      { call: 'OpenChange', with: task },
      { beside: [small('4', true)] },
      ...there(2),
      ...merged(2),
      full(),
      goesBy,
      ...looked,
      full(),
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a pull request asked for where the plan has a reviewer: reviewed first, then opened as a draft',
    seed: 'fresh',
    folders,
    compared: shipped,
    recordInAnyOrder: true,
    looksInOwnTime: true,
    turns: { reviewer: [passes('It holds.')] },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...withReviewer, small('1', true)] },
      { call: 'OpenChange', with: task, during: true },
      ...goesOn(4),
      ...looked,
      { call: 'OpenChange', with: task, refused: true },
    ],
  },
]
