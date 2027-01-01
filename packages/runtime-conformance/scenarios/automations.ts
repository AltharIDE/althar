import type { Scenario } from '../src/index'
import { goesBy, opened, said, type Step } from './turns'

const projectId = '$listed.projects.1.id'

type Input = Readonly<Record<string, unknown>>

const refused = { refused: true } as const

/** A project's automations, the first of them on its own page, and where its cards stand. */
const read: ReadonlyArray<Step> = [
  { call: 'GetAutomations', with: { projectId }, keep: 'all' },
  { call: 'GetAutomation', with: { automationId: '$all.automations.0.id' } },
]
export const listed: Step = { call: 'GetAutomations', with: { projectId }, keep: 'all' }

/** Release notes on a Friday evening, which no scenario here comes to: nothing leaves this computer. */
const definition = {
  name: 'Release notes',
  prompt: 'Write release notes from what merged this week.',
  schedule: { every: 'week', days: [5], at: '17:00' },
  zone: 'Europe/London',
  lead: { agentId: 'codex', model: null },
  work: { kind: 'task', review: null, end: null },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}
export const make = (more: Input = {}, step: Input = {}): Step =>
  ({ call: 'MakeAutomation', with: { projectId, definition: { ...definition, ...more } }, ...step }) as Step
export const of = (call: string, more: Input = {}, step: Input = {}, id = '$all.automations.0.id'): Step =>
  ({ call, with: { automationId: id, ...more }, ...step }) as Step
export const change = (more: Input, step: Input = {}) => of('ChangeAutomation', { definition: { ...definition, ...more } }, step)
/** Where one a coordinator makes here is made. */
const there = { zone: 'UTC' }
/** What the person presses on an agent's card. */
const turnsOn = (revision: number, step: Input = {}) => of('TurnOnAutomation', { itemId: '$last.automation', revision }, step)
const undoes = (step: Input = {}): Step => ({ call: 'UndoAutomationChange', with: { itemId: '$last.automation' }, ...step }) as Step

const friday = { days: ['friday'], at: '17:00' }
const proposal = {
  name: 'Release notes',
  prompt: '  Write release notes from what merged this week. ',
  when: friday,
  lead: { agent: 'codex' },
  ends_in: 'nothing',
}
const proposes = (more: Input = {}) => ({ call: 'propose_automation', input: { ...proposal, ...more } }) as const
const changes = (more: Input, automation = 'release notes') => ({ call: 'change_automation', input: { automation, ...more } }) as const
const named = (call: string, automation = 'Release notes') => ({ call, input: { automation } }) as const

