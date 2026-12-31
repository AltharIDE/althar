import type { Scenario } from '../src/index'
import type { Put } from '../src/scenario/tables'
import { compared, opens, theirs as theirBranch } from './attaching'
import { at, atWork, commits, folders, models, ran, reached, started } from './pushes'
import { goesBy, type Step } from './turns'

const path = ['kestrel', 'api']
const link = (number: number) => `https://github.test/kestrel/api/pull/${number}`
const thread = '$project.coordinatorThreadId'

const refused = { refused: true } as const
const reads = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const

const says = (threadId: string, body: string): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })
const log = ['one', 'FAIL rounds it', 'three', 'four'].join('\n')

/** What other people have on the harness's GitHub: one that fails and was spoken of, a draft from a fork, and one merged. */
const theirs: Step = {
  host: [
    {
      act: 'open',
      path,
      author: 'mara',
      title: 'Round up',
      body: 'It loses a cent.',
      source: 'mara/round',
      additions: 12,
      deletions: 3,
      changedFiles: 2,
    },
    { act: 'open', path, author: 'sam', title: 'Say "whole"\ncents', draft: true, fork: ['sam', 'api'], source: 'whole' },
    { act: 'open', path, author: 'mara', title: 'Old', state: 'merged' },
    {
      act: 'checks',
      number: 1,
      checks: [
        { name: 'verify', state: 'failed', log },
        { name: 'lint', state: 'passed' },
      ],
    },
    { act: 'comment', number: 1, author: 'lee', body: 'Why up?', path: 'round.ts', line: 3 },
    { act: 'review', number: 1, author: 'ada', verdict: 'changes_requested', body: 'It rounds twice.' },
    { act: 'comment', number: 1, author: 'coderabbitai[bot]', body: 'Consider a test.', bot: true },
    { act: 'conflict', number: 1, yes: true },
  ],
}

/** The issue the task came from, on the harness's GitHub. */
const from: Put = {
  into: 'external_links',
  row: {
    id: `xlink_${'8'.repeat(32)}`,
    project_id: '$project.id',
    created_at: at,
    updated_at: at,
    task_id: '$task.id',
    connection_id: '$connection.id',
    product: 'github',
    kind: 'issue',
    external_id: 'kestrel/api#12',
    ref: 'kestrel/api#12',
    key: '#12',
    url: 'https://github.test/kestrel/api/issues/12',
    snapshot: { title: 'Checkout gives up after one try', status: { name: 'Open', category: 'unstarted' } },
  },
}

/** What agents read of pull requests on their host, and which they link and attach. */
export const pullRequestReads: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that lists a project’s pull requests, reads one and its checks, whoever opened it, and attaches a task to one',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          reads('find_pull_requests'),
          reads('find_pull_requests', { state: 'all', text: 'o' }),
          reads('find_pull_requests', { author: 'mara', draft: false }),
          reads('find_pull_requests', { author: 'nobody' }),
          reads('read_pull_request', { pull_request: '#1' }),
          reads('read_pull_request', { pull_request: link(2) }),
          reads('read_pull_request', { pull_request: '3' }),
          reads('read_pull_request', { pull_request: '#9' }, refused),
          reads('read_pull_request', { pull_request: 'the first' }, refused),
          reads('read_pull_request', { pull_request: 'https://github.test/kestrel/other/pull/1' }, refused),
          reads('read_pull_request', { pull_request: 'https://github.test/kestrel/api/issues/12' }, refused),
          reads('read_pull_request', { pull_request: 'https://elsewhere.test/a/b/pull/1' }, refused),
          { say: 'I read them.' },
        ],
        [
          reads('read_checks'),
          reads('read_checks', { pull_request: 1 }),
          reads('read_checks', { pull_request: '#1', queue: true, ref: 'main' }),
          reads('read_checks', { pull_request: '#1', queue: true }),
          reads('read_checks', { pull_request: '#1', ref: 'main' }),
          reads('read_checks', { pull_request: '#1', check: 'verify', tail: 2 }),
          reads('read_checks', { pull_request: '#1', check: 'verify', grep: 'fail', context: 1 }),
          reads('read_check_log', { pull_request: '#1', check: 'Verify' }),
          reads('read_check_log', { pull_request: '#1', check: 'verify', from_line: 2 }),
          reads('read_check_log', { pull_request: '#1', check: 'unit' }, refused),
          reads('read_check_log', { pull_request: '#1', check: 'verify', queue: true }),
          reads('read_default_branch_checks'),
          reads('read_default_branch_checks', { repository: 'api', branch: ' release ' }),
          reads('read_default_branch_checks', { repository: 'web' }, refused),
          { say: 'And their checks.' },
        ],
        [
          reads('attach_pull_request', { task: 'no-such-task', pull_request: '#1' }, refused),
          reads('attach_pull_request', { task: 'retry-checkout', pull_request: 'the first' }, refused),
          reads('attach_pull_request', { task: 'retry-checkout', pull_request: '#3' }, refused),
          { say: 'Not those.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { watch: [thread] },
      theirs,
      says(thread, 'What is open?'),
      goesBy,
      says(thread, 'How do their checks stand?'),
      goesBy,
      says(thread, 'Attach the task to one of those.'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator that attaches a task to someone’s pull request: at once where the person asks, and asked of them first where a program does',
    seed: 'fresh',
    folders,
    compared,
    turns: {
      coordinator: [
        [reads('attach_pull_request', { task: 'retry-checkout', pull_request: '#1' }), { say: 'Shall I start it from there?' }],
        [
          reads('attach_pull_request', { task: 'retry-checkout', pull_request: link(1) }),
          reads('attach_pull_request', { task: 'retry-checkout', pull_request: '1', start_from_head: true }),
          { say: 'It follows it.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, ...theirBranch('sam/retry')] },
      ...opens('sam/retry'),
      { byHand: commits('mine.txt', 'mine') },
      { ...says(thread, 'Attach the task to PR 1.'), as: 'actor' } as Step,
      goesBy,
      says(thread, 'Go on, then.'),
      goesBy,
    ],
  },
  {
    name: 'a lead that reads its own pull request and its checks, and links it to the issue its task came from',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        [
          reads('read_pull_request', {}, refused),
          reads('read_checks', {}, refused),
          reads('read_check_log', { check: 'verify' }, refused),
          reads('read_default_branch_checks', {}, refused),
          reads('link_pull_request', {}, refused),
          { say: 'There is none yet.' },
        ],
        [{ say: 'As I said.' }],
        [
          reads('read_pull_request'),
          reads('read_checks'),
          reads('read_checks', { check: 'verify', tail: 1 }),
          reads('read_checks', { queue: true }),
          reads('read_checks', { ref: 'main' }),
          reads('read_check_log', { check: 'verify' }),
          reads('read_check_log', { check: 'nobody' }, refused),
          reads('read_default_branch_checks'),
          reads('link_pull_request'),
          reads('link_pull_request'),
          { say: 'I read it.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: [...ran, from] },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      says('$task.threadId', 'How does it stand?'),
      goesBy,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      {
        host: [
          { act: 'checks', number: 1, checks: [{ name: 'verify', state: 'passed', log }] },
          { act: 'comment', number: 1, author: 'lee', body: 'Why up?', member: false },
        ],
      },
      says('$task.threadId', 'And now?'),
      goesBy,
    ],
  },
]
