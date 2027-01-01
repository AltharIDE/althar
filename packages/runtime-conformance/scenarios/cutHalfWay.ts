import type { Scenario } from '../src/index'
import { opens, theirs } from './attaching'
import { goesOn, looked, MADE, onHost, reports, under } from './finishing'
import { CHANGES, changes, ISSUE, issue, REVIEW, review } from './drafts'
import { stoppedByLimit } from './holds'
import { checks as checksOf, half as halfATurn, leaves, merges, sweeps, two } from './mergeLine'
import { MADE as OVER, overTheirs } from './answers'
import { BOOKS, opened as books, pair } from './made'
import { checks, goes, opened as shipOpened, waits as shipWaits } from './shipping'
import { atWork, beside, change, changeRow, commits, folders, models, ran, reached, started } from './pushes'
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

const waitsFor = (attentionId: string, more: With = {}): Step => asks('AnswerStuck', { attentionId, answer: { kind: 'wait' } }, more)

const DRAFTS = kept('review_drafts', 'issue_drafts', 'thread_items', 'mutation_receipts', 'record_events')
/** What went outside and couldn't be kept as gone, looked at, then pressed again once it can, whatever that is answered. */
const lost = (of: string, when: string, press: Step): ReadonlyArray<Step> => {
  const seen: Step = { call: 'GetThread', with: { threadId: '$task.threadId' } }
  return [{ beside: [{ refuses: 'UPDATE', of, when }] }, press, seen, takes(of), soon, seen]
}

/** Pressed with every change of `of` turned down, and again once they are taken. */
const changing = (of: string, press: { readonly call: string; readonly with: With; readonly refused?: true }): ReadonlyArray<Step> => {
  const seen: Step = { call: 'GetThread', with: { threadId: '$task.threadId' } }
  return [{ beside: [{ refuses: 'UPDATE', of }] }, { ...press, refused: true } as Step, seen, takes(of), press as Step, seen]
}

const LINE = kept('errands', 'errand_steps', 'tasks', 'thread_items', 'mutation_receipts')
const checks1 = (state: 'passed') => checksOf(1, state)

const HELD = '2026-12-01T09:00:00.000Z'

const WORKTREE = '$worktrees/api/retry-checkout/api'

