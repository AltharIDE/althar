import type { Scenario } from '../src/index'
import { checks, folders, two } from './mergeLine'
import { goesBy, type Step } from './turns'

const thread = '$project.coordinatorThreadId'
const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const readsTurn = { call: 'read_turn' } as const
const readsErrands = { call: 'read_errands' } as const
const message = '$read_turn.messages.0'
/** The first of the thread's errands, and the step of it that merges. */
const step = { errand: '$read_errands.0.id', step: 'merge' } as const
const says = (threadId: string, body: string): Step => ({ call: 'Send', with: { threadId, body, disposition: 'after_current' } })
const starts: Step = { call: 'StartSession', with: { threadId: '$task.threadId', agentId: 'codex' } }
/** What is read of the host comes to the thread, and the turn it wakes ends. */
const looks = (times = 2): ReadonlyArray<Step> => Array.from({ length: times }, () => goesBy)

/**
 * Merges agents make, each on the person's word alone, once, at the head they saw. An agent says nothing after it asks for
 * one: the line's card comes to its thread from the sweep that follows, before its words or after.
 */
export const agentMerges: ReadonlyArray<Scenario> = [
  {
    name: 'a coordinator that merges pull requests on the person’s word alone, at the head they saw: at once where green, else once it is, its thread woken',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('merge_pull_request', { pull_request: '#1' }, refused),
          does('merge_pull_request', { pull_request: '#1', message: 'input_none' }, refused),
          does('merge_pull_request', { message }, refused),
          does('merge_pull_request', { pull_request: '#9', message }, refused),
          does('merge_pull_request', { pull_request: '#1', head: 'f'.repeat(40), message }, refused),
          does('merge_pull_request', { pull_request: '#1', head: 'head-1', message }),
          does('merge_pull_request', { pull_request: '#1', head: 'head-1', message }),
          readsErrands,
        ],
        [readsErrands, does('merge_pull_request', step), readsErrands],
        [readsTurn, does('merge_pull_request', { pull_request: '#1', message }), { say: 'It is in already.' }],
      ],
    },
    steps: [
      ...two,
      says(thread, 'Merge the first once it is green.'),
      goesBy,
      checks(1, 'passed'),
      ...looks(3),
      says(thread, 'Merge it.'),
      goesBy,
    ],
  },
  {
    name: 'a coordinator whose merge its checks send back, and which it takes out of the line',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [readsTurn, does('merge_pull_request', { pull_request: '#3', head: 'head-3', message })],
        [readsErrands, does('merge_pull_request', step)],
        [does('leave_queue', { pull_request: '#3' }), does('leave_queue', { pull_request: '#3' }), readsErrands, { say: 'It is out.' }],
      ],
    },
    steps: [
      ...two,
      // One no task follows: the line alone reads its checks.
      { host: [{ act: 'open', path: ['kestrel', 'api'], title: 'Round up', author: 'mara' }] },
      checks(3, 'running'),
      says(thread, 'Merge Mara’s once it is green.'),
      goesBy,
      checks(3, 'failed'),
      ...looks(3),
      checks(3, 'running'),
      ...looks(),
      says(thread, 'Take it out.'),
      goesBy,
    ],
  },
  {
    name: 'a lead that merges all of its task’s pull requests on the person’s word, one after another',
    seed: 'fresh',
    // The line, the listening and the turn's end go on beside each other once the first merges: what came of it is compared.
    compared: ['agents', 'database › errands', 'database › errand_steps', 'database › mutation_receipts', 'database › external_links'],
    folders,
    turns: {
      lead: [
        [{ say: 'I have read it.' }],
        [
          readsTurn,
          does('merge_pull_request', { message: 'input_none' }, refused),
          does('merge_pull_request', { message }),
          readsErrands,
          { say: 'One after another.' },
        ],
        [readsErrands, does('merge_pull_request', { errand: '$read_errands.0.id', step: 'merge-2' }), { say: 'Both are in.' }],
      ],
    },
    steps: [...two, checks(1, 'passed'), checks(2, 'passed'), goesBy, starts, goesBy, says('$task.threadId', 'Merge it all.'), ...looks(5)],
  },
  {
    name: 'a coordinator that merges into a branch with the host’s own queue: it goes in once green, and the host lands it',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          does('merge_pull_request', { pull_request: '#1', head: 'head-1', message }),
          does('merge_pull_request', { pull_request: '#2', head: 'head-2', message }),
          readsErrands,
        ],
      ],
    },
    steps: [
      ...two,
      { host: [{ act: 'queues' }] },
      checks(1, 'passed'),
      says(thread, 'Queue both.'),
      goesBy,
      { host: [{ act: 'merge', number: 1 }] },
      goesBy,
    ],
  },
]
