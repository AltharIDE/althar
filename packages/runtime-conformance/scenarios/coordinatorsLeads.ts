import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { cardSaid, coordinator, goesBy, opened, said, type Step, works } from './turns'

const project = '$listed.projects.1.id'

/** Said, or done, while an agent is at work. */
const during = (step: Step): Step => ({ ...step, during: true }) as Step

/** A plan's countdown ends, before Althar gives the coordinator the news of a draft with no plan, which comes a little later. */
const counts: Step = { do: 'advance', ms: 26_000, during: true }

/** A few seconds go by: what was said is a turn, and that turn ends. */
const soon: Step = { do: 'advance', ms: 5_000, during: true }

/** Said to the coordinator by a client on the socket, which gives none of the person's word. */
const bySocket = (body: string): Step => ({
  call: 'Send',
  with: { threadId: coordinator, body, disposition: 'after_current' },
  as: 'actor',
  during: true,
})

/** A task started at once. */
const quick = (title: string) => ({ call: 'start_task', input: { title, repositories: ['ledger'], lead: { agent: 'codex' } } }) as const

const drafted = (title: string) => ({ call: 'draft_task', input: { title, repositories: ['ledger'] } }) as const

/** A goal set on a task by a message of the turn, as read_turn named it. */
const goal = (task: string, objective: string, message: string, more: { readonly refused?: true } = {}) =>
  ({ call: 'set_goal', input: { task, objective, message }, ...more }) as const

/** A turn that goes on until the scenario ends. */
const atWork = [{ say: 'Looking.' }, { steered: 'takes' }] as const

const artifact = (title: string, more: Readonly<Record<string, unknown>> = {}) =>
  ({
    call: 'start_artifact',
    input: { title, request: 'Draw the statuses.', lead: { agent: 'codex', reason: 'A sketch.' }, ...more },
  }) as const

/** The coordinator started on codex, the one agent there is. */
const turned = (agentId: 'claude-code' | 'codex', off: boolean): Step => ({ call: 'SetAgentOff', with: { agentId, off } })

/** The agent of the session made last, so one that isn't there can't start it again. */
const leadsAgent = (agentId: string): Step => ({ beside: [{ last: 'provider_sessions', set: { agent_id: agentId } }] })

/** What a task's lead waits on the person for, in place of what stopped it. */
const question: Step = {
  beside: [
    { last: 'attention_requests', set: { payload: { step: 'implement', why: 'waiting_on_person', detail: 'Cents, or whole?', round: 0 } } },
  ],
}

/** The same, asked by a lead that goes on working. */
const asks: Put = {
  into: 'attention_requests',
  row: {
    id: `attn_${'1'.repeat(32)}`,
    project_id: project,
    task_id: { lastOf: 'tasks' },
    kind: 'stuck',
    state: 'open',
    payload: { step: 'implement', why: 'waiting_on_person', detail: 'Cents, or whole?', round: 0 },
    created_at: '2026-01-01T00:00:00.000Z',
  },
}

/** The store lets no run be made, as where Althar stops as a plan is accepted; or no plan be accepted. */
const noRun: Step = { beside: [{ refuses: 'INSERT', of: 'runs' }] }
const runsAgain: Step = { beside: [{ takes: 'runs' }] }
const noStart: Step = { beside: [{ refuses: 'UPDATE', of: 'task_plans' }] }
const startsAgain: Step = { beside: [{ takes: 'task_plans' }] }
const noPicture: Step = { beside: [{ refuses: 'INSERT', of: 'thread_items', when: "NEW.kind = 'artifact'" }] }
const pictureAgain: Step = { beside: [{ takes: 'thread_items' }], during: true }

const failed = { refused: true } as const

