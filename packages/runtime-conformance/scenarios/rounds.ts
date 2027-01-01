import type { Scenario } from '../src/index'
import { goesOn, MADE, onHost, reports } from './finishing'
import { folders as hosted } from './pushes'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

/** The one task there is, which its coordinator starts: on Scratch, it is on no board. */
const TASK = '$last.task'
const its = { threadId: '$last.thread' }

const board: Step = { call: 'GetBoard', with: { projectId: '$project.id' }, during: true }
const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: its, keep: 'shown', during: true },
  board,
  { call: 'GetHome', during: true },
]

/** Waits until its thread says so, a turn beginning in its own time. */
const says = (words: string): ReadonlyArray<Step> => [...goesOn(1), { call: 'GetThread', with: its, until: words, during: true }]

const tells = (body: string, threadId: string = its.threadId): Step => ({
  call: 'Send',
  with: { threadId, body, disposition: 'after_current' },
  during: true,
})

/** The coordinator starts a quick task at once, with no plan of the person's. */
const starts = (repository: string) =>
  [
    { call: 'start_task', input: { title: 'Look around', repositories: [repository], lead: { agent: 'codex' } } },
    { say: 'It is on it.' },
  ] as const

/** A project of the scenario's own, its coordinator told to start one. */
const opened: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
]
const quick: ReadonlyArray<Step> = [
  { call: 'StartSession', with: { threadId: '$project.coordinatorThreadId', agentId: 'codex' }, during: true },
  tells('Look around.', '$project.coordinatorThreadId'),
  ...goesOn(2),
]

/** Under the title it has: one given another as it is spoken to is found by either, by when search looks. */
const change = (more: With = {}) =>
  ({ call: 'make_it_a_change', input: { title: 'Look around', review: null, output: 'draft', ...more } }) as const
const refuses = (more: With) => ({ ...change(more), refused: true }) as const

const looks = [{ call: 'finish_step', input: { summary: 'I looked.', built: 'Nothing.' } }, { say: 'I looked around.' }] as const
const commits = { commit: 'one.ts', message: 'Round the amounts' } as const

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
const APART = ['answers ›', 'database ›', 'disk ›']

