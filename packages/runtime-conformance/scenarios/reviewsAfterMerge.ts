import type { Scenario } from '../src/index'
import { goesOn, looked, onHost, reports } from './finishing'
import { commits, folders, instructed, models as known } from './pushes'
import { finds, half, lead, passes, reviewer } from './reviewing'
import { APART } from './reviewsCut'
import { compared as shipped } from './shipping'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

const its = { taskId: '$task.id' }

const says = (review: 'review' | 'none' | null, more: With = {}): Step =>
  ({ call: 'SetReviewAfterMerge', with: { ...its, review }, during: true, ...more }) as Step
export const press = (call: 'FixAfterMerge' | 'LeaveAfterMerge', more: With = {}): Step =>
  ({ call, with: its, during: true, ...more }) as Step
const worktree = '$worktrees/api/round-the-amounts/api'
/** Merged at the head its lead's work has there. */
export const merges: ReadonlyArray<Step> = [
  { commitAt: worktree, keep: 'one' },
  { call: 'Merge', with: { ...its, head: '$one', how: 'now' }, during: true },
]
const rules = (afterMergeReview: 'major' | 'all' | 'none'): Step => ({
  call: 'SetProjectRules',
  with: { projectId: '$project.id', expectedRevision: 2, resolveConflicts: false, afterMergeReview },
  during: true,
})

const starts = {
  call: 'StartTask',
  with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead, reviewer], repositories: ['api'] },
  keep: 'task',
} as const

/** A task on the harness's GitHub, whose work Codex reads before it goes up. */
const under: ReadonlyArray<Step> = [...onHost(true).slice(0, -1), { ...starts, during: true }]

/** One whose work Codex reads once it merged: said so before its lead begins. */
export const opened: ReadonlyArray<Step> = [
  ...onHost(true).slice(0, -1),
  { online: false },
  starts,
  says('review'),
  { online: true },
  ...goesOn(6),
]

export const works = [
  { commit: 'one.ts', message: 'Round the amounts' },
  reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
  { say: 'It is on its way.' },
] as const

/** No reviewer of what merged can start a session, until it can. */
const noReviewer: Step = {
  beside: [
    { refuses: 'INSERT', of: 'provider_sessions', when: `(SELECT node_key FROM threads WHERE id = NEW.thread_id) = 'merge_review'` },
  ],
}
const canStart: Step = { beside: [{ takes: 'provider_sessions' }] }

/** Who reads it, as written past Althar. */
const readBy = (model: string): Step => ({
  beside: [{ last: 'merge_reviews', set: { reviewer: { agentId: 'codex', model, effort: null, bringsBack: 'major' } } }],
})

const reads = [{ say: 'Reading the rounding.' }, { steered: 'takes' }] as const

const small = { ...half, severity: 'minor', title: 'A name' } as const

/** Its lead's fix of what was found of it. */
const fixes = [
  { commit: 'two.ts', message: 'Round half to even' },
  reports({
    summary: 'Half a cent goes to even.',
    title: 'Round half to even',
    descriptions: [{ text: 'Half a cent goes to even, as #1 left it going up.' }],
  }),
  { say: 'The fix is in.' },
] as const

const compared = APART

/** What a fix did and said: not how often its pull request was looked at on its host, which is each runtime's own. */
const fixed = [
  'answers',
  'agents',
  'disk',
  ...['merge_reviews', 'mutation_receipts', 'runs', 'tasks', 'thread_items', 'user_inputs'].map((table) => `database › ${table} `),
]

const answers = (answer: 'fix' | 'leave', more: With = {}) => ({ call: 'answer_review_after_merge', input: { answer, ...more } }) as const
const named = { task: 'round-the-amounts' }
const refused = { refused: true } as const
const toldTo = (threadId: string, body: string): Step => ({
  call: 'Send',
  with: { threadId, body, disposition: 'after_current' },
  during: true,
})
/** Agents' models are known, as they are once anyone looked. */
const models = { ...known, during: true } as Step
const asks = (body: string) => toldTo('$project.coordinatorThreadId', body)

