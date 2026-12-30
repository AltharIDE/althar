import type { Put, Scenario } from '../src/index'

type Step = Scenario['steps'][number]

const lead = { key: 'implement', agentId: 'claude-code', model: null, skipped: false } as const
const review = { key: 'review', agentId: 'codex', model: null, skipped: false } as const

const BOOKS = '$listed.projects.1.id'

/** Offline from the start, so what begins waits whole for a place (ADR-060): a plan up to a run admitted in the record. */
const offline: ReadonlyArray<Step> = [{ online: false }, { call: 'ListProjects', keep: 'listed' }]

const started = (title: string, more: Readonly<Record<string, unknown>> = {}): Step => ({
  call: 'StartTask',
  with: { projectId: BOOKS, title, steps: [lead, review], repositories: ['ledger'], ...more },
  keep: 'task',
})

/** Its thread and its card. */
const looked: ReadonlyArray<Step> = [
  { call: 'GetThread', with: { threadId: '$task.threadId' } },
  { call: 'GetBoard', with: { projectId: BOOKS } },
]

const PLAN = '$last.plan'

const AT = '2026-11-30T09:00:00.000Z'

/** A plan that counts down to `startsAt`, as an agent would have proposed it. */
const counting = (id: string, taskId: string, startsAt: string): ReadonlyArray<Put> => [
  {
    into: 'workflow_definitions',
    row: { id: `wdef_${id.repeat(32)}`, name: `by hand ${id}`, created_at: AT },
  },
  {
    into: 'workflow_versions',
    row: {
      id: `wver_${id.repeat(32)}`,
      definition_id: `wdef_${id.repeat(32)}`,
      version: 1,
      content_hash: id.repeat(64),
      definition: {},
      created_at: AT,
    },
  },
  {
    into: 'task_plans',
    row: {
      id: `plan_${id.repeat(32)}`,
      project_id: BOOKS,
      task_id: taskId,
      workflow_version_id: `wver_${id.repeat(32)}`,
      parameters: { steps: [lead], reason: null, end: null, here: true },
      proposed_by_actor_id: { lastOf: 'actors' },
      state: 'proposed',
      proposed_at: AT,
      starts_at: startsAt,
    },
  },
]

