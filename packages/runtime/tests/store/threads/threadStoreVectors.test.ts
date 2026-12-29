import { type CommandEnvelope, type CommandId, type DeviceId, type ActorId, type ProjectId, type ThreadItemKind } from '@althar/domain'
import { Commands } from '@althar/persistence-sqlite'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { LeftOut } from '../../../src/agents/tools/workerMcp'
import { keepComments } from '../../../src/store/threads/canvasComments'
import { type Ended, lastDone } from '../../../src/store/threads/lastDone'
import { dropNote, editNote, keepNote, notesOf, sayNotes } from '../../../src/store/threads/notes'
import {
  addItem,
  moveToEnd,
  sayMissingMcp,
  transcript,
  transcriptEnd,
  transcriptLines,
  updateItem,
} from '../../../src/store/threads/threads'
import {
  at,
  BASE,
  DEVICE,
  idOf,
  itemRow,
  overStore,
  PERSON,
  PROJECT,
  READS,
  readRows,
  row,
  SESSION,
  TASK,
  THREAD,
  TURN,
} from '../../support/storeVectors'

/*
 * What is read of a thread as a store keeps it, its transcript and what its agent last did, and the small writers beside
 * it, a project's notes, the person's comments on canvases and the line for missing servers, for the Rust that does each to
 * do the same (apps/runtime/crates/store/src).
 */

const FILE = new URL('../../../../../apps/runtime/crates/store/tests/vectors/threadStore.json', import.meta.url)

const attention = (n: number, state: string, payload: unknown) =>
  row('attention_requests', {
    id: idOf('attn', n),
    project_id: PROJECT,
    task_id: TASK,
    kind: 'question',
    state,
    payload: JSON.stringify(payload),
    created_at: at(-30),
  })

const input = (n: number, state: string, more: Readonly<Record<string, string>> = {}) =>
  row('user_inputs', {
    id: idOf('input', n),
    project_id: PROJECT,
    thread_id: THREAD,
    sequence: n,
    command_id: idOf('cmd', n),
    disposition: 'queue',
    body: 'x',
    author_actor_id: PERSON,
    state,
    accepted_at: at(-30),
    ...more,
  })

const issueDraft = (n: number, state: string, more: Readonly<Record<string, string>> = {}) =>
  row('issue_drafts', {
    id: idOf('idr', n),
    project_id: PROJECT,
    thread_id: THREAD,
    connection_id: idOf('conn', 1),
    product: 'linear',
    tracker_name: 'Linear',
    container: 'c',
    container_name: 'C',
    title: `Issue ${n}`,
    body: 'b',
    state,
    drafted_by_actor_id: PERSON,
    created_at: at(-30),
    updated_at: at(-30),
    ...more,
  })

const reviewDraft = (n: number, state: string, more: Readonly<Record<string, string>> = {}) =>
  row('review_drafts', {
    id: idOf('rdr', n),
    project_id: PROJECT,
    task_id: TASK,
    thread_id: THREAD,
    connection_id: idOf('conn', 1),
    product: 'github',
    repository: 'a/b',
    number: 10 + n,
    url: 'https://code.test/a/b/pull/1',
    title: 'T',
    author: 'ada',
    outside: 0,
    head_commit: 'a'.repeat(40),
    suggested: 'approve',
    summary: 's',
    state,
    drafted_by_actor_id: PERSON,
    created_at: at(-30),
    updated_at: at(-30),
    ...more,
  })

const issueChanges = (n: number, state: string) =>
  row('issue_changes', {
    id: idOf('ich', n),
    project_id: PROJECT,
    thread_id: THREAD,
    state,
    proposed_by: 'lead',
    proposed_by_actor_id: PERSON,
    created_at: at(-30),
    updated_at: at(-30),
  })

const field = (id: string, question: string, more: object = {}) => ({
  id,
  question,
  type: 'choice',
  options: [
    { value: 'a', label: 'Option A' },
    { value: 'b', label: 'Option B' },
  ],
  multiple: false,
  required: true,
  ...more,
})

