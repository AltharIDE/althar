import type { Scenario } from '../src/index'
import { goesOn, looked, MADE, onHost, reports, tells, under } from './finishing'
import { folders as hosted } from './pushes'
import { finds, fixed, half, passes, settles } from './reviewing'
import type { Step } from './turns'

type With = Readonly<Record<string, unknown>>

const its = { taskId: '$task.id' }

const step = (key: 'implement' | 'review', agentId: string, model: string | null = null, more: With = {}) => ({
  key,
  agentId,
  model,
  skipped: false,
  ...more,
})
type Planned = ReturnType<typeof step>
const implement = step('implement', 'claude-code')
const review = step('review', 'codex')
const off = { ...review, skipped: true }

/** The person changes who does the task, or a part of it, whatever its lead is at. */
const team = (steps: ReadonlyArray<With>, more: With = {}): Step =>
  ({ call: 'ChangeTeam', with: { ...its, steps }, during: true, ...more }) as Step
const shape = (preset: string, more: With = {}): Step => ({ call: 'ShapeTask', with: { ...its, preset }, during: true, ...more }) as Step
const says = (call: 'SkipReview' | 'DeclineReview', more: With = {}): Step => ({ call, with: its, during: true, ...more }) as Step

/** A preset the person keeps. */
const preset = (name: string, parts: With): Step => ({
  call: 'SavePreset',
  with: { name, parts: { folder: 'worktree', checked: 'none', shelf: 'board', lead: null, reviewer: null, brief: '', ...parts } },
})

/** Waits until its thread says so. */
const until = (words: string): ReadonlyArray<Step> => [
  ...goesOn(1),
  { call: 'GetThread', with: { threadId: '$task.threadId' }, until: words, during: true },
]

/** What the person says to the project's coordinator, and the thread of the one task there is, which it started. */
const asks = (body: string): Step => ({
  call: 'Send',
  with: { threadId: '$project.coordinatorThreadId', body, disposition: 'after_current' },
  during: true,
})
const itsChat = { threadId: '$last.thread' }
const chat: ReadonlyArray<Step> = [
  { call: 'GetThread', with: itsChat, during: true },
  { call: 'GetBoard', with: { projectId: '$project.id' }, during: true },
]
const inIt = (words: string): ReadonlyArray<Step> => [...goesOn(1), { call: 'GetThread', with: itsChat, until: words, during: true }]

/** All but the feed: which step hears a turn begin is a matter of how long starting an agent takes. */
const APART = ['answers ›', 'database ›', 'disk ›']

/** What a review of a pull request did and said: not how often its host was looked at, which is each runtime's own. */
const READ = [
  'answers',
  'agents',
  'disk',
  ...[
    'record_events',
    'external_links',
    'repository_changes',
    'node_attempts',
    'runs',
    'task_plans',
    'tasks',
    'thread_items',
    'user_inputs',
  ].map((table) => `database › ${table} `),
]

const commits = { commit: 'one.ts', message: 'Round the amounts' } as const
const nowhere = { taskId: 'task_no_such' }

/** Offline, so what begins waits whole for a place: a plan as it is carried out, before any agent is on it. */
const waiting = (steps: ReadonlyArray<Planned>, more: With = {}): ReadonlyArray<Step> => [
  { online: false },
  { call: 'ListProjects', keep: 'listed' },
  {
    call: 'StartTask',
    with: { projectId: '$listed.projects.1.id', title: 'Round the amounts', steps, repositories: ['ledger'], ...more },
    keep: 'task',
  } as Step,
  { watch: ['$task.threadId'] },
]
const seen: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: '$listed.projects.1.id' } },
]

const thread: Step = { call: 'GetThread', with: { threadId: '$task.threadId' } }

/** The plan it goes by, as written past Althar. */
const planned = (parameters: With, more: With = {}): Step =>
  ({ beside: [{ last: 'task_plans', set: { parameters: { reason: null, ...parameters } } }], ...more }) as Step

