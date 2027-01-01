import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { coordinator, goesBy, opened, said, saidMeanwhile, type Step, works } from './turns'

const at = '2026-01-01T00:00:00.000Z'
const project = '$listed.projects.1.id'
const noted = `note_${'1'.repeat(32)}`

/** A note the person made, by an id the coordinator's script can name. */
const note: Put = {
  into: 'project_notes',
  row: { id: noted, project_id: project, body: 'No weekend releases.', created_by_actor_id: { lastOf: 'actors' }, created_at: at },
}

/** A plan's countdown ends, not so long after it as the computer sleeping through it, and what it started is under way. */
const counts: Step = { do: 'advance', ms: 30_000, during: true }

/** Said while a task's lead is at work. */
const during = (step: Step): Step => ({ ...step, during: true }) as Step

/** A look at something, in the person's checkout. */
const look = (at: string) =>
  ({
    call: 'start_task',
    input: { title: `Look at ${at}`, repositories: ['ledger'], lead: { agent: 'codex' }, works_in: 'local' },
  }) as const

/** A few seconds go by: what was said is a turn, that turn ends, and what it planned still counts down. */
const soon: Step = { do: 'advance', ms: 5_000, during: true }

/** A task drafted and planned, `more` as its plan says. */
const planned = (title: string, more: Readonly<Record<string, unknown>> = {}) =>
  [
    { call: 'draft_task', input: { title, repositories: ['ledger'] } },
    { call: 'propose_plan', input: { task: title.toLowerCase().replaceAll(' ', '-'), lead: { agent: 'codex' }, ...more } },
  ] as const

/** A task started at once. */
const quick = (title: string, more: { readonly refused?: true } = {}) =>
  ({ call: 'start_task', input: { title, repositories: ['ledger'], lead: { agent: 'codex' } }, ...more }) as const

