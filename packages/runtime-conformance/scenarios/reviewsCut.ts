import type { Scenario } from '../src/index'
import { goesOn, looked, MADE } from './finishing'
import { finds, fixed, half, passes, settles, under, works } from './reviewing'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

const stops: Step = { call: 'StopTask', with: { taskId: '$task.id' } }
const resumes = (given: With = {}): Step => ({ call: 'ResumeTask', with: { taskId: '$task.id', ...given }, during: true }) as Step

const answers = (answer: With): Step =>
  ({ call: 'AnswerStuck', with: { attentionId: '$shown.attention.0.id', answer }, during: true }) as Step

const turned = (agentId: 'claude-code' | 'codex', off: boolean): Step => ({ call: 'SetAgentOff', with: { agentId, off }, during: true })
/** Turns down a step being let in. */
export const unadmitted = (step: string) =>
  ({
    refuses: 'INSERT',
    of: 'node_attempts',
    when: `(SELECT node_key FROM nodes WHERE id = NEW.node_id) = '${step}'`,
  }) as const

/** As `under`, nothing handed to another agent or account by itself. */
const waited: ReadonlyArray<Step> = [
  ...under.slice(0, 2),
  { call: 'SetUsageLimit', with: { projectId: '$project.id', policy: 'wait' } },
  ...under.slice(2),
]

export const reading = [{ say: 'Reading the rounding.' }, { steered: 'takes' }] as const
const settling = [{ say: 'Looking at what it found.' }, { steered: 'takes' }] as const

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
export const APART = ['answers ›', 'database ›', 'disk ›']

/** No review's session can start. */
const noReviewer: Step = {
  beside: [{ refuses: 'INSERT', of: 'provider_sessions', when: `(SELECT node_key FROM threads WHERE id = NEW.thread_id) = 'review'` }],
}

const still = { ...half, claim: 'A negative amount still goes up.' }

/** Its review done, its fixes checked, and a finding still open: the person's to decide. */
const outOfRounds = {
  lead: [works, settles('two.ts', [fixed]), settles('three.ts', [])],
  reviewer: [finds(half), finds(still)],
} as const

