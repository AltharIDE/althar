import type { Scenario } from '../src/index'
import { MADE, reports, under } from './finishing'
import { folders, models } from './pushes'
import { goesBy, type Step } from './turns'

const thread = '$project.coordinatorThreadId'
const refused = { refused: true } as const
const does = (tool: string, input: Readonly<Record<string, unknown>> = {}, more: { readonly refused?: true } = {}) =>
  ({ call: tool, input, ...more }) as const
const readsTurn = { call: 'read_turn' } as const
const readsErrands = { call: 'read_errands' } as const
/** The person's message in the turn at hand, which gives their word, and the thread's first errand. */
const word = '$read_turn.messages.0'
const errand = '$read_errands.0.id'

const says = (body: string, more: { readonly as?: 'actor' } = {}): Step => ({
  call: 'Send',
  with: { threadId: thread, body, disposition: 'after_current' },
  ...more,
})

const project: Scenario['steps'] = [
  { watch: [] },
  { call: 'GrantWorkspaceFolder', with: { path: '$made.api' }, keep: 'folder' },
  { call: 'OpenProject', with: { grant: '$folder.grant' }, keep: 'project' },
  { call: 'CreateTask', with: { projectId: '$project.id', title: 'Retry checkout' }, keep: 'task' },
  { call: 'CreateTask', with: { projectId: '$project.id', title: 'Send receipts' }, keep: 'other' },
  { watch: [thread, '$task.threadId'] },
]

const waits = [{ kind: 'lead_done', target: 'retry-checkout', says: 'once its lead is done.' }]
/** A step that tells the task's lead something once it is done. */
const tells = (key = 'tell', more: Readonly<Record<string, unknown>> = {}) => ({
  key,
  tool: 'message_lead',
  taskId: 'retry-checkout',
  target: 'retry-checkout',
  says: 'Ask it for a note.',
  request: { task: 'retry-checkout', message: 'Leave a note.' },
  waits,
  ...more,
})
/** The same, of the task whose lead is at work. */
const on = { taskId: 'round-the-amounts', target: 'round-the-amounts', waits: [{ kind: 'lead_done', target: 'round-the-amounts' }] }
const keeps = (steps: ReadonlyArray<unknown>, more: { readonly refused?: true } = {}, message: string = word) =>
  does('keep_errand', { message, steps }, more)

const merge = (more: Readonly<Record<string, unknown>> = {}) =>
  tells('merge', {
    tool: 'merge_pull_request',
    target: 'task:retry-checkout',
    request: {},
    waits: [{ kind: 'task_pull_request', target: 'retry-checkout' }],
    ...more,
  })
const tag = (more: Readonly<Record<string, unknown>> = {}) => ({
  key: 'tag',
  tool: 'push_tag',
  target: 'kestrel/api tag v1.0.0',
  request: { tag: 'v1.0.0' },
  waits: [{ kind: 'task_merged', target: 'retry-checkout' }],
  ...more,
})