/** A review of it under way, as written past Althar: what a skip has to stop. */
const reviewsBeside: Step = {
  beside: [
    {
      into: 'nodes',
      row: {
        id: `node_${'4'.repeat(32)}`,
        project_id: '$project.id',
        execution_id: { lastOf: 'workflow_executions' },
        node_key: 'review',
        type: 'agent',
        added_in_revision: 1,
        state: 'running',
        created_at: '2026-12-01T09:00:00.000Z',
      },
    },
    {
      into: 'node_attempts',
      row: {
        id: `natt_${'4'.repeat(32)}`,
        project_id: '$project.id',
        node_id: `node_${'4'.repeat(32)}`,
        attempt_number: 1,
        run_attempt_id: { lastOf: 'run_attempts' },
        controller_generation: 1,
        state: 'running',
        admitted_at: '2026-12-01T09:00:00.000Z',
      },
    },
  ],
  during: true,
}

/** Who does a task, how its work is checked and how it ends, each changed at any time. */
export const teams: ReadonlyArray<Scenario> = [
  {
    name: 'a task’s team changed while its first step waits for a place',
    seed: 'opened',
    steps: [
      ...waiting([implement, review]),
      ...seen,
      // Its lead alone: its review stays, whatever model it is on.
      team([step('implement', 'claude-code', 'large')]),
      ...seen,
      team([step('implement', 'claude-code', null, { effort: 'high' })], { command: 'harder' }),
      team([step('implement', 'claude-code', null, { effort: 'high' })], { command: 'harder' }),
      team([step('implement', 'codex'), step('review', 'claude-code', 'large')], { as: 'device' }),
      ...seen,
      // It has that team already.
      team([step('implement', 'codex'), step('review', 'claude-code', 'large')], { as: 'actor' }),
      team([]),
      // Taking a review off its run has is the person's word, which a socket never gives.
      team([{ ...step('review', 'claude-code', 'large'), skipped: true }], { as: 'actor', refused: true }),
      team([{ ...step('review', 'claude-code', 'large'), skipped: true }]),
      ...seen,
      team([review], { as: 'actor' }),
      says('SkipReview', { as: 'actor', refused: true }),
      says('SkipReview', { command: 'skipped' }),
      says('SkipReview', { command: 'skipped' }),
      says('SkipReview'),
      ...seen,
      team([implement, off]),
      says('DeclineReview'),
      says('DeclineReview', { as: 'actor' }),
      ...seen,
      { call: 'ChangeTeam', with: { ...nowhere, steps: [implement] }, refused: true },
      { call: 'SkipReview', with: nowhere },
      { call: 'DeclineReview', with: nowhere, refused: true },
      { call: 'AbandonTask', with: its },
      team([implement], { refused: true }),
      says('SkipReview'),
      ...seen,
    ],
  },
  {
    name: 'a held plan’s team changed, and what one started from it goes by',
    seed: 'opened',
    steps: [
      ...waiting([implement, off]),
      { call: 'HoldPlan', with: { planId: '$last.plan' } },
      team([step('implement', 'codex'), review], { as: 'actor' }),
      team([off], { as: 'actor' }),
      team([review]),
      ...seen,
      { call: 'StartPlan', with: { planId: '$last.plan' } },
      ...seen,
    ],
  },
  {
    name: 'a task of one preset’s parts made another’s, and back, before an agent is on it',
    seed: 'opened',
    steps: [
      preset('At hand', { folder: 'local', end: 'none' }),
      preset('By nobody', { folder: 'local', checked: 'before', end: 'none', shelf: 'scratch', reviewer: 'codex/no-such-model' }),
      ...waiting([implement, review], { end: 'draft' }),
      // Who reviews it is settled first: nothing of the preset is on it.
      shape('By nobody', { refused: true }),
      ...seen,
      shape('no such preset', { refused: true }),
      shape('Review a PR', { refused: true }),
      shape('prototype', { as: 'actor', refused: true }),
      shape('prototype'),
      ...seen,
      shape('Prototype'),
      shape('Change', { as: 'actor' }),
      ...seen,
      shape('Chat', { command: 'chat' }),
      shape('Chat', { command: 'chat' }),
      ...seen,
      shape('builtin:small-change'),
      ...seen,
      shape('At hand'),
      ...seen,
      shape('Change'),
      ...seen,
      { call: 'ShapeTask', with: { ...nowhere, preset: 'Change' }, refused: true },
      { call: 'AbandonTask', with: its },
      shape('Prototype', { refused: true }),
    ],
  },
  {
    name: 'a task on a worker made no preset’s that works Local, nor one that reads someone else’s any other’s',
    seed: 'opened',
    // Nothing brings a card up to a plan written past Althar: only what the thread shows is asked for.
    steps: [
      preset('At hand', { folder: 'local', end: 'none' }),
      ...waiting([implement, review], { end: 'draft' }),
      planned({ steps: [implement, review], end: 'draft', workerId: `wrk_${'3'.repeat(32)}` }),
      shape('At hand', { refused: true }),
      thread,
      planned({ steps: [implement], reads: true }),
      shape('Review a PR', { refused: true }),
      shape('Change', { refused: true }),
      thread,
    ],
  },
  {
    name: 'a task’s lead changed with its review taken off takes over though the review can’t be, and is told again where it wasn’t',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'I am on it.' }, { steered: 'takes' }]] },
    steps: [
      ...under(['ledger'], { steps: [implement, review] }),
      ...until('I am on it.'),
      reviewsBeside,
      { beside: [{ refuses: 'INSERT', of: 'record_events', when: "NEW.type = 'run.review_skipped'" }], during: true },
      team([step('implement', 'codex'), off], { refused: true }),
      ...looked,
      { beside: [{ takes: 'record_events' }], during: true },
      // Its plan changed since, and its session told of nobody, as a change cut short between the two left it.
      planned({ steps: [step('implement', 'claude-code', 'large'), off], leadChanged: '2026-12-01T09:30:00.000Z' }, { during: true }),
      team([step('implement', 'claude-code', 'large'), off]),
      ...looked,
      team([step('implement', 'claude-code', 'large'), off]),
      { call: 'StopTask', with: its },
      ...looked,
    ],
  },
  {
    name: 'a task’s lead its session was never told of, kept by a client on the socket that would take its review off: refused, and told',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: { lead: [[{ say: 'I am on it.' }, { steered: 'takes' }]] },
    steps: [
      ...under(['ledger'], { steps: [implement, review] }),
      ...until('I am on it.'),
      planned({ steps: [step('implement', 'claude-code', 'large'), review], leadChanged: '2026-12-01T09:30:00.000Z' }, { during: true }),
      team([step('implement', 'claude-code', 'large'), off], { as: 'actor', refused: true }),
      ...looked,
      { call: 'StopTask', with: its },
      ...looked,
    ],
  },
  {
    name: 'a task’s lead changed as it works takes over from its next turn, and its reviewer once its work is done',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [[{ say: 'I am on it.' }, commits, reports(), { say: 'All of it is in.' }], [{ say: 'I have it from here.' }]],
    },
    steps: [
      ...under(['ledger']),
      ...until('I am on it.'),
      team([step('implement', 'codex')]),
      ...until('All of it is in.'),
      ...goesOn(4),
      ...looked,
      team([review]),
      ...looked,
      team([step('review', 'claude-code', 'large')]),
      team([off]),
      ...looked,
      tells('How is it?'),
      ...until('I have it from here.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a planned task made a change by its lead takes its review and its ending where it stands',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      lead: [
        [commits, reports(), { say: 'All of it is in.' }],
        [
          { call: 'make_it_a_change', input: { title: ' ', review: null }, refused: true },
          { call: 'make_it_a_change', input: { title: 'Round the tax', review: { model: 'no-such-model' } }, refused: true },
          { call: 'make_it_a_change', input: { title: 'Round the amounts', review: { agent: 'codex' }, output: 'ready' } },
          { call: 'make_it_a_change', input: { title: 'Round the amounts', review: null, output: 'draft' } },
          { say: 'It is a change.' },
        ],
      ],
    },
    steps: [
      ...under(['ledger']),
      ...until('All of it is in.'),
      ...goesOn(4),
      ...looked,
      tells('Make it a change.'),
      ...until('It is a change.'),
      ...goesOn(2),
      ...looked,
    ],
  },
  {
    name: 'a change with its pull request open stepped back to a prototype keeps it, and goes on in it once it is a change again',
    seed: 'opened',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [[commits, reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }), { say: 'It is on its way.' }]],
    },
    steps: [
      ...onHost(true),
      ...until('It is on its way.'),
      ...goesOn(2),
      ...looked,
      shape('Prototype'),
      ...looked,
      shape('Change'),
      ...looked,
    ],
  },
  {
    name: 'the coordinator and a lead change who does a task: from its lead’s next turn, told first what they say',
    seed: 'opened',
    compared: APART,
    folders: MADE,
    turns: {
      coordinator: [
        [
          { call: 'start_task', input: { title: 'Look around', repositories: ['ledger'], lead: { agent: 'codex' } } },
          { say: 'It is on it.' },
        ],
        [
          { call: 'change_lead', input: { task: 'look-around' }, refused: true },
          { call: 'change_lead', input: { task: 'no-such-task', lead: { agent: 'codex' } }, refused: true },
          { call: 'change_lead', input: { task: 'look-around', lead: { model: 'no-such-model' } }, refused: true },
          { call: 'change_lead', input: { task: 'look-around', lead: { agent: 'codex' }, review: null } },
          {
            call: 'change_lead',
            input: { task: 'look-around', lead: { agent: 'claude-code' }, message: ' Read the notes first. ', why: 'the person asked.' },
          },
          { say: 'Another has it.' },
        ],
      ],
      lead: [
        [{ call: 'finish_step', input: { summary: 'I looked.', built: 'Nothing.' } }, { say: 'I looked around.' }],
        [
          { call: 'change_lead', input: { review: { agent: 'codex' }, why: 'it grew' } },
          { call: 'change_lead', input: { review: null } },
          { say: 'I read the notes.' },
        ],
      ],
    },
    steps: [
      { call: 'GrantWorkspaceFolder', with: { path: '$made.books' }, keep: 'folder' },
      { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
      { call: 'StartSession', with: { threadId: '$project.coordinatorThreadId', agentId: 'codex' }, during: true },
      asks('Look around.'),
      ...goesOn(2),
      ...inIt('I looked around.'),
      ...goesOn(2),
      ...chat,
      asks('Have another agent do it.'),
      ...goesOn(4),
      ...inIt('I read the notes.'),
      ...goesOn(2),
      ...chat,
    ],
  },
  {
    name: 'a preset of the person’s marks an open draft ready and has its review after the merge, never for a client on the socket',
    seed: 'opened',
    compared: APART,
    folders: hosted,
    turns: {
      lead: [[commits, reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }), { say: 'It is on its way.' }]],
    },
    steps: [
      preset('Fast lane', { checked: 'after', end: 'ready', reviewer: 'codex' }),
      preset('Beside', { checked: 'before', end: 'draft', shelf: 'scratch', reviewer: 'codex/large' }),
      preset('Read', { checked: 'none', reviews: true }),
      ...onHost(true),
      ...until('It is on its way.'),
      ...goesOn(2),
      shape('Fast lane', { as: 'actor', refused: true }),
      // Its host is asked first: where it doesn't mark it ready, the task stays as it was.
      { host: [{ act: 'fail', method: 'markReady', reason: 'rejected', message: 'Not now.' }] },
      shape('Fast lane', { refused: true }),
      ...looked,
      shape(' fast LANE '),
      ...looked,
      shape('Fast lane', { as: 'actor' }),
      shape('Read', { refused: true }),
      // The review it has after the merge is the person's to drop.
      shape('Prototype', { as: 'actor', refused: true }),
      team([off], { as: 'actor', refused: true }),
      shape('Beside', { as: 'actor' }),
      ...looked,
      shape('Fast lane'),
      team([off]),
      ...looked,
    ],
  },
  {
    name: 'a review put on a task whose pull request is open reads what is up there, once, and passes it',
    seed: 'opened',
    compared: READ,
    looksInOwnTime: true,
    folders: hosted,
    turns: {
      lead: [[commits, reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }), { say: 'It is on its way.' }]],
      reviewer: [passes('Each amount is rounded as it says.')],
    },
    steps: [
      ...onHost(true),
      ...until('It is on its way.'),
      ...goesOn(2),
      ...looked,
      team([review], { command: 'put' }),
      team([review], { command: 'put' }),
      ...goesOn(6),
      ...looked,
    ],
  },
  {
    name: 'a review put on a task whose pull request is open finds something: its lead settles it, and the fix waits for Ship',
    seed: 'opened',
    compared: READ,
    looksInOwnTime: true,
    folders: hosted,
    turns: {
      lead: [
        [commits, reports({ descriptions: [{ text: 'Rounds each amount to a whole cent.' }] }), { say: 'It is on its way.' }],
        settles('two.ts', [fixed]),
      ],
      reviewer: [finds(half), passes('It holds.')],
    },
    steps: [...onHost(true), ...until('It is on its way.'), ...goesOn(2), team([review]), ...goesOn(12), ...looked],
  },
]
