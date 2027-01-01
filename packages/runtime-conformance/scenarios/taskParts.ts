import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { opens, theirs } from './attaching'
import { at, atWork, commits, folders, models, reached, started } from './pushes'
import { planned as ran } from './shipping'
import { coordinator, goesBy, opened, type Step } from './turns'

const docs = '$worktrees/api/retry-checkout/api-docs'
const refused = { refused: true } as const

type Input = Readonly<Record<string, unknown>>
/** A part of a task's, by the coordinator who names it, or by its own lead who need not. */
const part = (call: 'add_part' | 'change_part' | 'remove_part', kind: string, input: Input = {}, slug?: string) =>
  ({ call, input: { ...(slug === undefined ? {} : { task: slug }), part: kind, ...input } }) as const
const own = (call: string, input: Input = {}) => ({ call, input }) as const

const said = (threadId: string, body: string): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })
const toLead = (body: string): Step => said('$task.threadId', body)
const toCoordinator = (body: string): Step => said('$project.coordinatorThreadId', body)

/** What that run did, and the plan its lead made it of, with nobody to read its work. */
const execution: Put = {
  into: 'workflow_executions',
  row: {
    id: `wexe_${'1'.repeat(32)}`,
    project_id: '$project.id',
    run_id: `run_${'1'.repeat(32)}`,
    workflow_version_id: `wver_${'1'.repeat(32)}`,
    state: 'succeeded',
    created_at: at,
  },
}
const plan: Put = {
  into: 'task_plans',
  row: {
    id: `plan_${'1'.repeat(32)}`,
    project_id: '$project.id',
    task_id: '$task.id',
    workflow_version_id: `wver_${'1'.repeat(32)}`,
    parameters: {
      steps: [
        {
          key: 'implement',
          agentId: 'codex',
          model: null,
          skipped: false,
        },
      ],
      reason: null,
      end: 'draft',
    },
    proposed_by_actor_id: { lastOf: 'actors' },
    state: 'accepted',
    proposed_at: at,
    starts_at: at,
    decided_at: at,
  },
}

/** A task whose lead made a run of it and is at rest, with a commit to its name. */
const built: ReadonlyArray<Step> = [
  { call: 'SetCoAuthor', with: { on: false } },
  ...atWork,
  { byHand: [...started, reached, ...commits('a.txt', 'one')] },
  models,
  { beside: [...ran, execution, plan] },
]
const leads: ReadonlyArray<Step> = [{ call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } }, goesBy]
const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: '$project.id' } },
]
const ready = [{ say: 'Ready.' }] as const

const compared = [
  'answers',
  'agents',
  'disk',
  ...[
    'external_links',
    'folders',
    'mutation_receipts',
    'repository_changes',
    'runs',
    'node_attempts',
    'task_plans',
    'tasks',
    'thread_items',
    'user_inputs',
  ].map((table) => `database › ${table} `),
]
const beside = { seed: 'fresh', folders, recordInAnyOrder: true, looksInOwnTime: true, compared } as const

const PLANNED = 'name-the-months'
const changes = (kind: string, input: Input = {}) => part('change_part', kind, input, PLANNED)
const removes = (kind: string, input: Input = {}) => part('remove_part', kind, input, PLANNED)
const adds = (kind: string, input: Input = {}) => part('add_part', kind, input, PLANNED)