/** A task's plan before an agent works on it: started, held, changed, placed and started again. */
export const plans: ReadonlyArray<Scenario> = [
  {
    name: 'a task the person starts, up to its first step waiting for a place, held and started again',
    seed: 'opened',
    steps: [
      ...offline,
      started('Round the amounts', { description: 'To the cent.', end: 'ready' }),
      { watch: ['$task.threadId'] },
      ...looked,
      { call: 'StartPlan', with: { planId: PLAN } },
      { call: 'HoldPlan', with: { planId: PLAN }, command: 'held' },
      { call: 'HoldPlan', with: { planId: PLAN }, command: 'held' },
      ...looked,
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'StartPlan', with: { planId: PLAN }, command: 'again' },
      { call: 'StartPlan', with: { planId: PLAN }, command: 'again' },
      { call: 'StartPlan', with: { planId: PLAN }, as: 'device' },
      ...looked,
      { call: 'GetHome' },
      { call: 'StartPlan', with: { planId: 'plan_missing' }, refused: true },
    ],
  },
  {
    name: 'what waits for a place put in the person’s own order, and back in its own',
    seed: 'opened',
    steps: [
      ...offline,
      { ...started('Round the amounts'), keep: 'one' },
      { do: 'advance', ms: 1_000 },
      { ...started('Sort the entries', { repositories: ['reports'] }), keep: 'two' },
      { do: 'advance', ms: 1_000 },
      { ...started('Close the month'), keep: 'three' },
      { watch: ['$three.threadId'] },
      { call: 'GetPlaces' },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { call: 'MoveInLine', with: { taskId: '$three.id', to: 0 }, command: 'first' },
      { call: 'MoveInLine', with: { taskId: '$three.id', to: 0 }, command: 'first' },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { call: 'GetThread', with: { threadId: '$three.threadId' } },
      { call: 'MoveInLine', with: { taskId: '$one.id', to: 9 }, as: 'device' },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { call: 'LineOldestFirst', with: { projectId: BOOKS } },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      // Held, it waits no more; moved, it starts, and waits where it was put.
      { call: 'GetThread', with: { threadId: '$two.threadId' } },
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'GetPlaces' },
      { call: 'MoveInLine', with: { taskId: '$two.id', to: 1 } },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      // None where the task is no one’s, or nothing of it waits.
      { call: 'MoveInLine', with: { taskId: `task_${'0'.repeat(32)}`, to: 0 } },
      { call: 'StartAnyway', with: { taskId: `task_${'0'.repeat(32)}` } },
      { call: 'SetAgentsAtOnce', with: { count: 1 }, command: 'one' },
      { call: 'SetAgentsAtOnce', with: { count: 1 }, command: 'one' },
      { call: 'GetPlaces', as: 'device' },
      { call: 'GetHome' },
      { call: 'SetAgentsAtOnce', with: { count: null } },
      { call: 'GetPlaces' },
    ],
  },
  {
    name: 'who does a task, what happens when it is done and where it works, changed before it begins and while it waits',
    seed: 'opened',
    steps: [
      ...offline,
      started('Round the amounts'),
      { watch: ['$task.threadId'] },
      ...looked,
      {
        call: 'ChangePlan',
        with: {
          planId: PLAN,
          steps: [
            { ...lead, agentId: 'codex' },
            { ...review, skipped: true },
          ],
        },
      },
      ...looked,
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'ChangePlan', with: { planId: PLAN, steps: [lead], end: 'draft' } },
      { call: 'ChangePlan', with: { planId: PLAN, end: null, steps: [{ ...lead, effort: 'high' }, review] }, as: 'device' },
      { call: 'ChangePlan', with: { planId: PLAN, steps: [lead, review], worksIn: 'checkout' } },
      ...looked,
      { call: 'ChangePlan', with: { planId: PLAN, steps: [lead, review], worksIn: 'worktree', toward: 'main' } },
      { call: 'ChangePlan', with: { planId: PLAN, steps: [lead, review], toward: null } },
      { call: 'ChangePlan', with: { planId: PLAN, steps: [lead, review], toward: 'no-such-branch' }, refused: true },
      { call: 'ChangePlan', with: { planId: 'plan_missing', steps: [lead], end: null }, refused: true },
      { call: 'StartPlan', with: { planId: PLAN } },
      ...looked,
    ],
  },
  {
    name: 'a preset put on a plan before it begins',
    seed: 'opened',
    steps: [
      ...offline,
      started('Round the amounts'),
      { watch: ['$task.threadId'] },
      ...looked,
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'ApplyPreset', with: { planId: PLAN, preset: 'Small change' }, command: 'small' },
      { call: 'ApplyPreset', with: { planId: PLAN, preset: 'Small change' }, command: 'small' },
      ...looked,
      { call: 'ApplyPreset', with: { planId: PLAN, preset: 'No such preset' }, refused: true },
      { call: 'StartPlan', with: { planId: PLAN } },
      // Its first step waits: its run is changed with it.
      { call: 'ApplyPreset', with: { planId: PLAN, preset: 'Small change' } },
      ...looked,
    ],
  },
  {
    name: 'where a plan runs, with no worker to run it on',
    seed: 'opened',
    steps: [
      ...offline,
      started('Round the amounts'),
      { watch: ['$task.threadId'] },
      ...looked,
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'PlacePlan', with: { planId: PLAN, workerId: null } },
      { call: 'PlacePlan', with: { planId: PLAN, workerId: 'auto' } },
      ...looked,
      { call: 'PlacePlan', with: { planId: PLAN, workerId: `wrk_${'0'.repeat(32)}` } },
      { call: 'StartPlan', with: { planId: PLAN, workerId: `wrk_${'0'.repeat(32)}` }, refused: true },
      { call: 'StartPlan', with: { planId: PLAN, workerId: null } },
      ...looked,
    ],
  },
  {
    name: 'a task that can’t be started as asked, and one started twice under one id',
    seed: 'opened',
    steps: [
      ...offline,
      started('Round the amounts', { taskId: `task_${'1'.repeat(32)}` }),
      { call: 'StartTask', with: { projectId: 'proj_missing', title: 'Lost', steps: [lead] }, refused: true },
      {
        call: 'StartTask',
        with: { projectId: BOOKS, title: 'On a worker', steps: [lead], repositories: ['ledger'], workerId: `wrk_${'0'.repeat(32)}` },
        refused: true,
      },
      { call: 'StartTask', with: { projectId: BOOKS, title: 'Of which?', steps: [lead] }, refused: true },
      { call: 'StartTask', with: { projectId: BOOKS, title: 'Elsewhere', steps: [lead], repositories: ['No such one'] }, refused: true },
      { call: 'GetBoard', with: { projectId: BOOKS } },
    ],
  },
  {
    name: 'a task held while its first step waited, abandoned and opened again, its plan with it',
    seed: 'opened',
    steps: [
      ...offline,
      started('Round the amounts'),
      { watch: ['$task.threadId'] },
      ...looked,
      { call: 'HoldPlan', with: { planId: PLAN } },
      { call: 'AbandonTask', with: { taskId: '$task.id' } },
      { do: 'advance', ms: 1_000 },
      { call: 'ReopenTask', with: { taskId: '$task.id' } },
      ...looked,
      { call: 'StartPlan', with: { planId: PLAN } },
      ...looked,
    ],
  },
  {
    name: 'plans that count down: held where they came due while Althar was closed or the computer slept, but for one that waits for a task, and started as their time comes',
    seed: 'opened',
    steps: [
      ...offline,
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Due while closed', repositories: ['ledger'] }, keep: 'due' },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Waits for the other', repositories: ['ledger'] }, keep: 'waits' },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Due in a while', repositories: ['ledger'] }, keep: 'soon' },
      { call: 'CreateTask', with: { projectId: BOOKS, title: 'Due overnight', repositories: ['ledger'] }, keep: 'slept' },
      {
        beside: [
          ...counting('1', '$due.id', '2026-11-30T10:00:00.000Z'),
          ...counting('2', '$waits.id', '2026-11-30T10:00:00.000Z'),
          ...counting('3', '$soon.id', '2026-12-01T09:00:08.000Z'),
          ...counting('4', '$slept.id', '2026-12-01T09:10:00.000Z'),
          {
            into: 'task_waits',
            row: { task_id: '$waits.id', on_task_id: '$due.id', created_at: AT },
          },
        ],
      },
      // A change of each, so its card is read again with its plan, which came beside the runtime.
      { call: 'RenameTask', with: { taskId: '$due.id', title: 'Came due while closed' } },
      { call: 'RenameTask', with: { taskId: '$waits.id', title: 'Waits for the one that came due' } },
      { call: 'RenameTask', with: { taskId: '$soon.id', title: 'Due in a moment' } },
      { call: 'RenameTask', with: { taskId: '$slept.id', title: 'Due while the computer sleeps' } },
      { relaunch: 'quit' },
      { online: false },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { do: 'advance', ms: 5_000 },
      { do: 'advance', ms: 5_000 },
      { call: 'GetHome' },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      // The clock goes on in one step, as that of a computer that slept: what came due meanwhile waits for the person.
      { do: 'advance', ms: 660_000 },
      { call: 'GetBoard', with: { projectId: BOOKS } },
      { call: 'StartPlan', with: { planId: `plan_${'2'.repeat(32)}` } },
      { call: 'GetBoard', with: { projectId: BOOKS } },
    ],
  },
]
