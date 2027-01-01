import type { Scenario } from '../src/index'
import { goesOn, looked, MADE, onHost, reports, stillSays, tells, under } from './finishing'
import { folders as hosted, models } from './pushes'
import { finds, fixed, half, passes, settles, under as underReview, works } from './reviewing'
import { reading } from './reviewsCut'
import { compared as SHIPS } from './shipping'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

// What a launch carries on by itself may be at work before the clock moves: an agent that starts afresh is told at once.
const quit = { relaunch: 'quit', during: true } as const
const crash = { relaunch: 'crash', during: true } as const

/** Waits until its thread says so, a turn beginning in its own time. */
const says = (words: string): Step => ({ call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true })
const reads = (words: string): ReadonlyArray<Step> => [...goesOn(1), says(words)]

/** A turn that says what it is on, and goes on until something stops it. */
const at = (words: string) => [{ say: words }, { steered: 'takes' }] as const
const ends = [{ commit: 'two.ts', message: 'Round the tax' }, reports(), { say: 'All of it is in.' }] as const

const answers = (answer: With): Step =>
  ({ call: 'AnswerStuck', with: { attentionId: '$shown.attention.0.id', answer }, during: true }) as Step

const last = (table: string, set: With): Step => ({ beside: [{ last: table, set }], during: true }) as Step

/** Let into its place as the person had answered, and no further. */
const letIn = (note: string): Step =>
  last('node_attempts', {
    state: 'admitted',
    output: {
      place: {
        how: 'answered',
        info: { step: 'implement', why: 'stalled', detail: null, agentId: 'claude-code', round: 0, open: 0 },
        answer: { kind: 'tell', note },
        sender: { kind: 'window' },
      },
      since: '2026-12-01T09:00:05.000Z',
    },
  })

/** The project's coordinator, on the agent its task's lead or reviewer is on, runs out of its usage. */
const runsOut = (agentId: 'claude-code' | 'codex' = 'claude-code'): ReadonlyArray<Step> => [
  // Known by name as the coordinator hears who leads.
  { ...models, during: true } as Step,
  { call: 'StartSession', with: { threadId: '$project.coordinatorThreadId', agentId }, during: true },
  {
    call: 'Send',
    with: { threadId: '$project.coordinatorThreadId', body: 'What are amounts in?', disposition: 'after_current' },
    during: true,
  },
  ...goesOn(2),
]

const turned = (agentId: 'claude-code' | 'codex', off: boolean): Step => ({ call: 'SetAgentOff', with: { agentId, off }, during: true })

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
const APART = ['answers ›', 'database ›', 'disk ›']

const books = { seed: 'opened', compared: APART, folders: MADE } as const