/** A thread with an item of each kind, in each way it is said. */
const SAID: ReadonlyArray<string> = (() => {
  const all: Array<string> = []
  const item = (kind: ThreadItemKind, content: unknown, more: Readonly<Record<string, string | number | null>> = {}) => {
    const n = all.length + 1
    const beside = kind === 'tool_call' ? { tool_call_id: `call ${n}` } : {}
    all.push(itemRow(n, kind, content, { provider_session_id: SESSION, ...beside, ...more }))
  }
  const person = (n: number, content: unknown) =>
    item('user_message', content, { user_input_id: idOf('input', n), provider_session_id: null })
  const card = (kind: ThreadItemKind, subject: string, content: unknown = {}) => item(kind, content, { subject_id: subject })
  person(1, { text: 'Do it' })
  person(2, { text: 'Look', pictures: [{}], files: [{ path: '/f/a.md' }] })
  person(3, { text: 'Look again', pictures: [{}, 1], files: [{ path: '/f/a.md' }, { name: 'none' }, { path: '/f/b.md' }] })
  person(4, { text: 'Waiting' })
  person(5, { text: 7 })
  item('agent_message', { text: 'On it.' })
  item('agent_message', { text: 'Said there.', brought: 'claude-code' })
  item('agent_message', { text: 'Said elsewhere.', brought: 'never heard of' })
  item('agent_message', { text: 'Of no session.' }, { provider_session_id: null })
  item('agent_message', { text: 'Undone.' }, { undone_at: at() })
  item('agent_message', '[1]')
  item('agent_thought', { text: 'Hm.' })
  item('tool_call', { title: 'npm test', status: 'completed' })
  item('tool_call', { title: 'npm test', status: 'failed', diagnostic: { text: 'It broke\nhere', truncated: false, redacted: true } })
  item('tool_call', { title: 'x', status: 'failed', diagnostic: { text: '' } })
  item('notice', { source: 'runtime', severity: 'info', title: 'Note', description: 'More' })
  item('notice', { source: 'runtime', severity: 'info', title: 'Alone' })
  item('notice', { source: 'runtime', severity: 'info', title: 'Codex could see 2 skills', role: 'skills' })
  item('pictures', { pictures: [{ caption: 'Before' }, { caption: 4 }, { caption: 'After' }, 'x'] })
  item('pictures', { pictures: [], brought: 'codex' })
  item('step_result', { step: 'review', verdict: 'approve', summary: 'Good.' }, { step: 'review' })
  item('step_result', { summary: 'Done.' })
  card('task', TASK, { taskId: TASK })
  card('task', idOf('task', 9), { taskId: idOf('task', 9) })
  card('issue_draft', idOf('idr', 1))
  card('issue_draft', idOf('idr', 2))
  card('issue_draft', idOf('idr', 3))
  card('review_draft', idOf('rdr', 1))
  card('review_draft', idOf('rdr', 2))
  card('review_draft', idOf('rdr', 3))
  card('issue_changes', idOf('ich', 1), {
    changesId: idOf('ich', 1),
    issues: [{ key: 'A-1', changes: [{ field: 'status', to: 'Done' }] }, { key: 'A-2', changes: 'none' }, 4],
  })
  card('issue_changes', idOf('ich', 1), { issues: 'none' })
  card('issue_changes', idOf('ich', 2), { issues: [] })
  const asked = [field('one', 'Which one?'), field('two', ''), field('three', 'Which?', { multiple: true, wordsField: 'more' })]
  card('question', idOf('attn', 1), { attentionId: idOf('attn', 1), message: 'Questions', fields: asked })
  card('question', idOf('attn', 2), { attentionId: idOf('attn', 2), message: 'Open', fields: asked })
  card('question', idOf('attn', 3), { attentionId: idOf('attn', 3), message: 'Never answered', fields: [] })
  card('question', idOf('attn', 4), { attentionId: idOf('attn', 4), message: 'No answers kept', fields: [], brought: 'codex' })
  card('question', idOf('attn', 9), { message: 'Of no call' })
  for (const content of [
    { count: 1, where: 'origin', state: 'pushed' },
    { count: 2, where: 'origin', state: 'replaced' },
    { count: 'x', where: 'origin', state: 'closed' },
    { count: 3, where: 'origin', state: 'open', blocked: 'rewritten' },
    { count: 3, where: 'origin', blocked: 'behind' },
    { count: 3, where: 'origin', blocked: 'unknown' },
    { count: 3, blocked: 'other' },
    {},
  ])
    item('push_request', content)
  for (const content of [
    { move: 'mark_done_now', slug: 'fix-it', state: 'open' },
    { move: 'stop', slug: 'fix-it', state: 'done' },
    { move: 'stop', slug: 'fix-it', state: 'declined' },
    { move: 'stop', slug: 'fix-it', state: 'said', said: 'Later' },
    {},
  ])
    item('task_ask', content)
  item('plan', { entries: [] })
  return [
    ...all,
    input(1, 'delivered'),
    input(2, 'delivered'),
    input(3, 'queued'),
    input(4, 'noted'),
    issueDraft(1, 'drafted'),
    issueDraft(2, 'filed', { issue_ref: 'r', issue_key: 'DEV-1', issue_url: 'https://tracker.test/DEV-1' }),
    reviewDraft(1, 'drafted'),
    reviewDraft(2, 'posted', { review_ref: 'r', review_url: 'https://code.test/r', decided_at: at(), verdict: 'comment' }),
    issueChanges(1, 'applied'),
    attention(1, 'answered', {
      answers: { one: { values: ['a', 'zed'] }, three: { values: ['b', 'a'], words: ' mine ' }, gone: { values: ['x'] } },
    }),
    attention(2, 'open', { answers: { one: { values: ['a'] } } }),
    attention(3, 'withdrawn', {}),
    attention(4, 'answered', {}),
  ]
})()

