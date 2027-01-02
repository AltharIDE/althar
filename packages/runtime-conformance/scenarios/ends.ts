import type { Scenario } from '../src/index'
import { works, type Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

/** A project of the scenario's own, with a repository. */
const MADE = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const

/** The project, and in it a task whose lead is at work from then on. */
const under: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  {
    call: 'StartTask',
    with: { projectId: '$books.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
    keep: 'task',
    during: true,
  },
]

/** Time goes by a few seconds at a time, so what each end leads to is under way before the next. */
const goesOn = (seconds: number): ReadonlyArray<Step> =>
  Array.from({ length: Math.ceil(seconds / 5) }, () => ({ do: 'advance', ms: 5_000, during: true }) as const)

const minutes = (count: number): Step => ({ do: 'advance', ms: count * 60_000, during: true })

const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'shown', during: true },
  { call: 'GetBoard', with: { projectId: '$books.id' }, during: true },
  { call: 'GetHome', during: true },
]

const tells = (body: string, disposition: 'after_current' | 'interrupt_and_continue' = 'after_current'): Step => ({
  call: 'Send',
  with: { threadId: '$task.threadId', body, disposition },
  during: true,
})

/** A turn that waits for words in it, so its agent is at work until the scenario ends. */
const reading = [{ say: 'Reading the ledger.' }, { steered: 'takes' }, { say: 'It holds.' }] as const

const stopped = [{ say: 'I stopped here.' }] as const

