import type { Scenario } from '../src/index'
import { atWork, commits, folders, models, ran, reached, started } from './pushes'
import { goesBy, type Step, works } from './turns'

const path = ['kestrel', 'api']
const link = (number: number) => `https://github.test/kestrel/api/pull/${number}`
const thread = '$project.coordinatorThreadId'

const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
/** What an agent does on the person's word, which their message in the turn at hand gives. */
const word = '$read_turn.messages.0'
const readsTurn = { call: 'read_turn' } as const

const says = (threadId: string, body: string): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })

/** What other people have on the harness's GitHub: one of its own people's, a draft from an outsider's fork, and one merged. */
const theirs: Step = {
  host: [
    { act: 'open', path, author: 'mara', title: 'Round up', body: 'It loses a cent.', source: 'mara/round' },
    { act: 'open', path, author: 'sam', title: 'Say whole cents', draft: true, member: false, fork: ['sam', 'api'], source: 'whole' },
    { act: 'open', path, author: 'mara', title: 'Old', state: 'merged' },
    {
      act: 'checks',
      number: 1,
      checks: [
        { name: 'verify', state: 'failed' },
        { name: 'e2e', state: 'failed' },
        { name: 'lint', state: 'passed' },
        { name: 'windows', state: 'running' },
      ],
    },
  ],
}

