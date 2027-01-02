import type { Scenario } from '../src/index'
import { works } from './reviewing'
import { APART, reading } from './reviewsCut'
import { goesBy, type Step, usageTold } from './turns'

const projectId = '$books.id'
const coordinator = '$books.coordinatorThreadId'

/** A project of its own, of one repository. */
const folders = { books: {}, 'books/ledger': { git: 'committed', files: { 'one.ts': 'export {}\n' } } } as const
const opened: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'books' },
  { watch: [coordinator] },
]
const said = (body: string): Step => ({ call: 'Send', with: { threadId: coordinator, body, disposition: 'after_current' } })

type Input = Readonly<Record<string, unknown>>

const refused = { refused: true } as const

/** An automation's page: how it stands, and its runs. */
const page: Step = { call: 'GetAutomation', with: { automationId: '$all.automations.0.id' } }
const read: ReadonlyArray<Step> = [{ call: 'GetAutomations', with: { projectId }, keep: 'all' }, page]
const board: Step = { call: 'GetBoard', with: { projectId } }

/** Release notes at half past nine, which every scenario's morning comes to: nothing leaves this computer. */
const definition = {
  name: 'Release notes',
  prompt: 'Write release notes from what merged this week.',
  schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '09:30' },
  zone: 'Europe/London',
  lead: { agentId: 'codex', model: null },
  work: { kind: 'task', review: null, end: null },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}
const make = (more: Input = {}, on = true): Step =>
  ({ call: 'MakeAutomation', with: { projectId, definition: { ...definition, ...more }, on } }) as Step
const of = (call: string, more: Input = {}, step: Input = {}): Step =>
  ({ call, with: { automationId: '$all.automations.0.id', ...more }, ...step }) as Step
const runs = (more: Input = {}, step: Input = {}) => of('RunAutomationNow', more, step)

const minutes = (count: number): Step => ({ do: 'advance', ms: count * 60_000 })
/** Whatever came as the computer slept, it waits to settle first. */
const settles = minutes(2)
/** Its time comes, and the few minutes after it that are its own. */
const itsTime: ReadonlyArray<Step> = [minutes(45), settles]
/** Another day comes to the same time. */
const nextDay: ReadonlyArray<Step> = [minutes(24 * 60), settles]

const finishes = [
  { say: 'Reading what merged.' },
  { call: 'finish_step', input: { summary: 'Nothing merged this week.', built: 'Read the log.' } },
  { say: 'There was nothing to write.' },
] as const
/** A lead that goes on until it is stopped. */
const goesOn = [{ say: 'Reading what merged.' }, { steered: 'takes' }] as const

const agentOff = (agentId: string, off: boolean): Step => ({ call: 'SetAgentOff', with: { agentId, off } })
const allOff = ['codex', 'claude-code'].map((one) => agentOff(one, true))

const proposal = {
  name: 'Release notes',
  prompt: 'Write release notes from what merged this week.',
  when: { days: ['friday'], at: '17:00' },
  lead: { agent: 'codex' },
  ends_in: 'nothing',
}
const runsIt = { call: 'run_automation_now', input: { automation: 'Release notes' } } as const

