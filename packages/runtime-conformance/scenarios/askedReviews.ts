import type { Scenario } from '../src/index'
import { goesOn, looked, MADE, under } from './finishing'
import { atWork, folders, models } from './pushes'
import { goesBy, type Step } from './turns'

type With = Readonly<Record<string, unknown>>

const step = (key: 'implement' | 'review', agentId: string, more: With = {}) => ({ key, agentId, model: null, skipped: false, ...more })
const implement = step('implement', 'claude-code')
const review = step('review', 'codex')

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
const APART = ['answers ›', 'database ›', 'disk ›']

/** The person's own say on a review after the merge, over the project's rule. */
const after = (says: 'review' | 'none' | null, more: With = {}): Step =>
  ({ call: 'SetReviewAfterMerge', with: { taskId: '$task.id', review: says }, during: true, ...more }) as Step

const saidThere = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$project.coordinatorThreadId', body, disposition: 'after_current' },
  during: true,
})

const refused = { refused: true } as const
const tool = (call: string, input: With, more: With = {}) => ({ call, input, ...more }) as const

/** The agent of the task's step can't start for a reason on this computer, which no look at the disk shows gone. */
const KEY = 'no_permission:~/ledger/notes'
const local = { key: KEY, path: '~/ledger/notes' }
const ATTENTION = `attn_${'1'.repeat(32)}`
const asksAbout = (payload: With): Step => ({
  beside: [
    {
      into: 'attention_requests',
      row: {
        id: ATTENTION,
        project_id: '$project.id',
        task_id: '$task.id',
        kind: 'stuck',
        state: 'open',
        payload: { step: 'implement', detail: 'it may not open `~/ledger/notes`.', agentId: 'codex', round: 0, open: 0, ...payload },
        created_at: '2026-12-01T09:00:00.000Z',
      },
    },
  ],
})
const fixes = (attentionId: string, more: With = {}): Step =>
  ({ call: 'FixWithCoordinator', with: { attentionId }, during: true, ...more }) as Step