interface Part {
  readonly budget: number
  readonly agent?: string
  readonly waiting?: boolean
  readonly before?: number
  readonly kinds?: ReadonlyArray<ThreadItemKind>
  readonly last?: number
}

const PARTS: ReadonlyArray<Part> = [
  { budget: 100_000 },
  { budget: 100_000, agent: 'Codex', waiting: false },
  { budget: 60 },
  { budget: 60, before: 12 },
  { budget: 60, before: 0 },
  { budget: 25, before: 3 },
  { budget: 100_000, kinds: ['agent_message', 'user_message'], last: 3 },
  { budget: 100_000, last: 0 },
  { budget: 100_000, before: 1_000, last: 2 },
  { budget: 0, last: 2 },
]

/**
 * A long thread, whose end is read a page at a time: more items than a page holds, texts longer than is read of them, and
 * answers that what waits tells itself, or did.
 */
const LONG: ReadonlyArray<string> = (() => {
  const all: Array<string> = []
  const item = (kind: ThreadItemKind, content: unknown, more: Readonly<Record<string, string | null>> = {}) =>
    all.push(itemRow(all.length + 1, kind, content, { provider_session_id: SESSION, ...more }))
  for (let n = 1; n <= 230; n += 1)
    if (n % 9 === 4) item('agent_thought', { text: `Thinking of ${n}.` })
    else item('agent_message', { text: `Step ${n}: ${'watered the basil. '.repeat(n % 7)}` })
  const person = (n: number, text: string) => item('user_message', { text }, { user_input_id: idOf('input', n), provider_session_id: null })
  person(1, `${'é🌿 '.repeat(400)}The mint is next.`)
  person(2, 'Taken back')
  person(3, 'Said again since')
  person(4, 'Waiting still')
  item(
    'tool_call',
    { title: 'npm test', status: 'failed', rawInput: 'x'.repeat(3_000), diagnostic: { text: 'broke\n'.repeat(200) } },
    { tool_call_id: 'long' },
  )
  item('push_request', { count: 2, where: 'x'.repeat(5_000) })
  const asked = [
    field('one', 'Which one?', { multiple: true, wordsField: 'more' }),
    { id: 'two', question: 'Why?', type: 'text', options: [], multiple: false, required: false },
  ]
  for (let n = 1; n <= 8; n += 1)
    item('question', { attentionId: idOf('attn', n), message: 'Questions', fields: asked }, { subject_id: idOf('attn', n) })
  item('question', { attentionId: idOf('attn', 9), message: 'x'.repeat(5_000), fields: asked }, { subject_id: idOf('attn', 9) })
  item('notice', { source: 'runtime', severity: 'info', title: 'Note', description: 'More' })
  const answers = { one: { values: ['b', 'a', 'b', 'zed'], words: ' mine ' }, two: { values: [], words: 'why not. '.repeat(40) } }
  const telling = (n: number, state: string) =>
    row('work_items', {
      id: idOf('work', n),
      project_id: PROJECT,
      kind: 'call_closed',
      subject_type: 'attention_request',
      subject_id: idOf('attn', n),
      state,
      ...(state === 'claimed' ? { claimed_by_instance_id: idOf('rt', 1), lease_expires_at: at(30) } : {}),
      available_at: at(-30),
      updated_at: at(-30),
      created_at: at(-30),
    })
  return [
    ...all,
    input(1, 'delivered'),
    input(2, 'withdrawn'),
    input(3, 'superseded', { superseded_by_input_id: idOf('input', 5) }),
    input(4, 'queued'),
    input(5, 'delivered'),
    attention(1, 'answered', { answers }),
    attention(2, 'answered', { answers, waitsForPlace: at(-20) }),
    attention(3, 'answered', { answers, telling: idOf('work', 3) }),
    attention(4, 'answered', { answers, telling: idOf('work', 4) }),
    // As a release that named the launch there kept it.
    attention(5, 'answered', { answers, telling: idOf('rt', 9) }),
    attention(6, 'answered', { answers, telling: idOf('work', 3), toldAs: idOf('input', 4) }),
    attention(7, 'answered', { answers, telling: idOf('work', 3), toldAs: idOf('input', 5) }),
    attention(8, 'withdrawn', { answers }),
    attention(9, 'answered', { answers }),
    telling(3, 'claimed'),
    telling(4, 'done'),
  ]
})()