/** What the coordinator does of its project with Althar's tools, each answer or refusal kept in its thread. */
export const coordinatorsTools: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that keeps and drops the project’s notes',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'keep_note', input: { note: '  Amounts are whole cents. ' } },
          { call: 'keep_note', input: { note: 'Amounts are whole cents.' } },
          { call: 'keep_note', input: { note: '   ' }, refused: true },
          { call: 'keep_note', input: { note: 'é'.repeat(301) }, refused: true },
          { call: 'keep_note', input: {}, refused: true },
          { call: 'drop_note', input: { id: noted } },
          { call: 'drop_note', input: { id: noted } },
          { call: 'drop_note', input: { id: 'note_gone' }, refused: true },
          { call: 'list_notes' },
          { say: 'Kept.' },
        ],
      ],
    },
    steps: [
      ...opened,
      { beside: [note] },
      said('Amounts are whole cents, and weekends are fine now.'),
      goesBy,
      { call: 'GetProjectNotes', with: { projectId: project } },
    ],
  },
  {
    name: 'a coordinator that reads its project, what can lead a task, and its own conversation',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'The ledger is in cents.' }],
        [
          { call: 'project_overview' },
          { call: 'list_presets' },
          { call: 'list_models' },
          { call: 'read_thread' },
          { call: 'read_thread', input: { coordinator: true, before: 2 } },
          { call: 'read_thread', input: { coordinator: true, task: 'no-such-task' } },
          { call: 'read_thread', input: { task: 'no-such-task' }, refused: true },
          { call: 'read_task_diff', input: { task: 'no-such-task' }, refused: true },
          // It has two repositories, and none is named.
          { call: 'set_run_command', input: { command: 'make' }, refused: true },
          { say: 'That is all of it.' },
        ],
      ],
    },
    steps: [...opened, said('What is the ledger in?'), goesBy, said('Read it all.'), goesBy],
  },
  {
    name: 'a coordinator that lists, finds and reads the project’s tasks',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'list_tasks' },
          { call: 'find_tasks', input: { text: 'amounts' } },
          { call: 'find_tasks', input: { text: 'nothing of the kind' } },
          { call: 'find_tasks', input: { text: '  ' }, refused: true },
          { call: 'read_task', input: { task: 'round-the-amounts' } },
          { call: 'read_task', input: { task: 'no-such-task' }, refused: true },
          { say: 'One drafted, and nothing planned.' },
        ],
      ],
    },
    steps: [
      ...opened,
      {
        call: 'CreateTask',
        with: { projectId: project, title: 'Round the amounts', description: 'To whole cents.', repositories: ['ledger'] },
      },
      { call: 'CreateTask', with: { projectId: project, title: 'Name the months', repositories: ['reports', 'ledger'] } },
      said('What is there to do?'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that drafts and plans a task, and plans it again',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'x'.repeat(61), repositories: ['ledger'] }, refused: true },
          { call: 'draft_task', input: { title: 'Round the amounts' }, refused: true },
          { call: 'draft_task', input: { title: 'Round the amounts', repositories: ['books'] }, refused: true },
          { call: 'draft_task', input: { title: 'Round the amounts', repositories: ['ledger'], toward: 'no/such' }, refused: true },
          { call: 'draft_task', input: { title: 'Round the amounts', repositories: ['ledger'], runs_on: 'Big Mac' }, refused: true },
          { call: 'draft_task', input: { title: 'Round the amounts', description: 'To whole cents.', repositories: ['ledger'] } },
          // Unsure the first worked, it asks again: the same task.
          { call: 'draft_task', input: { title: ' round the Amounts ', repositories: ['ledger'] } },
          { call: 'propose_plan', input: { task: 'no-such-task', lead: { agent: 'codex' } }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: {} }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { model: 'Nobody 9' } }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'nobody' } }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex', effort: 'no-such' } }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' }, runs_on: 'Big Mac' }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' }, toward: 'no/such' }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' }, preset: 'No such' }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex', reason: 'It knows sums.' } } },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex', reason: 'It knows sums.' } } },
          {
            call: 'propose_plan',
            input: {
              task: 'round-the-amounts',
              lead: { agent: 'codex' },
              review: { agent: 'claude-code' },
              works_in_why: ' Beside yours. ',
            },
          },
          { say: 'Planned.' },
        ],
        [
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'claude-code' } }, refused: true },
          { say: 'It has started.' },
        ],
      ],
      lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]],
    },
    steps: [...opened, said('Round the amounts, please.'), works, counts, during(said('Give it to another.')), works],
    leftAtWork: true,
  },
  {
    name: 'a task held as its coordinator drafts it, whose plan comes held',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'Round the amounts', repositories: ['ledger'] } },
          { say: 'Looking.' },
          { steered: 'takes' },
        ],
        [
          // What the person holds isn't started, by a call that takes no plan of it either.
          { call: 'start_task', input: { title: 'Round the amounts', repositories: ['ledger'], lead: { agent: 'codex' } }, refused: true },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' }, small_change: true } },
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'claude-code' }, small_change: true } },
          { say: 'Planned.' },
        ],
      ],
    },
    steps: [
      ...opened,
      said('Round the amounts, please.'),
      works,
      { call: 'WatchLive', until: 'round-the-amounts', keep: 'live', during: true },
      { call: 'HoldDraft', with: { threadId: coordinator, key: 'no-such' }, refused: true, during: true },
      { call: 'HoldDraft', with: { threadId: coordinator, key: '$live.0.drafts.0.key' }, during: true },
      saidMeanwhile('Go on.', 'interrupt_and_continue'),
      goesBy,
      goesBy,
    ],
  },
  {
    name: 'a draft held once the turn that made it is over, its plan counting down already',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'Round the amounts', repositories: ['ledger'] } },
          { say: 'Looking.' },
          { steered: 'takes' },
        ],
        [{ call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' } } }, { say: 'Planned.' }],
        [{ call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'claude-code' } } }, { say: 'Changed.' }],
      ],
    },
    steps: [
      ...opened,
      said('Round the amounts, please.'),
      works,
      { call: 'WatchLive', until: 'round-the-amounts', keep: 'live', during: true },
      saidMeanwhile('Go on.', 'interrupt_and_continue'),
      { do: 'advance', ms: 5_000 },
      { call: 'HoldDraft', with: { threadId: coordinator, key: '$live.0.drafts.0.key' } },
      { do: 'advance', ms: 30_000 },
      said('Give it to another.'),
      { do: 'advance', ms: 5_000 },
    ],
  },
  {
    name: 'a task discarded as its coordinator drafts it, which its draft says at once',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'Round the amounts', repositories: ['ledger'] } },
          { say: 'Looking.' },
          { steered: 'takes' },
        ],
        [{ call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' } }, refused: true }, { say: 'It is gone.' }],
      ],
    },
    steps: [
      ...opened,
      said('Round the amounts, please.'),
      works,
      { call: 'WatchLive', until: 'round-the-amounts', keep: 'live', during: true },
      { call: 'AbandonTask', with: { taskId: '$live.0.drafts.0.taskId' }, during: true },
      { call: 'WatchLive', until: '"discarded":true', during: true },
      saidMeanwhile('Go on.', 'interrupt_and_continue'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator whose draft has no plan as its turn ends, told of it once',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ call: 'draft_task', input: { title: 'Round the amounts', repositories: ['ledger'] } }, { say: 'Planned.' }],
        [{ say: 'It has no plan after all.' }],
        [{ say: 'Yes.' }],
      ],
    },
    steps: [...opened, said('Round the amounts, please.'), goesBy, goesBy, said('Is it there?'), goesBy, { do: 'advance', ms: 6 * 60_000 }],
  },
  {
    name: 'a coordinator that starts tasks it planned, but none the person holds or changed since',
    seed: 'opened',
    turns: {
      coordinator: [
        [...planned('Round the amounts'), { say: 'Planned.' }],
        [quick('Round the amounts', { refused: true }), ...planned('Name the months'), { say: 'It is held.' }],
        [quick('Name the months', { refused: true }), ...planned('Name the years'), quick('Name the years'), { say: 'It is theirs.' }],
      ],
      lead: [[{ say: 'Naming.' }, { steered: 'takes' }]],
    },
    steps: [
      ...opened,
      said('Round the amounts, please.'),
      soon,
      { call: 'HoldPlan', with: { planId: '$last.plan' } },
      said('Do it now.'),
      soon,
      {
        call: 'ChangePlan',
        with: { planId: '$last.plan', steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }] },
      },
      said('And the months.'),
      soon,
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that plans small changes from presets, which start at once as the preset has them',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          ...planned('Sketch the months', { small_change: true, preset: 'prototype', review: { agent: 'claude-code' } }),
          // With no such preset, it is as it was given, and waits the countdown.
          { call: 'draft_task', input: { title: 'Sketch the years', repositories: ['reports'] } },
          {
            call: 'propose_plan',
            input: { task: 'sketch-the-years', lead: { agent: 'codex' }, small_change: true, preset: 'protoype' },
            refused: true,
          },
          { say: 'On it.' },
        ],
      ],
      lead: [[{ say: 'Sketching.' }, { steered: 'takes' }]],
    },
    steps: [...opened, said('Sketch them.'), soon, { call: 'GetBoard', with: { projectId: project }, during: true }],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that starts a task at once, and never one for a review',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'start_task', input: { title: 'Say what a cent is', lead: { model: 'Nobody 9' } }, refused: true },
          { call: 'start_task', input: { title: 'Say what a cent is', lead: { agent: 'codex', reason: 'Quick.' } } },
          { call: 'start_task', input: { title: 'Say what a cent is', lead: { agent: 'codex', reason: 'Quick.' } } },
          { say: 'On it.' },
        ],
        [
          { call: 'start_task', input: { title: 'Look at it', lead: { agent: 'codex' } }, refused: true },
          { call: 'draft_task', input: { title: 'Look at it', repositories: ['ledger'] }, refused: true },
          { say: 'That is a review.' },
        ],
        [{ call: 'start_task', input: { title: 'Answer it', lead: { agent: 'codex' }, runs_on: 'any worker' } }, { say: 'It is held.' }],
      ],
      lead: [[{ say: 'A hundredth.' }, { steered: 'takes' }]],
    },
    steps: [
      ...opened,
      said('What is a cent?'),
      works,
      during(said('Please review #12.')),
      works,
      during(said('Answer the review comments on #12.')),
      works,
      { do: 'advance', ms: 5_000, during: true },
      { app: 'told', during: true },
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that starts work in the person’s checkout, over what is theirs: they are asked',
    seed: 'opened',
    turns: { coordinator: [[look('one'), { say: 'They are asked.' }]] },
    steps: [
      ...opened,
      { byHand: [{ write: '$listed.projects.1.repository/README.md', text: 'Mine.\n' }] },
      said('Look at it here.'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that starts work in the person’s checkout, one task at a time',
    seed: 'opened',
    turns: {
      coordinator: [
        [look('one'), { say: 'On it.' }],
        [
          look('two'),
          { call: 'draft_task', input: { title: 'Look at three', repositories: ['ledger'], works_in: 'local' } },
          { call: 'propose_plan', input: { task: 'look-at-three', lead: { agent: 'codex' } } },
          { call: 'propose_plan', input: { task: 'look-at-three', lead: { agent: 'codex' }, works_in: 'worktree' } },
          { say: 'They wait.' },
        ],
      ],
      lead: [[{ say: 'Looking.' }, { steered: 'takes' }]],
    },
    steps: [...opened, said('Look at it here.'), works, during(said('And these.')), works],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that plans tasks which wait for others, on workers there aren’t, and from a preset',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'One', repositories: ['ledger'] } },
          { call: 'draft_task', input: { title: 'Two', repositories: ['reports'], works_in: 'local' } },
          { call: 'draft_task', input: { title: 'Three', repositories: ['ledger'], runs_on: 'any free worker' } },
          { call: 'propose_plan', input: { task: 'two', lead: { agent: 'codex' }, waits_for: ['no-such-task'] }, refused: true },
          { call: 'propose_plan', input: { task: 'two', lead: { agent: 'codex' }, waits_for: ['one', 'two'] } },
          {
            call: 'propose_plan',
            input: {
              task: 'one',
              lead: { agent: 'codex' },
              review: { agent: 'claude-code' },
              waits_for: ['two', 'three'],
              preset: 'small change',
            },
          },
          { call: 'propose_plan', input: { task: 'three', lead: { agent: 'codex' } } },
          { call: 'propose_plan', input: { task: 'three', lead: { agent: 'codex' }, review: null } },
          { call: 'propose_plan', input: { task: 'three', lead: { agent: 'codex' }, runs_on: 'the workspace', waits_for: ['one'] } },
          { call: 'list_tasks' },
          { say: 'All planned.' },
        ],
      ],
    },
    steps: [...opened, said('Plan all three.'), goesBy, goesBy],
  },
  {
    name: 'a lead that starts tasks from its own, as many as it may, and plans no other’s',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'Name the months', repositories: ['reports'], runs_on: 'auto' } },
          { call: 'propose_plan', input: { task: 'name-the-months', lead: { agent: 'codex' } } },
          { call: 'start_task', input: { title: 'Split the ledger', lead: { agent: 'codex' } } },
          { say: 'On it.' },
          // Its copies are made fresh as its turn ends, which would have the branches its lead makes or not: it ends after.
          { steered: 'takes' },
        ],
        [{ say: 'They are named.' }],
      ],
      lead: [
        [
          { call: 'propose_plan', input: { task: 'name-the-months', lead: { agent: 'claude-code' } }, refused: true },
          { call: 'draft_task', input: { title: 'Name the years', repositories: ['reports'] } },
          { call: 'draft_task', input: { title: 'Name the years', repositories: ['reports'] } },
          { call: 'propose_plan', input: { task: 'name-the-years', lead: { agent: 'codex' } } },
          { call: 'start_task', input: { title: 'Name the weeks', repositories: ['reports'], lead: { agent: 'codex' }, runs_on: 'auto' } },
          { call: 'start_task', input: { title: 'Name the days', repositories: ['reports'], lead: { agent: 'codex' } } },
          // Unsure the first worked, it asks again: the plan it made stands, counting down or held.
          { call: 'start_task', input: { title: 'Name the days', repositories: ['reports'], lead: { agent: 'codex' } } },
          { call: 'start_task', input: { title: 'Name the weeks', repositories: ['reports'], lead: { agent: 'codex' }, runs_on: 'auto' } },
          { call: 'start_task', input: { title: 'Name the hours', repositories: ['reports'], lead: { agent: 'codex' } }, refused: true },
          { call: 'draft_task', input: { title: 'Name the hours', repositories: ['reports'] }, refused: true },
          { say: 'Three started.' },
          { steered: 'takes' },
        ],
        [{ say: 'Naming.' }, { steered: 'takes' }],
        [{ say: 'Naming.' }, { steered: 'takes' }],
      ],
    },
    steps: [
      ...opened,
      said('Split the ledger.'),
      works,
      saidMeanwhile('Go on.', 'interrupt_and_continue'),
      works,
      { call: 'GetBoard', with: { projectId: project }, during: true },
    ],
    leftAtWork: true,
  },
]