/** A review, or its lead settling it, that went no further by itself: stopped, stuck, or without its report. */
export const reviewsCut: ReadonlyArray<Scenario> = [
  {
    name: 'a review out of rounds, gone on without what it still finds',
    seed: 'opened',
    folders: MADE,
    turns: outOfRounds,
    steps: [...under, ...goesOn(16), ...looked, answers({ kind: 'abandon' }), ...goesOn(2), ...looked],
  },
  {
    name: 'a review out of rounds, its reviewer told what to look at',
    seed: 'opened',
    folders: MADE,
    turns: { lead: outOfRounds.lead, reviewer: [...outOfRounds.reviewer, passes('It holds now.')] },
    steps: [...under, ...goesOn(16), ...looked, answers({ kind: 'tell', note: 'Read three.ts too.' }), ...goesOn(4), ...looked],
  },
  {
    name: 'a review out of rounds, handed to another agent',
    seed: 'opened',
    folders: MADE,
    turns: { lead: outOfRounds.lead, reviewer: [...outOfRounds.reviewer, passes('It holds now.')] },
    steps: [...under, ...goesOn(16), ...looked, answers({ kind: 'retry', agentId: 'claude-code' }), ...goesOn(4), ...looked],
  },
  {
    name: 'a fix after the check left to the person, as their setting has it',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [works, settles('two.ts', [fixed]), settles('three.ts', [fixed])],
      reviewer: [finds(half), finds(still)],
    },
    steps: [{ call: 'SetPlansAndReviews', with: { roundsOut: 'ask' } }, ...under, ...goesOn(16), ...looked],
  },
  {
    name: 'a review stopped with its task as it reads, and carried on: read again, by its reviewer',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [works], reviewer: [reading, passes('It holds.')] },
    steps: [...under, ...goesOn(6), stops, ...looked, resumes(), ...goesOn(6), ...looked],
  },
  {
    name: 'a review skipped as it reads: its agent stops, and the task goes on to its ending without it',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [works], reviewer: [reading] },
    steps: [
      ...under,
      ...goesOn(6),
      { call: 'SkipReview', with: { taskId: '$task.id' }, during: true },
      ...goesOn(4),
      ...looked,
      { call: 'SkipReview', with: { taskId: '$task.id' }, during: true },
      ...looked,
    ],
  },
  {
    name: 'a review stopped with its task as its lead settles it, and carried on: settled by its lead, told what is open',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [works, settling, settles('one.ts', [fixed])], reviewer: [finds(half)] },
    steps: [...under, ...goesOn(8), stops, ...looked, resumes(), ...goesOn(8), ...looked],
  },
  {
    name: 'a reviewer that ends without its report: reminded, and then its review handed to another by itself',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [[{ say: 'It looks right.' }], [{ say: 'As I said.' }], passes('It holds.')] },
    steps: [...under, ...goesOn(14), ...looked],
  },
  {
    name: 'a review no agent reports: the person’s to answer, told to report it',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [works],
      reviewer: [
        [{ say: 'It looks right.' }],
        [{ say: 'As I said.' }],
        [{ say: 'So it does.' }],
        [{ say: 'Yes.' }],
        // The person's words come after its brief: it is still at it as they do.
        [{ writes: 'I looked at it once more.', every: 150 }, ...passes('It holds.')],
      ],
    },
    steps: [...under, ...goesOn(20), ...looked, answers({ kind: 'tell', note: 'Report it.' }), ...goesOn(6), ...looked],
  },
  {
    name: 'a reviewer that is off as its review begins: another agent takes it over',
    seed: 'opened',
    folders: MADE,
    turns: {
      lead: [[{ call: 'wait_for_person', input: { question: 'Whole cents?' } }, { say: 'I wait.' }], works],
      reviewer: [passes('It holds.')],
    },
    steps: [
      ...under,
      ...goesOn(2),
      ...looked,
      turned('codex', true),
      answers({ kind: 'tell', note: 'Whole cents.' }),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a review whose agent can’t start: the person’s to answer, and read as they hand it to another',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [
      ...under.slice(0, -1),
      noReviewer,
      ...under.slice(-1),
      ...goesOn(6),
      ...looked,
      { beside: [{ takes: 'provider_sessions' }] },
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a review whose agent can’t start on what the person picked: tried again, it keeps the model, but for its account, removed since',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [
      { call: 'AddAccount', with: { agentId: 'codex', name: 'Work' }, keep: 'work' },
      ...under.slice(0, -1),
      noReviewer,
      ...under.slice(-1),
      ...goesOn(6),
      ...looked,
      answers({ kind: 'retry', agentId: 'codex', accountId: '$work.id', model: 'small', effort: 'high' }),
      ...goesOn(1),
      ...looked,
      { call: 'RemoveAccount', with: { accountId: '$work.id', anyway: true }, during: true },
      { beside: [{ takes: 'provider_sessions' }] },
      answers({ kind: 'retry', agentId: 'codex' }),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a reviewer out of usage, waited for and then gone on without',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [[{ say: 'Reading.' }, { fail: 'usage-limit' }]] },
    steps: [...waited, ...goesOn(8), ...looked, answers({ kind: 'abandon' }), ...goesOn(4), ...looked],
  },
  {
    name: 'a reviewer whose agent goes as it reads',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [[{ say: 'Reading.' }, { fail: 'gone' }], passes('It holds.')] },
    steps: [...under, ...goesOn(14), ...looked],
  },
  {
    name: 'a step’s work kept, and the review after it that couldn’t be: the person is asked, and it is read as they try again',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [passes('It holds.')] },
    steps: [
      { beside: [unadmitted('review')] },
      ...under,
      ...goesOn(4),
      ...looked,
      { beside: [{ takes: 'node_attempts' }] },
      answers({ kind: 'retry', agentId: 'claude-code' }),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a review kept, and what its lead was to settle that couldn’t be: the person is asked, and it is read again as they try again',
    seed: 'opened',
    folders: MADE,
    turns: { lead: [works], reviewer: [finds(half), passes('It holds now.')] },
    steps: [
      { beside: [unadmitted('settle')] },
      ...under,
      ...goesOn(6),
      ...looked,
      { beside: [{ takes: 'node_attempts' }] },
      answers({ kind: 'retry', agentId: 'codex' }),
      ...goesOn(8),
      ...looked,
    ],
  },
]
