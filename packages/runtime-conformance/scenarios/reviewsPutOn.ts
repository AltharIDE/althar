import type { Scenario } from '../src/index'
import { goesOn, looked, onHost, reports, tells } from './finishing'
import { commits, folders } from './pushes'
import { passes, reviewer } from './reviewing'
import { compared as shipped } from './shipping'
import type { Step } from './turns'

const worktree = '$worktrees/api/round-the-amounts/api'
const off = { ...reviewer, skipped: true }

const team = (...steps: ReadonlyArray<Readonly<Record<string, unknown>>>): Step =>
  ({ call: 'ChangeTeam', with: { taskId: '$task.id', steps }, during: true }) as Step
/** A commit of the person's own on the task's branch, which waits for Ship. */
const byHand = (file: string, text: string): Step => ({ byHand: commits(file, text, { at: worktree }), during: true }) as Step

const ships = [
  { commit: 'one.ts', message: 'Round the amounts' },
  reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
  { say: 'It is on its way.' },
] as const
/** A turn of its lead's that goes on until the person stops it. */
const stays = [{ say: 'Looking at the tax.' }, { steered: 'takes' }] as const
const atIt: ReadonlyArray<Step> = [
  tells('And the tax?'),
  ...goesOn(1),
  { call: 'GetThread', with: { threadId: '$task.threadId' }, until: 'Looking at the tax.', during: true },
]
const over: Step = { call: 'Interrupt', with: { threadId: '$task.threadId' } }

/** Its work up in an open pull request, which nobody reviewed: its run is over. */
const up: ReadonlyArray<Step> = [...onHost(true), ...goesOn(6)]

const both = {
  seed: 'fresh',
  folders,
  recordInAnyOrder: true,
  looksInOwnTime: true,
  // All that `shipping` holds but when what listens to the host saw a change's state.
  compared: shipped.filter((table) => !table.includes('repository_changes')),
} as const

/** A review the person puts on a task once its work went up in a pull request with none: its reviewer reads it as it is there. */
export const reviewsPutOn: ReadonlyArray<Scenario> = [
  {
    ...both,
    name: 'a review put on a task whose pull request is open, taken off while its reviewer waits for a place: nothing reads it',
    turns: { lead: [ships] },
    steps: [
      ...up,
      { online: false },
      team(reviewer),
      ...goesOn(1),
      ...looked,
      team(off),
      ...goesOn(1),
      { online: true },
      ...goesOn(3),
      ...looked,
    ],
  },
  {
    ...both,
    name: 'a review put on a task whose lead is in a turn, and taken off again before that turn is over: nothing reads it, nor says it did',
    turns: { lead: [ships, stays] },
    steps: [...up, ...atIt, team(reviewer), ...goesOn(1), team(off), over, ...goesOn(4), ...looked],
  },
  {
    ...both,
    name: 'a review put on a task whose branch and pull request moved on before its lead’s turn was over: it reads the branch as it is by then, and sends nothing',
    // Its lead is told that someone pushed to its pull request, once it rests, as its reviewer begins: its turn goes
    // on until the person says more, so the review is over first, each time.
    turns: {
      lead: [ships, stays, [{ steered: 'takes' }], [{ say: 'Theirs are in hand.' }]],
      reviewer: [passes('All of it holds.')],
    },
    steps: [
      ...up,
      ...atIt,
      team(reviewer),
      byHand('two.ts', 'two'),
      { host: [{ act: 'push', number: 1, head: 'a'.repeat(40) }], during: true } as Step,
      { call: 'RefreshTask', with: { taskId: '$task.id' }, during: true },
      over,
      ...goesOn(1),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, until: 'Reviewed.', during: true },
      { call: 'Send', with: { threadId: '$task.threadId', body: 'Take theirs.', disposition: 'interrupt_and_continue' }, during: true },
      ...goesOn(1),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, until: 'Theirs are in hand.', during: true },
      ...goesOn(4),
      ...looked,
    ],
  },
]
