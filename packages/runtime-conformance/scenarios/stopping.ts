import type { Scenario } from '../src/index'
import { goesOn, looked, MADE, onHost, reports, stillSays, tells, under } from './finishing'
import { folders as hosted } from './pushes'
import type { Step } from './turns'

const stops = (more: Readonly<Record<string, unknown>> = {}): Step => ({ call: 'StopTask', with: { taskId: '$task.id' }, ...more }) as Step

/** Waits until its thread says so. */
const says = (words: string): Step => ({ call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true })

/** A turn that says what it is on, and goes on until something stops it. */
const working = [{ commit: 'one.ts', message: 'Round the amounts' }, { say: 'Rounding.' }, { steered: 'takes' }] as const

/** A task the person stops, wherever its run stands: it is cut short there, its agents stop, and nothing starts by itself. */
export const stopping: ReadonlyArray<Scenario> = [
  {
    name: 'a task stopped in its lead’s turn: its step cut short, once however often it is pressed, and nothing starts after',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [working] },
    steps: [
      ...under(['ledger']),
      ...goesOn(1),
      says('Rounding.'),
      stops({ command: 'stop' }),
      ...looked,
      stops({ command: 'stop' }),
      stops(),
      { call: 'StopTask', with: { taskId: 'task_gone' }, refused: true },
      ...goesOn(14),
      ...looked,
    ],
  },
  {
    name: 'a task stopped while it waits on the person: its call is withdrawn, and an answer to it refused',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ call: 'wait_for_person', input: { question: 'Whole cents?' } }, { say: 'I wait.' }]] },
    steps: [
      ...under(['ledger']),
      ...goesOn(2),
      { call: 'GetThread', with: { threadId: '$task.threadId' }, keep: 'asked', during: true },
      stops(),
      ...looked,
      {
        call: 'AnswerStuck',
        with: { attentionId: '$asked.attention.0.id', answer: { kind: 'tell', note: 'Whole cents.' } },
        refused: true,
      },
    ],
  },
  {
    name: 'a task stopped while its lead waits for a time: it comes, and nothing starts',
    seed: 'opened',
    // All but the feed: which step hears the wait looked at is a matter of time.
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: MADE,
    turns: {
      lead: [
        [
          {
            call: 'wait_for',
            input: { reason: 'The release goes out', conditions: [{ kind: 'time', at: '2026-12-01T09:02:00.000Z' }] },
          },
          stillSays('I wait for it.'),
        ],
      ],
    },
    steps: [
      ...under(['ledger']),
      says('Waiting: The release'),
      ...goesOn(1),
      says('"lastCheck":"2026'),
      ...goesOn(5),
      stops(),
      ...looked,
      ...goesOn(24),
      ...looked,
    ],
  },
  {
    name: 'a task stopped once its run is over: its lead at rest goes, and its run stands as it ended',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [[{ commit: 'one.ts', message: 'Round the amounts' }, reports(), { say: 'All of it is in.' }]] },
    steps: [...under(['ledger']), ...goesOn(2), ...looked, stops(), ...looked, stops(), ...goesOn(2)],
  },
  {
    name: 'a task stopped before its first step has a place, its goal with it: back online, nothing starts',
    seed: 'opened',
    folders: MADE,
    turns: {},
    steps: [
      { online: false },
      ...under(['ledger']),
      ...goesOn(1),
      {
        call: 'SetThreadGoal',
        with: { threadId: '$task.threadId', control: { action: 'set', objective: 'Every amount in whole cents' } },
      },
      stops(),
      ...looked,
      { online: true },
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a task stopped while its push is refused: what its lead commits after goes nowhere by itself',
    seed: 'fresh',
    // All but the feed: which step hears the lead's turn begin is a matter of how long git takes.
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: hosted,
    turns: {
      lead: [
        [
          { commit: 'one.txt', message: 'Round the amounts' },
          reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
          { say: 'It is on its way.' },
        ],
        [{ say: 'I am back.' }],
        [{ commit: 'two.txt', message: 'Round the tax too' }, { say: 'The tax is in.' }],
      ],
    },
    steps: [
      ...onHost(false),
      ...goesOn(2),
      ...looked,
      stops(),
      { byHand: [{ git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.kestrel' }] },
      ...looked,
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'claude-code' }, during: true },
      ...goesOn(1),
      says('I am back.'),
      ...goesOn(1),
      tells('And the tax?'),
      ...goesOn(1),
      says('The tax is in.'),
      ...goesOn(14),
      ...looked,
      { byHand: [{ git: ['for-each-ref', '--format=%(refname) %(objectname:short)'], at: '$made.kestrel' }] },
    ],
  },
  {
    name: 'a lead whose turn, session and task the person stops with its pull request open: its change is theirs from then',
    seed: 'fresh',
    // All but the feed: which step hears the lead's turn begin is a matter of how long git takes.
    compared: ['answers ›', 'database ›', 'disk ›'],
    folders: hosted,
    turns: {
      lead: [
        [
          { commit: 'one.txt', message: 'Round the amounts' },
          reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }),
          { say: 'It is on its way.' },
        ],
        [{ say: 'Looking.' }, { steered: 'takes' }],
      ],
    },
    steps: [
      ...onHost(true),
      // Opened just after a half minute, and over before the next.
      ...goesOn(20),
      ...looked,
      tells('And the tax?'),
      ...goesOn(1),
      says('Looking.'),
      { call: 'Interrupt', with: { threadId: '$task.threadId' } },
      { call: 'StopSession', with: { threadId: '$task.threadId' } },
      stops(),
      ...looked,
    ],
  },
  {
    name: 'a task abandoned in its lead’s turn, its run suspended, and opened again as it stood',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [working] },
    steps: [
      ...under(['ledger']),
      ...goesOn(1),
      says('Rounding.'),
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      ...looked,
      stops(),
      { call: 'ReopenTask', with: { taskId: '$task.id' } },
      ...looked,
      ...goesOn(6),
    ],
  },
]
