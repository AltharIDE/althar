import type { Scenario } from '../src/index'
import { usageTold } from './turns'
import { goesOn, looked, MADE, reports, tells, under } from './finishing'
import { finds, fixed, half, passes, settles, under as reviewed, works } from './reviewing'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

/** Waits until its thread says so, a turn beginning in its own time. */
export const reads = (words: string): ReadonlyArray<Step> => [
  ...goesOn(1),
  { call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true },
]

export const answers = (values: ReadonlyArray<string>, more: With = {}): Step =>
  ({
    call: 'AnswerQuestion',
    with: { attentionId: '$last.asking', answers: values.length === 0 ? {} : { database: { values } } },
    during: true,
    ...more,
  }) as Step

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
const APART = ['answers ›', 'database ›', 'disk ›']

const ends = [reports(), { say: 'All of it is in.' }] as const
export const goesTo = (agentId: string, more: With = {}, step: With = {}): Step =>
  ({ call: 'HandOverHeld', with: { taskId: '$task.id', agentId, ...more }, during: true, ...step }) as Step

const RESETS = '2026-12-01T09:20:00.000Z'

/** The person waits for the reset, which the agent's words didn't say: the step is held until then. */
const waitsFor = (step: 'implement' | 'review' | 'settle', agentId: string): ReadonlyArray<Step> => [
  {
    beside: [
      {
        last: 'attention_requests',
        set: {
          payload: {
            step,
            why: 'usage_limit',
            detail: null,
            agentId,
            round: 0,
            open: 0,
            limit: { accountId: null, resetsAt: RESETS, choices: [] },
          },
        },
      },
    ],
  },
  { call: 'AnswerStuck', with: { attentionId: '$last.asked', answer: { kind: 'wait' } } },
  ...looked,
]

/**
 * Its lead out of usage in its first turn, and the person waits for the reset, which the agent's words didn't say: its step is
 * held until then.
 */
export const held: ReadonlyArray<Step> = [
  ...under(['ledger']).slice(0, 2),
  { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'ask' } },
  ...under(['ledger']).slice(2),
  goesTo('codex', {}, { refused: true }),
  ...reads('Reading.'),
  ...goesOn(4),
  ...waitsFor('implement', 'claude-code'),
]

const shelved = (shelf: 'scratch' | null, more: With = {}): Step =>
  ({ call: 'ShelveTask', with: { taskId: '$task.id', shelf }, during: true, ...more }) as Step
const toBeTask = { call: 'wait_for_person', input: { question: 'Make it a task?', make_it_a_task: true } } as const