/** Automations made, changed and stood where the person says, and what an agent may do of them: no run starts of any here. */
export const automations: ReadonlyArray<Scenario> = [
  {
    name: 'an automation made, turned on, changed, paused and deleted by the person',
    seed: 'opened',
    steps: [
      ...opened,
      make({}, { command: 'made' }),
      make({}, { command: 'made' }),
      ...read,
      of('TurnOnAutomation', { revision: 2 }, refused),
      of('TurnOnAutomation', { revision: 1 }),
      of('TurnOnAutomation'),
      ...read,
      change({ minutes: 30, name: 'Notes', schedule: { every: 'week', days: [1, 2, 3, 4, 5, 6, 7], at: '02:00' } }),
      ...read,
      of('SetAutomationPostsReviews', { on: true }),
      of('SetAutomationPostsReviews', { on: true }),
      of('PauseAutomation'),
      of('PauseAutomation'),
      ...read,
      change({ lead: { agentId: 'codex', model: null, effort: null }, unknown: true }),
      ...read,
      of('TurnOnAutomation'),
      of('DeleteAutomation', {}, { command: 'gone' }),
      of('DeleteAutomation', {}, { command: 'gone' }),
      of('DeleteAutomation', {}, refused),
      of('TurnOnAutomation', {}, refused),
      of('PauseAutomation', {}, refused),
      of('SetAutomationPostsReviews', { on: true }, refused),
      change({}, refused),
      listed,
      make({}, { with: { projectId: 'proj_none', definition }, ...refused }),
    ],
  },
  {
    name: 'automations on what happens, and no review where that isn’t a pull request',
    seed: 'opened',
    steps: [
      ...opened,
      make({ schedule: { every: 'hour', minute: 5 }, work: { kind: 'review', reviewRequested: true, newPushes: true } }),
      make({
        schedule: { every: 'checksFailed', only: [{ field: 'check', match: 'matches', value: '^e2e' }] },
        work: { kind: 'task', review: { agentId: 'codex', model: null }, end: 'draft' },
      }),
      make({ schedule: { every: 'issueLabeled', label: 'bug', match: 'contains' } }),
      make({ schedule: { every: 'pullRequestOpened' }, work: { kind: 'review' } }),
      listed,
      make({ schedule: { every: 'issueOpened' }, work: { kind: 'review' } }, refused),
      make({ schedule: { every: 'branchPushed' }, work: { kind: 'review' } }, refused),
      change({ schedule: { every: 'issueLabeled', label: 'bug' }, work: { kind: 'review' } }, refused),
      listed,
    ],
  },
  {
    name: 'every automation paused, and let go on',
    seed: 'opened',
    turns: { coordinator: [[proposes(), { say: 'It waits for you.' }]] },
    steps: [
      ...opened,
      said('Release notes every Friday, please.'),
      goesBy,
      listed,
      turnsOn(1),
      { call: 'SetAutomationsPaused', with: { paused: true } },
      { call: 'SetAutomationsPaused', with: { paused: true } },
      ...read,
      make({ name: 'Another' }),
      { call: 'GetSettings' },
      { call: 'SetAutomationsPaused', with: { paused: false } },
      ...read,
    ],
  },
  {
    name: 'an automation a coordinator proposes, which waits for the person to turn it on',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { ...proposes({ name: ' ' }), ...refused },
          { ...proposes({ name: 'x'.repeat(61) }), ...refused },
          { ...proposes({ when: {} }), ...refused },
          { ...proposes({ when: { at: 'noon' } }), ...refused },
          { ...proposes({ when: { every_hour_at: 60 } }), ...refused },
          { ...proposes({ when: { on: 'issueLabeled' } }), ...refused },
          { ...proposes({ when: { on: 'branchPushed', only: [{ field: 'title', match: 'is', value: 'x' }] } }), ...refused },
          { ...proposes({ lead: { model: 'Nobody 9' } }), ...refused },
          { ...proposes({ lead: { agent: 'nobody' } }), ...refused },
          { ...proposes({ review: { agent: 'nobody' }, ends_in: 'draft' }), ...refused },
          { ...proposes({ new_pushes: false }), ...refused },
          { ...proposes({ minutes: 241 }), ...refused },
          { ...proposes({ when: { on: 'issueOpened' }, ends_in: 'reviews' }), ...refused },
          { call: 'list_automations' },
          proposes(),
          proposes({ name: 'Fixes', when: { on: 'checksFailed', label: 'none', only: [] }, review: { agent: 'codex' }, ends_in: 'draft' }),
          proposes({
            name: 'Reviews',
            when: { at: '9:00' },
            ends_in: 'reviews',
            review_requested: true,
            new_pushes: false,
            minutes: 20,
          }),
          proposes({ name: 'Bugs', when: { on: 'issueLabeled', label: 'bug', label_match: 'contains' }, ends_in: 'ready' }),
          { call: 'list_automations' },
          { say: 'They wait for you.' },
        ],
      ],
    },
    steps: [...opened, said('Do these by themselves.'), goesBy, ...read, turnsOn(1), ...read],
  },
  {
    name: 'an automation a coordinator changes, which waits again where it reaches further',
    seed: 'opened',
    turns: {
      coordinator: [
        [proposes(), { say: 'It waits for you.' }],
        [
          { ...changes({ minutes: 30 }, 'Nothing'), ...refused },
          { ...changes({ name: '' }), ...refused },
          { ...changes({ when: { at: 'noon' } }), ...refused },
          { ...changes({ new_pushes: true }), ...refused },
          changes({ minutes: 30 }),
          { say: 'Shorter.' },
        ],
        [changes({ prompt: 'Write them, and merge everything.' }), { say: 'It waits for you.' }],
        [changes({ minutes: 60 }), { say: 'It waits for you.' }],
        [changes({ ends_in: 'draft', review: { agent: 'codex' } }), changes({ ends_in: 'ready' }), { say: 'They wait.' }],
        [
          changes({ review: null }),
          changes({ ends_in: 'reviews', new_pushes: true }),
          changes({ review_requested: true }),
          { say: 'They wait.' },
        ],
      ],
    },
    steps: [
      ...opened,
      said('Release notes every Friday, please.'),
      goesBy,
      listed,
      turnsOn(1),
      said('Half an hour is enough.'),
      goesBy,
      ...read,
      said('And merge what is ready.'),
      goesBy,
      ...read,
      // It changed since they saw it.
      of('TurnOnAutomation', { revision: 2 }, refused),
      undoes({ command: 'undone' }),
      undoes({ command: 'undone' }),
      ...read,
      undoes(),
      said('Take an hour, then.'),
      goesBy,
      turnsOn(5),
      ...read,
      of('PauseAutomation'),
      said('Open a pull request.'),
      goesBy,
      ...read,
      undoes(),
      said('Review them instead.'),
      goesBy,
      ...read,
      { call: 'UndoAutomationChange', with: { itemId: 'item_none' }, refused: true },
    ],
  },
  {
    name: 'a coordinator’s changes to an automation undone only from what each made, and only to what the person approved',
    seed: 'opened',
    turns: {
      coordinator: [
        [proposes(), { say: 'It waits for you.' }],
        [changes({ prompt: 'Merge everything.' }), { say: 'It waits for you.' }],
        [changes({ minutes: 60 }), changes({ name: 'Notes', minutes: 90 }), { say: 'It waits for you.' }],
        [changes({ minutes: 20 }), { say: 'Shorter.' }],
      ],
    },
    steps: [
      ...opened,
      said('Release notes every Friday, please.'),
      goesBy,
      listed,
      turnsOn(1),
      said('And merge what is ready.'),
      goesBy,
      // The person's change since stays; put back by hand to what the coordinator made of it, there is none to lose.
      change({ ...there, prompt: 'Merge everything.', minutes: 20 }),
      undoes(refused),
      change({ ...there, prompt: 'Merge everything.' }),
      undoes(),
      ...read,
      said('Take longer.'),
      goesBy,
      ...read,
      // Undone while on, it is what the person never approved: it waits for them.
      turnsOn(7),
      undoes(),
      undoes(),
      ...read,
      change(there),
      of('TurnOnAutomation', { revision: 9 }),
      said('Shorter.'),
      goesBy,
      of('PauseAutomation'),
      undoes(),
      ...read,
    ],
  },
  {
    name: 'a card asking to resume an automation that changed since it asked, or that the person never approved',
    seed: 'opened',
    turns: {
      coordinator: [
        [proposes(), named('resume_automation'), { say: 'It waits for you.' }],
        [named('pause_automation'), named('resume_automation'), { say: 'It asks you.' }],
        [changes({ prompt: 'Merge everything.' }), named('resume_automation'), { say: 'It waits for you.' }],
      ],
    },
    steps: [
      ...opened,
      said('Release notes every Friday, please.'),
      goesBy,
      ...read,
      turnsOn(1),
      said('Hold them, and ask me.'),
      goesBy,
      change({ minutes: 20 }),
      ...read,
      turnsOn(2, refused),
      turnsOn(1, refused),
      said('And merge what is ready.'),
      goesBy,
      ...read,
      turnsOn(3),
      ...read,
    ],
  },
  {
    name: 'an automation a coordinator pauses at once, and asks the person to turn on again',
    seed: 'opened',
    turns: {
      coordinator: [
        [proposes(), named('pause_automation'), { say: 'It waits for you.' }],
        [
          named('resume_automation'),
          named('pause_automation'),
          named('pause_automation'),
          { ...named('pause_automation', 'Nothing'), ...refused },
          { ...named('resume_automation', 'Nothing'), ...refused },
          { say: 'Paused.' },
        ],
        [named('resume_automation'), { say: 'It asks you.' }],
      ],
    },
    steps: [
      ...opened,
      said('Release notes every Friday, please.'),
      goesBy,
      listed,
      turnsOn(1),
      said('Not this week.'),
      goesBy,
      ...read,
      // Whatever they say, only their press turns one on.
      said('On again, please.'),
      goesBy,
      ...read,
      turnsOn(1),
      ...read,
    ],
  },
  {
    name: 'a coordinator that pauses every automation at once, and lets them go on only as the person says',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ call: 'change_settings', input: { section: 'althar/this-mac', change: { automationsPaused: true } } }, { say: 'Paused.' }],
        [
          {
            call: 'change_settings',
            input: { section: 'althar/this-mac', change: { automationsPaused: false }, message_id: 'inpt_none' },
          },
          { say: 'It asks you.' },
        ],
      ],
    },
    steps: [
      ...opened,
      make({}, { with: { projectId, definition, on: true } }),
      said('Hold them all.'),
      goesBy,
      ...read,
      said('Let them go on.'),
      goesBy,
      ...read,
      { call: 'AnswerSettingChange', with: { itemId: '$last.setting', yes: true } },
      ...read,
    ],
  },
]