/** A review the person has skipped or kept for after the merge, and a cause on this computer they have the coordinator fix. */
export const askedReviews: ReadonlyArray<Scenario> = [
  {
    name: 'a task reviewed before its merge has that review after it instead, as the person asks, and drops it again',
    seed: 'opened',
    steps: [
      { online: false },
      { call: 'ListProjects', keep: 'listed' },
      {
        call: 'StartTask',
        with: { projectId: '$listed.projects.1.id', title: 'Round the amounts', steps: [implement, review], repositories: ['ledger'] },
        keep: 'task',
      },
      { watch: ['$task.threadId'] },
      after('review'),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      after('review', { as: 'device' }),
      after('none'),
      after(null),
      after('review'),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' } },
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      after('none'),
    ],
  },
  {
    name: 'a review kept for after the merge as it reads: its agent stops, and the task goes on to its ending without it',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [
          { commit: 'one.ts', message: 'Round the amounts' },
          { call: 'finish_step', input: { summary: 'The amounts are rounded.', built: 'Every amount is rounded.' } },
          { say: 'It is in.' },
        ],
      ],
      reviewer: [[{ say: 'Reading the rounding.' }, { steered: 'takes' }]],
    },
    steps: [...under(['ledger'], { steps: [implement, review] }), ...goesOn(6), after('review'), ...goesOn(4), ...looked],
  },
  {
    name: 'a lead and the coordinator that skip a review, or keep one for after the merge, each saying so in the task',
    seed: 'opened',
    leftAtWork: true,
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [
          tool('review_after_merge', { review: 'project' }),
          tool('review_after_merge', { review: 'review', why: ' the person asked. ' }),
          tool('review_after_merge', { review: 'none' }),
          tool('review_after_merge', { task: 'no-such-task', review: 'none' }, refused),
          tool('skip_review', {}),
          { say: 'It has none.' },
          { steered: 'takes' },
        ],
      ],
      coordinator: [
        [
          tool('review_after_merge', { review: 'none' }, refused),
          tool('review_after_merge', { task: 'round-the-amounts', review: 'review' }),
          tool('review_after_merge', { task: 'round-the-amounts', review: 'project', why: 'the person asked' }),
          tool('skip_review', { task: 'no-such-task' }, refused),
          tool('skip_review', { task: 'round-the-amounts', why: 'It is small.' }),
          { say: 'It is read once it merged.' },
        ],
      ],
    },
    steps: [
      { call: 'SetNewProjectDefaults', with: { afterMergeReview: 'all' } },
      ...under(['ledger'], { steps: [implement, review] }),
      ...goesOn(3),
      ...looked,
      // Agents' models are known, as they are once anyone looked: how the coordinator is told of its lead's.
      { ...models, during: true } as Step,
      saidThere('Read it once it merged.'),
      ...goesOn(3),
      ...looked,
    ],
  },
  {
    name: 'a review after the merge that no reviewer would do, and one its project’s rule leaves out',
    seed: 'opened',
    leftAtWork: true,
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [
          tool('review_after_merge', { review: 'review' }, refused),
          tool('review_after_merge', { review: 'project' }),
          tool('skip_review', { why: '.' }),
          { say: 'Nobody reads it.' },
          { steered: 'takes' },
        ],
      ],
    },
    steps: [
      { call: 'SetNewProjectDefaults', with: { afterMergeReview: 'none' } },
      ...under(['ledger'], { steps: [implement] }),
      ...goesOn(3),
      after('review', refused),
      ...looked,
    ],
  },
  {
    name: 'a cause on this computer the person has the coordinator fix: told what it is, and never for a call that is something else',
    seed: 'opened',
    folders,
    turns: { coordinator: [[{ say: 'I look at its notes.' }], [{ say: 'I am on it.' }]] },
    steps: [
      ...atWork,
      asksAbout({ why: 'failed' }),
      fixes('attn_missing', refused),
      fixes(ATTENTION, refused),
      { beside: [{ last: 'attention_requests', set: { payload: { step: 'implement', why: 'local_cause', round: 0, open: 0 } } }] },
      fixes(ATTENTION),
      goesBy,
      {
        beside: [
          {
            last: 'attention_requests',
            set: {
              payload: {
                step: 'implement',
                why: 'local_cause',
                detail: 'it may not open `~/ledger/notes`.',
                agentId: 'codex',
                round: 0,
                open: 0,
                cause: local,
              },
            },
          },
        ],
      },
      fixes(ATTENTION, { command: 'fix' }),
      fixes(ATTENTION, { command: 'fix' }),
      goesBy,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetCoordinator', with: { projectId: '$project.id' } },
    ],
  },
  {
    name: 'a cause on this computer that another task waits on too: the coordinator the person has fix it is told of both',
    seed: 'opened',
    folders: MADE,
    turns: { coordinator: [[{ say: 'I look at its notes.' }]] },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { online: false },
      ...['Round the amounts', 'Round the tax'].map((title, at): Step => ({
        call: 'StartTask',
        with: { projectId: '$project.id', title, steps: [implement], repositories: ['ledger'] },
        keep: at === 0 ? 'task' : 'other',
      })),
      asksAbout({ why: 'local_cause', agentId: 'claude-code', cause: local }),
      // Each card is written so.
      { call: 'RenameTask', with: { taskId: '$task.id', title: 'Round every amount' } },
      {
        beside: [
          { last: 'node_attempts', set: { hold_reason: 'agent_unavailable', output: { heldFor: 'claude-code', local: { key: KEY } } } },
        ],
      },
      { call: 'RenameTask', with: { taskId: '$other.id', title: 'Round every tax' } },
      fixes(ATTENTION),
      goesBy,
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      { call: 'GetCoordinator', with: { projectId: '$project.id' } },
    ],
  },
]