/** What a task's agent asks the person, and who carries on with their answer. */
export const questions: ReadonlyArray<Scenario> = [
  {
    name: 'a lead’s question, answered as it waits: it carries on with the answer, once however often it is given',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ question: true }], ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Which database?'),
      ...goesOn(1),
      ...looked,
      answers([], { refused: true }),
      answers(['neither'], { refused: true }),
      // An agent's client of the API answers nothing for them.
      answers(['sqlite'], { as: 'actor', refused: true }),
      answers(['sqlite'], { command: 'once' }),
      answers(['sqlite'], { command: 'once' }),
      ...reads('All of it is in.'),
      ...goesOn(2),
      answers(['postgres'], { refused: true }),
      ...looked,
      ...usageTold,
    ],
  },
  {
    name: 'a lead’s question, its answer kept for a place as Althar closed: told as it is back',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [ends, [{ question: true }], [{ say: 'That one, then.' }]] },
    steps: [
      ...under(['ledger']),
      ...reads('All of it is in.'),
      ...goesOn(2),
      tells('Pick a database.'),
      ...reads('Which database?'),
      ...goesOn(1),
      { relaunch: 'quit' },
      // What the person does never waits here, only for a worker: kept as an answer on one is.
      {
        beside: [
          {
            last: 'attention_requests',
            set: {
              state: 'answered',
              answered_at: '2026-12-01T09:00:20.000Z',
              payload: {
                threadId: '$task.threadId',
                sessionId: 'sess_gone',
                itemId: '$last.question',
                toolCallId: null,
                message: 'Which database?',
                fields: [
                  {
                    id: 'database',
                    question: 'Which database?',
                    required: true,
                    type: 'choice',
                    options: [
                      { value: 'postgres', label: 'postgres' },
                      { value: 'sqlite', label: 'sqlite' },
                    ],
                    multiple: false,
                  },
                ],
                answers: { database: { values: ['postgres'] } },
                waitsForPlace: '2026-12-01T09:00:20.000Z',
              },
            },
          },
        ],
      },
      { relaunch: 'quit' },
      ...reads('That one, then.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a lead’s question after its plan, answered once Althar was quit and is back: a lead starts to read it',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [ends, [{ question: true }], [{ say: 'That one, then.' }]] },
    steps: [
      ...under(['ledger']),
      ...reads('All of it is in.'),
      ...goesOn(2),
      tells('Pick a database.'),
      ...reads('Which database?'),
      ...goesOn(1),
      { relaunch: 'quit' },
      ...looked,
      answers(['postgres']),
      ...reads('That one, then.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a step held for a usage limit, handed to another agent before the reset',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], ends] },
    steps: [
      ...held,
      goesTo('codex', { accountId: 'acc_gone' }, { refused: true }),
      { ...goesTo('codex', {}, { refused: true }), with: { taskId: 'task_gone', agentId: 'codex' } } as Step,
      goesTo('codex', { model: 'large' }),
      goesTo('codex', {}, { refused: true }),
      ...reads('All of it is in.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a review held for a usage limit goes on at the reset, on its reviewer',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [works], reviewer: [[{ say: 'Reading it.' }, { fail: 'usage-limit' }], passes('It holds.')] },
    steps: [
      ...reviewed.slice(0, 2),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'ask' } },
      ...reviewed.slice(2),
      ...goesOn(8),
      ...waitsFor('review', 'codex'),
      ...looked,
      { do: 'advance', ms: 65 * 60_000, during: true },
      // Read before the clock moves further, which starting its reviewer takes its own time for.
      ...reads('It holds.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a lead settling what its reviewer found, held for a usage limit, goes on at the reset',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [works, [{ say: 'Reading them.' }, { fail: 'usage-limit' }], settles('one.ts', [fixed])],
      reviewer: [finds(half)],
    },
    steps: [
      ...reviewed.slice(0, 2),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'ask' } },
      ...reviewed.slice(2),
      ...reads('Reading them.'),
      ...goesOn(4),
      ...waitsFor('settle', 'claude-code'),
      { do: 'advance', ms: 65 * 60_000, during: true },
      ...reads('Settled.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task’s lead told something after its plan, out of usage where the project waits: it goes to it at the reset',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [ends, [{ fail: 'usage-limit' }], [{ say: 'To a whole cent.' }]] },
    steps: [
      ...under(['ledger']).slice(0, 2),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'wait' } },
      ...under(['ledger']).slice(2),
      ...reads('All of it is in.'),
      ...goesOn(2),
      tells('What does it round to?'),
      ...goesOn(1),
      // Its card says it waits for the reset with nothing else to wake it, before the clock moves further.
      { call: 'GetThread', with: { threadId: '$task.threadId' }, until: '"waits":{', during: true },
      ...goesOn(3),
      ...looked,
      { do: 'advance', ms: 65 * 60_000, during: true },
      ...reads('To a whole cent.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a review held for a usage limit, handed to another agent before the reset',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [works], reviewer: [[{ say: 'Reading it.' }, { fail: 'usage-limit' }], passes('It holds.')] },
    steps: [
      ...reviewed.slice(0, 2),
      { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'ask' } },
      ...reviewed.slice(2),
      ...goesOn(8),
      ...waitsFor('review', 'codex'),
      goesTo('claude-code'),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a step held for a usage limit, handed to another agent while none may start: it waits its turn, and goes on so',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], ends] },
    steps: [
      ...held,
      { online: false },
      goesTo('codex', {}, { as: 'actor', refused: true }),
      goesTo('codex'),
      ...looked,
      { online: true, during: true },
      ...reads('All of it is in.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a step held for a usage limit, handed to an agent that can’t start: the person is asked',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }]] },
    steps: [...held, { call: 'SetAgentOff', with: { agentId: 'codex', off: true } }, goesTo('codex'), ...goesOn(2), ...looked],
  },
  {
    name: 'a step held for a usage limit, whose hold can’t be read, handed to another agent',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], ends] },
    steps: [
      ...held,
      { beside: [{ last: 'node_attempts', set: { output: {} } }], during: true },
      goesTo('codex'),
      ...reads('All of it is in.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a step held for a usage limit, whose hold can’t be read as it is looked at again: it is left as it is, and the app told where that failed',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }]] },
    steps: [
      ...held,
      { beside: [{ last: 'node_attempts', set: { output: {} } }], during: true },
      // What is held is looked at as the connection is back.
      { online: false, during: true },
      { online: true, during: true },
      ...goesOn(2),
      { app: 'told', during: true },
      ...looked,
    ],
  },
  {
    name: 'a step held for a usage limit, handed by the project’s coordinator to the lead it names',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [
        [
          {
            call: 'change_lead',
            input: { task: 'round-the-amounts', lead: { agent: 'codex' }, message: 'Mind the cents.', why: 'it waits' },
          },
          { say: 'Another has it.' },
        ],
      ],
      lead: [[{ say: 'Reading.' }, { fail: 'usage-limit' }], ends],
    },
    steps: [
      ...held,
      { call: 'StartSession', with: { threadId: '$project.coordinatorThreadId', agentId: 'codex' }, during: true },
      {
        call: 'Send',
        with: { threadId: '$project.coordinatorThreadId', body: 'Hand it on.', disposition: 'after_current' },
        during: true,
      },
      ...goesOn(2),
      ...reads('All of it is in.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'an aside whose lead waits only to be made a task carries on as it is made one',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [toBeTask, { say: 'I wait.' }],
        [{ call: 'wait_for_person', input: { question: 'Which screens?' } }, { say: 'And I wait again.' }],
        ends,
      ],
    },
    steps: [
      // Put on Scratch before an agent is on it.
      { online: false },
      ...under(['ledger']),
      shelved('scratch'),
      { online: true, during: true },
      ...reads('I wait.'),
      ...goesOn(1),
      ...looked,
      shelved(null, { command: 'made' }),
      shelved(null, { command: 'made' }),
      ...reads('And I wait again.'),
      ...goesOn(1),
      ...looked,
      // Asked something else, it waits for the person's answer still.
      shelved('scratch'),
      shelved(null),
      ...looked,
      {
        call: 'AnswerStuck',
        with: { attentionId: '$shown.attention.0.id', answer: { kind: 'tell', note: 'Both.' } },
        during: true,
      },
      ...reads('All of it is in.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'an aside whose lead waits between steps to be made a task is started again as it is made one',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [ends, [toBeTask, { say: 'Make it one.' }], [{ say: 'Going on with it.' }]] },
    steps: [
      ...under(['ledger']),
      ...reads('All of it is in.'),
      ...goesOn(2),
      shelved('scratch'),
      tells('Build it.'),
      ...reads('Make it one.'),
      ...goesOn(1),
      shelved(null),
      ...reads('Going on with it.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a task moved to Local and back between its lead’s turns: what is said next starts its lead afresh where it is',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [ends, [{ commit: 'two.ts', message: 'Round the tax too' }, { say: 'Two is in, here.' }], [{ say: 'Back in my own.' }]],
    },
    steps: [
      ...under(['ledger']),
      ...reads('All of it is in.'),
      ...goesOn(2),
      { call: 'MoveTask', with: { taskId: '$task.id', to: 'checkout' }, during: true },
      ...goesOn(1),
      tells('And the tax?'),
      ...reads('Two is in, here.'),
      ...goesOn(2),
      { call: 'MoveTask', with: { taskId: '$task.id', to: 'worktree' }, during: true },
      ...goesOn(1),
      tells('Is it all there?'),
      ...reads('Back in my own.'),
      ...goesOn(2),
      ...looked,
    ],
  },
]
