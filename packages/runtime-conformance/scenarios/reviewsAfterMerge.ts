import type { Scenario } from '../src/index'
import { goesOn, looked, onHost, reports } from './finishing'
import { folders } from './pushes'
import { finds, half, lead, passes, reviewer } from './reviewing'
import { APART } from './reviewsCut'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

const its = { taskId: '$task.id' }

const says = (review: 'review' | 'none' | null, more: With = {}): Step =>
  ({ call: 'SetReviewAfterMerge', with: { ...its, review }, during: true, ...more }) as Step
const press = (call: 'FixAfterMerge' | 'LeaveAfterMerge', more: With = {}): Step => ({ call, with: its, during: true, ...more }) as Step
const merges: Step = { call: 'Merge', with: { ...its, head: 'head-1', how: 'now' }, during: true }
const rules = (afterMergeReview: 'major' | 'all' | 'none'): Step => ({
  call: 'SetProjectRules',
  with: { projectId: '$project.id', expectedRevision: 2, resolveConflicts: false, afterMergeReview },
  during: true,
})

/** A task on the harness's GitHub, whose work Codex reads once it merged: said so before its lead begins. */
const opened: ReadonlyArray<Step> = [
  ...onHost(true).slice(0, -1),
  { online: false },
  {
    call: 'StartTask',
    with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead, reviewer], repositories: ['api'] },
    keep: 'task',
  },
  says('review'),
  { online: true },
  ...goesOn(6),
]

const works = [
  { commit: 'one.ts', message: 'Round the amounts' },
  reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
  { say: 'It is on its way.' },
] as const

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

/** A review of what merged with none, in the task itself, and what the person does of what it found. */
export const reviewsAfterMerge: ReadonlyArray<Scenario> = [
  {
    name: 'a task whose work is read once it merged, and passes',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [passes('Each amount is rounded as it says.')] },
    steps: [...opened, ...looked, merges, ...goesOn(8), ...looked, says('none', { refused: true })],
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
      merges,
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
    steps: [...opened, merges, ...goesOn(8), ...looked, press('FixAfterMerge'), ...goesOn(3), ...looked],
  },
  {
    name: 'a review after a merge that found nothing major: kept in the thread, nothing waiting on the person',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [finds(small)] },
    steps: [...opened, merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a review after a merge where the project’s rule brings back any finding',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [finds(small)] },
    steps: [...opened, rules('all'), merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a merge that owes no review: its project’s rule says none, and the person took back their word over it',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works] },
    steps: [...opened, rules('none'), ...looked, says('none'), ...looked, says(null), merges, ...goesOn(6), ...looked],
  },
  {
    name: 'a review after a merge the person asked for, whatever its project’s rule says',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [...opened, rules('none'), merges, ...goesOn(8), ...looked],
  },
  {
    name: 'a reviewer after a merge that never reports: reminded once, and then its review stops',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [[{ say: 'I read it.' }], [{ say: 'I did read it.' }]] },
    steps: [...opened, merges, ...goesOn(12), ...looked],
  },
  {
    name: 'a reviewer after a merge that goes by itself: its review starts again after a wait',
    seed: 'opened',
    folders,
    compared,
    turns: { lead: [works], reviewer: [[{ say: 'Reading.' }, { fail: 'lost' }], passes('It holds.')] },
    steps: [...opened, merges, ...goesOn(6), ...looked, ...goesOn(20), ...looked],
  },
]
