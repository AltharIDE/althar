import type { Scenario } from '../src/index'
import { goesOn, looked, MADE, onHost, reports, tells, under } from './finishing'
import { folders as hosted } from './pushes'
import type { Step } from './turns'

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const

type With = Readonly<Record<string, unknown>>

const stops: Step = { call: 'StopTask', with: { taskId: '$task.id' } }
const resumes = (given: With = {}, more: With = {}): Step =>
  ({ call: 'ResumeTask', with: { taskId: '$task.id', ...given }, during: true, ...more }) as Step

/** Waits until its thread says so, a turn beginning in its own time. */
const says = (words: string): Step => ({ call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true })
const reads = (words: string): ReadonlyArray<Step> => [...goesOn(1), says(words)]

/** A turn that says what it is on, and goes on until something stops it. */
const working = [{ commit: 'one.ts', message: 'Round the amounts' }, { say: 'Rounding.' }, { steered: 'takes' }] as const
const ends = [{ commit: 'two.ts', message: 'Round the tax' }, reports(), { say: 'All of it is in.' }] as const

/** The task stopped while what carries it on is under way: it is stopped at once, waiting for none of it, and then that is let go on. */
export const stoppedAs = (under: Step, over: Step): ReadonlyArray<Step> => [
  { ...resumes(), unanswered: 'resumed' } as Step,
  under,
  { ...stops, unanswered: 'stopped' } as Step,
  { recorded: { last: 'runs', says: { state: 'suspended' } } },
  over,
  { answered: 'stopped' },
  { answered: 'resumed' },
]
/** The host takes a push only once it is let, and says when one has come. */
const HOLDING = `#!/bin/sh
: > pushing
i=0
while [ ! -e let ] && [ "$i" -lt 600 ]; do sleep 0.1; i=$((i + 1)); done
`
export const pushing = { there: '$made.kestrel/.git/pushing' } as const
export const lets = { byHand: [{ write: '$made.kestrel/.git/let', text: '' }] } as const
const pushed = { byHand: [{ git: ['for-each-ref', '--format=%(refname) %(objectname:short)'], at: '$made.kestrel' }] } as const