const ENDS: ReadonlyArray<Part> = [
  { budget: 100_000 },
  { budget: 100_000, agent: 'Codex', waiting: false },
  { budget: 1_000, waiting: false },
  { budget: 4_000 },
  { budget: 8_000, waiting: false },
  { budget: 90, waiting: false },
  { budget: 0 },
]

const attempt = (started: string | null) =>
  row('node_attempts', {
    id: idOf('natt', 1),
    project_id: PROJECT,
    node_id: idOf('node', 1),
    attempt_number: 1,
    run_attempt_id: idOf('ratt', 1),
    controller_generation: 1,
    state: 'failed',
    admitted_at: at(-38),
    started_at: started,
  })
const turn = row('turn_deliveries', {
  id: TURN,
  project_id: PROJECT,
  thread_id: THREAD,
  provider_session_id: SESSION,
  controller_generation: 1,
  state: 'completed',
  requested_at: at(-38),
})
const refusal = (n: number, call: string, reason: string | null, outcome = 'reject') => [
  row('permission_requests', {
    id: idOf('perm', n),
    project_id: PROJECT,
    provider_session_id: SESSION,
    tool_call_id: call,
    tool_kind: 'execute',
    title: 't',
    action_digest: 'd',
    state: 'decided',
    received_at: at(n),
  }),
  row('decisions', {
    id: idOf('dec', n),
    project_id: PROJECT,
    permission_request_id: idOf('perm', n),
    outcome,
    scope: 'once',
    reason,
    decided_by_actor_id: PERSON,
    decided_at: at(n),
  }),
]
const called = (n: number, content: unknown, more: Readonly<Record<string, string | null>> = {}) =>
  itemRow(n, 'tool_call', content, { provider_session_id: SESSION, tool_call_id: `c${n}`, ...more })