/** A task whose plan is over, as written on the record beside while its step waited for the connection, and its lead at rest. */
const past: ReadonlyArray<Step> = [
  { online: false },
  ...under,
  {
    beside: [
      { last: 'node_attempts', set: { state: 'succeeded', hold_reason: null, output: null } },
      { last: 'runs', set: { state: 'succeeded' } },
    ],
  },
  { online: true },
  { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' }, during: true },
  ...goesOn(30),
]

/** What follows a turn's end, or a session's, of a task's lead whose step is still open. */
export const ends: ReadonlyArray<Scenario> = [
  {
    name: 'a lead that ends its turn without its report is reminded once, and then its step goes to another agent',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [stopped, [{ say: 'Still here.' }], reading] },
    leftAtWork: true,
    steps: [...under, ...goesOn(60), ...looked],
  },
  {
    name: 'a step handed on already, whose next agent ends without its report too: the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [stopped, stopped, stopped, stopped, reading] },
    leftAtWork: true,
    steps: [
      ...under,
      ...goesOn(90),
      ...looked,
      {
        call: 'AnswerStuck',
        with: { attentionId: '$shown.attention.0.id', answer: { kind: 'tell', note: 'Round to cents.' } },
        during: true,
      },
      works,
      ...looked,
    ],
  },
  {
    name: 'a lead that ends without its report where no other agent is on: the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [stopped, stopped] },
    steps: [{ call: 'SetAgentOff', with: { agentId: 'codex', off: true } }, ...under, ...goesOn(60), ...looked],
  },
  {
    name: 'a lead cut off by its own limit on a turn carries on three times, and is then reminded',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[{ end: 'max_tokens' }], [{ end: 'max_tokens' }], [{ say: 'More.' }, { end: 'max_tokens' }], [{ end: 'max_tokens' }], reading],
    },
    leftAtWork: true,
    steps: [...under, ...goesOn(90), ...looked],
  },
  {
    name: 'a lead whose service refuses its turn: the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { end: 'refusal' }]] },
    steps: [...under, ...goesOn(30), ...looked],
  },
  {
    name: 'a lead signed out in its turn: the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'signed-out' }]] },
    steps: [...under, ...goesOn(30), ...looked],
  },
  {
    name: 'a lead whose session is lost is started again',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'lost' }], reading] },
    leftAtWork: true,
    steps: [...under, ...goesOn(60), ...looked],
  },
  {
    name: 'a lead that goes on its own is started again, and gone again soon after, the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [{ say: 'Reading.' }, { fail: 'gone' }],
        [{ say: 'Reading again.' }, { fail: 'gone' }],
      ],
    },
    steps: [...under, ...goesOn(60), ...looked],
  },
  {
    name: 'a lead that goes a while after it was started again is started once more',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ fail: 'gone' }], [{ steered: 'takes' }, { fail: 'gone' }], reading] },
    leftAtWork: true,
    steps: [...under, ...goesOn(60), minutes(6), tells('Keep the cents.'), ...goesOn(60), ...looked],
  },
  {
    name: 'a lead whose service fails is held a while and tried again, longer each time, and then the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ fail: 'service' }], [{ fail: 'service' }], [{ fail: 'service' }], [{ fail: 'service' }]] },
    steps: [
      ...under,
      ...goesOn(20),
      ...looked,
      minutes(1),
      minutes(1),
      ...looked,
      minutes(5),
      minutes(5),
      ...looked,
      minutes(20),
      ...looked,
    ],
  },
  {
    name: 'a lead whose service fails while the computer is offline waits for the connection',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { steered: 'takes' }, { fail: 'service' }], reading] },
    leftAtWork: true,
    steps: [
      ...under,
      works,
      { online: false, during: true },
      tells('Keep the cents.'),
      ...goesOn(20),
      ...looked,
      minutes(30),
      { online: true, during: true },
      works,
      ...looked,
    ],
  },
  {
    name: 'a task started while the computer is offline waits, and its lead starts once it is back',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading] },
    leftAtWork: true,
    steps: [{ online: false, during: true }, ...under, ...goesOn(20), ...looked, { online: true, during: true }, works, ...looked],
  },
  {
    name: 'a lead whose turn waits on a connection that is gone has it stopped, and goes on once it is back',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { steered: 'takes' }, { reconnects: true }], reading] },
    leftAtWork: true,
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
      {
        call: 'StartTask',
        with: {
          projectId: '$books.id',
          title: 'Round the amounts',
          steps: [{ ...lead, agentId: 'codex' }],
          repositories: ['ledger'],
        },
        keep: 'task',
        during: true,
      },
      works,
      { online: false, during: true },
      tells('Keep the cents.'),
      ...goesOn(20),
      ...looked,
      { online: true, during: true },
      works,
      ...looked,
    ],
  },
  {
    name: 'a lead whose turn did nothing is told to carry on a minute after',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ blank: true }], reading] },
    leftAtWork: true,
    steps: [...under, ...goesOn(30), ...looked, ...goesOn(60), ...looked],
  },
  {
    name: 'a lead whose turns keep doing nothing: the person is asked',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ blank: true }], [{ blank: true }], [{ blank: true }], [{ blank: true }], reading] },
    leftAtWork: true,
    steps: [...under, ...[1, 2, 3, 4].flatMap(() => [minutes(1), ...goesOn(10)]), ...looked],
  },
  {
    name: 'a lead out of usage in its turn: another agent takes its step',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], reading] },
    leftAtWork: true,
    steps: [...under, ...goesOn(60), ...looked],
  },
  {
    name: 'a lead out of usage in its turn, where the project waits: its step is held until the reset',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], reading] },
    leftAtWork: true,
    steps: [
      ...under.slice(0, 2),
      { call: 'SetUsageLimit', with: { projectId: '$books.id', policy: 'wait' } },
      ...under.slice(2),
      ...goesOn(30),
      ...looked,
      minutes(61),
      works,
      ...looked,
    ],
  },
  {
    name: 'a lead out of usage in its turn, where the project asks: the person has another take it',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], reading] },
    leftAtWork: true,
    steps: [
      ...under.slice(0, 2),
      { call: 'SetUsageLimit', with: { projectId: '$books.id', policy: 'ask' } },
      ...under.slice(2),
      ...goesOn(30),
      ...looked,
      {
        call: 'AnswerStuck',
        with: { attentionId: '$shown.attention.0.id', answer: { kind: 'retry', agentId: 'codex' } },
        during: true,
      },
      works,
      ...looked,
      ...goesOn(5),
      { app: 'told', during: true },
    ],
  },
  {
    name: 'a lead’s turn the person stops is theirs to carry on',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [reading, reading] },
    leftAtWork: true,
    steps: [
      ...under,
      works,
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      ...goesOn(30),
      ...looked,
      tells('Go on, then.'),
      works,
      ...looked,
    ],
  },
  {
    name: 'a lead that ends its turn with more said to it has its turn on that first',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ steered: 'refuses' }, { say: 'Done with the first.' }], reading] },
    leftAtWork: true,
    steps: [...under, works, tells('And the tax.'), works, ...looked],
  },
  {
    name: 'a lead past its plan that goes on its own in a turn on the person’s words is started again, and waits for them',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Kept.' }], [{ fail: 'gone' }], [{ say: 'The tax holds.' }]] },
    steps: [...past, ...looked, tells('And the tax?'), ...goesOn(30), ...looked, tells('Go on, then.'), ...goesOn(30), ...looked],
  },
  {
    name: 'a lead past its plan whose last words only point back at what it said before: it is told once to say it in full',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [
        [{ say: 'Kept.' }],
        [
          { say: 'Each amount is rounded to a whole cent, the tax after it, and the totals of all forty accounts still hold.' },
          { uses: 'Read three.ts' },
          { say: 'The answer is above.' },
        ],
        [{ say: 'The answer is above, as I said.' }],
      ],
    },
    steps: [...past, tells('How does it round?'), ...goesOn(30), ...looked],
  },
  {
    name: 'a lead past its plan whose turns do nothing: told to carry on a minute after each, and then the thread says so',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ say: 'Kept.' }], [{ blank: true }], [{ blank: true }], [{ blank: true }], [{ blank: true }]] },
    steps: [...past, tells('And the tax?'), ...[1, 2, 3, 4].flatMap(() => [minutes(1), ...goesOn(10)]), ...looked],
  },
]
