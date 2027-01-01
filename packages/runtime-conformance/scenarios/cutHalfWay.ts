import type { Scenario } from '../src/index'
import { opens, theirs } from './attaching'
import { goesOn, looked, MADE, onHost, reports, under } from './finishing'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import { finds, half, lead, reviewer } from './reviewing'
import { goesBy as soon, type Step } from './turns'

type With = Readonly<Record<string, unknown>>

const its = { taskId: '$task.id' }

/** A command of the person's, while agents may be at work. */
const asks = (call: string, given: With, more: With = {}): Step => ({ call, with: given, during: true, ...more }) as Step

/** One write is refused, as a full disk refuses it, until `takes`: what came before it must not stay by itself. */
const refuses = (of: string, when?: string): Step =>
  ({ beside: [{ refuses: 'INSERT', of, ...(when === undefined ? {} : { when }) }], during: true }) as Step
const takes = (table: string): Step => ({ beside: [{ takes: table }], during: true })
const fact = (type: string) => `NEW.type = '${type}'`

const notice = (words: string) => `NEW.kind = 'notice' AND NEW.content LIKE '%${words}%'`

/** What was answered, and what stayed: not how often each was told of. */
const kept = (...tables: ReadonlyArray<string>) => ['answers', ...tables.map((table) => `database › ${table} `)]

/** The record, and what it is of. */
const RECORD = ['task_plans', 'runs', 'node_attempts', 'tasks', 'thread_items', 'record_events']

/** A task planned while this computer is offline: its first step waits whole. */
const waits = (steps: ReadonlyArray<With>, more: With = {}): ReadonlyArray<Step> => [
  { online: false },
  { call: 'ListProjects', keep: 'listed' },
  {
    call: 'StartTask',
    with: { projectId: '$listed.projects.1.id', title: 'Round the amounts', steps, repositories: ['ledger'], ...more },
    keep: 'task',
  } as unknown as Step,
]

/** Pressed with one write of it turned down, and again once it is taken: what stands is looked at after each. */
const twice = (
  call: string,
  given: With,
  turned: string | { readonly of: string; readonly when: string } | undefined,
): ReadonlyArray<Step> => {
  const seen: Step = { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true }
  if (turned === undefined) return [asks(call, given), seen]
  const { of, when } = typeof turned === 'string' ? { of: 'record_events', when: fact(turned) } : turned
  return [refuses(of, when), asks(call, given, { refused: true }), seen, takes(of), asks(call, given), seen]
}

const HOST = kept('tasks', 'runs', 'thread_items', 'change_sets', 'mutation_receipts', 'record_events')
const pull = 'https://github.test/kestrel/api/pull/1'
const hosted: ReadonlyArray<Step> = [{ call: 'GetThread', with: { threadId: '$task.threadId' } }]

/** What the run its lead would have made of the task goes by. */
const planned = { last: 'runs', set: { parameters: { steps: [lead], reason: null, end: 'draft' } } } as const

const ATTENTION = `attn_${'1'.repeat(32)}`

const works = [
  { commit: 'one.ts', message: 'Round the amounts' },
  reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
  { say: 'It is on its way.' },
] as const
const fixes = [
  { commit: 'two.ts', message: 'Round half to even' },
  reports({ summary: 'Half a cent goes to even.', title: 'Round half to even', descriptions: [{ text: 'Half a cent goes to even.' }] }),
  { say: 'The fix is in.' },
] as const