/** A task's parts, added, changed and taken off by its lead or the coordinator, each as the person does it from the parts row. */
export const taskParts: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that changes the parts of a task it planned: who checks it, how it ends, its preset, its shelf and where it runs',
    seed: 'opened',
    turns: {
      coordinator: [
        [
          { call: 'draft_task', input: { title: 'Name the months', repositories: ['ledger'] } },
          { ...changes('folder', { runs_on: 'workspace' }), ...refused },
          { call: 'propose_plan', input: { task: PLANNED, lead: { agent: 'codex' } } },
          { call: 'hold_task', input: { task: PLANNED } },
          adds('checked_by', { why: 'It is subtle.' }),
          adds('checked_by'),
          changes('checked_by', { review: { agent: 'claude-code' } }),
          changes('checked_by', { review: null }),
          { ...changes('ending'), ...refused },
          changes('ending', { end: 'ready' }),
          changes('ending', { end: 'draft', ship: true }),
          changes('ending', { end: 'branch' }),
          changes('ending', { end: 'here' }),
          { say: 'So it is.' },
        ],
        [
          { ...changes('preset'), ...refused },
          { ...changes('preset', { preset: 'No such' }), ...refused },
          changes('preset', { preset: 'prototype' }),
          changes('preset', { preset: 'Change', review: null }),
          adds('preset', { preset: 'Change', review: { agent: 'claude-code' } }),
          adds('preset', { preset: 'Change' }),
          removes('checked_by'),
          removes('ending'),
          { say: 'So it is.' },
        ],
        [
          adds('shelf', { shelf: 'scratch' }),
          changes('shelf', { shelf: 'board' }),
          adds('shelf', { shelf: 'scratch' }),
          removes('shelf'),
          { ...adds('access'), ...refused },
          { ...changes('access'), ...refused },
          { ...removes('access'), ...refused },
          { ...adds('reviewing'), ...refused },
          removes('reviewing', { pull_request: 12 }),
          { ...adds('output'), ...refused },
          { ...removes('output'), ...refused },
          { ...removes('output', { pull_request: '#12' }), ...refused },
          { ...changes('folder'), ...refused },
          { ...changes('elsewhere'), ...refused },
          { ...changes('folder', { runs_on: 'the shed' }), ...refused },
          changes('folder', { runs_on: 'workspace', model: 'gpt-5.5' }),
          { say: 'So it is.' },
        ],
      ],
    },
    steps: [
      ...opened,
      said(coordinator, 'Name the months, but not yet.'),
      goesBy,
      said(coordinator, 'As a prototype. No, a change.'),
      goesBy,
      said(coordinator, 'And the rest of it.'),
      goesBy,
      { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' } },
    ],
    compared: [
      'answers',
      'agents',
      ...['folders', 'task_plans', 'tasks', 'thread_items', 'user_inputs'].map((table) => `database › ${table} `),
    ],
  },
  {
    name: 'a lead that splits its work into changes, stacked, waiting and beside, keeps two together and drops another',
    ...beside,
    turns: {
      lead: [
        ready,
        [
          own('start_change', { name: 'Docs', why: 'They read on their own.' }),
          { ...own('start_change', { name: 'docs' }), ...refused },
          { ...own('start_change', { name: 'Sizes', on: 'nobody’s' }), ...refused },
          own('start_change', { name: 'Sizes', on: 'Docs' }),
          own('start_change', { name: 'Later', waits_for: 'Docs' }),
          part('add_part', 'folder', { name: 'Beside', why: 'It is another matter.' }),
          part('add_part', 'folder'),
          { ...own('join_changes', { change: 'nobody’s' }), ...refused },
          { say: 'It is split.' },
        ],
        [
          own('join_changes', { change: 'Sizes', into: 'Docs' }),
          own('join_changes', { change: 'Docs' }),
          part('remove_part', 'folder', { name: 'Beside' }),
          { ...part('remove_part', 'folder', { name: 'nobody’s' }), ...refused },
          { say: 'It is one again.' },
        ],
      ],
    },
    steps: [
      ...built,
      ...leads,
      toLead('Split it.'),
      goesBy,
      {
        byHand: [
          { write: `${docs}/docs.txt`, text: 'docs\n' },
          { git: ['add', '-A'], at: docs },
          { git: ['commit', '-q', '-m', 'docs'], at: docs },
        ],
      },
      toLead('Keep them together after all.'),
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a coordinator that starts a change of a task, which its lead hears of',
    ...beside,
    turns: {
      coordinator: [
        [
          { call: 'start_change', input: { task: 'retry-checkout', name: 'Docs', toward: 'main', why: 'They read on their own.' } },
          { say: 'It is started.' },
        ],
      ],
      lead: [ready, [{ say: 'I will work there too.' }]],
    },
    steps: [...built, ...leads, toCoordinator('Give the docs a change of their own.'), goesBy, goesBy, ...looked],
  },
  {
    name: 'a coordinator that moves a task to the person’s checkout and back, to a copy and to a worktree again',
    ...beside,
    turns: {
      coordinator: [
        [part('change_part', 'folder', { toward: 'main' }, 'retry-checkout'), { say: 'It is there.' }],
        [part('change_part', 'folder', { to: 'checkout' }, 'retry-checkout'), { say: 'It moves.' }],
        [part('change_part', 'folder', { to: 'worktree' }, 'retry-checkout'), { say: 'It moves.' }],
        [
          part('remove_part', 'folder', {}, 'retry-checkout'),
          { ...part('remove_part', 'folder', {}, 'retry-checkout'), ...refused },
          part('add_part', 'workspace', {}, 'retry-checkout'),
          { say: 'It has its worktree again.' },
        ],
      ],
    },
    steps: [
      ...built,
      ...['Work toward main.', 'Work Local.', 'Work apart.', 'Give it a copy, and a worktree again.'].flatMap((words) => [
        toCoordinator(words),
        goesBy,
      ]),
      ...looked,
    ],
  },
  {
    name: 'a lead that takes its pull request off as a part, which closes it, and has it end in one again, shipped',
    ...beside,
    turns: {
      lead: [
        ready,
        [
          part('change_part', 'ending', { end: 'ready' }),
          part('change_part', 'ending', { end: 'here' }),
          part('change_part', 'ending', { end: 'ready' }),
          part('remove_part', 'ending'),
          part('remove_part', 'ending'),
          { say: 'It has none.' },
        ],
        [
          part('add_part', 'ending', { end: 'draft', ship: true, why: 'You asked.' }),
          { commit: 'b.txt', message: 'two' },
          { say: 'It ships.' },
        ],
      ],
    },
    steps: [
      ...built,
      ...leads,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      toLead('Without a pull request.'),
      goesBy,
      toLead('With one after all, now.'),
      goesBy,
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a coordinator that has a task follow a pull request it didn’t open, asks where its branch isn’t based on it, and lets it go',
    ...beside,
    turns: {
      coordinator: [
        [
          { ...part('add_part', 'output', { pull_request: '#9' }, 'retry-checkout'), ...refused },
          part('add_part', 'output', { pull_request: 1 }, 'retry-checkout'),
          { call: 'attach_pull_request', input: { task: 'retry-checkout', pull_request: '#1', start_from_head: true } },
          { say: 'It follows it.' },
        ],
        [part('add_part', 'output', { pull_request: '#1' }, 'retry-checkout'), { say: 'It follows it still.' }],
        // Apart: following it has it looked at beside what comes next, which is over before it is let go.
        [part('remove_part', 'output', { pull_request: '#1' }, 'retry-checkout'), { say: 'It follows it no more.' }],
      ],
    },
    steps: [
      { call: 'SetCoAuthor', with: { on: false } },
      ...atWork,
      { byHand: [...started, ...theirs('sam/retry')] },
      ...opens('sam/retry'),
      { byHand: commits('mine.txt', 'mine') },
      toCoordinator('Follow Sam’s pull request.'),
      goesBy,
      toCoordinator('Follow it still.'),
      goesBy,
      toCoordinator('Let it go.'),
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a coordinator that moves a task to the person’s checkout off a commit of theirs, on no branch, which it is put back on',
    ...beside,
    turns: {
      coordinator: [
        [part('change_part', 'folder', { to: 'checkout' }, 'retry-checkout'), { say: 'It moves.' }],
        [part('change_part', 'folder', { to: 'worktree' }, 'retry-checkout'), { say: 'It moves back.' }],
      ],
    },
    steps: [
      ...built,
      {
        byHand: [
          { git: ['switch', '-q', '--detach'], at: '$made.api' },
          { git: ['commit', '-q', '--allow-empty', '-m', 'A try of mine'], at: '$made.api' },
        ],
      },
      toCoordinator('Work Local.'),
      goesBy,
      toCoordinator('Work apart.'),
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a coordinator that has a task review someone’s pull request as a part of it, beside its own work, then no more, then once more, and again where its copy couldn’t be made',
    ...beside,
    turns: {
      coordinator: [
        [
          { ...part('add_part', 'reviewing', {}, 'retry-checkout'), ...refused },
          { ...part('add_part', 'reviewing', { pull_request: '#9' }, 'retry-checkout'), ...refused },
          part('add_part', 'reviewing', { pull_request: 1, why: 'You asked.' }, 'retry-checkout'),
          part('change_part', 'reviewing', { pull_request: ' #1 ' }, 'retry-checkout'),
          { say: 'It reads it too.' },
        ],
        [
          part('remove_part', 'reviewing', { pull_request: '#1' }, 'retry-checkout'),
          part('remove_part', 'reviewing', {}, 'retry-checkout'),
          { say: 'It reads it no more.' },
        ],
        [
          part('add_part', 'reviewing', { pull_request: '#1' }, 'retry-checkout'),
          own('add_review', { task: 'retry-checkout', pull_request: 1 }),
          { say: 'It reads it again.' },
        ],
        [part('add_part', 'reviewing', { pull_request: '#1' }, 'retry-checkout'), { say: 'It has its copy now.' }],
      ],
      lead: [ready, [{ say: 'I read it.' }], [{ say: 'I read it again.' }], [{ say: 'I have it.' }]],
    },
    steps: [
      ...built,
      ...leads,
      {
        byHand: [
          ...theirs('sam/retry'),
          // Where its host keeps each pull request's head, which a review's copy is made of.
          { git: ['push', '-q', '$made.kestrel', 'HEAD:refs/pull/1/head'], at: '$made.api' },
        ],
      },
      ...opens('sam/retry'),
      toCoordinator('Have it review Sam’s pull request too.'),
      goesBy,
      goesBy,
      toCoordinator('No more.'),
      goesBy,
      toCoordinator('Or yes, once more.'),
      goesBy,
      goesBy,
      { beside: [{ last: 'folders', set: { state: 'failed' } }] },
      toCoordinator('It has no copy.'),
      goesBy,
      goesBy,
      ...looked,
    ],
  },
]
