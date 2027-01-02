import type { Scenario } from '../src/index'
import { change, listed, make, of } from './automations'
import { CHANGES, changes, ISSUE, issue, REVIEW, review } from './drafts'
import { atWork, commits, folders, reached, started } from './pushes'
import { points, release } from './towards'
import { goesBy, opened, type Step } from './turns'

export type Cut = { readonly refuses: 'INSERT' | 'UPDATE'; readonly of: string; readonly when?: string }

const its = { taskId: '$task.id' }
const worktree = '$worktrees/api/retry-checkout/api'
const reads: Step = { call: 'GetThread', with: { threadId: '$task.threadId' }, during: true }
export const FACTS: Cut = { refuses: 'INSERT', of: 'record_events' }

/** Pressed while one of its writes is turned down, looked at, then pressed again once it is taken. */
export const cut = (press: Step, by: Cut = FACTS, after: ReadonlyArray<Step> = []): ReadonlyArray<Step> => [
  { beside: [by] },
  { ...press, refused: true } as Step,
  ...after,
  { beside: [{ takes: by.of }] },
  press,
  ...after,
]

/** What the person presses of automations, drafts and a task's branch, each but for one write, and pressed again. */
export const cutElsewhere: ReadonlyArray<Scenario> = [
  {
    name: 'an automation made, turned on, changed, paused and deleted, each but for one write, and pressed again',
    seed: 'opened',
    steps: [
      ...opened,
      ...cut(make(), FACTS, [listed]),
      ...cut(of('TurnOnAutomation'), FACTS, [listed]),
      ...cut(change({ name: 'Notes', minutes: 30 }), FACTS, [listed]),
      ...cut(of('PauseAutomation'), FACTS, [listed]),
      ...cut(of('DeleteAutomation'), FACTS, [listed]),
    ],
  },
  {
    name: 'what an agent drafted, discarded but for one write, and discarded again',
    seed: 'fresh',
    folders,
    // The drafts are put in the store by hand, which the TypeScript's card hears of only as its task is next written.
    compared: ['database', 'disk'],
    steps: [
      ...atWork,
      { host: [{ act: 'open', path: ['kestrel', 'api'], author: 'mara', title: 'Round up' }] },
      { beside: [...review('1', 1), ...issue('3', '$task.threadId'), ...changes('5', '$task.threadId', 'lead', [{ comment: 'Done.' }])] },
      ...cut({ call: 'DiscardReviewDraft', with: { draftId: REVIEW } }, { refuses: 'UPDATE', of: 'thread_items' }, [reads]),
      ...cut({ call: 'DiscardIssueDraft', with: { draftId: ISSUE } }, FACTS, [reads]),
      ...cut({ call: 'DiscardIssueChanges', with: { changesId: CHANGES } }, FACTS, [reads]),
    ],
  },
  {
    name: 'a task’s branch pushed, said but for one write, and pushed again',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      { commitAt: worktree, keep: 'one' },
      ...cut(
        { call: 'PushBranch', with: { ...its, heads: [{ repository: 'api', head: '$one' }] } },
        { refuses: 'INSERT', of: 'thread_items' },
        [reads],
      ),
    ],
  },
  {
    name: 'a task pointed at a release branch, but for the write of its ask, and pointed at it again',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...release('# api, 0.8\n'), ...commits('a.txt', 'one')] },
      ...cut(points('release/0.8'), { refuses: 'UPDATE', of: 'folders' }, [goesBy, reads]),
    ],
  },
  {
    name: 'a task pointed at a release branch, where it went kept but for one write: it is moved there once it can be',
    seed: 'fresh',
    folders,
    steps: [
      ...atWork,
      { byHand: [...release('# api, 0.8\n'), ...commits('a.txt', 'one')] },
      { beside: [{ refuses: 'UPDATE', of: 'folders', when: 'NEW.toward IS NOT OLD.toward' }] },
      points('release/0.8'),
      goesBy,
      reads,
      { beside: [{ takes: 'folders' }] },
      goesBy,
      points('release/0.8'),
      goesBy,
      reads,
    ],
  },
]