const saidIt = (n: number, text: unknown, more: Readonly<Record<string, string | null>> = {}) =>
  itemRow(n, 'agent_message', { text }, { provider_session_id: SESSION, ...more })

const WENT: Readonly<Record<string, { readonly seed: ReadonlyArray<string>; readonly turn?: Ended }>> = {
  'no turn': { seed: [attempt(null)] },
  'nothing done': { seed: [turn, attempt(null)] },
  'no attempt': { seed: [turn, called(1, { title: 'Before', status: 'completed' })] },
  'its last call and words': {
    seed: [
      turn,
      attempt(at(-37)),
      called(1, { title: 'Too early' }),
      called(4, { title: 'npm  run\nlint', status: 'completed' }),
      saidIt(5, 'All\n of it.'),
    ],
    turn: { errorClass: 'usage_limit' },
  },
  'a failed call, words said since undone': {
    seed: [
      turn,
      attempt(null),
      called(4, { title: 'npm test', status: 'failed' }),
      called(5, { title: 'x' }, { undone_at: at() }),
      saidIt(6, 'x', { undone_at: at() }),
    ],
    turn: { stopReason: 'max_tokens' },
  },
  'a call and words that say nothing': {
    seed: [turn, attempt(null), called(4, { title: ' ' }), saidIt(5, ' ')],
    turn: { errorClass: 'no such', failure: '  ' },
  },
  'what another session did': {
    seed: [turn, attempt(null), called(4, { title: 'x' }, { provider_session_id: idOf('sess', 3) })],
    turn: { errorClass: 'transient', failure: 'It went wrong' },
  },
  'a refusal comes first': {
    seed: [
      turn,
      attempt(null),
      called(4, { title: 'rm -rf x' }),
      called(5, { title: 'later' }),
      ...refusal(1, 'c4', 'Not here'),
      ...refusal(2, 'c4', 'Not\nthere'),
      ...refusal(3, 'c5', null, 'allow'),
    ],
    turn: { errorClass: 'context_full', stopReason: 'max_tokens' },
  },
  'a refusal of a call with no words, for no reason': {
    seed: [turn, attempt(null), called(4, {}), ...refusal(1, 'c4', ' '), saidIt(5, `${'long words '.repeat(40)}end`)],
    turn: { errorClass: 'session_lost' },
  },
  'signed out': { seed: [turn, attempt(null)], turn: { errorClass: 'auth_required' } },
  refused: { seed: [turn, attempt(null)], turn: { errorClass: 'invalid_request' } },
}

const NOTES_READ = {
  notes: 'SELECT id, body, created_by_actor_id, created_at, dropped_by_actor_id, dropped_at, revision FROM project_notes ORDER BY rowid',
  events: 'SELECT aggregate_type, aggregate_id, type, payload, actor_id, command_id FROM record_events ORDER BY rowid',
  feed: READS.feed,
  receipts: 'SELECT command_id, command_type, project_id, result FROM command_receipts ORDER BY rowid',
} as const

type NoteStep =
  | { readonly do: 'keep'; readonly command: number; readonly body: string }
  | { readonly do: 'edit'; readonly command: number; readonly note: string; readonly body: string }
  | { readonly do: 'drop'; readonly command: number; readonly note: string }

const envelope = (command: number, commandType: string): CommandEnvelope => ({
  actorId: PERSON as ActorId,
  commandId: idOf('cmd', command) as CommandId,
  commandType,
  schemaVersion: 1,
  deviceId: DEVICE as DeviceId,
  issuedAt: at(0) as CommandEnvelope['issuedAt'],
  payload: {},
})