/** What the coordinator, or a lead, does of a task's lead with the window's buttons, and the goals and artifacts they start. */
export const coordinatorsLeads: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that sets the goal a message asks for on one task, the person’s or a socket’s, and no other',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'read_turn' },
          drafted('Round the amounts'),
          goal('round-the-amounts', 'Every amount is whole', 'input_elsewhere', { refused: true }),
          goal('no-such-task', 'Every amount is whole', '$read_turn.messages.0', { refused: true }),
          goal('round-the-amounts', ' ', '$read_turn.messages.0', { refused: true }),
          goal('round-the-amounts', ' Every amount is whole ', '$read_turn.messages.0'),
          goal('round-the-amounts', 'Every amount is whole', '$read_turn.messages.0'),
          goal('round-the-amounts', 'Every amount is whole, and signed', '$read_turn.messages.0'),
          goal('page-on-failure', 'Every failure pages', '$read_turn.messages.0', { refused: true }),
          { call: 'propose_plan', input: { task: 'round-the-amounts', lead: { agent: 'codex' } } },
          { say: 'It waits for its plan.' },
        ],
        [
          drafted('Name the months'),
          goal('name-the-months', 'Every month is named', '$read_turn.messages.0', { refused: true }),
          { call: 'read_turn' },
          goal('name-the-months', 'Every month is named', '$read_turn.socketMessages.0'),
          { call: 'propose_plan', input: { task: 'name-the-months', lead: { agent: 'codex' } } },
          { say: 'It waits for its plan too.' },
        ],
      ],
      lead: [atWork],
    },
    steps: [...opened, said('Set a goal: every amount is whole.'), works, counts, bySocket('Every month is to be named.'), soon],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that passes messages on to a task’s lead, has it compact, and gives the task another title',
    seed: 'opened',
    // The lead starts as the coordinator ends its turn; the other task is drafted first, as a lead already at work is told of it.
    recordInAnyOrder: true,
    turns: {
      coordinator: [
        [drafted('Name the months'), quick('Split the ledger'), { say: 'On it.' }],
        [
          { call: 'message_lead', input: { task: 'no-such-task', message: 'By month.' }, refused: true },
          { call: 'message_lead', input: { task: 'split-the-ledger', message: 'By month.' } },
          { call: 'message_lead', input: { task: 'split-the-ledger', message: 'By year.', now: true } },
          { call: 'message_lead', input: { task: 'name-the-months', message: 'In full.' } },
          { call: 'rename_task', input: { task_id: 'split-the-ledger', title: '  ' }, refused: true },
          { call: 'rename_task', input: { task_id: 'split-the-ledger', title: 'é'.repeat(61) }, refused: true },
          { call: 'rename_task', input: { task_id: 'split-the-ledger', title: ' Split the ledger by year ' } },
          { call: 'rename_task', input: { task_id: 'split-the-ledger', title: 'Split the ledger by year' } },
          { call: 'compact_lead', input: { task: 'split-the-ledger', why: ' It is long. ' } },
          { call: 'compact_lead', input: { task: 'name-the-months' }, refused: true },
          { call: 'try_again', input: { task: 'split-the-ledger' } },
          { call: 'try_again', input: { task: 'name-the-months' } },
          { say: 'Passed on.' },
        ],
      ],
      lead: [[{ say: 'Splitting.' }, { steered: 'takes' }, { say: 'By year, then.' }, { steered: 'takes' }]],
    },
    steps: [...opened, said('Split the ledger.'), works, during(said('By month. No, by year.')), works],
    leftAtWork: true,
  },
  {
    name: 'a lead that passes a message on to another task’s, signed with its own, and has its own context compacted',
    seed: 'opened',
    turns: {
      coordinator: [
        [quick('Split the ledger'), { say: 'On it.' }],
        [quick('Name the months'), { say: 'On it too.' }],
      ],
      lead: [
        atWork,
        [
          { call: 'message_lead', input: { task: 'name-the-months', message: 'To myself.' }, refused: true },
          { call: 'message_lead', input: { task: 'split-the-ledger', message: 'The months are named.' } },
          { call: 'compact_lead', input: { task: 'name-the-months', why: 'Long.' } },
          { call: 'compact_lead', input: { task: 'split-the-ledger' } },
          { say: 'Told.' },
          { steered: 'takes' },
        ],
      ],
    },
    steps: [...opened, said('Split the ledger.'), works, during(said('Name the months.')), works],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that passes on what a lead waits on the person for: theirs only in a turn they started, and said to be so',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'I am here.' }],
        [
          { call: 'message_lead', input: { task: 'round-the-amounts', message: 'Whole.', answers_question: true } },
          { say: 'It is theirs to answer.' },
        ],
        [
          { call: 'message_lead', input: { task: 'round-the-amounts', message: 'Whole.' } },
          { call: 'message_lead', input: { task: 'round-the-amounts', message: 'Whole, they say.', answers_question: true } },
          { say: 'Answered.' },
        ],
      ],
      lead: [atWork],
    },
    steps: [
      ...opened,
      said('Are you there?'),
      goesBy,
      { online: false },
      {
        call: 'StartTask',
        with: {
          projectId: project,
          title: 'Round the amounts',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          repositories: ['ledger'],
        },
      },
      turned('claude-code', true),
      turned('codex', true),
      { online: true },
      question,
      turned('claude-code', false),
      turned('codex', false),
      { ...bySocket('Whole, I say.'), during: undefined } as Step,
      goesBy,
      said('Whole.'),
      works,
      // What the coordinator passed on is its lead's once nothing more is said for a moment.
      soon,
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that passes a message on to a lead at work which also waits on the person, told what is still open',
    seed: 'opened',
    turns: {
      coordinator: [
        [quick('Round the amounts'), { say: 'On it.' }],
        [
          { call: 'message_lead', input: { task: 'round-the-amounts', message: 'Whole.', answers_question: true } },
          { say: 'It is theirs to answer.' },
        ],
        [{ call: 'message_lead', input: { task: 'round-the-amounts', message: 'The books are open.' } }, { say: 'Passed on.' }],
      ],
      lead: [atWork],
    },
    steps: [
      ...opened,
      said('Round the amounts.'),
      works,
      { beside: [asks], during: true },
      bySocket('Whole, I say.'),
      soon,
      during(said('The books are open.')),
      soon,
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that tries a lead’s failed turn again: what the person said in it goes only on their own message',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'try_again', input: { task: 'round-to-the-cent' }, refused: true },
          { call: 'try_again', input: { task: 'page-on-failure' } },
          { say: 'It waits for them.' },
        ],
        [
          { call: 'try_again', input: { task: 'round-to-the-cent', why: 'the person asked' } },
          { call: 'try_again', input: { task: 'round-to-the-cent' } },
          { say: 'Again.' },
        ],
      ],
      lead: [[{ say: 'Rounding.' }], [{ fail: 'service' }], [{ say: 'In cents, then.' }]],
    },
    steps: [
      ...opened,
      ...cardSaid,
      { call: 'StartSession', with: { threadId: '$board.tasks.0.threadId', agentId: 'claude-code' } },
      goesBy,
      { call: 'Send', with: { threadId: '$board.tasks.0.threadId', body: 'In cents.', disposition: 'after_current' } },
      goesBy,
      { ...bySocket('Again.'), during: undefined } as Step,
      goesBy,
      said('Again.'),
      goesBy,
      goesBy,
    ],
    // The lead's words and the coordinator's come in either order, side by side: the messages alone are compared.
    compared: ['database › user_inputs'],
  },
  {
    name: 'a coordinator that tries again only what failed, and tells a lead that can’t start: its message waits, said once',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'I am here.' }],
        [{ call: 'try_again', input: { task: 'round-to-the-cent' } }, { say: 'You stopped it.' }],
        [{ call: 'message_lead', input: { task: 'round-to-the-cent', message: 'In whole cents.' } }, { say: 'It waits.' }],
        [{ call: 'try_again', input: { task: 'round-to-the-cent' } }, { say: 'It goes on.' }],
      ],
      lead: [[{ say: 'Rounding.' }], [{ say: 'In whole cents, then.' }]],
    },
    steps: [
      ...opened,
      ...cardSaid,
      said('Are you there?'),
      goesBy,
      { call: 'StartSession', with: { threadId: '$board.tasks.0.threadId', agentId: 'claude-code' } },
      goesBy,
      { call: 'StopSession', with: { threadId: '$board.tasks.0.threadId' } },
      said('Try it again.'),
      goesBy,
      leadsAgent('no-such-agent'),
      said('Tell it: in whole cents.'),
      goesBy,
      { call: 'StartSession', with: { threadId: '$board.tasks.0.threadId', agentId: 'no-such-agent' }, refused: true },
      leadsAgent('claude-code'),
      said('Now try.'),
      goesBy,
      goesBy,
    ],
    // The lead's card is worked out at its turn's end on one side and at its stop on the other: what is kept and told is compared.
    compared: ['agents', 'database'],
  },
  {
    name: 'a coordinator that starts an artifact, once, which its chat draws',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { ...artifact('  '), refused: true },
          { ...artifact('Checkout statuses', { lead: { model: 'Nobody 9' } }), refused: true },
          artifact(' Checkout statuses '),
          artifact('Checkout statuses'),
          artifact('checkout Statuses', { request: 'Draw them again.' }),
          { say: 'It draws them.' },
        ],
        [{ ...artifact('Months'), refused: true }, { say: 'That is a review.' }],
      ],
      lead: [atWork],
    },
    steps: [
      ...opened,
      said('Draw the checkout statuses.'),
      works,
      during(said('Please review #12.')),
      works,
      { call: 'GetBoard', with: { projectId: project }, during: true },
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator that starts an artifact again once the person has discarded it: it stays gone',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ ...artifact('Checkout statuses'), ...failed }, { say: 'It failed.' }],
        [artifact('Checkout statuses'), { ...artifact('Checkout statuses', { request: 'Draw them now.' }) }, { say: 'It is gone.' }],
      ],
    },
    steps: [
      ...opened,
      noRun,
      said('Draw the checkout statuses.'),
      goesBy,
      { call: 'AbandonTask', with: { taskId: '$last.task' } },
      runsAgain,
      // Its folders are cleaned up by then, and none is made again for it.
      goesBy,
      said('Draw them after all.'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that tunes the built-in presets as the person’s own, and takes one back',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'list_presets' },
          { call: 'tune_preset', input: { preset: 'no such' }, refused: true },
          { call: 'tune_preset', input: { preset: 'change', lead: { model: 'Nobody 9' } }, refused: true },
          {
            call: 'tune_preset',
            input: { preset: ' Change ', lead: { agent: 'codex' }, review: { agent: 'claude-code' }, brief: ' Keep it small. ' },
          },
          { call: 'tune_preset', input: { preset: 'change', review: null } },
          { call: 'tune_preset', input: { preset: 'change', brief: null } },
          { call: 'tune_preset', input: { preset: 'prototype' } },
          { call: 'list_presets' },
          { call: 'tune_preset', input: { preset: 'change', reset: true, brief: 'Not this.' } },
          { say: 'Tuned.' },
        ],
      ],
    },
    steps: [...opened, said('Tune my presets.'), goesBy, { call: 'ListPresets', with: { projectId: project } }],
  },
  {
    name: 'a coordinator whose start_task was cut off before its lead was on it: the same call starts it, and other words do',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ ...quick('Round the amounts'), ...failed }, { say: 'It failed.' }],
        [{ ...quick('Name the months'), ...failed }, { ...quick('Split the ledger'), ...failed }, { say: 'These too.' }],
        [
          quick('Round the amounts'),
          { call: 'start_task', input: { title: 'Name the months', description: 'In full.', lead: { agent: 'codex' } } },
          { call: 'propose_plan', input: { task: 'split-the-ledger', lead: { agent: 'codex' }, small_change: true } },
          { say: 'Started.' },
        ],
      ],
      lead: [atWork, atWork, atWork],
    },
    steps: [
      ...opened,
      noRun,
      said('Round the amounts.'),
      goesBy,
      runsAgain,
      noStart,
      said('Name the months, and split the ledger.'),
      goesBy,
      startsAgain,
      { call: 'GetBoard', with: { projectId: project } },
      said('Again.'),
      works,
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator whose start_task was cut off, and whose plan the person then held or changed: it stays theirs to start',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ ...quick('Round the amounts'), ...failed }, { say: 'It failed.' }],
        [
          quick('Round the amounts'),
          { call: 'start_task', input: { title: 'Round the amounts', description: 'Whole.', lead: { agent: 'codex' } }, refused: true },
          { ...quick('Name the months'), ...failed },
          { say: 'It is held.' },
        ],
        [
          quick('Name the months'),
          { call: 'propose_plan', input: { task: 'name-the-months', lead: { agent: 'codex' } } },
          { say: 'Held too.' },
        ],
      ],
    },
    steps: [
      ...opened,
      noRun,
      said('Round the amounts.'),
      goesBy,
      { call: 'HoldPlan', with: { planId: '$last.plan' } },
      { call: 'HoldPlan', with: { planId: '$last.plan' } },
      said('Again, and name the months.'),
      goesBy,
      {
        call: 'ChangePlan',
        with: { planId: '$last.plan', steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }] },
      },
      runsAgain,
      said('And again.'),
      goesBy,
      { call: 'GetBoard', with: { projectId: project } },
    ],
  },
  {
    name: 'a coordinator whose artifacts were cut off before they were drawn: the same call draws one, and leaves one the person held',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ ...artifact('Checkout statuses'), ...failed }, { say: 'It failed.' }],
        [{ ...artifact('Months'), ...failed }, { say: 'It failed too.' }],
        [artifact('Checkout statuses'), artifact('Months'), { say: 'It draws one.' }],
      ],
      lead: [atWork],
    },
    steps: [
      ...opened,
      noRun,
      said('Draw the checkout statuses.'),
      goesBy,
      said('Draw the months.'),
      goesBy,
      { call: 'HoldPlan', with: { planId: '$last.plan' } },
      runsAgain,
      said('Again.'),
      works,
    ],
    leftAtWork: true,
  },
  {
    name: 'a coordinator cut off once its artifact had started, before its thread showed it: the same call shows it, once',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ ...artifact('Checkout statuses'), ...failed }, { say: 'It failed.' }],
        [artifact('Checkout statuses'), artifact('Checkout statuses'), { say: 'It is being drawn.' }],
      ],
      lead: [atWork],
    },
    steps: [...opened, noPicture, said('Draw the checkout statuses.'), works, pictureAgain, during(said('Again.')), works],
    leftAtWork: true,
  },
]