/** What agents do on the code host to pull requests, theirs and other people's, and what waits for the person's word. */
export const pullRequestActs: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that works on other people’s pull requests: runs checks again, brings one up to date, replies and edits, and moves them on the person’s word alone',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          does('rerun_check', { pull_request: '#1', check: 'Windows' }),
          does('rerun_check', { pull_request: '#1', check: 'unit' }, refused),
          does('rerun_check', { pull_request: 1 }),
          does('rerun_check', { pull_request: '#3' }, refused),
          does('rerun_check', { pull_request: '#9' }, refused),
          does('rerun_check', { pull_request: 'the first' }, refused),
          does('rerun_check', { repository: 'api' }),
          does('rerun_check', { pull_request: 'https://elsewhere.test/a/b/pull/1' }, refused),
          does('rerun_check', { pull_request: 'https://github.test/kestrel/other/pull/1' }, refused),
          does('rerun_check', { pull_request: 'https://github.test/kestrel/api/issues/12' }, refused),
          does('update_branch', { pull_request: '#1' }),
          does('update_branch', { pull_request: link(2) }),
          does('update_branch', { pull_request: '#3' }, refused),
          { say: 'I ran them again.' },
        ],
        [
          does('update_branch', { pull_request: '#1' }),
          does('reply_on_pull_request', { pull_request: '#1', body: 'Which way?\n\nCo-Authored-By: Claude <noreply@anthropic.com>' }),
          does('reply_on_pull_request', { pull_request: '#1', body: '  ' }, refused),
          does('reply_on_pull_request', { pull_request: '#2', body: 'Thank you.' }, refused),
          does('edit_pull_request', { pull_request: '#1' }, refused),
          does('edit_pull_request', { pull_request: '#1', title: 'Round  to the nearest', description: 'It keeps the cent.' }),
          does('edit_pull_request', { pull_request: '#1', title: 'Round to the nearest' }),
          does('edit_pull_request', { pull_request: '#1', description: ' ' }, refused),
          does('edit_pull_request', { pull_request: '#2', title: 'Whole cents' }, refused),
          does('edit_pull_request', { pull_request: '#3', title: 'Older' }, refused),
          does('mark_ready', { pull_request: '#2' }, refused),
          does('close_pull_request', { pull_request: '#1' }, refused),
          does('close_pull_request', { pull_request: '#1', message: 'input_none' }, refused),
          { say: 'The rest is theirs.' },
        ],
        [
          readsTurn,
          does('reply_on_pull_request', { pull_request: '#2', body: 'Thank you.', message: word }),
          does('edit_pull_request', { pull_request: '#2', title: 'Whole cents', message: word }),
          does('mark_ready', { pull_request: '#2', message: word }),
          does('mark_ready', { pull_request: '#2', message: word }),
          does('close_pull_request', { pull_request: '#2', message: word }),
          does('close_pull_request', { pull_request: '#2', message: word }),
          does('mark_ready', { pull_request: '#2', message: word }, refused),
          does('reopen_pull_request', { pull_request: '#2', message: word }),
          does('reopen_pull_request', { pull_request: '#2', message: word }),
          does('reopen_pull_request', { pull_request: '#3', message: word }, refused),
          { say: 'Done, as you said.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      theirs,
      { host: [{ act: 'behind', number: 1 }] },
      says(thread, 'Run what failed again.'),
      goesBy,
      { host: [{ act: 'behind', number: 1, conflicts: ['round.ts', 'cents.ts'] }] },
      says(thread, 'Answer them.'),
      goesBy,
      says(thread, 'Answer Sam, call it Whole cents, and get it ready. Then close it, no, open it again.'),
      goesBy,
    ],
  },
  {
    name: 'a lead that runs its pull request’s checks again, brings them to the person, replies on it and describes it again, as the coordinator renames it after',
    seed: 'fresh',
    folders,
    turns: {
      lead: [
        [
          does('rerun_check', {}, refused),
          does('hand_checks_to_person', { why: 'It fails on main too.' }, refused),
          does('reply_on_pull_request', { body: 'Yes.' }, refused),
          does('edit_pull_request', { title: 'Retry checkout' }, refused),
          { say: 'There is none yet.' },
        ],
        [{ say: 'As I said.' }],
        [
          does('rerun_check', { check: 'verify' }),
          does('rerun_check', { pull_request: 'web#3' }, refused),
          does('hand_checks_to_person', { why: '``' }, refused),
          does('reply_on_pull_request', { body: 'Up, as the bank does.' }),
          does('reply_on_pull_request', { body: 'Up, as the bank does.', pull_request: '#1' }),
          does('reply_on_pull_request', { body: 'Welcome.', pull_request: '#2' }, refused),
          { say: 'I answered.' },
        ],
        [
          does('edit_pull_request', {}, refused),
          does('edit_pull_request', { title: 'x'.repeat(61) }, refused),
          does('edit_pull_request', { title: 'Retry checkout', description: 'It tries again.' }),
          does('edit_pull_request', { title: 'Retry checkout', description: 'It tries again.', pull_request: 'api#1' }),
          does('edit_pull_request', { description: 'It tries again, twice.', pull_request: link(1) }),
          does('edit_pull_request', { title: 'Theirs', pull_request: 'web#3' }, refused),
          { say: 'It says so now.' },
        ],
        [
          does('hand_checks_to_person', { why: 'Fails on main too: `verify` times out!', fix: 'Raise its limit.' }),
          { say: 'It is yours.' },
        ],
      ],
      coordinator: [
        [
          does('edit_pull_request', { pull_request: '#1', title: 'Retry checkout twice', description: 'It tries twice.' }),
          does('edit_pull_request', { pull_request: '#1', title: 'Retry checkout three times' }),
          does('reply_on_pull_request', { pull_request: '#1', body: 'Merged soon.' }),
          does('close_pull_request', { pull_request: '#1' }),
          does('reopen_pull_request', { pull_request: '#1' }),
          { say: 'Renamed.' },
        ],
      ],
    },
    steps: [
      ...atWork,
      { byHand: [...started, reached, ...commits('a.txt', 'one')] },
      models,
      { beside: ran },
      { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } },
      says('$task.threadId', 'How does it stand?'),
      goesBy,
      { call: 'OpenChange', with: { taskId: '$task.id' } },
      {
        host: [
          { act: 'open', path, author: 'sam', title: 'Say whole cents', member: false, fork: ['sam', 'api'], source: 'whole' },
          { act: 'checks', number: 1, checks: [{ name: 'verify', state: 'failed' }] },
        ],
      },
      says('$task.threadId', 'And now?'),
      goesBy,
      says('$task.threadId', 'Say what it does.'),
      goesBy,
      // They fail still once they had time to show running again, which its lead is told, at work as that minute ends.
      goesBy,
      goesBy,
      works,
      ...Array.from({ length: 5 }, () => goesBy),
      says(thread, 'Call it what it does.'),
      goesBy,
    ],
  },
]