/** A press of the person's whose last write fails: pressed again once it can be written, it does what it would have. */
export const cutHalfWay: ReadonlyArray<Scenario> = [
  {
    name: 'a fix after a merge its lead couldn’t be told of: what was found still waits on the person, who presses it again',
    seed: 'opened',
    folders,
    compared: kept('merge_reviews', 'thread_items', 'user_inputs', 'tasks', 'runs'),
    looksInOwnTime: true,
    turns: { lead: [works, fixes], reviewer: [finds(half)] },
    steps: [
      ...onHost(true).slice(0, -1),
      { online: false },
      {
        call: 'StartTask',
        with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead, reviewer], repositories: ['api'] },
        keep: 'task',
      },
      asks('SetReviewAfterMerge', { ...its, review: 'review' }),
      { online: true },
      ...goesOn(6),
      { commitAt: '$worktrees/api/round-the-amounts/api', keep: 'one' },
      asks('Merge', { ...its, head: '$one', how: 'now' }),
      ...goesOn(8),
      refuses('user_inputs'),
      asks('FixAfterMerge', its, { refused: true }),
      ...looked,
      takes('user_inputs'),
      asks('FixAfterMerge', its),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a review after the merge whose choice couldn’t be kept: the plan reviews before it still, until it is asked again',
    seed: 'opened',
    compared: kept('task_plans', 'runs', 'record_events'),
    steps: [
      { online: false },
      { call: 'ListProjects', keep: 'listed' },
      {
        call: 'StartTask',
        with: { projectId: '$listed.projects.1.id', title: 'Round the amounts', steps: [lead, reviewer], repositories: ['ledger'] },
        keep: 'task',
      },
      refuses('record_events', fact('task.after_merge_review_set')),
      asks('SetReviewAfterMerge', { ...its, review: 'review' }, { refused: true }),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      takes('record_events'),
      asks('SetReviewAfterMerge', { ...its, review: 'review' }),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'the coordinator asked to fix a cause here, cut short: its card doesn’t say it was asked, until it is',
    seed: 'opened',
    folders: MADE,
    compared: kept('attention_requests', 'record_events', 'thread_items', 'user_inputs'),
    turns: { coordinator: [[{ say: 'I look.' }]] },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { online: false },
      {
        call: 'StartTask',
        with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
        keep: 'task',
      },
      {
        beside: [
          {
            into: 'attention_requests',
            row: {
              id: ATTENTION,
              project_id: '$project.id',
              task_id: '$task.id',
              kind: 'stuck',
              state: 'open',
              payload: {
                step: 'implement',
                why: 'local_cause',
                detail: 'it may not open `~/notes`.',
                agentId: 'codex',
                round: 0,
                open: 0,
                cause: { key: 'no_permission:~/notes', path: '~/notes' },
              },
              created_at: '2026-12-01T09:00:00.000Z',
            },
          },
        ],
      },
      refuses('thread_items', notice('Asked the coordinator')),
      asks('FixWithCoordinator', { attentionId: ATTENTION }, { refused: true }),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      takes('thread_items'),
      asks('FixWithCoordinator', { attentionId: ATTENTION }),
      ...goesOn(2),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a team changed but for one write: its plan, its run and its offer stay as they were',
    seed: 'opened',
    folders: MADE,
    compared: kept('task_plans', 'runs', 'record_events'),
    turns: { lead: [[{ say: 'I am on it.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...under(['ledger']),
      ...goesOn(2),
      refuses('record_events', fact('run.plan_changed')),
      asks('ChangeTeam', { ...its, steps: [reviewer] }, { refused: true }),
      ...looked,
      takes('record_events'),
      asks('ChangeTeam', { ...its, steps: [reviewer] }),
      ...looked,
    ],
  },
  {
    name: 'what the person says of a task that waits for a place, each but for one write, and said again',
    seed: 'opened',
    compared: kept(...RECORD),
    steps: [
      ...waits([lead, reviewer]),
      ...twice('RenameTask', { ...its, title: 'Round every amount' }, 'task.renamed'),
      ...twice('ShelveTask', { ...its, shelf: 'scratch' }, 'task.shelved'),
      ...twice('SetTaskResolveConflicts', { ...its, resolveConflicts: false }, 'task.conflicts_set'),
      ...twice('DeclineReview', its, 'task.review_offer_declined'),
      ...twice('SkipReview', its, 'run.review_skipped'),
      ...twice('ChangeTeam', { ...its, steps: [{ ...lead, agentId: 'codex' }] }, 'run.plan_changed'),
      ...twice('AbandonTask', its, 'task.abandoned'),
      ...twice('ReopenTask', its, 'task.reopened'),
    ],
  },
  {
    name: 'a plan started and held, each but for one write, and pressed again',
    seed: 'opened',
    compared: kept(...RECORD),
    steps: [
      ...waits([lead]),
      ...twice('HoldPlan', { planId: '$last.plan' }, 'task_plan.held'),
      ...twice('ChangePlan', { planId: '$last.plan', steps: [{ ...lead, agentId: 'codex' }] }, 'task_plan.changed'),
      ...twice('StartPlan', { planId: '$last.plan' }, 'run.admitted'),
      ...twice('StartPlan', { planId: '$last.plan' }, undefined),
    ],
  },
  {
    name: 'a task made another preset’s, cut short at each of what it changes, and made it again',
    seed: 'opened',
    compared: kept(...RECORD),
    steps: [
      ...waits([lead, reviewer], { end: 'draft' }),
      ...twice('ShapeTask', { ...its, preset: 'prototype' }, 'run.plan_changed'),
      ...twice('ShapeTask', { ...its, preset: 'Change' }, 'task_plan.changed'),
      ...twice('ShapeTask', { ...its, preset: 'prototype' }, { of: 'thread_items', when: "NEW.kind = 'notice'" }),
    ],
  },
  {
    name: 'a task stopped and carried on, each but for one write, and pressed again',
    seed: 'opened',
    folders: MADE,
    compared: kept('task_plans', 'runs', 'node_attempts', 'tasks'),
    turns: {
      lead: [
        [{ say: 'I am on it.' }, { steered: 'takes' }],
        [{ say: 'I go on.' }, { steered: 'takes' }],
      ],
    },
    leftAtWork: true,
    steps: [
      ...under(['ledger']),
      ...goesOn(2),
      ...twice('StopTask', its, 'run.suspended'),
      ...goesOn(1),
      ...twice('ResumeTask', its, 'run.resumed'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a pull request opened whose record was cut short: looked for, and never opened twice',
    seed: 'fresh',
    folders,
    compared: HOST,
    looksInOwnTime: true,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, planned] },
      ...twice('OpenChange', its, 'external_link.change_opened'),
      soon,
      asks('MarkReady', its),
      soon,
      ...hosted,
    ],
  },
  {
    name: 'later commits shipped, cut short as its run is made, and as it is over',
    seed: 'fresh',
    folders,
    // A Ship has what it sends in its own run: that one cut short keeps it once more, as a plan’s would, is read by nothing.
    compared: kept('tasks', 'thread_items', 'change_sets', 'mutation_receipts', 'attention_requests', 'node_attempts'),
    looksInOwnTime: true,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, planned] },
      asks('OpenChange', its),
      soon,
      { byHand: commits('b.txt', 'two') },
      ...twice('Ship', { ...its, route: { review: false, far: 'push' } }, 'run.admitted'),
      soon,
      ...hosted,
      { byHand: commits('c.txt', 'three') },
      refuses('record_events', fact('run.succeeded')),
      asks('Ship', { ...its, route: { review: false, far: 'push' } }),
      soon,
      ...hosted,
      takes('record_events'),
      // What went up is up: tried again, it is over, and nothing is sent twice.
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown' },
      asks('AnswerStuck', { attentionId: '$shown.attention.0.id', answer: { kind: 'retry', agentId: 'althar' } }),
      soon,
      ...hosted,
    ],
  },
  {
    name: 'a pull request taken on, and let go of, each but for one write, and asked again',
    seed: 'fresh',
    folders,
    compared: HOST,
    looksInOwnTime: true,
    steps: [
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      ...twice('AttachPullRequest', { ...its, pullRequest: pull, start: true }, 'external_link.change_attached'),
      soon,
      ...twice('StopListening', { ...its, url: pull }, 'external_link.stopped_listening'),
      ...hosted,
    ],
  },
  {
    name: 'work merged here, cut short as its task settles, and accepted again',
    seed: 'fresh',
    folders,
    compared: HOST,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      {
        byHand: [
          { git: ['fetch', '-q', '$made.kestrel', 'main:refs/remotes/origin/main'], at: '$made.api' },
          { git: ['branch', '-q', '--set-upstream-to=origin/main', 'main'], at: '$made.api' },
        ],
      },
      models,
      { beside: [...ran, planned] },
      { commitAt: '$worktrees/api/retry-checkout/api', keep: 'one' },
      refuses('record_events', fact('task.done')),
      asks('MergeHere', { ...its, heads: [{ repository: 'api', head: '$one' }] }),
      ...hosted,
      takes('record_events'),
      soon,
      ...hosted,
    ],
  },
]
