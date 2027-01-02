import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { at, folders } from './pushes'
import { goesBy, type Step, usageTold } from './turns'

const projectId = '$project.id'
const path = ['kestrel', 'api']

type Input = Readonly<Record<string, unknown>>
type HostActs = Extract<Scenario['steps'][number], { readonly host: unknown }>['host']

const minutes = (count: number): Step => ({ do: 'advance', ms: count * 60_000 })
const page: Step = { call: 'GetAutomation', with: { automationId: '$all.automations.0.id' } }
const read: ReadonlyArray<Step> = [{ call: 'GetAutomations', with: { projectId }, keep: 'all' }, page]
const board: Step = { call: 'GetBoard', with: { projectId } }
const connects: Step = { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' }

const opened: ReadonlyArray<Step> = [
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { watch: ['$project.coordinatorThreadId'] },
]

/** A task on each thing its event happens to, which leaves nothing off this computer. */
const definition = {
  name: 'Triage',
  prompt: 'Look at what happened, and say what it needs.',
  schedule: { every: 'pullRequestOpened' },
  zone: 'Europe/London',
  lead: { agentId: 'codex', model: null },
  work: { kind: 'task', review: null, end: null },
  allowEverything: true,
  minutes: 45,
  late: 'once',
}
const runsOn = (schedule: Input) => ({ ...definition, schedule })
const make = (schedule: Input, on = true): Step =>
  ({ call: 'MakeAutomation', with: { projectId, definition: runsOn(schedule), on } }) as Step
const change = (schedule: Input): Step =>
  ({ call: 'ChangeAutomation', with: { automationId: '$all.automations.0.id', definition: runsOn(schedule) } }) as Step
const runNow = (step: Input = {}, automationId = '$all.automations.0.id'): Step =>
  ({ call: 'RunAutomationNow', with: { automationId }, ...step }) as Step

const host = (...acts: HostActs): Step => ({ host: acts })
const opens = (title: string, author = 'sam', more: Input = {}) => ({ act: 'open', path, title, author, ...more }) as HostActs[number]
const issue = (n: number, title: string, more: Input = {}) =>
  ({ act: 'issue', ref: `kestrel/api#${n}`, title, ...more }) as HostActs[number]

/** A pull request its last run's task opened, as publishing it keeps it. */
const itsOwn = (n: number): Put => {
  const url = `https://github.test/kestrel/api/pull/${n}`
  return {
    into: 'external_links',
    row: {
      id: `xlink_${String(n).repeat(32)}`,
      project_id: projectId,
      task_id: { lastOf: 'tasks' },
      product: 'github',
      kind: 'change',
      external_id: `change-${n}`,
      ref: String(n),
      key: `#${n}`,
      url,
      snapshot: { number: n, url, title: 'Changelog' },
      state: 'open',
      created_at: at,
      updated_at: at,
    },
  }
}
/** And an issue its agent drafted, which the person filed. */
const itFiled = (n: number): Put => ({
  into: 'issue_drafts',
  row: {
    id: `idr_${String(n).repeat(32)}`,
    project_id: projectId,
    thread_id: { lastOf: 'threads' },
    connection_id: '$connection.id',
    product: 'github',
    tracker_name: 'GitHub',
    container: 'kestrel/api',
    container_name: 'kestrel/api',
    title: 'Follow up',
    body: '',
    labels: [],
    state: 'filed',
    issue_ref: `kestrel/api#${n}`,
    issue_key: `#${n}`,
    issue_url: `https://github.test/kestrel/api/issues/${n}`,
    drafted_by_actor_id: { lastOf: 'actors' },
    created_at: at,
    updated_at: at,
  },
})

const finishes = [
  { say: 'Looking at what happened.' },
  { call: 'finish_step', input: { summary: 'It needs nothing.', built: 'Read it.' } },
  { say: 'There was nothing to do.' },
] as const
const times = (count: number) => Array.from({ length: count }, () => finishes)

/** Turned on, it looks first once the computer has settled, and keeps what is so already. */
const starts = minutes(2)
/** It looks, as often as it does, once the computer has settled from those minutes at once; and what it found has run. */
const looks: ReadonlyArray<Step> = [minutes(5), minutes(2), goesBy]
/** Another hour, in which what it can't do is said again. */
const anHour = minutes(60)
/** Another event from here on, on which it looks first at what is so already. */
const listensFor = (schedule: Input): ReadonlyArray<Step> => [change(schedule), goesBy]

/** Its code host's clock with its own: each thing done there is done at the scenario's time, as when it was tells what is new. */
const inTime = (scenario: Scenario): Scenario => {
  let now = Date.parse('2026-12-01T09:00:00.000Z')
  const steps = scenario.steps.map((step): Step => {
    if ('do' in step && step.do === 'advance') now += step.ms
    return 'host' in step ? { ...step, host: [{ act: 'clock', at: new Date(now).toISOString() }, ...step.host] } : step
  })
  return { ...scenario, steps }
}

/** What is compared where its tasks are at work beside each other. */
const compared = ['automations', 'automation_occurrences', 'automation_seen', 'record_events', 'tasks', 'external_links'].map(
  (table) => `database › ${table}`,
)

const pausesAll = (paused: boolean): Step => ({ call: 'SetAutomationsPaused', with: { paused } })

const scenarios: ReadonlyArray<Scenario> = [
  {
    name: 'an automation on each pull request opened after it was on, by its title, the oldest first and none twice',
    seed: 'fresh',
    // Two of its tasks are at work beside each other.
    compared: ['answers', 'agents', ...compared],
    recordInAnyOrder: true,
    folders,
    turns: { lead: times(3) },
    steps: [
      connects,
      ...opened,
      host(opens('Fix checkout, before')),
      make({ every: 'pullRequestOpened', only: [{ field: 'title', match: 'matches', value: '^fix\\b(?!.*later)' }] }),
      ...read,
      starts,
      host(
        opens('Fix checkout'),
        opens('A chore'),
        opens('Fix it later'),
        opens('fix: the receipts', 'lee'),
        opens('Fix a draft', 'sam', { draft: true }),
      ),
      ...looks,
      page,
      board,
      ...looks,
      host({ act: 'ready', number: 6 }),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on what else happens to a pull request, one event after another',
    seed: 'fresh',
    folders,
    turns: { lead: times(8) },
    steps: [
      connects,
      ...opened,
      host(opens('Retry checkout'), opens('Send receipts', 'lee'), {
        act: 'checks',
        number: 2,
        checks: [{ name: 'lint', state: 'failed' }],
      }),
      make({ every: 'checksFailed', only: [{ field: 'check', match: 'contains', value: 'e2e' }] }),
      ...read,
      starts,
      host({
        act: 'checks',
        number: 1,
        checks: [
          { name: 'e2e (chrome)', state: 'failed' },
          { name: 'lint', state: 'passed' },
        ],
      }),
      ...looks,
      // The same head fails still, and then another of it.
      ...looks,
      page,
      ...listensFor({ every: 'pullRequestPushed' }),
      host({ act: 'push', number: 1, head: 'a'.repeat(40) }),
      ...looks,
      ...listensFor({ every: 'pullRequestConflicted' }),
      host({ act: 'conflict', number: 2, yes: true }),
      ...looks,
      ...listensFor({ every: 'pullRequestCommented', only: [{ field: 'commenter', match: 'isNot', value: 'Robin' }] }),
      host(
        { act: 'push', number: 1, head: 'b'.repeat(40) },
        { act: 'push', number: 2, head: 'c'.repeat(40) },
        { act: 'comment', number: 1, author: 'lee', body: 'Is this right?' },
        { act: 'comment', number: 1, author: 'robin', body: 'It is.' },
        { act: 'comment', number: 2, author: 'checker', body: 'Coverage fell.', bot: true },
      ),
      ...looks,
      page,
      ...listensFor({ every: 'pullRequestApproved' }),
      host({ act: 'review', number: 1, author: 'lee', verdict: 'approved' }),
      ...looks,
      ...listensFor({ every: 'changesRequested' }),
      host({ act: 'review', number: 2, author: 'sam', verdict: 'changes_requested', body: 'Not yet.' }),
      ...looks,
      ...listensFor({ every: 'pullRequestMerged', only: [{ field: 'target', match: 'is', value: 'main' }] }),
      host({ act: 'merge', number: 1 }),
      ...looks,
      ...listensFor({ every: 'pullRequestClosed' }),
      host({ act: 'close', number: 2 }),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on the default branch, moved and failing its checks',
    seed: 'fresh',
    folders,
    turns: { lead: times(2) },
    steps: [
      connects,
      ...opened,
      host(opens('Retry checkout'), opens('Send receipts')),
      make({ every: 'branchPushed' }),
      ...read,
      starts,
      host({ act: 'merge', number: 1 }),
      ...looks,
      page,
      ...listensFor({ every: 'branchChecksFailed' }),
      host({ act: 'merge', number: 2 }, { act: 'checksAt', sha: 'merge-2', state: 'failed' }),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on issues opened, assigned and labelled',
    seed: 'fresh',
    folders,
    turns: { lead: times(4) },
    steps: [
      connects,
      ...opened,
      host(issue(7, 'There before', { labels: ['area/export'] })),
      make({ every: 'issueOpened', only: [{ field: 'label', match: 'isNot', value: 'idea' }] }),
      ...read,
      starts,
      host(
        { act: 'clock', at: '2026-12-01T09:04:00.000Z' },
        issue(8, 'Export is broken', { labels: ['bug', 'area/export'] }),
        issue(9, 'A wish', { labels: ['idea'] }),
      ),
      ...looks,
      page,
      ...listensFor({ every: 'issueAssigned' }),
      host(issue(10, 'Sign in loops', { assigned: true })),
      ...looks,
      ...listensFor({ every: 'issueLabeled', label: 'bug' }),
      host(issue(11, 'Another bug', { labels: ['Bug'] })),
      ...looks,
      ...listensFor({ every: 'issueLabeled', label: '^area/(auth|billing)$', match: 'matches' }),
      host(issue(12, 'Refunds', { labels: ['area/billing', 'later'] }), issue(13, 'Loops', { labels: ['area/authors'] })),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation that never starts itself again, by the branch its own work moved, its pull request merged or an issue it filed',
    seed: 'fresh',
    folders,
    turns: { lead: times(4) },
    steps: [
      connects,
      ...opened,
      make({ every: 'branchPushed' }),
      ...read,
      starts,
      host(opens('Send receipts'), { act: 'merge', number: 1 }),
      ...looks,
      host(opens('Changelog')),
      { beside: [itsOwn(2)] },
      host({ act: 'merge', number: 2 }),
      ...looks,
      page,
      // Someone's push after is news again.
      host(opens('Round up'), { act: 'merge', number: 3 }),
      ...looks,
      page,
      ...listensFor({ every: 'pullRequestMerged' }),
      host(opens('Changelog'), opens('Refund')),
      { beside: [itsOwn(4)] },
      host({ act: 'merge', number: 4 }, { act: 'merge', number: 5 }),
      ...looks,
      page,
      ...listensFor({ every: 'issueOpened' }),
      { beside: [itFiled(9)] },
      host(issue(9, 'Follow up'), issue(10, 'Export is broken')),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on what happens, run now on the latest it hasn’t run on, or on nothing',
    seed: 'fresh',
    folders,
    turns: { lead: times(3) },
    steps: [
      connects,
      ...opened,
      make({ every: 'pullRequestOpened' }, false),
      ...read,
      runNow(),
      goesBy,
      page,
      host(opens('Retry checkout')),
      goesBy,
      host(opens('Send receipts')),
      runNow(),
      goesBy,
      goesBy,
      runNow(),
      goesBy,
      goesBy,
      page,
      runNow(),
      goesBy,
      page,
      // On, what it is asked to run on is seen from then: its own look doesn't run on it again.
      { call: 'TurnOnAutomation', with: { automationId: '$all.automations.0.id' } },
      goesBy,
      host(opens('Round up')),
      runNow(),
      goesBy,
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on what happens that nothing can run, or that can’t be read, said once an hour and found again after',
    seed: 'fresh',
    folders,
    turns: { lead: times(1) },
    steps: [
      ...opened,
      make({ every: 'pullRequestOpened' }),
      ...read,
      starts,
      ...looks,
      page,
      connects,
      ...looks,
      ...['codex', 'claude-code'].map((agentId): Step => ({ call: 'SetAgentOff', with: { agentId, off: true } })),
      host(opens('Retry checkout')),
      anHour,
      ...looks,
      ...looks,
      page,
      { call: 'SetAgentOff', with: { agentId: 'codex', off: false } },
      ...looks,
      page,
      // The network's own failures pass by themselves; a refusal waits on the person.
      ...listensFor({ every: 'branchPushed' }),
      host({ act: 'fail', method: 'branchHead', reason: 'unreachable' }),
      anHour,
      minutes(2),
      page,
      host({ act: 'fail', method: 'branchHead', reason: 'forbidden', message: 'Not yours.' }),
      ...looks,
      page,
      ...usageTold,
    ],
  },
  {
    name: 'an automation on each comment, a few a run: those said while all was paused, and those left over',
    seed: 'fresh',
    compared: ['answers', 'agents', ...compared],
    recordInAnyOrder: true,
    folders,
    turns: { lead: times(7) },
    steps: [
      connects,
      ...opened,
      host(opens('Retry checkout')),
      make({ every: 'pullRequestCommented' }),
      ...read,
      starts,
      pausesAll(true),
      host(
        ...Array.from({ length: 7 }, (_, n): HostActs[number] => ({ act: 'comment', number: 1, author: 'lee', body: `Comment ${n + 1}.` })),
        { act: 'push', number: 1, head: 'a'.repeat(40) },
      ),
      ...looks,
      page,
      pausesAll(false),
      ...looks,
      page,
      ...looks,
      page,
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on each pull request merged, never on one that merged long before, past where its first look read',
    seed: 'fresh',
    folders,
    turns: { lead: times(1) },
    steps: [
      connects,
      ...opened,
      host(
        ...Array.from({ length: 102 }, (_, n): ReadonlyArray<HostActs[number]> => [
          opens(`Change ${n + 1}`),
          { act: 'merge', number: n + 1 },
        ]).flat(),
      ),
      // Each took the host a second.
      minutes(10),
      make({ every: 'pullRequestMerged' }),
      ...read,
      starts,
      // Someone touches the first: the host lists it first again.
      host({ act: 'ready', number: 1 }),
      ...looks,
      page,
      host(opens('Send receipts'), { act: 'merge', number: 103 }),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on each pull request opened, never on one open before it was on, however many were',
    seed: 'fresh',
    folders,
    steps: [
      connects,
      ...opened,
      host(...Array.from({ length: 302 }, (_, n) => opens(`Change ${n + 1}`))),
      make({ every: 'pullRequestOpened' }),
      ...read,
      starts,
      host({ act: 'close', number: 302 }, { act: 'close', number: 301 }),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation on what happens, looking on where the clock was set back',
    seed: 'fresh',
    folders,
    turns: { lead: times(1) },
    steps: [
      connects,
      ...opened,
      make({ every: 'branchPushed' }),
      ...read,
      starts,
      minutes(-600),
      host(opens('Retry checkout'), { act: 'merge', number: 1 }),
      // What wakes the clock, which sleeps to a time long to come, as no computer's does.
      pausesAll(false),
      ...looks,
      page,
    ],
  },
  {
    name: 'an automation run now whose host is slow, and another that starts meanwhile',
    seed: 'fresh',
    compared: ['answers', 'agents', ...compared],
    recordInAnyOrder: true,
    folders,
    turns: { lead: times(2) },
    steps: [
      connects,
      ...opened,
      host(opens('Retry checkout')),
      make({ every: 'pullRequestOpened' }, false),
      { call: 'GetAutomations', with: { projectId }, keep: 'slow' },
      { ...make({ every: 'week', days: [1], at: '08:00' }, false), keep: 'other' } as Step,
      goesBy,
      host({ act: 'hold', method: 'listChanges' }),
      { ...runNow({}, '$slow.automations.0.id'), unanswered: 'slow' } as Step,
      runNow({}, '$other.automationId'),
      host({ act: 'letGo' }),
      { answered: 'slow' },
      goesBy,
      goesBy,
      { call: 'GetAutomation', with: { automationId: '$slow.automations.0.id' } },
      { call: 'GetAutomation', with: { automationId: '$other.automationId' } },
    ],
  },
]

/** What starts an automation as something happens on its project's code host or its tracker. */
export const automationEvents: ReadonlyArray<Scenario> = scenarios.map(inTime)