/** What the person asks for that takes more than one turn, kept, read, held, set going and called off by their agents. */
export const errands: ReadonlyArray<Scenario> = [
  {
    name: 'an errand kept on the person’s word, whose thread is woken once its wait is met, held for an objection and resumed on a fresh word',
    seed: 'fresh',
    folders: MADE,
    turns: {
      lead: [[{ commit: 'one.txt', message: 'Round the amounts' }, reports(), { say: 'Done.' }]],
      coordinator: [
        [
          readsTurn,
          readsErrands,
          keeps([tells('tell', on)], refused, 'input_none'),
          keeps([tells('tell', on), tells('again', { ...on, target: 'round-the-amounts twice', head: 'abc', branch: 'main' })]),
          // Unsure the first worked, it keeps it again: the same errand.
          keeps([tells('tell', on), tells('again', { ...on, target: 'round-the-amounts twice', head: 'abc', branch: 'main' })]),
          readsErrands,
          { say: 'Kept.' },
        ],
        // Its lead reported: news, which gives nobody's word.
        [readsTurn, readsErrands, does('resume_errand', { errand, message: 'input_none' }, refused), { say: 'I asked it.' }],
        [
          readsTurn,
          readsErrands,
          does('pause_errand', { errand, reason: 'Its review found something new. Ask the person’s word again.' }),
          does('pause_errand', { errand, reason: 'Again.' }),
          does('resume_errand', { errand, message: word }, refused),
          does('resume_errand', { errand: 'errand_none', message: word }, refused),
          readsErrands,
          { say: 'It waits for you.' },
        ],
        [
          readsTurn,
          readsErrands,
          does('resume_errand', { errand, message: word }),
          does('resume_errand', { errand, message: word }, refused),
          readsErrands,
          { say: 'On it goes.' },
        ],
        [
          readsTurn,
          readsErrands,
          does('cancel_errand', { errand, message: 'input_none' }, refused),
          does('cancel_errand', { errand, message: word }),
          does('cancel_errand', { errand, message: word }),
          does('pause_errand', { errand, reason: 'Too late.' }),
          readsErrands,
          { say: 'Called off.' },
        ],
      ],
    },
    steps: [
      models,
      // Its lead starts, reports and is done, which meets the wait of an errand kept after.
      ...under(['ledger']),
      goesBy,
      { watch: [thread] },
      says('Once the rounding is done, ask it for a note, twice.'),
      goesBy,
      goesBy,
      goesBy,
      says('Wait, its review found something.'),
      goesBy,
      says('Never mind, go ahead.'),
      goesBy,
      says('Forget it.'),
      goesBy,
    ],
  },
  {
    name: 'errands refused as they are kept: what Althar can’t watch, or doesn’t know, said to who keeps them',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          keeps([], refused),
          keeps([tells(), tells()], refused),
          keeps([tells('tell', { taskId: 'no-such-task' })], refused),
          keeps([tells('tell', { target: '' })], refused),
          keeps([tells('tell', { waits: [] })], refused),
          keeps([tells('tell', { waits: [{ kind: 'tomorrow', target: 'noon' }] })], refused),
          keeps([tells('tell', { waits: [{ kind: 'lead_done', target: ' ' }] })], refused),
          keeps([tells('tell', { waits: [{ kind: 'lead_done', target: 'no-such-task' }] })], refused),
          keeps([tells('tell', { waits: [{ kind: 'checks', target: 'main' }] })], refused),
          { say: 'It can’t be kept so.' },
        ],
        [
          readsTurn,
          keeps([merge({ target: 'https://github.test/kestrel/api/pull/1' })], refused),
          keeps([merge({ taskId: undefined })], refused),
          keeps([merge({ head: 'abc' })], refused),
          keeps([merge({ target: 'task:send-receipts' })], refused),
          keeps([merge({ request: { method: 'fast' } })], refused),
          keeps([merge({ request: { now: 'yes' } })], refused),
          keeps([merge({ request: { why: 'soon' } })], refused),
          keeps([merge({ waits: [{ kind: 'checks', target: 'main' }] })], refused),
          keeps([merge({ waits: [{ kind: 'task_pull_request', target: 'send-receipts' }] })], refused),
          keeps([merge({ waits: [{ kind: 'nothing', target: 'send-receipts' }] })], refused),
          keeps([tag({ target: 'v1.0.0' })], refused),
          keeps([tag({ request: {} })], refused),
          keeps([tag({ waits: [{ kind: 'run', target: 'v1.0.0' }] })], refused),
          keeps([tag({ waits: [{ kind: 'task_pull_request', target: 'retry-checkout' }] })], refused),
          keeps([tag({ tool: 'approve_release_run', target: 'kestrel/api tag v1.0.0 approval' })], refused),
          keeps([tag({ tool: 'publish_release', target: 'kestrel/api release v1.0.0' })], refused),
          does('keep_errand', { message: word, steps: [{ key: 'tag' }] }, refused),
          does('pause_errand', {}, refused),
          readsErrands,
          { say: 'Nor so.' },
        ],
        // A client on the local socket gives none of the person's word.
        [
          readsTurn,
          does('keep_errand', { message: '$read_turn.socketMessages.0', steps: [tells()] }, refused),
          { say: 'Not on that word.' },
        ],
      ],
    },
    steps: [
      ...project,
      says('Keep these for later.'),
      goesBy,
      says('And the merge, and the tag.'),
      goesBy,
      says('Ask it for a note once it is done.', { as: 'actor' }),
      goesBy,
    ],
  },
  {
    name: 'an errand whose task is discarded is held, and one that waits for days says so once',
    seed: 'fresh',
    folders,
    turns: {
      coordinator: [
        [
          readsTurn,
          keeps([tells('receipts', { taskId: 'send-receipts', waits: [{ kind: 'review_settled', target: 'send-receipts' }] })]),
          keeps([tells()]),
          readsErrands,
          { say: 'Kept, both.' },
        ],
        [readsErrands, { say: 'One is held.' }],
      ],
    },
    steps: [
      ...project,
      says('Ask both for a note once they are done.'),
      goesBy,
      { call: 'AbandonTask', with: { taskId: '$other.id' } },
      goesBy,
      { do: 'advance', ms: 3 * 86_400_000 },
      goesBy,
      goesBy,
      goesBy,
      goesBy,
      says('How do they stand?'),
      goesBy,
    ],
  },
]