/** A review of what merged with none, in the task itself, and what the person does of what it found. */
export const reviewsAfterMerge: ReadonlyArray<Scenario> = [
  {
    name: 'a task whose work is read once it merged, and passes',
    seed: 'opened',
    folders: instructed,
    compared,
    turns: { lead: [works], reviewer: [passes('Each amount is rounded as it says.')] },
    steps: [...opened, ...looked, ...merges, ...goesOn(8), ...looked, says('none', { refused: true })],
  },
  {
    name: 'a review after a merge that found something major: left as it is by the person, once',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [finds(half, small)] },
    steps: [
      ...opened,
      press('LeaveAfterMerge', { refused: true }),
      ...merges,
      ...goesOn(8),
      ...looked,
      press('LeaveAfterMerge'),
      ...looked,
      press('FixAfterMerge', { refused: true }),
    ],
  },
  {
    name: 'a review after a merge whose findings the lead fixes: the fix goes out as the next pull request',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works, fixes], reviewer: [finds(half)] },
    steps: [...opened, ...merges, ...goesOn(8), ...looked, press('FixAfterMerge'), ...goesOn(3), ...looked],
  },
  {
    name: 'a review after a merge that found nothing major: kept in the thread, nothing waiting on the person',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [finds(small)] },
    steps: [...opened, ...merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a review after a merge where the project’s rule brings back any finding',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [finds(small)] },
    steps: [...opened, rules('all'), ...merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a merge that owes no review: its project’s rule says none, and the person took back their word over it',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works] },
    steps: [...opened, rules('none'), ...looked, says('none'), ...looked, says(null), ...merges, ...goesOn(6), ...looked],
  },
  {
    name: 'a review after a merge the person asked for, whatever its project’s rule says',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [...opened, rules('none'), ...merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a reviewer after a merge that never reports: reminded once, and then its review stops',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [[{ say: 'I read it.' }], [{ say: 'I did read it.' }]] },
    steps: [...opened, ...merges, ...goesOn(12), ...looked],
  },
  {
    name: 'a reviewer after a merge that goes by itself: its review starts again after a wait',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [[{ say: 'Reading.' }, { fail: 'lost' }], passes('It holds.')] },
    steps: [...opened, ...merges, ...goesOn(6), ...looked, ...goesOn(20), ...looked],
  },
  {
    name: 'a review after a merge whose reviewer can’t start: said once, tried again after a wait, and read once it can',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [...opened, noReviewer, ...merges, ...goesOn(8), ...looked, ...goesOn(14), ...looked, canStart, ...goesOn(50), ...looked],
  },
  {
    name: 'a review after a merge on a model its agent doesn’t offer: owed, saying so, and read on one it does',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [
      ...opened,
      noReviewer,
      ...merges,
      ...goesOn(6),
      readBy('no-such-model'),
      canStart,
      ...goesOn(14),
      ...looked,
      readBy('Large'),
      ...goesOn(50),
      ...looked,
    ],
  },
  {
    name: 'a review after a merge whose reviewer’s service refuses its turn: owed again, and read after a wait',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [[{ say: 'Reading.' }, { end: 'refusal' }], passes('It holds.')] },
    steps: [...opened, ...merges, ...goesOn(6), ...looked, ...goesOn(20), ...looked],
  },
  {
    name: 'a review after a merge cut short as Althar quits: read again once it is back',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [reads, passes('It holds.')] },
    steps: [...opened, ...merges, ...goesOn(4), ...looked, { relaunch: 'quit' }, ...goesOn(20), ...looked],
  },
  {
    name: 'a pull request merged now with what waited here: read once it merged',
    seed: 'opened',
    folders,
    compared: [...shipped, 'database › merge_reviews '],
    looksInOwnTime: true,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [
      ...opened,
      { byHand: commits('b.txt', 'two', { at: worktree }) },
      { commitAt: worktree, keep: 'two' },
      { host: [{ act: 'push', number: 1, head: '$two' }] },
      { call: 'RefreshTask', with: its },
      { call: 'Merge', with: { ...its, head: '$two', how: 'now' }, during: true },
      ...goesOn(8),
      ...looked,
    ],
  },
  {
    name: 'a merge of what its plan’s reviewer read whole owes no other review, though the person has it read after',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [...under, ...goesOn(8), says('review'), ...looked, ...merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a coordinator that leaves what a review after a merge found, once, and answers none that waits for nobody',
    seed: 'opened',
    folders,
    compared,
    turns: {
      lead: [works],
      reviewer: [finds(half, small)],
      coordinator: [
        [
          { ...answers('leave', named), ...refused },
          { ...answers('fix', named), ...refused },
          { ...answers('leave'), ...refused },
          { say: 'Nothing was found yet.' },
        ],
        [
          answers('leave', { ...named, why: 'the person asked.' }),
          { ...answers('leave', named), ...refused },
          { say: 'It stays as it is.' },
        ],
      ],
    },
    steps: [
      ...opened,
      models,
      asks('Leave what it found.'),
      ...goesOn(3),
      ...merges,
      ...goesOn(8),
      asks('Leave it now.'),
      ...goesOn(3),
      ...looked,
    ],
  },
  {
    name: 'a coordinator that has the lead fix what a review after a merge found: its fix ships, and that one’s review is its own say',
    seed: 'opened',
    folders,
    compared: fixed,
    looksInOwnTime: true,
    turns: {
      lead: [works, fixes],
      reviewer: [finds(half)],
      coordinator: [
        [answers('fix', named), { say: 'Its lead has it.' }],
        [{ call: 'review_after_merge', input: { ...named, review: 'none' } }, { say: 'Nobody reads the fix.' }],
      ],
    },
    steps: [
      ...opened,
      models,
      ...merges,
      ...goesOn(8),
      asks('Have it fixed.'),
      ...goesOn(4),
      ...looked,
      asks('Don’t review the fix once it merged.'),
      ...goesOn(3),
      ...looked,
      says('review'),
      ...looked,
    ],
  },
  {
    name: 'a lead that takes what the review after its merge found, on the person’s word: its next turn fixes it, and that ships',
    seed: 'opened',
    folders,
    compared: fixed,
    looksInOwnTime: true,
    turns: { lead: [works, [answers('fix', { why: 'the person asked' }), { say: 'I fix it next.' }], fixes], reviewer: [finds(half)] },
    steps: [
      ...opened,
      ...merges,
      ...goesOn(8),
      toldTo('$task.threadId', 'Fix it, please.'),
      // Its agent went as the task settled.
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' }, during: true },
      ...goesOn(8),
      ...looked,
    ],
  },
]
