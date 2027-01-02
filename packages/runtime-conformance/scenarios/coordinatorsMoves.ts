import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { at, atWork as open, commits, folders, merged, models, ran, reached, started as pushed } from './pushes'
import { cardSaid, coordinator, goesBy, opened, said, type Step, works } from './turns'

const project = '$listed.projects.1.id'
const worktree = '$worktrees/api/retry-checkout/api'

/** Said, or done, while an agent is at work. */
const during = (step: Step): Step => ({ ...step, during: true }) as Step

/** A few seconds go by: what was said is a turn, and that turn ends. */
const soon: Step = { do: 'advance', ms: 5_000, during: true }

/** A task the person starts, its lead at work beside nobody else. */
const started = (title: string): Step => ({
  call: 'StartTask',
  with: {
    projectId: project,
    title,
    steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
    repositories: ['ledger'],
  },
  during: true,
})

/** Said by a client on the socket, which gives none of the person's word. */
const bySocket = (body: string, threadId = coordinator): Step => ({
  call: 'Send',
  with: { threadId, body, disposition: 'after_current' },
  as: 'actor',
})

const refused = { refused: true } as const

/** A task planned, which counts down to its start. */
const planned = (title: string, slug: string) =>
  [
    { call: 'draft_task', input: { title, repositories: ['ledger'] } },
    { call: 'propose_plan', input: { task: slug, lead: { agent: 'codex' } } },
  ] as const

type Input = Readonly<Record<string, unknown>>
const task = (call: string, slug: string, more: Input = {}) => ({ call, input: { task: slug, ...more } }) as const
const settle = (slug: string, how: 'done' | 'keep' | 'discard', more: Input = {}) => task('settle_task', slug, { how, ...more })

/** A turn that goes on until the scenario ends. */
const reading = [{ say: 'Looking.' }, { steered: 'takes' }] as const

/** The task's lead waits on the person for its step, as `payload` says. */
const stuck = (of: string, payload: Input, taskId: Put['row'][string] = '$task.id'): Put => ({
  into: 'attention_requests',
  row: {
    id: `attn_${of.repeat(32)}`,
    project_id: '$project.id',
    task_id: taskId,
    kind: 'stuck',
    state: 'open',
    payload: { step: 'implement', why: 'failed', detail: null, agentId: 'codex', round: 0, open: 0, ...payload },
    created_at: at,
  },
})

/** The coordinator's card in its chat, asking the person to move a task. */
export const card = (of: string, sequence: number, move: string, more: Input = {}, made = at): Put => ({
  into: 'thread_items',
  row: {
    id: `item_${of.repeat(32)}`,
    project_id: '$project.id',
    thread_id: '$project.coordinatorThreadId',
    sequence,
    kind: 'task_ask',
    content: {
      taskId: '$task.id',
      threadId: '$task.threadId',
      slug: 'retry-checkout',
      title: 'Retry checkout',
      move,
      why: null,
      state: 'open',
      said: null,
      ...more,
    },
    created_at: made,
  },
})
/** One to restart a task, in the chat of the project every scenario opens. */
const listedCard = (of: string, sequence: number, made: string): Put => {
  const put = card(of, sequence, 'restart', {}, made)
  return { ...put, row: { ...put.row, project_id: project, thread_id: coordinator } }
}
export const yes = (of: string, more: Input = {}): Step =>
  ({ call: 'AnswerTaskAsk', with: { itemId: `item_${of.repeat(32)}`, yes: true }, ...more }) as Step

/** Said to the coordinator of the project a scenario opened itself. */
const saidThere = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$project.coordinatorThreadId', body, disposition: 'after_current' },
})