const note = (n: number, more: Readonly<Record<string, string>> = {}) =>
  row('project_notes', {
    id: idOf('note', n),
    project_id: PROJECT,
    body: `Note ${n}`,
    created_by_actor_id: PERSON,
    created_at: at(-30),
    ...more,
  })

const NOTES: Readonly<Record<string, { readonly seed: ReadonlyArray<string>; readonly steps: ReadonlyArray<NoteStep> }>> = {
  'kept, said again, edited and dropped': {
    seed: [
      row('actors', { id: idOf('act', 5), kind: 'agent', display_name: 'Codex', agent_id: 'codex', created_at: at(-60) }),
      note(1, { created_by_actor_id: idOf('act', 5) }),
      note(2, { dropped_at: at(-20), dropped_by_actor_id: PERSON }),
    ],
    steps: [
      { do: 'keep', command: 1, body: '  Issue drafts\n need  a card ' },
      { do: 'keep', command: 1, body: 'Issue drafts need a card' },
      { do: 'keep', command: 2, body: 'issue DRAFTS need a card' },
      { do: 'keep', command: 3, body: 'Note 2' },
      { do: 'keep', command: 4, body: ' \n ' },
      { do: 'keep', command: 5, body: 'é'.repeat(501) },
      { do: 'edit', command: 6, note: idOf('note', 1), body: 'Note  one' },
      { do: 'edit', command: 7, note: idOf('note', 1), body: 'Note one' },
      { do: 'edit', command: 8, note: idOf('note', 2), body: 'x' },
      { do: 'edit', command: 9, note: idOf('note', 7), body: 'x' },
      { do: 'edit', command: 10, note: idOf('note', 1), body: '' },
      { do: 'drop', command: 11, note: idOf('note', 1) },
      { do: 'drop', command: 12, note: idOf('note', 1) },
      { do: 'drop', command: 13, note: idOf('note', 7) },
    ],
  },
  'no more than are kept': {
    seed: Array.from({ length: 40 }, (_, n) => note(n + 1)),
    steps: [
      { do: 'keep', command: 1, body: 'One more' },
      { do: 'keep', command: 2, body: 'note 3' },
      { do: 'drop', command: 3, note: idOf('note', 3) },
      { do: 'keep', command: 4, body: 'One more' },
    ],
  },
}

/** A canvas with a second version. */
const canvas = (n: number, project = PROJECT) => {
  const made = { title: 'Flow', kind: 'svg', created_at: at(-30) }
  return [
    row('canvases', { id: idOf('cnv', n), project_id: project, name: `flow-${n}`, created_by_actor_id: PERSON, ...made }),
    row('canvas_versions', {
      canvas_id: idOf('cnv', n),
      number: 2,
      manifest: 'a'.repeat(64),
      entry: 'flow.svg',
      entry_sha256: 'b'.repeat(64),
      files: 1,
      bytes: 1,
      actor_id: PERSON,
      thread_id: THREAD,
      ...made,
    }),
  ]
}

/** What the person's message sends with it, by canvas, version, anchor and words. */
const SENT: Readonly<Record<string, ReadonlyArray<readonly [canvas: number, version: number, anchor: unknown, body: string]>>> = {
  'on two canvases': [
    [2, 2, { x: 0.5, y: 1, of: { file: 'flow.svg' } }, 'Here'],
    [1, 2, { line: 3 }, `${'é'.repeat(1_999)}xyz`],
    [2, 2, {}, ''],
  ],
  'on a version there is none of': [
    [1, 2, {}, 'Kept with the rest or not at all'],
    [1, 3, {}, 'x'],
  ],
  'on another project’s canvas': [[3, 2, {}, 'x']],
}

