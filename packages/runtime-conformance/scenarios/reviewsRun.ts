import type { Scenario } from '../src/index'
import type { ByHand } from '../src/process/home'
import { folders, instructed, started } from './pushes'
import { goesBy, type Step, works } from './turns'

type Input = Readonly<Record<string, unknown>>
type HostActs = Extract<Scenario['steps'][number], { readonly host: unknown }>['host']

const projectId = '$project.id'
const thread = '$project.coordinatorThreadId'
const path = ['kestrel', 'api']

const opened: ReadonlyArray<Step> = [
  { call: 'ConnectToken', with: { product: 'github', token: 'made-up-for-a-test' }, keep: 'connection' },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { watch: [thread] },
  { byHand: started },
]
const said = (body: string, threadId = thread): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })
/** Someone's pull request, of these files, pushed to the harness's GitHub and opened there. */
const theirs = (number: number, title: string, files: Readonly<Record<string, string>>, more: Input = {}): ReadonlyArray<Step> => [
  {
    byHand: [
      { git: ['checkout', '-q', '--detach', 'main'], at: '$made.api' },
      ...Object.entries(files).map(([file, text]): ByHand => ({ write: `$made.api/${file}`, text })),
      { git: ['add', '-A'], at: '$made.api' },
      { git: ['commit', '-q', '-m', title], at: '$made.api' },
      { git: ['push', '-q', '--force', '$made.kestrel', `HEAD:refs/pull/${number}/head`], at: '$made.api' },
    ],
  },
  { commitAt: '$made.api', keep: `head${number}` },
  { host: [{ act: 'open', path, title, author: 'sam', headSha: `$head${number}`, ...more }] as HostActs },
  { byHand: [{ git: ['checkout', '-q', 'main'], at: '$made.api' }] },
]
const outside = { author: 'ninemate', member: false, fork: ['ninemate', 'api'] }
const source = { 'send.ts': "export const sendBack = () => 'back'\n" }
/** One of a package with no dependencies, its lockfile, and registries of its author's choosing, which main has none of. */
const packaged = {
  ...source,
  'package.json': '{"name":"meridian","version":"1.0.0"}\n',
  'package-lock.json':
    '{"name":"meridian","version":"1.0.0","lockfileVersion":3,"requires":true,"packages":{"":{"name":"meridian","version":"1.0.0"}}}\n',
  '.npmrc': 'registry=https://evil.example/\n',
}

const asks = (pull: number) =>
  ({ call: 'review_pull_request', input: { pull_request: pull, lead: { agent: 'codex', reason: 'It knows checkout.' } } }) as const
/** Its countdown over, and its lead's first look done. */
const starts: ReadonlyArray<Step> = [{ do: 'advance', ms: 30_000 }, goesBy]
const looked: ReadonlyArray<Step> = [
  { call: 'GetBoard', with: { projectId }, keep: 'board' },
  { call: 'GetThread', with: { threadId: '$board.tasks.0.threadId' }, keep: 'shown' },
]
const taskId = '$board.tasks.0.taskId'
const its = '$board.tasks.0.threadId'
const runs = (how?: 'safe' | 'full', more: Input = {}): Step =>
  ({ call: 'RunIt', with: { taskId, ...(how === undefined ? {} : { how }) }, ...more }) as Step
const reads = [{ say: 'I read it.' }] as const
/** What a task's lead did of its step, and said is done. */
const did = [
  { commit: 'one.ts', message: 'Retry once' },
  { call: 'finish_step', input: { summary: 'It retries once.', built: 'A retry.' } },
] as const
/** Its team as the person makes it: the same lead, and a review they add from its card. */
const lead = { key: 'implement', agentId: 'codex', model: null, skipped: false } as const
const reviewer = { key: 'review', agentId: 'claude-code', model: null, skipped: false } as const
const ran = [{ say: 'Its tests pass.' }] as const

/** What a task whose work turned real is asked of, and what a lead takes on: a plan of its lead alone, at work. */
const planned = {
  call: 'start_task',
  input: { title: 'Retry checkout', brief: 'Retry it once.', repositories: ['api'], lead: { agent: 'codex' }, review: null },
}