/** The task's branch has work to merge, and main follows the one it was cloned from. */
const built: ReadonlyArray<Step> = [
  { byHand: [...pushed, reached] },
  {
    byHand: [
      { git: ['fetch', '-q', '$made.kestrel', 'main:refs/remotes/origin/main'], at: '$made.api' },
      { git: ['branch', '-q', '--set-upstream-to=origin/main', 'main'], at: '$made.api' },
      ...commits('a.txt', 'one'),
    ],
  },
  { commitAt: worktree, keep: 'one' },
]

const accept = (more: Input = {}) => task('accept_task', 'retry-checkout', more)
const push = (more: Input = {}) => task('push_accepted_task', 'retry-checkout', more)

/** What the person last said is kept as an errand, to accept the task later, which was paused since. */
const paused: Step = {
  beside: [
    {
      into: 'errands',
      row: {
        id: `errand_${'5'.repeat(32)}`,
        project_id: '$project.id',
        thread_id: '$project.coordinatorThreadId',
        message_id: { lastOf: 'user_inputs' },
        words: 'Accept it once its checks pass.',
        state: 'paused',
        reason: 'Its review found something new.',
        created_at: at,
        news_at: at,
      },
    },
    {
      into: 'errand_steps',
      row: {
        errand_id: `errand_${'5'.repeat(32)}`,
        project_id: '$project.id',
        step_key: 'accept',
        position: 1,
        tool: 'accept_task',
        task_id: '$task.id',
        target: 'retry-checkout',
        request: { head: 'main' },
        waits: [{ kind: 'checks', target: 'retry-checkout' }],
        state: 'waiting',
      },
    },
  ],
}

/**
 * What was answered, done and said. How often a card is written between two moves a moment apart is a matter of time, on either
 * runtime.
 */
const done = [
  'answers',
  'agents',
  ...['attention_requests', 'record_events', 'task_plans', 'tasks', 'thread_items', 'user_inputs'].map((table) => `database › ${table}`),
]