/** A step at work when Althar stopped, carried on by itself as it starts again, or put to the person. */
export const recovering: ReadonlyArray<Scenario> = [
  {
    ...books,
    name: 'a lead at work as Althar is quit, twice in a row: carried on by itself each time, nothing asked',
    turns: { lead: [at('Rounding.'), at('Going on with it.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      quit,
      ...reads('Going on with it.'),
      ...looked,
      quit,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead Althar crashes on twice, soon after it was carried on: the person is asked, over a quit too, and tries it again',
    turns: { lead: [at('Rounding.'), at('Going on with it.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      crash,
      ...reads('Going on with it.'),
      crash,
      ...goesOn(2),
      ...looked,
      quit,
      ...goesOn(2),
      ...looked,
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead Althar crashes on again a good while after it was carried on, more said since: carried on once more',
    turns: { lead: [at('Rounding.'), at('Going on with it.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      crash,
      ...reads('Going on with it.'),
      { do: 'advance', ms: 360_000, during: true },
      tells('Keep the cents.'),
      crash,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a step told something by the person as Althar stopped before its lead had started: its lead reads it, once',
    turns: { lead: [at('Rounding.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      letIn('Use the second table.'),
      crash,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a step told something by the person, crashed on twice before its lead had started: they are asked, with what they said kept',
    turns: { lead: [at('Rounding.'), at('Going on with it.')] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      crash,
      ...reads('Going on with it.'),
      letIn('Use the second table.'),
      crash,
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead that asked the person something as Althar is quit: it waits on them, and goes on with their answer',
    turns: { lead: [[{ question: true }], ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Which database?'),
      quit,
      ...goesOn(2),
      ...looked,
      { call: 'AnswerQuestion', with: { attentionId: '$last.asked', answers: { database: { values: ['postgres'] } } }, during: true },
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead no agent can start for once Althar is back: the person is asked, and tries it again',
    turns: { lead: [at('Rounding.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      turned('claude-code', true),
      turned('codex', true),
      quit,
      ...goesOn(2),
      ...looked,
      turned('claude-code', false),
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead that waits for a time as Althar is quit: it goes on waiting, and goes on once it comes',
    turns: {
      lead: [
        [
          {
            call: 'wait_for',
            input: { reason: 'The figures are out at two past.', conditions: [{ kind: 'time', at: '2026-12-01T09:02:00.000Z' }] },
          },
          stillSays('I wait for the figures.'),
        ],
        ends,
      ],
    },
    steps: [
      ...under(['ledger']),
      // Its turn over, the clock moves, and the wait is looked at.
      says('Waiting: The figures are out'),
      ...goesOn(1),
      says('"lastCheck":"2026'),
      quit,
      ...goesOn(2),
      ...looked,
      { do: 'advance', ms: 120_000, during: true },
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task whose pull request was being opened as Althar is quit: opened once it is back, as its first screen is there',
    seed: 'opened',
    // Who reviews it is named by the models, which either runtime looks up in its own time.
    compared: SHIPS,
    folders: hosted,
    turns: {
      lead: [
        [
          { commit: 'one.txt', message: 'Round the amounts' },
          reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
          { say: 'It is on its way.' },
        ],
      ],
    },
    steps: [
      ...onHost(false),
      ...reads('It is on its way.'),
      ...goesOn(4),
      ...looked,
      // As it stood while it was at it: under way, nothing asked.
      last('node_attempts', { state: 'running' }),
      last('attention_requests', { state: 'withdrawn' }),
      { byHand: [{ git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.kestrel' }] },
      quit,
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead at work as Althar is quit, its agent out of usage since: another agent takes its step, and still stands in after a quit',
    turns: { coordinator: [[{ fail: 'usage-limit' }]], lead: [at('Rounding.'), at('Going on with it.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'ask' }, during: true },
      ...runsOut(),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'move' }, during: true },
      quit,
      ...reads('Going on with it.'),
      quit,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a lead at work as Althar is quit, its agent out of usage since, where the project waits: its step is held for the reset, over a quit too',
    turns: { coordinator: [[{ fail: 'usage-limit' }], [{ say: 'In cents.' }]], lead: [at('Rounding.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'wait' }, during: true },
      ...runsOut(),
      quit,
      ...goesOn(2),
      ...looked,
      quit,
      { do: 'advance', ms: 61 * 60_000, during: true },
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a step an earlier Althar asked about for being restarted: carried on after a quit, its call withdrawn, but not after a crash',
    turns: { lead: [at('Rounding.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      turned('claude-code', true),
      turned('codex', true),
      quit,
      ...goesOn(2),
      last('attention_requests', {
        payload: { step: 'implement', why: 'restarted', detail: null, agentId: 'claude-code', round: 0, open: 0 },
      }),
      turned('claude-code', false),
      crash,
      ...goesOn(2),
      ...looked,
      quit,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a step let into its place as Althar is quit, then one that waits for its place as it crashes: each goes on once it is back',
    turns: { lead: [at('Rounding.'), at('Going on with it.'), ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      last('node_attempts', { state: 'admitted' }),
      quit,
      ...reads('Going on with it.'),
      last('node_attempts', {
        state: 'held',
        hold_reason: 'machine_busy',
        output: { place: { how: 'restart' }, since: '2026-12-01T09:00:05.000Z' },
      }),
      // Its lead works all the same, and a quit would end its turn, which has the places read again before Althar is gone.
      crash,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    // How often the card of what waits is read again is a matter of how long starting the other takes.
    compared: ['answers ›', 'disk ›'],
    name: 'a task that waits for its place as Althar is quit, another at work: what that frees as it stops is nobody’s, and both go on',
    turns: { lead: [at('Rounding.'), at('Going on with it.'), at('Sorting.')] },
    leftAtWork: true,
    steps: [
      { call: 'SetAgentsAtOnce', with: { count: 1 } },
      ...under(['ledger']),
      ...reads('Rounding.'),
      {
        call: 'StartTask',
        with: {
          projectId: '$project.id',
          title: 'Sort the entries',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          repositories: ['ledger'],
        },
        keep: 'waits',
        during: true,
      },
      ...goesOn(1),
      { call: 'GetPlaces', during: true },
      quit,
      ...reads('Going on with it.'),
      { call: 'GetPlaces', during: true },
      { call: 'SetAgentsAtOnce', with: { count: 2 }, during: true },
      { call: 'GetThread', with: { threadId: '$waits.threadId' }, until: 'Sorting.', during: true },
    ],
  },
  {
    ...books,
    name: 'a lead carried on whose first turn did nothing: it is told to carry on a minute after',
    turns: { lead: [at('Rounding.'), [{ blank: true }], ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      quit,
      ...goesOn(15),
      ...looked,
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a review at work as Althar is quit: read again by its reviewer, once it is back',
    turns: { lead: [works], reviewer: [reading, passes('Each amount is rounded as it says.')] },
    steps: [...underReview, ...goesOn(6), ...looked, quit, ...goesOn(6), ...looked],
  },
  {
    ...books,
    name: 'a review Althar crashes on twice, soon after it was carried on: the person is asked, and has it read again',
    turns: { lead: [works], reviewer: [reading, reading, passes('It holds.')] },
    steps: [
      ...underReview,
      ...goesOn(6),
      crash,
      ...goesOn(4),
      ...looked,
      crash,
      ...goesOn(2),
      ...looked,
      answers({ kind: 'retry', agentId: 'codex' }),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a review at work as Althar is quit, its reviewer out of usage since: another agent reads it',
    turns: { coordinator: [[{ fail: 'usage-limit' }]], lead: [works], reviewer: [reading, passes('It holds.')] },
    steps: [
      ...underReview,
      ...goesOn(6),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'ask' }, during: true },
      ...runsOut('codex'),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'move' }, during: true },
      quit,
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    ...books,
    name: 'a check of the fixes at work as Althar is quit: made again with what the lead settled before it',
    turns: { lead: [works, settles('two.ts', [fixed])], reviewer: [finds(half), reading, passes('The fix holds.')] },
    steps: [...underReview, ...goesOn(12), ...looked, quit, ...goesOn(6), ...looked],
  },
  {
    ...books,
    name: 'a review its lead settles as Althar is quit: settled by its lead once it is back, told what is open',
    turns: { lead: [works, at('Looking at what it found.'), settles('one.ts', [fixed])], reviewer: [finds(half)] },
    steps: [...underReview, ...goesOn(8), ...looked, quit, ...goesOn(8), ...looked],
  },
]