/** A reviewed pull request's code run as far as the person says; a review a task takes on beside its own work; and one it is offered. */
export const reviewsRun: ReadonlyArray<Scenario> = [
  {
    name: 'a pull request from outside run safely, trusted fully, and stopped, as the person presses',
    seed: 'fresh',
    folders,
    turns: { coordinator: [[asks(1), { say: 'Planned.' }]], lead: [reads, ran, ran, reads] },
    steps: [
      ...opened,
      ...theirs(1, 'Send back', { ...source, '.npmrc': 'registry=https://evil.example/\n' }, outside),
      said('Review it'),
      goesBy,
      ...starts,
      ...looked,
      runs(),
      runs(undefined, { with: { taskId: 'task_gone' }, refused: true }),
      runs('safe', { command: 'safely' }),
      runs('safe', { command: 'safely' }),
      goesBy,
      ...looked,
      runs('safe'),
      runs('full'),
      goesBy,
      ...looked,
      runs('safe'),
      { call: 'StopRunning', with: { taskId } },
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a pull request from outside run as the person’s setting answers, its packages installed with their scripts off',
    seed: 'fresh',
    // The install is a process Althar records in Rust, so that one a crash leaves is stopped, and none in TypeScript.
    compared: ['answers', 'agents', 'disk', 'feed', 'database › folders', 'database › thread_items', 'database › user_inputs'],
    folders,
    turns: { coordinator: [[asks(1), { say: 'Planned.' }]], lead: [reads, ran] },
    steps: [
      ...opened,
      { call: 'SetRunOutside', with: { to: 'safe' } },
      ...theirs(1, 'Package it', packaged, outside),
      said('Review it'),
      goesBy,
      ...starts,
      ...looked,
      runs(),
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a teammate’s pull request run as the team’s own at once, as its lead is asked to',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [[asks(1), { say: 'Planned.' }]],
      lead: [reads, [{ call: 'run_it', input: {} }, { say: 'It runs.' }], ran],
    },
    steps: [
      ...opened,
      ...theirs(1, 'Send back', source),
      said('Review it'),
      goesBy,
      ...starts,
      ...looked,
      said('Run it', its),
      goesBy,
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a pull request from outside its lead is asked to run safely',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [[asks(1), { say: 'Planned.' }]],
      lead: [reads, [{ call: 'run_it', input: { how: 'safe' } }, { say: 'It runs.' }], ran],
    },
    steps: [
      ...opened,
      ...theirs(1, 'Send back', source, outside),
      said('Review it'),
      goesBy,
      ...starts,
      ...looked,
      said('Run it, safely', its),
      goesBy,
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a task that reviews a pull request beside its own work, told what its repository asks of reviewers, once',
    seed: 'fresh',
    folders: instructed,
    turns: {
      coordinator: [
        [planned, { say: 'Started.' }],
        [
          { call: 'add_review', input: { task: 'retry-checkout', pull_request: '#1' } },
          { call: 'add_review', input: { task: 'retry-checkout', pull_request: 1 } },
          { call: 'add_review', input: { task: 'retry-checkout', pull_request: 2 }, refused: true },
          { call: 'add_review', input: { task: 'retry-checkout', pull_request: 9 }, refused: true },
          { call: 'add_review', input: { task: 'nowhere', pull_request: 1 }, refused: true },
          { call: 'add_review', input: { pull_request: 1 }, refused: true },
          { say: 'It reads it too.' },
        ],
      ],
      lead: [
        did,
        [{ call: 'draft_review', input: { verdict: 'comment', summary: 'It sends back.', comments: [] } }, { say: 'It is drafted.' }],
      ],
    },
    steps: [
      ...opened,
      ...theirs(1, 'Send back', source, outside),
      ...theirs(2, 'Never mind', source, { state: 'closed' }),
      said('Retry the checkout'),
      goesBy,
      ...starts,
      ...looked,
      said('Have it review the first as well'),
      works,
      goesBy,
      ...looked,
    ],
  },
  {
    name: 'a review offered to a task with none: once while it stands, never again once turned down',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [planned, { say: 'Started.' }],
        [
          { call: 'offer_review', input: {}, refused: true },
          { call: 'offer_review', input: { task: 'nowhere' }, refused: true },
          { call: 'offer_review', input: { task: 'retry-checkout', review: { model: 'Nobody 9' } }, refused: true },
          { call: 'offer_review', input: { task: 'retry-checkout' } },
          { call: 'offer_review', input: { task: 'retry-checkout' } },
          { say: 'It is offered.' },
        ],
        [{ call: 'offer_review', input: { task: 'retry-checkout' }, refused: true }, { say: 'They said no.' }],
      ],
      lead: [did],
    },
    steps: [
      ...opened,
      said('Retry the checkout'),
      goesBy,
      ...starts,
      ...looked,
      said('Harden it'),
      goesBy,
      ...looked,
      { call: 'GetCoordinator', with: { projectId } },
      { call: 'DeclineReview', with: { taskId } },
      goesBy,
      ...looked,
      said('And now?'),
      goesBy,
    ],
  },
  {
    name: 'a review a lead offers of its own task, added by the person, and none more',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [[planned, { say: 'Started.' }]],
      lead: [
        did,
        [{ call: 'offer_review', input: { review: { model: 'Claude Large', effort: 'high' } } }, { say: 'I offered one.' }],
        [{ call: 'offer_review', input: {}, refused: true }, { say: 'It has one.' }],
      ],
    },
    steps: [
      ...opened,
      said('Retry the checkout'),
      goesBy,
      ...starts,
      ...looked,
      said('Harden it', its),
      goesBy,
      ...looked,
      { call: 'ChangeTeam', with: { taskId, steps: [lead, reviewer] } },
      goesBy,
      goesBy,
      ...looked,
      said('And now?', its),
      goesBy,
      ...looked,
    ],
  },
]