const CLOSE = { ...its, url: 'https://github.test/kestrel/api/pull/2', deleteBranch: false }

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
    name: 'a stopped task carried on whose step couldn’t be: it stays stopped, and goes on once it is pressed again',
    seed: 'opened',
    folders: MADE,
    compared: kept('task_plans', 'runs', 'run_attempts', 'node_attempts', 'tasks'),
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
      asks('StopTask', its),
      ...goesOn(1),
      refuses('node_attempts', "NEW.state = 'admitted'"),
      asks('ResumeTask', its, { refused: true }),
      { recorded: { last: 'runs', says: { state: 'suspended' } }, during: true },
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      takes('node_attempts'),
      asks('ResumeTask', its),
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
    name: 'a pull request taken on but for its line: the task follows none until it is asked again, and then once',
    seed: 'fresh',
    folders,
    compared: [...HOST, 'database › external_links '],
    looksInOwnTime: true,
    steps: [
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      ...twice('AttachPullRequest', { ...its, pullRequest: pull, start: true }, { of: 'thread_items', when: notice('Following') }),
      soon,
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
  {
    name: 'a step told to wait for its reset whose wait couldn’t be kept: it still waits on the person, who says it again',
    seed: 'opened',
    folders: MADE,
    compared: kept('attention_requests', 'node_attempts', 'thread_items', 'decisions'),
    steps: [
      ...stoppedByLimit,
      refuses('record_events', fact('node_attempt.held')),
      waitsFor('$shown.attention.0.id', { refused: true }),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      takes('record_events'),
      waitsFor('$shown.attention.0.id'),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a step tried again whose start couldn’t be kept: it still waits on the person, who says it again',
    seed: 'opened',
    folders: MADE,
    compared: kept('attention_requests', 'node_attempts', 'decisions'),
    turns: { lead: [[{ say: 'I am on it.' }, { steered: 'takes' }]] },
    leftAtWork: true,
    steps: [
      ...stoppedByLimit,
      { call: 'SetAgentOff', with: { agentId: 'claude-code', off: false }, during: true },
      refuses('record_events', fact('node_attempt.running')),
      asks('AnswerStuck', { attentionId: '$shown.attention.0.id', answer: { kind: 'retry', agentId: 'claude-code' } }, { refused: true }),
      ...goesOn(1),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
      takes('record_events'),
      asks('AnswerStuck', { attentionId: '$shown.attention.0.id', answer: { kind: 'retry', agentId: 'claude-code' } }),
      ...goesOn(2),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true },
    ],
  },
  {
    name: 'a review posted whose record was cut short: what the host has is never posted twice',
    seed: 'fresh',
    folders,
    compared: DRAFTS,
    steps: [
      ...atWork,
      { host: [{ act: 'open', path: ['kestrel', 'api'], author: 'mara', title: 'Round up' }] },
      { beside: [...review('1', 1)] },
      { call: 'ChangeReviewDraft', with: { draftId: REVIEW, verdict: 'changes' } },
      ...lost('review_drafts', "NEW.state = 'posted'", { call: 'PostReviewDraft', with: { draftId: REVIEW }, refused: true }),
    ],
  },
  {
    name: 'an issue filed whose record was cut short: what the tracker has is never filed twice',
    seed: 'fresh',
    folders,
    compared: DRAFTS,
    steps: [
      ...atWork,
      { beside: [...issue('3', '$task.threadId')] },
      ...lost('issue_drafts', "NEW.state = 'filed'", { call: 'FileIssueDraft', with: { draftId: ISSUE }, refused: true }),
    ],
  },
  {
    name: 'a pull request merged whose record was cut short: it isn’t merged twice, and its task hears that it merged',
    seed: 'fresh',
    folders,
    // Each says it isn’t sure in its own words: what is held is that it merged once, and its task is done of it.
    compared: ['database › tasks ', 'database › mutation_receipts ', 'database › external_links '],
    looksInOwnTime: true,
    steps: [
      ...two,
      { host: [{ act: 'checks', number: 1, checks: [{ name: 'build', state: 'passed' }] }] },
      refuses('record_events', fact('mutation_receipt.confirmed')),
      merges(1, 'one'),
      soon,
      ...hosted,
      takes('record_events'),
      soon,
      merges(2, 'two'),
      { host: [{ act: 'checks', number: 2, checks: [{ name: 'build', state: 'passed' }] }] },
      soon,
      soon,
      ...hosted,
    ],
  },
  {
    name: 'a task moved between its worktree and Local, cut short each way, and moved again',
    seed: 'opened',
    folders: pair,
    compared: ['disk', ...kept('folders', 'tasks')],
    steps: [
      ...books,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Work here', repositories: ['ledger'] }, keep: 'task' },
      ...changing('folders', { call: 'MoveTask', with: { ...its, to: 'checkout' } }),
      { byHand: [{ write: '$made.books/ledger/src/task.ts', text: 'task\n' }] },
      ...changing('folders', { call: 'MoveTask', with: { ...its, to: 'worktree' } }),
    ],
  },
  {
    name: 'a change kept together with its first, and another dropped, each cut short as it is said, and asked again',
    seed: 'fresh',
    folders,
    compared: ['disk', ...kept('folders', 'tasks', 'thread_items')],
    steps: [
      ...atWork,
      { byHand: [...started, ...commits('a.txt', 'one'), ...change('docs'), ...change('sizes')] },
      { beside: [changeRow('2', 'Docs'), changeRow('3', 'Sizes')] },
      {
        byHand: [
          { write: `${beside('docs')}/docs.md`, text: 'how\n' },
          { git: ['add', '-A'], at: beside('docs') },
          { git: ['commit', '-q', '-m', 'docs'], at: beside('docs') },
        ],
      },
      ...changing('folders', { call: 'JoinChanges', with: { ...its, change: 'docs' }, refused: true }),
      ...changing('folders', { call: 'DropChange', with: { ...its, change: 'althar/sizes' }, refused: true }),
    ],
  },
  {
    name: 'a task that works Local, its first change asked to be kept together with another: refused before any of it goes',
    seed: 'fresh',
    folders,
    compared: ['disk', ...kept('folders', 'tasks', 'thread_items')],
    steps: [
      ...atWork,
      { beside: [{ last: 'folders', set: { kind: 'checkout' } }] },
      { byHand: [...started, ...commits('a.txt', 'one'), ...change('docs')] },
      { beside: [changeRow('2', 'Docs')] },
      { call: 'JoinChanges', with: { ...its, change: 'althar/retry-checkout', into: 'docs' }, refused: true },
      ...hosted,
    ],
  },
  {
    name: 'commits left out, and a pull request closed, each but for one write, and pressed again',
    seed: 'fresh',
    folders,
    compared: [...HOST, 'database › folders '],
    looksInOwnTime: true,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, planned] },
      asks('OpenChange', its),
      { byHand: [{ git: ['push', '-q', '$made.kestrel', 'HEAD:main'], at: '$worktrees/api/retry-checkout/api' }] },
      { host: [{ act: 'merge', number: 1 }] },
      { call: 'RefreshTask', with: its },
      { byHand: commits('b.txt', 'two') },
      // Held for Ship until they are left out, or they would go up by themselves meanwhile.
      { beside: [{ last: 'folders', set: { held_at: HELD } }] },
      refuses('record_events', fact('task.left_out')),
      asks('LeaveOutCommits', its, { refused: true }),
      { recorded: { last: 'folders', says: { held_at: HELD } }, during: true },
      takes('record_events'),
      asks('LeaveOutCommits', its),
      { recorded: { last: 'folders', says: { held_at: null } }, during: true },
      ...hosted,
      { byHand: commits('c.txt', 'three') },
      asks('OpenChange', its),
      refuses('record_events', fact('mutation_receipt.confirmed')),
      { ...asks('ClosePullRequest', CLOSE), refused: true } as Step,
      soon,
      takes('record_events'),
      asks('ClosePullRequest', CLOSE),
      soon,
      ...hosted,
    ],
  },
  {
    name: 'a task moved to Local whose plan couldn’t say so: its lead works on in the checkout, not the folder that went',
    seed: 'fresh',
    folders,
    turns: { lead: [[{ say: 'I have read it.' }], [{ commit: 'b.txt', message: 'two' }, { say: 'Kept.' }]] },
    compared: ['disk', ...kept('folders', 'runs', 'thread_items')],
    steps: [
      ...atWork,
      { byHand: [...started, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, { last: 'runs', set: { ...planned.set, state: 'suspended', ended_at: null } }] },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { beside: [{ refuses: 'UPDATE', of: 'runs' }] },
      { call: 'MoveTask', with: { ...its, to: 'checkout' }, refused: true },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Carry on.', disposition: 'after_current' } },
      soon,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a task moved to Local and back with its lead between turns: each turn after starts afresh where the task is',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        [{ say: 'I have read it.' }],
        [{ commit: 'b.txt', message: 'two' }, { say: 'Kept.' }],
        [{ commit: 'c.txt', message: 'three' }, { say: 'Kept too.' }],
      ],
    },
    compared: ['disk', ...kept('folders', 'runs', 'thread_items')],
    steps: [
      ...atWork,
      { byHand: [...started, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      { call: 'MoveTask', with: { ...its, to: 'checkout' } },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Carry on.', disposition: 'after_current' } },
      soon,
      { call: 'MoveTask', with: { ...its, to: 'worktree' } },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'And on.', disposition: 'after_current' } },
      soon,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
    ],
  },
  {
    name: 'a pull request replaced whose record was cut short: pressed again, its branch stands as the person saw it, once',
    seed: 'fresh',
    folders,
    compared: HOST,
    looksInOwnTime: true,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, planned] },
      asks('OpenChange', its),
      { commitAt: WORKTREE, keep: 'one' },
      { byHand: commits('a.txt', 'one, again', { amend: true }) },
      { commitAt: WORKTREE, keep: 'again' },
      refuses('record_events', fact('mutation_receipt.confirmed')),
      asks('ReplacePullRequest', { ...its, head: '$again', replaces: '$one' }),
      soon,
      takes('record_events'),
      asks('ReplacePullRequest', { ...its, head: '$again', replaces: '$one' }),
      soon,
      ...hosted,
    ],
  },
  {
    name: 'how far a Ship goes, changed but for one write, and changed again',
    seed: 'fresh',
    folders,
    compared: HOST,
    looksInOwnTime: true,
    steps: [
      { host: [{ act: 'requires', checks: ['build'] }] },
      ...shipOpened,
      ...shipWaits('b.txt', 'two', 1),
      checks(1, 'running', 'two'),
      { call: 'Ship', with: goes('merge') },
      soon,
      { beside: [{ refuses: 'UPDATE', of: 'runs' }] },
      { call: 'RouteShip', with: goes('ready'), refused: true },
      ...hosted,
      takes('runs'),
      { call: 'RouteShip', with: goes('ready') },
      soon,
      ...hosted,
    ],
  },
  {
    name: 'changes asked of an issue, applied whose end couldn’t be kept: what went isn’t sent twice',
    seed: 'fresh',
    folders,
    compared: kept('issue_changes', 'thread_items', 'mutation_receipts', 'record_events'),
    steps: [
      ...atWork,
      { beside: [...changes('5', '$task.threadId', 'lead', [{ comment: 'Three is enough.' }])] },
      ...lost('issue_changes', "NEW.state IN ('applied', 'failed')", {
        call: 'ApplyIssueChanges',
        with: { changesId: CHANGES },
        refused: true,
      }),
      asks('ApplyIssueChanges', { changesId: CHANGES }),
      soon,
      ...hosted,
    ],
  },
  {
    name: 'a checkout the person answers about, each but for one write, and answered again',
    seed: 'opened',
    folders: OVER,
    compared: kept('runs', 'task_plans', 'node_attempts', 'attention_requests', 'thread_items'),
    steps: [
      ...overTheirs,
      { beside: [{ refuses: 'UPDATE', of: 'node_attempts' }] },
      { call: 'AnswerCheckout', with: { attentionId: '$shown.attention.0.id', answer: 'wait' }, refused: true },
      ...hosted,
      takes('node_attempts'),
      { beside: [{ refuses: 'UPDATE', of: 'runs' }] },
      { call: 'AnswerCheckout', with: { attentionId: '$shown.attention.0.id', answer: 'worktree' }, refused: true },
      ...hosted,
      takes('runs'),
      { call: 'AnswerCheckout', with: { attentionId: '$shown.attention.0.id', answer: 'wait' } },
      ...hosted,
    ],
  },
  {
    name: 'a merge waiting for its checks that couldn’t be kept: it says so, and waits once it is pressed again',
    seed: 'fresh',
    folders,
    looksInOwnTime: true,
    // Each says in its own words that it couldn’t: what is held is what it kept.
    compared: LINE.slice(1),
    steps: [
      ...two,
      refuses('errands'),
      merges(1, 'one'),
      halfATurn,
      ...hosted,
      takes('errands'),
      merges(1, 'two'),
      ...sweeps,
      ...hosted,
      checks1('passed'),
      ...sweeps,
      ...sweeps,
      ...hosted,
    ],
  },
  {
    name: 'a merge waiting for its checks, taken back though it couldn’t be kept: it is out once it is pressed again',
    seed: 'fresh',
    folders,
    looksInOwnTime: true,
    // Each says in its own words that it couldn’t: what is held is what it kept.
    compared: LINE.slice(1),
    steps: [
      ...two,
      merges(1, 'one'),
      ...sweeps,
      { beside: [{ refuses: 'UPDATE', of: 'errands' }] },
      { ...leaves(1, 'two'), refused: true },
      halfATurn,
      ...hosted,
      takes('errands'),
      leaves(1, 'three'),
      ...sweeps,
      checks1('passed'),
      ...sweeps,
      ...hosted,
    ],
  },
  {
    name: 'a merge sent as its checks pass, its end kept only later: it merged once, and its line says so',
    seed: 'fresh',
    folders,
    looksInOwnTime: true,
    compared: LINE,
    steps: [
      ...two,
      merges(1, 'one'),
      ...sweeps,
      { beside: [{ refuses: 'UPDATE', of: 'errands' }] },
      checks1('passed'),
      ...sweeps,
      ...sweeps,
      ...hosted,
      takes('errands'),
      ...sweeps,
      ...sweeps,
      ...hosted,
    ],
  },
]