/** The host takes pushes again, each once it is let. */
export const holds = {
  byHand: [
    { git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.kestrel' },
    { write: '$made.kestrel/.git/hooks/pre-receive', text: HOLDING },
  ],
} as const

/**
 * What a task stopped as its lead starts comes to. Not its processes: the Rust runtime writes a program down as it is started,
 * the TypeScript once its agent is up, which one called off never is.
 */
const CALLED_OFF = [
  'answers ›',
  'disk ›',
  ...[
    'runs',
    'run_attempts',
    'nodes',
    'node_attempts',
    'provider_sessions',
    'turn_deliveries',
    'user_inputs',
    'thread_items',
    'attention_requests',
    'tasks',
  ].map((table) => `database › ${table} `),
]

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
const APART = ['answers ›', 'database ›', 'disk ›']

/** A task the person stopped, carried on: from the step it was cut short in, on its last lead or the one they pick. */
export const resuming: ReadonlyArray<Scenario> = [
  {
    name: 'a task stopped in its lead’s turn, carried on: its step again on its last lead, once however often it is pressed',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [working, ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      { ...resumes({}, { refused: true }), with: { taskId: 'task_gone' } } as Step,
      // Not stopped, it has nothing to carry on.
      resumes(),
      stops,
      ...looked,
      resumes({}, { command: 'resume' }),
      resumes({}, { command: 'resume' }),
      resumes(),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
      resumes(),
      ...looked,
    ],
  },
  {
    name: 'a task stopped twice, carried on by a client of the API and then on another agent the person picks',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [working, [{ say: 'Going on with it.' }, { steered: 'takes' }], ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      stops,
      resumes({}, { as: 'actor' }),
      ...reads('Going on with it.'),
      stops,
      ...looked,
      resumes({ agentId: 'codex', effort: 'high' }),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task stopped while its lead waits on the person, told something, and carried on: it reads that as it goes on',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ call: 'wait_for_person', input: { question: 'Whole cents?' } }, { say: 'I wait.' }], ends] },
    steps: [
      ...under(['ledger']),
      ...reads('I wait.'),
      ...goesOn(1),
      stops,
      tells('Whole cents.'),
      ...looked,
      resumes(),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task stopped before its first step has a place, carried on while there is none: it waits, and starts once there is',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [ends] },
    steps: [
      { online: false },
      ...under(['ledger']),
      ...goesOn(1),
      stops,
      resumes(),
      ...goesOn(1),
      ...looked,
      { online: true },
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task stopped and carried on with every agent off: its lead can’t start, and the person is asked who takes it',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [working] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      stops,
      { call: 'SetAgentOff', with: { agentId: 'claude-code', off: true } },
      { call: 'SetAgentOff', with: { agentId: 'codex', off: true } },
      resumes(),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a task stopped while its push is refused, carried on once its host takes it: its pull request opens',
    seed: 'fresh',
    compared: APART,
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
      ...goesOn(2),
      ...looked,
      stops,
      { byHand: [{ git: ['config', '--unset-all', 'receive.hideRefs'], at: '$made.kestrel' }] },
      // Opened just after a half minute, and over before the next.
      ...goesOn(4),
      resumes(),
      ...goesOn(2),
      ...looked,
      { byHand: [{ git: ['for-each-ref', '--format=%(refname) %(objectname:short)'], at: '$made.kestrel' }] },
    ],
  },
  {
    name: 'a task abandoned in its lead’s turn, opened again and carried on',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [working, ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      // Settled, it isn't carried on.
      resumes(),
      ...looked,
      { call: 'ReopenTask', with: { taskId: '$task.id' } },
      resumes(),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task stopped while it waits for its checkout, carried on on another agent: it waits again, and starts on that one there',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [ends] },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      // The person's own work, not committed yet, is in the way.
      { byHand: [{ write: '$made.books/ledger/one.ts', text: 'mine\n' }] },
      { online: false },
      {
        call: 'StartTask',
        with: { projectId: '$project.id', title: 'Round the amounts', steps: [lead], repositories: ['ledger'] },
        keep: 'task',
      },
      { call: 'ChangePlan', with: { planId: '$last.plan', steps: [lead], worksIn: 'checkout' } },
      { online: true },
      ...looked,
      stops,
      resumes({ agentId: 'codex' }),
      ...looked,
      {
        byHand: [
          { git: ['add', '--all'], at: '$made.books/ledger' },
          { git: ['commit', '--quiet', '--message', 'Mine'], at: '$made.books/ledger' },
        ],
      },
      { call: 'AnswerCheckout', with: { attentionId: '$shown.attention.0.id', answer: 'wait' }, during: true },
      ...goesOn(2),
      says('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task stopped again as its lead is being started to carry it on: that start is called off, and the next one carries on',
    seed: 'opened',
    compared: CALLED_OFF,
    folders: MADE,
    turns: { lead: [working, ends] },
    steps: [
      ...under(['ledger']),
      ...reads('Rounding.'),
      stops,
      { starts: 'held' },
      ...stoppedAs({ starts: 'reached' }, { starts: 'let' }),
      ...looked,
      ...goesOn(2),
      ...looked,
      resumes(),
      ...reads('All of it is in.'),
      ...goesOn(4),
      ...looked,
    ],
  },
  {
    name: 'a task stopped again as its push goes up once more: nothing opens for it, and nothing is asked, until it is carried on',
    seed: 'fresh',
    compared: APART,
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
      ...goesOn(2),
      stops,
      holds,
      ...goesOn(4),
      ...stoppedAs(pushing, lets),
      ...looked,
      ...goesOn(1),
      ...looked,
      resumes(),
      ...goesOn(1),
      ...looked,
      pushed,
    ],
  },
]