type Write =
  | {
      readonly do: 'add'
      readonly kind: ThreadItemKind
      readonly content: unknown
      readonly links?: { readonly id?: string; readonly userInputId?: string; readonly toolCallId?: string }
    }
  | { readonly do: 'update'; readonly id: string; readonly kind: ThreadItemKind; readonly content: unknown; readonly quiet?: true }
  | { readonly do: 'move'; readonly id: string; readonly after: ReadonlyArray<string> }

const ask = idOf('item', 1)
const card = idOf('item', 2)
const ran = idOf('item', 3)

/** Items written in turn: what the person asked and what a lead reported find the task, a card stands for its record. */
const WRITES: ReadonlyArray<Write> = [
  {
    do: 'add',
    kind: 'user_message',
    content: { text: 'Fix the total\u2028 of the cart' },
    links: { id: ask, userInputId: idOf('input', 1) },
  },
  { do: 'add', kind: 'task', content: { taskId: TASK }, links: { id: card } },
  { do: 'move', id: card, after: [] },
  { do: 'add', kind: 'tool_call', content: { title: 'ls', kind: 'execute', status: 'in_progress' }, links: { id: ran, toolCallId: 'c' } },
  {
    do: 'update',
    id: ran,
    kind: 'tool_call',
    content: { title: 'ls', kind: 'edit', status: 'completed', locations: [{ path: 'src/a.ts' }] },
    quiet: true,
  },
  { do: 'add', kind: 'step_result', content: { step: 'implement', round: 1, summary: 'It rounds down', verdict: 'done' } },
  { do: 'move', id: ran, after: [ask] },
  { do: 'move', id: card, after: [ran] },
  { do: 'move', id: card, after: [ran] },
  { do: 'update', id: card, kind: 'task', content: { taskId: '' } },
  { do: 'move', id: idOf('item', 9), after: [] },
]