/** A quick task made a change by its lead, as the person asked, and the round of work that opens for it once its run is over. */
export const rounds: ReadonlyArray<Scenario> = [
  {
    name: 'a quick task that is done, made a change: a round opens for it, on its branch where no host is known',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [starts('ledger'), [{ say: 'I hear it is a change.' }]],
      lead: [looks, [change(), commits, reports(), { say: 'All of it is in.' }]],
    },
    steps: [
      ...opened,
      ...quick,
      ...says('I looked around.'),
      ...goesOn(4),
      ...looked,
      tells('Make it a change.'),
      ...says('All of it is in.'),
      ...goesOn(4),
      ...looked,
      tells('How is it?', '$project.coordinatorThreadId'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a quick task made a change while its first run is under way: that run has its new ending',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [starts('ledger')],
      lead: [
        [
          refuses({ title: ' ' }),
          refuses({ title: 'x'.repeat(61) }),
          refuses({ review: {} }),
          refuses({ review: { model: 'no-such-model' } }),
          { call: 'make_it_a_change', input: { title: 'Round the amounts' }, refused: true },
          commits,
          change({ title: 'Round the amounts', output: 'ready' }),
          reports(),
          { say: 'All of it is in.' },
        ],
      ],
    },
    steps: [...opened, ...quick, ...says('All of it is in.'), ...goesOn(4), ...looked],
  },
  {
    name: 'a settled quick task made a change with nothing new in it: it opens again for its round, and settles as the round ends',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [starts('ledger')],
      lead: [
        looks,
        [change(), { call: 'finish_step', input: { summary: 'Nothing to change.', built: 'Nothing new.' } }, { say: 'Nothing new.' }],
      ],
    },
    steps: [
      ...opened,
      ...quick,
      ...says('I looked around.'),
      ...goesOn(4),
      { call: 'MarkTaskDone', with: { taskId: TASK } },
      ...looked,
      // Started again, its lead goes on with a turn of its own.
      { call: 'StartSession', with: { threadId: its.threadId, agentId: 'codex' }, during: true },
      ...says('Nothing new.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a quick task whose lead left a command running, marked done: the command goes, then its lead, and nothing is said of it',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [starts('ledger')],
      lead: [
        [{ serve: true }, { call: 'finish_step', input: { summary: 'I looked.', built: 'Nothing.' } }, { say: 'It runs at its address.' }],
      ],
    },
    steps: [
      ...opened,
      ...quick,
      ...says('It runs at its address.'),
      ...goesOn(4),
      ...looked,
      { call: 'MarkTaskDone', with: { taskId: TASK } },
      ...goesOn(4),
      ...looked,
      // The look for what was left behind, a while after Althar starts and every few minutes after, finds nothing more.
      { do: 'advance', ms: 6 * 60_000, during: true },
      ...goesOn(1),
      ...looked,
    ],
  },
  {
    name: 'a quick task’s round stopped as its lead is on it, and carried on: the change is what the round was opened for',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [starts('ledger')],
      lead: [
        looks,
        [change(), commits, { say: 'Rounding.' }, { steered: 'takes' }],
        [{ commit: 'two.ts', message: 'Round the tax' }, reports(), { say: 'All of it is in.' }],
      ],
    },
    steps: [
      ...opened,
      ...quick,
      ...says('I looked around.'),
      ...goesOn(4),
      tells('Make it a change.'),
      ...says('Rounding.'),
      ...looked,
      { call: 'StopTask', with: { taskId: TASK } },
      ...looked,
      { call: 'ResumeTask', with: { taskId: TASK }, during: true },
      ...says('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a quick task’s round whose lead’s last turn was over as Althar crashed, nothing new made: the round ends, nothing carried on',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { coordinator: [starts('ledger')], lead: [looks, [change(), { say: 'It is a change.' }, { steered: 'takes' }]] },
    steps: [
      ...opened,
      ...quick,
      ...says('I looked around.'),
      ...goesOn(4),
      tells('Make it a change.'),
      ...says('It is a change.'),
      { beside: [{ last: 'turn_deliveries', set: { state: 'completed', ended_at: '2026-12-01T09:00:35.000Z' } }], during: true },
      { relaunch: 'crash' },
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a quick task’s round its lead is at as Althar is quit, nothing new made yet: carried on, not ended',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [starts('ledger')],
      lead: [looks, [change(), { say: 'It is a change.' }, { steered: 'takes' }], [{ say: 'Going on with it.' }, { steered: 'takes' }]],
    },
    leftAtWork: true,
    steps: [
      ...opened,
      ...quick,
      ...says('I looked around.'),
      ...goesOn(4),
      tells('Make it a change.'),
      ...says('It is a change.'),
      { relaunch: 'quit', during: true },
      ...says('Going on with it.'),
      ...looked,
    ],
  },
  {
    name: 'a quick task on a host made a change once it is done: its round opens its pull request, a draft',
    seed: 'fresh',
    compared: APART,
    folders: hosted,
    turns: {
      coordinator: [starts('api')],
      lead: [
        looks,
        [
          change(),
          { commit: 'one.txt', message: 'Round the amounts' },
          reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
          { say: 'It is on its way.' },
        ],
      ],
    },
    steps: [
      ...onHost(true).slice(0, -1),
      ...quick,
      ...says('I looked around.'),
      ...goesOn(4),
      tells('Make it a change.'),
      ...says('It is on its way.'),
      ...goesOn(2),
      ...looked,
      { byHand: [{ git: ['for-each-ref', '--format=%(refname) %(objectname:short)'], at: '$made.kestrel' }] },
    ],
  },
]