/** What starts an automation, and its runs up to where its agent works: at its time, or as the person says. */
export const automationRuns: ReadonlyArray<Scenario> = [
  {
    name: 'an automation whose time comes, run once a day',
    seed: 'opened',
    folders,
    turns: { lead: [finishes, finishes] },
    steps: [...opened, make(), ...read, ...itsTime, page, board, minutes(30), settles, page, ...nextDay, goesBy, page],
  },
  {
    name: 'an automation run now, on or not yet, only as the person saw it and one at a time',
    seed: 'opened',
    folders,
    turns: { lead: [goesOn, finishes] },
    steps: [
      ...opened,
      make({}, false),
      ...read,
      runs({ revision: 2 }, refused),
      runs({ revision: 1 }, { during: true, command: 'run' }),
      runs({ revision: 1 }, { during: true, command: 'run' }),
      runs({}, { ...refused, during: true }),
      { ...page, during: true } as Step,
      { call: 'StopTask', with: { taskId: '$last.task' } },
      goesBy,
      page,
      runs({}),
      goesBy,
      page,
      of('DeleteAutomation'),
      runs({}, refused),
    ],
  },
  {
    name: 'a time that comes while every automation is paused, or this one, or that it no longer has',
    seed: 'opened',
    folders,
    turns: { lead: [finishes] },
    steps: [
      ...opened,
      make({ late: 'skip' }),
      ...read,
      { call: 'SetAutomationsPaused', with: { paused: true } },
      ...itsTime,
      page,
      { call: 'SetAutomationsPaused', with: { paused: false } },
      minutes(10),
      settles,
      page,
      // Its time changed to one just gone, at a minute to ten: it runs at the next.
      of('ChangeAutomation', { definition: { ...definition, schedule: { every: 'hour', minute: 40 } } }),
      minutes(10),
      settles,
      page,
      // Paused as its time comes, and turned on again after.
      of('PauseAutomation'),
      minutes(48),
      settles,
      page,
      of('TurnOnAutomation'),
      minutes(10),
      settles,
      page,
      minutes(40),
      settles,
      page,
    ],
  },
  {
    name: 'an automation whose runs no agent can take, which asks once, and runs again as the person says',
    seed: 'opened',
    folders,
    turns: { lead: [finishes] },
    steps: [
      ...opened,
      make(),
      ...read,
      ...allOff,
      runs({}, refused),
      ...itsTime,
      page,
      ...nextDay,
      page,
      ...nextDay,
      page,
      board,
      { call: 'AnswerQuestion', with: { attentionId: '$last.asked', answers: { next: { values: ['run'] } } }, refused: true },
      agentOff('codex', false),
      { call: 'AnswerQuestion', with: { attentionId: '$last.asked', answers: { next: { values: ['run'] } } } },
      goesBy,
      page,
      board,
    ],
  },
  {
    name: 'an automation whose runs were stopped three times in a row, which pauses itself',
    seed: 'opened',
    folders,
    turns: { lead: [goesOn, goesOn, goesOn] },
    steps: [
      ...opened,
      make(),
      ...read,
      ...[1, 2, 3].flatMap((): ReadonlyArray<Step> => [
        runs({}, { during: true }),
        { call: 'StopTask', with: { taskId: '$last.task' } },
        goesBy,
        page,
      ]),
      ...itsTime,
      page,
      of('TurnOnAutomation'),
      page,
      ...usageTold,
    ],
  },
  {
    name: 'an automation a coordinator runs now on the person’s word, or asks them to, only as they approved it',
    seed: 'opened',
    folders,
    // Its turn goes on beside the run it starts, whose task its lead takes meanwhile.
    compared: [
      'answers',
      'agents',
      ...['automations', 'automation_occurrences', 'attention_requests', 'record_events', 'tasks', 'thread_items'].map(
        (table) => `database › ${table}`,
      ),
    ],
    recordInAnyOrder: true,
    turns: {
      coordinator: [
        [{ call: 'propose_automation', input: proposal }, runsIt, { say: 'It waits for you.' }],
        [runsIt, { say: 'Started.' }],
        [{ call: 'pause_automation', input: { automation: 'Release notes' } }, runsIt, { say: 'It asks you.' }],
      ],
      lead: [finishes, finishes],
    },
    steps: [
      ...opened,
      said('Release notes every Friday, please.'),
      goesBy,
      ...read,
      { call: 'TurnOnAutomation', with: { automationId: '$all.automations.0.id', itemId: '$last.automation', revision: 1 } },
      said('Run them now.'),
      goesBy,
      goesBy,
      page,
      said('Pause them, but run them once more.'),
      goesBy,
      page,
      runs({ itemId: '$last.automation', revision: 1 }),
      goesBy,
      page,
    ],
  },
  {
    name: 'a run that worked its minutes, stopped, and the time that came meanwhile skipped',
    seed: 'opened',
    folders,
    leftAtWork: true,
    turns: { lead: [goesOn] },
    steps: [...opened, make(), ...read, runs({}, { during: true }), minutes(30), settles, page, minutes(20), settles, page, board],
  },
  {
    name: 'a run whose reviewer worked past its minutes: its review stops, not its task, which goes on without one',
    seed: 'opened',
    compared: APART,
    folders,
    turns: { lead: [works], reviewer: [reading] },
    steps: [
      ...opened,
      make({ work: { kind: 'task', review: { agentId: 'claude-code', model: null }, end: null }, minutes: 5 }),
      ...read,
      runs({}, { during: true }),
      ...Array.from({ length: 7 }, (): Step => ({ do: 'advance', ms: 60_000, during: true })),
      goesBy,
      page,
      board,
    ],
  },
]