describe.skipIf(process.platform === 'win32')('a thread as its store keeps it', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  it.effect('reads as text', () =>
    Effect.gen(function* () {
      const input = { seed: [...BASE, ...SAID], parts: PARTS }
      const output = yield* overStore(input, () =>
        Effect.gen(function* () {
          const lines = yield* transcriptLines(THREAD)
          const parts: Array<unknown> = []
          for (const { budget, ...options } of PARTS) parts.push(yield* transcript(THREAD, budget, options))
          return { lines, parts }
        }),
      )
      vector('transcript', input, output)
    }),
  )

  for (const [name, said] of Object.entries({ 'of each kind': SAID, 'longer than a page': LONG }))
    it.effect(`reads from its end: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: [...BASE, ...said], ends: ENDS }
        const output = yield* overStore(input, () =>
          Effect.forEach(ENDS, ({ budget, ...options }) => transcriptEnd(THREAD, budget, options)),
        )
        vector(`its end: ${name}`, input, output)
      }),
    )

  for (const [name, { seed, turn = {} }] of Object.entries(WENT))
    it.effect(`says what its agent last did: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: [...BASE, ...seed], failed: { attemptId: idOf('natt', 1), turnId: TURN }, turn }
        vector(`last done: ${name}`, input, yield* overStore(input, () => lastDone(THREAD, input.failed, turn)))
      }),
    )

  for (const [name, { seed, steps }] of Object.entries(NOTES))
    it.effect(`keeps a project's notes: ${name}`, () =>
      Effect.gen(function* () {
        const input = { seed: [...BASE, ...seed], steps, reads: NOTES_READ }
        const output = yield* overStore(input, () =>
          Effect.gen(function* () {
            const after: Array<unknown> = []
            for (const step of steps) {
              const done =
                step.do === 'keep'
                  ? keepNote({ envelope: envelope(step.command, 'KeepNote'), projectId: PROJECT as ProjectId, body: step.body })
                  : step.do === 'edit'
                    ? editNote({ envelope: envelope(step.command, 'EditNote'), projectId: PROJECT, noteId: step.note, body: step.body })
                    : dropNote({ envelope: envelope(step.command, 'DropNote'), projectId: PROJECT, noteId: step.note })
              after.push(
                yield* Effect.match(done, {
                  onSuccess: (kept) => (kept === undefined ? 'done' : kept) as unknown,
                  onFailure: (error) => ({ refused: error }) as unknown,
                }),
              )
            }
            const said = sayNotes(yield* notesOf(PROJECT))
            return { after, said, ...(yield* readRows(NOTES_READ)) }
          }).pipe(Effect.provide(Commands.layer)),
        )
        vector(`notes: ${name}`, input, output)
      }),
    )

  it.effect('writes items, and what they are found by', () =>
    Effect.gen(function* () {
      const reads = {
        ...READS,
        search: 'SELECT task_id, project_id, title, asked, summaries, refs, files, changed_at FROM task_search_rows ORDER BY task_id',
        of: 'SELECT id, user_input_id, delivery_id, provider_session_id FROM thread_items ORDER BY sequence',
      }
      const input_ = { seed: [...BASE, input(1, 'queued'), turn], steps: WRITES, reads }
      const output = yield* overStore(input_, () =>
        Effect.gen(function* () {
          const place = { projectId: PROJECT as ProjectId, threadId: THREAD, sessionId: SESSION, deliveryId: TURN }
          for (const write of WRITES)
            if (write.do === 'add') yield* addItem(place, write.kind, write.content as never, write.links)
            else if (write.do === 'update')
              yield* updateItem(place.projectId, write.id, write.kind, write.content as never, { logged: write.quiet !== true })
            else yield* moveToEnd(place.projectId, THREAD, write.id, write.after)
          return yield* readRows(reads)
        }),
      )
      vector('items', input_, output)
    }),
  )

  it.effect('says once which servers a worker lacks', () =>
    Effect.gen(function* () {
      const linear: LeftOut = { name: 'linear', why: 'update' }
      const github: LeftOut = { name: 'github', why: 'missing', program: 'gh-mcp' }
      const steps: ReadonlyArray<{ readonly worker: string | null; readonly left: ReadonlyArray<LeftOut> }> = [
        { worker: 'one', left: [] },
        { worker: 'one', left: [linear, github] },
        { worker: 'one', left: [github, linear] },
        { worker: null, left: [linear] },
        { worker: 'one', left: [linear, github] },
        { worker: 'two', left: [linear, github] },
      ]
      const input = { seed: BASE, steps, reads: { ...READS, thread: 'SELECT worker_mcp_missing FROM threads ORDER BY id' } }
      const output = yield* overStore(input, () =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          for (const { worker, left } of steps)
            yield* sql.withTransaction(sayMissingMcp({ projectId: PROJECT as ProjectId, threadId: THREAD }, worker, 'Studio', left))
          return yield* readRows(input.reads)
        }),
      )
      vector('missing servers', input, output)
    }),
  )

  for (const [name, all] of Object.entries(SENT))
    it.effect(`keeps the person's comments ${name}`, () =>
      Effect.gen(function* () {
        const comments = all.map(([n, version, anchor, body]) => ({ canvasId: idOf('cnv', n), version, anchor, body }))
        const reads = {
          comments:
            'SELECT id, canvas_id, version, anchor, body, author_actor_id, user_input_id, thread_id, position, created_at FROM canvas_comments ORDER BY position',
          feed: READS.feed,
        }
        const input_ = { seed: [...BASE, input(1, 'accepted'), ...canvas(1), ...canvas(2), ...canvas(3, idOf('proj', 2))], comments, reads }
        const output = yield* overStore(input_, () =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const sending = { projectId: PROJECT, threadId: THREAD, inputId: idOf('input', 1), actorId: PERSON }
            const done = yield* sql.withTransaction(keepComments({ ...sending, comments: comments as never })).pipe(
              Effect.as('kept' as unknown),
              Effect.catch((refused) => Effect.succeed({ refused } as unknown)),
            )
            return { done, ...(yield* readRows(reads)) }
          }),
        )
        vector(`canvas comments ${name}`, input_, output)
      }),
    )
})