/** What the coordinator, a lead, or the person from the coordinator's card, does to a task as a whole. */
export const coordinatorsMoves: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that holds, discards and reopens tasks it planned, and settles others, each once and saying why',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          ...planned('Name the months', 'name-the-months'),
          { ...task('hold_task', 'no-such-task'), ...refused },
          task('hold_task', 'name-the-months', { why: ' The person asked. ' }),
          task('hold_task', 'name-the-months'),
          task('stop_task', 'name-the-months', { why: 'Nothing runs.' }),
          task('stop_task', 'name-the-months', { turn: true }),
          settle('name-the-months', 'done'),
          settle('name-the-months', 'keep'),
          settle('name-the-months', 'discard', { why: '.' }),
          settle('name-the-months', 'discard'),
          settle('name-the-months', 'done'),
          task('hold_task', 'name-the-months'),
          task('restart_task', 'name-the-months'),
          { ...settle('', 'done'), ...refused },
          { say: 'It is open again.' },
        ],
        [
          settle('round-to-the-cent', 'keep', { why: 'later' }),
          settle('round-to-the-cent', 'keep'),
          settle('round-to-the-cent', 'done'),
          settle('page-on-failure', 'done'),
          task('restart_task', 'page-on-failure'),
          task('stop_task', 'page-on-failure', { why: 'It is over.' }),
          { ...task('stop_task', 'page-on-failure', { into: 'page-on-failure' }), ...refused },
          { say: 'Settled.' },
        ],
      ],
    },
    steps: [
      ...opened,
      ...cardSaid,
      said('Name the months, but not yet.'),
      goesBy,
      bySocket('Settle the others.'),
      goesBy,
      { call: 'GetBoard', with: { projectId: project } },
    ],
    compared: done,
  },
  {
    name: 'a coordinator that has a task wait for others, and stop waiting: its plan starts once it waits for none',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          ...planned('Name the months', 'name-the-months'),
          { call: 'draft_task', input: { title: 'Split the ledger', repositories: ['ledger'] } },
          { ...task('wait_for_tasks', 'name-the-months'), ...refused },
          { ...task('wait_for_tasks', 'name-the-months', { on: ['no-such-task'] }), ...refused },
          task('wait_for_tasks', 'name-the-months', { on: ['split-the-ledger', 'name-the-months'], why: 'It reads its months.' }),
          task('wait_for_tasks', 'name-the-months', { on: ['split-the-ledger'], stop: ['page-on-failure'] }),
          task('wait_for_tasks', 'split-the-ledger', { on: ['name-the-months'] }),
          { say: 'It waits.' },
        ],
        [task('wait_for_tasks', 'name-the-months', { stop: ['split-the-ledger'], why: 'the person asked.' }), { say: 'It goes on.' }],
      ],
      lead: [reading],
    },
    steps: [
      ...opened,
      said('Name the months after the ledger is split.'),
      goesBy,
      { call: 'StopWaiting', with: { taskId: '$last.task', on: 'task_gone' } },
      said('Never mind the split.'),
      works,
      works,
    ],
    leftAtWork: true,
  },
  {
    name: 'a task the person has stop waiting for another',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          ...planned('Split the ledger', 'split-the-ledger'),
          task('hold_task', 'split-the-ledger'),
          ...planned('Name the months', 'name-the-months'),
          task('hold_task', 'name-the-months'),
          task('wait_for_tasks', 'name-the-months', { on: ['split-the-ledger'] }),
          { say: 'It waits.' },
        ],
      ],
    },
    steps: [
      ...opened,
      { call: 'GetBoard', with: { projectId: project }, keep: 'before' },
      said('Name the months after the ledger is split.'),
      goesBy,
      { call: 'GetBoard', with: { projectId: project }, keep: 'board' },
      { call: 'StopWaiting', with: { taskId: '$board.tasks.0.taskId', on: '$board.tasks.1.taskId' }, command: 'stop' },
      { call: 'StopWaiting', with: { taskId: '$board.tasks.0.taskId', on: '$board.tasks.1.taskId' }, command: 'stop' },
      { call: 'StopWaiting', with: { taskId: '$board.tasks.1.taskId', on: '$board.tasks.0.taskId' }, as: 'actor' },
      { call: 'StopWaiting', with: { taskId: 'task_gone', on: '$board.tasks.0.taskId' } },
      { call: 'GetBoard', with: { projectId: project } },
    ],
  },
  {
    name: 'a coordinator that stops a lead’s turn, once, and holds and marks done nothing that is at work',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'I am here.' }],
        [
          task('hold_task', 'round-the-amounts'),
          task('restart_task', 'round-the-amounts'),
          settle('round-the-amounts', 'done'),
          task('move_to_front', 'round-the-amounts'),
          task('start_anyway', 'round-the-amounts'),
          { ...task('stop_following', 'round-the-amounts', { pull_request: '#12' }), ...refused },
          task('stop_task', 'round-the-amounts', { turn: true, why: 'the person asked' }),
          { say: 'It waits.' },
        ],
        [task('stop_task', 'round-the-amounts', { turn: true }), { say: 'It waits already.' }],
      ],
      lead: [[{ say: 'Rounding.' }, { steered: 'takes' }]],
    },
    steps: [
      ...opened,
      said('Are you there?'),
      goesBy,
      started('Round the amounts'),
      works,
      during(said('Leave it for now.')),
      works,
      during(said('Stop it, please.')),
      works,
    ],
    leftAtWork: true,
    compared: done,
    recordInAnyOrder: true,
  },
  {
    name: 'a coordinator that stops a task at work, whole, has nothing more to stop, and carries it on',
    seed: 'opened',
    turns: {
      coordinator: [
        [{ say: 'I am here.' }],
        [task('stop_task', 'round-the-amounts', { why: 'the person asked' }), { say: 'It is stopped.' }],
        [task('stop_task', 'round-the-amounts'), { say: 'It was already.' }],
        [task('restart_task', 'round-the-amounts', { why: 'the person asked' }), { say: 'It goes on.' }],
      ],
      lead: [
        [{ say: 'Rounding.' }, { steered: 'takes' }],
        [{ say: 'Rounding on.' }, { steered: 'takes' }],
      ],
    },
    steps: [
      ...opened,
      said('Are you there?'),
      goesBy,
      started('Round the amounts'),
      works,
      during(said('Stop it.')),
      works,
      goesBy,
      { call: 'GetBoard', with: { projectId: project } },
      said('Stop it, please.'),
      goesBy,
      said('Carry it on.'),
      works,
      soon,
    ],
    leftAtWork: true,
    compared: done,
    recordInAnyOrder: true,
  },
  {
    name: 'a lead that stops, holds and restarts nothing of its own, holds another’s plan, and discards its own as its turn ends',
    seed: 'opened',
    turns: {
      coordinator: [[...planned('Name the months', 'name-the-months'), { say: 'On it.' }]],
      lead: [
        [
          { ...task('stop_task', 'round-the-amounts'), ...refused },
          { ...task('stop_task', 'round-the-amounts', { turn: true }), ...refused },
          { ...task('hold_task', 'round-the-amounts'), ...refused },
          { ...task('restart_task', 'round-the-amounts'), ...refused },
          task('hold_task', 'name-the-months', { why: 'I change what it reads.' }),
          { call: 'settle_task', input: { how: 'done' } },
          { call: 'settle_task', input: { how: 'discard', why: 'the person asked' } },
          { say: 'It is discarded.' },
        ],
      ],
    },
    steps: [
      ...opened,
      said('Name the months.'),
      soon,
      started('Round the amounts'),
      goesBy,
      { call: 'GetBoard', with: { projectId: project } },
    ],
    compared: done,
    recordInAnyOrder: true,
  },
  {
    name: 'a review’s lead that settles only its own review',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'start_task', input: { title: 'Round the amounts', repositories: ['ledger'], lead: { agent: 'codex' } } },
          { say: 'On it.' },
        ],
      ],
      lead: [
        [{ say: 'Read.' }],
        [
          { ...settle('page-on-failure', 'keep'), ...refused },
          { call: 'settle_task', input: { how: 'keep', why: 'the person asked' } },
          { call: 'settle_task', input: { how: 'done' } },
          { say: 'Kept.' },
        ],
      ],
    },
    steps: [
      ...opened,
      said('Round the amounts.'),
      goesBy,
      {
        beside: [
          {
            into: 'external_links',
            row: {
              id: `xlink_${'4'.repeat(32)}`,
              project_id: project,
              task_id: { lastOf: 'tasks' },
              product: 'github',
              kind: 'review',
              external_id: '9',
              ref: 'kestrel/ledger#9',
              key: '#9',
              url: 'https://github.test/kestrel/ledger/pull/9',
              snapshot: { number: 9, url: 'https://github.test/kestrel/ledger/pull/9', title: 'Round up' },
              created_at: at,
              updated_at: at,
            },
          },
        ],
      },
      { call: 'Send', with: { threadId: '$last.thread', body: 'Keep it.', disposition: 'after_current' } },
      goesBy,
    ],
    compared: ['agents', 'database'],
  },
  {
    name: 'a task accepted and pushed on the person’s own message, at the head they saw, and on nobody else’s word',
    seed: 'opened',
    folders,
    turns: {
      coordinator: [
        [
          { call: 'read_turn' },
          { ...accept({ head: '$one' }), ...refused },
          { ...accept({ head: '$one', message: '$read_turn.socketMessages.0' }), ...refused },
          { ...push({ message: '$read_turn.socketMessages.0' }), ...refused },
          { say: 'That is theirs to say.' },
        ],
        [
          { call: 'read_turn' },
          { ...accept({ head: '$one', message: '$read_turn.messages.0' }), ...refused },
          { say: 'Something new was found: say so again.' },
        ],
        [
          { call: 'read_turn' },
          { ...accept({ message: '$read_turn.messages.0' }), ...refused },
          { ...accept({ head: 'main', message: '$read_turn.messages.0' }), ...refused },
          { ...accept({ heads: [{ repository: 'web', head: '$one' }], message: '$read_turn.messages.0' }), ...refused },
          { ...accept({ head: '$one' }), ...refused },
          { ...accept({ head: '$one', message: 'input_elsewhere' }), ...refused },
          accept({ head: '0'.repeat(40), message: '$read_turn.messages.0' }),
          push({ message: '$read_turn.messages.0' }),
          accept({ head: '$one', message: '$read_turn.messages.0' }),
          accept({ head: '$one', message: '$read_turn.messages.0' }),
          settle('retry-checkout', 'discard'),
          { say: 'Merged.' },
        ],
        [{ call: 'read_turn' }, push({ message: '$read_turn.messages.0' }), { say: 'Pushed.' }],
      ],
    },
    steps: [
      ...open,
      ...built,
      bySocket('Accept it.', '$project.coordinatorThreadId'),
      goesBy,
      during(saidThere('Accept it once its checks pass.')),
      { ...paused, during: true },
      goesBy,
      saidThere('  Accept it,\n  and settle it. '),
      goesBy,
      saidThere('Push it.'),
      goesBy,
    ],
    compared: done,
  },
  {
    name: 'a stuck step a coordinator tries again only as its card does, and never where the lead waits on the person',
    seed: 'opened',
    folders,
    turns: {
      coordinator: [
        [task('answer_stuck_step', 'retry-checkout', { answer: 'again' }), { say: 'Nothing is stuck.' }],
        [
          { ...task('answer_stuck_step', 'retry-checkout', { answer: 'again' }), ...refused },
          { ...task('answer_stuck_step', 'retry-checkout', { answer: 'hand_on', agent: 'codex' }), ...refused },
          { say: 'It is theirs to answer.' },
        ],
        [
          { ...task('answer_stuck_step', 'retry-checkout', { answer: 'as_is' }), ...refused },
          { ...task('answer_stuck_step', 'retry-checkout', { answer: 'again' }), ...refused },
          { ...task('answer_stuck_step', 'retry-checkout', { answer: 'hand_on' }), ...refused },
          { ...task('answer_stuck_step', 'retry-checkout', { answer: 'hand_on', agent: 'Nobody' }), ...refused },
          { say: 'Its lead is told.' },
        ],
        [{ ...task('answer_stuck_step', 'retry-checkout', { answer: 'again' }), ...refused }, { say: 'It had nobody.' }],
      ],
    },
    steps: [
      ...open,
      saidThere('Is it stuck?'),
      goesBy,
      { beside: [stuck('1', { why: 'waiting_on_person', detail: 'Cents, or whole?' })] },
      { call: 'RenameTask', with: { taskId: '$task.id', title: 'Retry the checkout' } },
      saidThere('Try it again.'),
      goesBy,
      { beside: [{ last: 'attention_requests', set: { payload: { step: 'implement', why: 'no_report', agentId: 'codex', round: 0 } } }] },
      { call: 'RenameTask', with: { taskId: '$task.id', title: 'Retry checkouts' } },
      saidThere('And now?'),
      goesBy,
      { beside: [{ last: 'attention_requests', set: { payload: { step: 'implement', why: 'failed', agentId: null, round: 0 } } }] },
      { call: 'RenameTask', with: { taskId: '$task.id', title: 'Retry a checkout' } },
      saidThere('And now?'),
      goesBy,
    ],
  },
  {
    name: 'the coordinator’s cards answered yes: each move as the task’s own button makes it, or moot where it no longer applies',
    seed: 'opened',
    folders,
    steps: [
      ...open,
      ...built,
      {
        beside: [
          card('1', 101, 'hold'),
          card('2', 102, 'stop_turn'),
          card('3', 103, 'done'),
          card('4', 104, 'keep'),
          card('5', 105, 'discard'),
          card('6', 106, 'restart'),
          card('7', 107, 'merge_here', { heads: [{ repository: 'api', head: '0'.repeat(40) }] }),
          card('8', 108, 'merge_here', { heads: [{ repository: 'api', head: '$one' }] }),
          card('9', 109, 'push_here'),
          card('a', 110, 'again', { attentionId: `attn_${'1'.repeat(32)}`, answer: { kind: 'retry', agentId: 'codex' } }),
          card('b', 111, 'push_here'),
        ],
      },
      yes('1'),
      yes('2'),
      yes('3'),
      yes('4', { command: 'keep' }),
      yes('4', { command: 'keep' }),
      yes('4'),
      yes('5', { as: 'device' }),
      yes('6'),
      yes('7'),
      yes('b'),
      yes('8'),
      // Pushed only from where the card shows the branch: one that names no commit, or another, pushes nothing.
      yes('9'),
      { commitAt: '$made.api', keep: 'merged' },
      {
        beside: [
          card('c', 112, 'push_here', { heads: [{ repository: 'api', head: '0'.repeat(40) }] }),
          card('d', 113, 'push_here', { heads: [{ repository: 'api', head: '$merged' }] }),
        ],
      },
      yes('c'),
      yes('d'),
      yes('a'),
      { call: 'GetCoordinator', with: { projectId: '$project.id' } },
    ],
  },
  {
    name: 'the coordinator’s cards to restart a held task, answered yes: only the plan it showed starts, never one changed since',
    seed: 'opened',
    steps: [
      { call: 'ListProjects', keep: 'listed' },
      { online: false },
      { ...started('Round the amounts'), keep: 'task' } as Step,
      { call: 'HoldPlan', with: { planId: '$last.plan' } },
      goesBy,
      { beside: [listedCard('1', 101, '2026-12-01T09:00:30.000Z')] },
      {
        call: 'ChangePlan',
        with: { planId: '$last.plan', steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }] },
      },
      yes('1'),
      goesBy,
      { beside: [listedCard('2', 102, '2026-12-01T09:01:30.000Z')] },
      yes('2'),
      { call: 'GetCoordinator', with: { projectId: project } },
    ],
  },
  {
    name: 'a merged task discarded: what it committed after its pull request is left out, and with nothing there it stays as it is',
    seed: 'opened',
    folders,
    steps: [
      ...open,
      { byHand: [...pushed, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      { call: 'MarkReady', with: { taskId: '$task.id' } },
      ...merged(1),
      { beside: [card('1', 101, 'discard'), card('2', 102, 'discard'), card('3', 103, 'discard')] },
      yes('1'),
      { byHand: commits('b.txt', 'two') },
      yes('2'),
      { call: 'GetThread', with: { threadId: '$task.threadId' } },
      yes('3'),
      { call: 'GetCoordinator', with: { projectId: '$project.id' } },
    ],
  },
  {
    name: 'a coordinator that holds a task, kept but for the record of it: neither thread has a line of its own',
    seed: 'opened',
    compared: ['database › thread_items ', 'database › record_events ', 'database › task_plans '],
    turns: {
      coordinator: [
        [...planned('Name the months', 'name-the-months'), { say: 'It is planned.' }],
        [{ ...task('hold_task', 'name-the-months'), ...refused }, { say: 'It waits.' }],
      ],
    },
    steps: [
      ...opened,
      said('Plan it.'),
      { do: 'advance', ms: 1_000 },
      { beside: [{ refuses: 'INSERT', of: 'record_events', when: `NEW.type = 'task.moved'` }] },
      said('Hold it.'),
      { do: 'advance', ms: 1_000 },
      { beside: [{ takes: 'record_events' }] },
    ],
  },
]
