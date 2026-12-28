import { dirname, join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Models } from '../../../src/agents/models/models'
import { Policies } from '../../../src/policy/policies'
import { makeSessionBriefs } from '../../../src/sessions/briefs/briefs'
import type {
  CoordinatorThread,
  ReviewThread,
  Running,
  Store,
  TaskRepository,
  TaskThread,
  ThreadContext,
  Why,
} from '../../../src/sessions/state'
import { evidenceForReview } from '../../../src/store/artifacts/evidence'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import {
  ACTORS,
  attentionRow,
  bindingRow,
  changeRow,
  committed,
  COORDINATOR_ACTOR,
  decisionRow,
  errandRows,
  eventRows,
  FIRST_COMMIT,
  folderRow,
  helperRow,
  inputRow,
  INSTANCE,
  instructionRow,
  linkRow,
  locationRow,
  type Made,
  makeRepository,
  noteRow,
  OTHER_TASK,
  OTHER_THREAD,
  planRow,
  policyRow,
  runRow,
  STARTED,
  stepRows,
  taskRow,
  threadRow,
  turnRow,
} from '../../support/sessionSeeds'
import {
  at,
  BASE,
  COORDINATOR,
  DEVICE,
  idOf,
  itemRow,
  overStore,
  PERSON,
  placed,
  PROJECT,
  row,
  TASK,
  THREAD,
} from '../../support/storeVectors'

/*
 * What each session is told as it starts, whole, for the Rust that tells it to say the same
 * (apps/runtime/crates/sessions/src/briefs). Both sides put the same rows in a new store, make the same repositories, and
 * brief the same thread. A paragraph two briefs share is kept once, in the first vector, and named by its place there.
 * Linux's words, as the vectors are made there: what this computer is called differs by its system (`thisDevice`).
 */

const FILE = new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/briefs.json', import.meta.url)

interface Case {
  readonly seed?: ReadonlyArray<string>
  readonly repositories?: Readonly<Record<string, ReadonlyArray<Made>>>
  readonly thread: ThreadContext
  /** A brief as a session starts, after a compaction, for an aside that became work, or a coordinator's that was lost. */
  readonly asks?: 'compaction' | 'work' | 'handover'
  readonly why?: Why
  /** Threads an agent is at work on. */
  readonly working?: ReadonlyArray<string>
  /** The agents' names and models can't be read. */
  readonly unnamed?: boolean
}

/** A text with the long words a case is given said as it says them, `‹words×n›`, where they are said several times on end. */
const shortened = (text: string, given: string) =>
  [...new Set([...given.matchAll(/‹([^×›]*)×(\d+)›/g)].flatMap(([, words = '', times]) => (Number(times) > 3 ? [words] : [])))].reduce(
    (said, words) =>
      said.replace(
        new RegExp(`(?:${words.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}){3,}`, 'g'),
        (run) => `‹${words}×${run.length / words.length}›`,
      ),
    text,
  )

/** What the agents offer, as a session's models are named from it. */
const AGENTS = [
  { id: 'codex', name: 'Codex', models: [{ id: 'large', name: 'Large' }] },
  { id: 'claude', name: 'Claude Code', models: [{ id: 'default', name: 'Default (Swift 2)' }] },
  { id: 'quiet', name: 'Quiet', models: [] },
]

const agents = Layer.succeed(Agents, { list: AGENTS.map(({ id, name }) => ({ definition: { id, name } })) } as never)
const models = (unnamed: boolean) =>
  Layer.succeed(Models, {
    catalog: unnamed
      ? Effect.die('no models')
      : Effect.succeed(AGENTS.map(({ id, models: offered }) => ({ agentId: id, models: offered }))),
  } as never)

const copy = (more: Partial<TaskRepository> = {}): TaskRepository => ({
  name: 'app',
  role: 'primary',
  worktree: '$FOLDER/app',
  branch: 'althar/fix-the-total',
  branched: 1,
  baseRef: 'main',
  baseCommit: FIRST_COMMIT,
  defaultBranch: 'main',
  toward: null,
  within: null,
  local: 0,
  ...more,
})

const API = copy({ name: 'api', role: 'backend', worktree: '$FOLDER/api' })

const lead = (more: Partial<TaskThread> = {}, repositories: ReadonlyArray<TaskRepository> = [copy()]): TaskThread =>
  ({
    role: 'task',
    threadId: THREAD,
    projectId: PROJECT,
    taskId: TASK,
    title: 'Fix the total',
    description: '',
    request: null,
    worktree: '$FOLDER/app',
    branch: 'althar/fix-the-total',
    baseRef: 'main',
    baseCommit: FIRST_COMMIT,
    defaultBranch: 'main',
    repositories,
    cwd: repositories.length > 1 ? '$FOLDER' : '$FOLDER/app',
    review: null,
    ...more,
  }) as TaskThread

const reviewer = (more: Partial<ReviewThread> = {}, repositories: ReadonlyArray<TaskRepository> = [copy()]): ReviewThread =>
  ({
    role: 'reviewer',
    threadId: OTHER_THREAD,
    projectId: PROJECT,
    taskId: TASK,
    title: 'Fix the total',
    description: 'It is one too many.',
    request: null,
    repositories,
    cwd: '$FOLDER',
    ...more,
  }) as ReviewThread

const coordinator = (repositories: CoordinatorThread['folder']['repositories'] = []): CoordinatorThread =>
  ({
    role: 'coordinator',
    threadId: COORDINATOR,
    projectId: PROJECT,
    projectName: 'Checkout',
    folder: { folder: '$FOLDER', repositories },
  }) as CoordinatorThread

const APP: Readonly<Record<string, ReadonlyArray<Made>>> = { app: STARTED }

/** Work on the task's branch: a commit, and more that isn't committed. */
const WORKED: ReadonlyArray<Made> = [
  ...STARTED,
  ['git', 'switch', '-q', '-c', 'althar/fix-the-total'],
  ...committed('Count from zero', { 'src/total.ts': 'export const total = 0\n' }),
  ['write', 'src/more.ts', 'export {}\n'],
]

const START: Why = { kind: 'start' }

/** What was said in the task's thread, and by whom. */
const SAID: ReadonlyArray<string> = [
  inputRow(1, { body: 'Fix the total' }),
  itemRow(1, 'user_message', { text: 'Fix the total' }, { user_input_id: idOf('input', 1) }),
  itemRow(2, 'agent_message', { text: 'It counts one too many.' }),
]

const PULL = 'https://github.com/acme/app/pull/12'

const REVIEWED = {
  repository: ['acme', 'app'],
  number: 12,
  url: PULL,
  title: 'Count from zero',
  author: 'someone',
  member: true,
  fork: null,
  outside: false,
  head: 'a'.repeat(40),
  base: 'main',
  baseCommit: 'b'.repeat(40),
  additions: 3,
  deletions: 1,
  changedFiles: 1,
  words: { noun: 'pull request', short: 'PR', prefix: '#' },
}

const LEADS: Readonly<Record<string, Case>> = {
  'a task with nothing beside it': { repositories: APP, thread: lead(), why: START },
  'a task in no repository': { thread: lead({}, []), why: START },
  'a task with everything a brief says': {
    seed: [
      ...ACTORS,
      ...SAID,
      policyRow(1, { source: 'person', resolveConflicts: false, pushCommits: false }),
      instructionRow('everywhere', 'Keep it short.'),
      instructionRow('project', 'Run the tests first.'),
      noteRow(1, { body: 'Totals are in cents.' }),
      bindingRow(1),
      bindingRow(2, { display_name: 'docs', role: 'docs' }),
      locationRow(1),
      locationRow(2),
      folderRow(1),
      ...errandRows(1, {}, [{ task_id: TASK, waits: JSON.stringify([{ kind: 'task_merged', target: 'fix-the-total' }]) }]),
      ...errandRows(2, {}, [{ task_id: OTHER_TASK }]),
      itemRow(3, 'plan', {
        entries: [
          { content: 'Find it', status: 'completed' },
          { content: 'Fix it', status: 'pending' },
        ],
      }),
      `UPDATE tasks SET request = 'Fix both totals' WHERE id = '${TASK}'`,
      taskRow(2, { title: 'Fix the other total', slug: 'fix-the-other-total', request: 'Fix both totals' }),
      threadRow(3, { task_id: OTHER_TASK }),
      turnRow(9, { thread_id: COORDINATOR, requested_at: at(-55), ended_at: null }),
    ],
    repositories: { app: WORKED },
    thread: lead({ description: 'It is one too many.', request: 'Fix both totals' }, [
      copy({ within: 'packages/total', toward: 'release/1.0' }),
    ]),
    why: { kind: 'takeover', from: 'Codex' } as Why,
  },
  'a task settled, asked again': {
    seed: [
      `UPDATE tasks SET state = 'done', settled_at = '${at()}', resolve_conflicts = 1 WHERE id = '${TASK}'`,
      policyRow(1, { source: 'person', resolveConflicts: false }),
    ],
    repositories: APP,
    thread: lead(),
    why: START,
  },
  'a task whose agent nobody knows took over from': { repositories: { app: WORKED }, thread: lead(), why: { kind: 'takeover' } as Why },
  'a task whose session was lost': { repositories: { app: WORKED }, thread: lead(), why: { kind: 'handover', lost: true } as Why },
  'a task whose folder moved': { repositories: APP, thread: lead(), why: { kind: 'handover' } as Why },
  'a long thread and much that changed': {
    seed: [itemRow(1, 'agent_message', { text: '‹long words ×4000›' }), itemRow(2, 'agent_message', { text: '‹more words ×2000›' })],
    repositories: {
      app: [
        ...STARTED,
        ...Array.from({ length: 80 }, (_, n) => ['write', `src/${'a-long-name-'.repeat(8)}${String(n).padStart(2, '0')}.ts`, 'words\n']),
      ],
    },
    thread: lead({}, [copy({ baseCommit: null })]),
    why: { kind: 'takeover' } as Why,
  },
  'several repositories': {
    seed: [linkRow(1, { url: PULL }), folderRow(1), changeRow(1, { pull_request_url: PULL, head_commit: 'c'.repeat(40) })],
    repositories: { app: WORKED, api: WORKED },
    thread: lead({}, [copy(), API]),
    why: { kind: 'handover', lost: true } as Why,
  },
  'several checkouts, starting': {
    repositories: { app: STARTED, api: STARTED },
    thread: lead({}, [copy({ local: 1, toward: 'release/1.0' }), { ...API, local: 1, toward: 'release/2.0' }]),
    why: START,
  },
  'several worktrees, starting': { repositories: { app: STARTED, api: STARTED }, thread: lead({}, [copy(), API]), why: START },
  'a checkout': { repositories: APP, thread: lead({}, [copy({ local: 1 })]), why: { kind: 'takeover' } as Why },
  'a checkout, starting': { repositories: APP, thread: lead({}, [copy({ local: 1, branched: 0 })]), why: START },
  'several changes of one repository': {
    repositories: { app: STARTED, next: STARTED },
    thread: lead({}, [copy(), copy({ worktree: '$FOLDER/next', branch: 'althar/next', change: 'Round it' })]),
    why: START,
  },
  'several changes of several repositories, one checked out': {
    repositories: { app: STARTED, api: STARTED },
    thread: lead({}, [copy({ local: 1 }), { ...API, change: 'Round it' }]),
    why: { kind: 'takeover' } as Why,
  },
  'a quick task with no branch yet': {
    seed: [...ACTORS, planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, here: true }) })],
    repositories: APP,
    thread: lead({}, [copy({ branched: 0 })]),
    why: START,
  },
  'a quick task on its branch, in several repositories': {
    seed: [...ACTORS, planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, here: true }) })],
    repositories: { app: STARTED, api: STARTED },
    thread: lead({}, [copy(), API]),
    why: START,
  },
  'a quick task on Scratch': {
    seed: [
      ...ACTORS,
      `UPDATE tasks SET shelf = 'scratch' WHERE id = '${TASK}'`,
      planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, here: true }) }),
    ],
    repositories: APP,
    thread: lead({}, [copy({ branched: 0 })]),
    why: START,
  },
  'a quick task on Scratch started at once': {
    seed: [
      ...ACTORS,
      `UPDATE tasks SET shelf = 'scratch' WHERE id = '${TASK}'`,
      planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, here: true }) }),
      ...eventRows([
        ['task', TASK, 'task.shelved', { shelf: 'scratch' }, COORDINATOR_ACTOR],
        ['task', TASK, 'task.started_at_once', {}, COORDINATOR_ACTOR],
      ]),
    ],
    repositories: APP,
    thread: lead(),
    why: START,
  },
  'helpers at work and kept': {
    seed: [
      folderRow(1, { name: 'Round it' }),
      helperRow(1),
      helperRow(2, { folder_id: null }),
      helperRow(3, { state: 'done', ended_at: at(-1) }),
      helperRow(4, { state: 'done', asks: 2, copy_path: '$FOLDER/copy', folder_id: null, ended_at: at(-1) }),
      helperRow(5, { state: 'done', let_go_at: at(-1) }),
      helperRow(6, { state: 'stopped' }),
    ],
    repositories: APP,
    thread: lead(),
    why: START,
  },
  'helpers kept with no worktree of the task’s': {
    seed: [helperRow(3, { state: 'done', ended_at: at(-1) })],
    repositories: APP,
    thread: lead(),
    why: START,
  },
  'a branch whose host saw its head': {
    seed: [
      linkRow(1, { url: PULL, snapshot: JSON.stringify({ headSha: 'd'.repeat(40) }) }),
      folderRow(1),
      changeRow(1, { pull_request_url: PULL, head_commit: 'c'.repeat(40) }),
    ],
    repositories: APP,
    thread: lead(),
    why: START,
  },
  'a branch whose pull request nobody saw': {
    seed: [folderRow(1), changeRow(1, { pull_request_url: PULL })],
    repositories: APP,
    thread: lead(),
    why: START,
  },
  'a branch Althar pushed': {
    repositories: { app: [...STARTED, ['git', 'update-ref', 'refs/althar/pushed/althar/fix-the-total', 'HEAD']] },
    thread: lead(),
    why: START,
  },
  'a branch a remote has': {
    repositories: {
      app: [
        ...STARTED,
        ['git', 'update-ref', 'refs/remotes/origin/main', 'HEAD'],
        ['git', 'update-ref', 'refs/remotes/origin/althar/fix-the-total', 'HEAD'],
      ],
    },
    thread: lead(),
    why: START,
  },
  'after a compaction': {
    seed: SAID,
    repositories: { app: WORKED },
    thread: lead(),
    asks: 'compaction',
  },
  'an aside that became work': {
    seed: [
      ...ACTORS,
      ...SAID,
      `UPDATE tasks SET shelf = 'scratch' WHERE id = '${TASK}'`,
      planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, aside: true }) }),
    ],
    repositories: APP,
    thread: lead(),
    asks: 'work',
  },
}

const GONE: Readonly<Record<string, Case>> = {
  'a task whose worktree isn’t there': { thread: lead(), why: { kind: 'takeover' } as Why },
  'worktrees of which one isn’t there': {
    repositories: APP,
    thread: lead({}, [copy({ toward: 'release/1.0' }), { ...API, toward: 'release/2.0' }]),
    why: { kind: 'handover' } as Why,
  },
}

const HELPER = { helperId: idOf('helper', 1), name: 'Tests', brief: 'Run the tests, and say which fail.', change: null }

const HELPERS: Readonly<Record<string, Case>> = {
  'a helper in the change’s worktree': { thread: lead({ helper: HELPER } as Partial<TaskThread>), why: START },
  'a helper on a change of its own, asked more': {
    seed: SAID,
    thread: lead({ helper: { ...HELPER, change: 'Round it' } } as Partial<TaskThread>),
    why: START,
  },
  'a helper in a copy it writes in': {
    thread: lead({ helper: { ...HELPER, copy: true, writes: true, change: 'Round it' } } as Partial<TaskThread>),
    why: START,
  },
  'a helper in a copy thrown away': { thread: lead({ helper: { ...HELPER, copy: true } } as Partial<TaskThread>), why: START },
  'a helper after a compaction': { thread: lead({ helper: HELPER } as Partial<TaskThread>), asks: 'compaction' },
}

const aside = (more: ReadonlyArray<string> = []) => [
  ...ACTORS,
  `UPDATE tasks SET shelf = 'scratch' WHERE id = '${TASK}'`,
  planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, aside: true }) }),
  ...SAID,
  ...more,
]

const COMPUTER = [
  `UPDATE projects SET kind = 'computer', device_id = '${DEVICE}' WHERE id = '${PROJECT}'`,
  instructionRow('everywhere', 'Keep it short.'),
  ...SAID,
]

const canvas = (kind: string) => [
  row('canvases', {
    id: idOf('cnv', 1),
    project_id: PROJECT,
    name: 'total',
    title: 'Totals',
    kind,
    created_by_actor_id: PERSON,
    created_at: at(-20),
  }),
  ...[1, 2].map((number) =>
    row('canvas_versions', {
      canvas_id: idOf('cnv', 1),
      number,
      manifest: 'a'.repeat(64),
      entry: 'index.html',
      entry_sha256: 'b'.repeat(64),
      kind,
      title: `Totals ${number}`,
      files: 1,
      bytes: 1,
      actor_id: PERSON,
      thread_id: THREAD,
      created_at: at(-20),
    }),
  ),
]

const artifactChat = (canvasId: string | null) => [
  `UPDATE tasks SET artifact_chat = 1, artifact_canvas_id = ${canvasId === null ? 'NULL' : `'${canvasId}'`} WHERE id = '${TASK}'`,
  ...SAID,
]

const QUICK: Readonly<Record<string, Case>> = {
  'an aside, starting': { seed: aside(), thread: lead({ request: 'What is the total?' }), why: START },
  'an aside in no repository, with everything it is told': {
    seed: aside([
      instructionRow('project', 'Run the tests first.'),
      noteRow(1, { body: 'Totals are in cents.' }),
      ...errandRows(1, {}, [{ task_id: TASK }]),
    ]),
    thread: lead({}, []),
    why: START,
  },
  'an aside taken over, in several repositories': { seed: aside(), thread: lead({}, [copy(), API]), why: { kind: 'takeover' } as Why },
  'an aside whose session was lost': {
    seed: aside(),
    thread: lead({}, [copy({ baseCommit: null })]),
    why: { kind: 'handover', lost: true } as Why,
  },
  'an aside whose folder moved': { seed: aside(), thread: lead(), why: { kind: 'handover' } as Why },
  'an aside after a compaction': { seed: aside(), thread: lead(), asks: 'compaction' },
  'a conversation brought in': {
    seed: [
      `UPDATE tasks SET shelf = 'scratch' WHERE id = '${TASK}'`,
      row('brought_in', { project_id: PROJECT, key: 'one', kind: 'conversation', tool: 'codex', task_id: TASK, created_at: at(-20) }),
      ...SAID,
    ],
    thread: lead(),
    why: START,
  },
  'a chat on this computer, starting': { seed: COMPUTER, thread: lead(), why: START },
  'a chat on this computer after a compaction': { seed: COMPUTER, thread: lead({}, []), asks: 'compaction' },
  'a chat on this computer taken over': { seed: COMPUTER, thread: lead(), why: { kind: 'takeover' } as Why },
  'a chat on this computer lost': { seed: COMPUTER, thread: lead(), why: { kind: 'handover', lost: true } as Why },
  'a chat on this computer moved': { seed: COMPUTER, thread: lead(), why: { kind: 'handover' } as Why },
  'an artifact to draw': { seed: artifactChat(null), thread: lead({ request: 'Draw the totals' }), why: START },
  'an artifact of boards': {
    seed: [...artifactChat(idOf('cnv', 1)), ...canvas('boards')],
    thread: lead({}, []),
    why: { kind: 'handover', lost: true } as Why,
  },
  'an artifact’s page, in several repositories': {
    seed: [
      ...artifactChat(idOf('cnv', 1)),
      ...canvas('html'),
      instructionRow('project', 'Run the tests first.'),
      noteRow(1, { body: 'Totals are in cents.' }),
    ],
    thread: lead({}, [copy(), API]),
    why: { kind: 'handover' } as Why,
  },
  'an artifact after a compaction': { seed: artifactChat(idOf('cnv', 9)), thread: lead(), asks: 'compaction' },
}

const REPORT = { summary: 'It counts from zero now.', evidence: [], unverified: [] }

/** What was asked since a task began: by the person, for them, in answers, and by a preset. */
const SINCE = [
  ...ACTORS,
  inputRow(1, { body: 'Fix the total', accepted_at: at(-29) }),
  row('task_request_inputs', { project_id: PROJECT, task_id: TASK, position: 1, user_input_id: idOf('input', 1) }),
  inputRow(2, { body: '  Round it too  ' }),
  inputRow(3, { body: '   ' }),
  inputRow(4, { body: 'Taken back', state: 'withdrawn' }),
  inputRow(5, {
    body: 'The coordinator passes this on:\n\n Do not break the API. ',
    author_actor_id: COORDINATOR_ACTOR,
    sender_kind: 'internal',
  }),
  inputRow(6, { body: 'The coordinator passes this on:\n\nA stranger’s words', author_actor_id: COORDINATOR_ACTOR, sender_kind: 'socket' }),
  inputRow(7, { body: 'The person’s own, by a command', sender_kind: 'socket' }),
  inputRow(8, { body: '‹very long words ×200›', sender_kind: 'paired_device' }),
  itemRow(1, 'notice', { title: 'Its lead made it a Change: a reviewer reads it' }),
  itemRow(2, 'notice', { title: 'The lead of “Other” made it a Prototype' }),
  itemRow(3, 'notice', { title: 'It was moved' }),
  // Said at the very moment the first was.
  itemRow(6, 'notice', { title: 'Its lead made it a Fix' }, { created_at: at(-28) }),
  itemRow(4, 'notice', {}),
  itemRow(5, 'notice', { title: 'The coordinator made it an Investigation: …' }, { undone_at: at() }),
  // Answers: a question's by its first field, one with none, a stuck step told and one waved on, and those that aren't theirs.
  attentionRow(1, {
    thread_id: THREAD,
    payload: JSON.stringify({ message: 'Answer these', fields: [{ question: 'Which currency is it in? There are two.' }] }),
  }),
  decisionRow(1, { attention_request_id: idOf('attn', 1), reason: 'Euros' }),
  attentionRow(2, { thread_id: THREAD, payload: JSON.stringify({ message: 'Which one', fields: [] }) }),
  decisionRow(2, { attention_request_id: idOf('attn', 2), reason: 'The first' }),
  attentionRow(3, { thread_id: OTHER_THREAD, payload: JSON.stringify({ message: 'A reviewer’s own' }) }),
  decisionRow(3, { attention_request_id: idOf('attn', 3), reason: 'Never said' }),
  ...stepRows(1, 'implement'),
  attentionRow(4, {
    kind: 'stuck',
    node_attempt_id: idOf('natt', 1),
    payload: JSON.stringify({ message: ' ', summary: 'Which port is it on' }),
  }),
  decisionRow(4, { attention_request_id: idOf('attn', 4), reason: 'The usual' }),
  attentionRow(5, { kind: 'stuck', node_attempt_id: idOf('natt', 1), payload: '{}' }),
  decisionRow(5, { attention_request_id: idOf('attn', 5), reason: 'Go on' }),
  attentionRow(6, { kind: 'stuck', node_attempt_id: idOf('natt', 1), payload: '{}' }),
  decisionRow(6, { attention_request_id: idOf('attn', 6), reason: 'Handed on' }),
  attentionRow(7, { thread_id: THREAD, payload: '[]' }),
  decisionRow(7, { attention_request_id: idOf('attn', 7), reason: null }),
  attentionRow(8, { kind: 'stuck', node_attempt_id: idOf('natt', 1), payload: '{}' }),
  decisionRow(8, { attention_request_id: idOf('attn', 8), reason: 'Nothing recorded' }),
  ...eventRows([
    ['attention_request', idOf('attn', 4), 'attention_request.answered', { kind: 'tell' }],
    ['attention_request', idOf('attn', 5), 'attention_request.answered', { kind: 'tell' }],
    ['attention_request', idOf('attn', 6), 'attention_request.answered', { kind: 'hand_on' }],
  ]),
]

const REVIEWS: Readonly<Record<string, Case>> = {
  'a reviewer of a change nothing is said of': { repositories: APP, thread: reviewer({ description: '' }, [copy({ baseCommit: null })]) },
  'a reviewer in no copy': { thread: reviewer({}, []) },
  'a reviewer told all that was asked': {
    seed: [
      ...SINCE,
      itemRow(9, 'step_result', REPORT, { step: 'implement' }),
      itemRow(10, 'agent_message', { text: 'I looked before.' }, { thread_id: OTHER_THREAD }),
    ],
    repositories: APP,
    thread: reviewer({ request: 'Fix the total, please' }),
  },
  'a reviewer of much that was asked': {
    seed: Array.from({ length: 9 }, (_, n) => inputRow(n + 1, { body: `${n} ‹many words ×90›` })),
    repositories: APP,
    thread: reviewer(),
  },
  'a reviewer of several repositories, on a worker': {
    seed: [
      ...ACTORS,
      planRow(1, { parameters: JSON.stringify({ steps: [], reason: null, workerId: 'worker_1' }) }),
      itemRow(
        1,
        'step_result',
        {
          summary: null,
          evidence: [{ kind: 'command', caption: 'The tests pass', command: 'bun test', exit: 0, text: 'ok' }],
          unverified: ['Nothing on Windows'],
        },
        { step: 'implement' },
      ),
    ],
    repositories: { app: STARTED, api: STARTED },
    thread: reviewer({}, [copy(), { ...API, baseCommit: null }]),
  },
  'a reviewer with the repository’s own instructions': {
    seed: [bindingRow(1, { default_base_ref: 'main' }), locationRow(1, { path: '$FOLDER/app' }), folderRow(1)],
    repositories: { app: [...STARTED, ...committed('Say how', { 'REVIEW.md': 'Look at the totals first.\n' })] },
    thread: reviewer(),
  },
  'a review after a merge': {
    seed: [itemRow(1, 'step_result', REPORT, { step: 'implement' })],
    repositories: APP,
    thread: reviewer({ merged: { url: PULL, words: 'pull request #12', bringsBack: 'all' } } as Partial<ReviewThread>),
  },
  'a review after a merge, of what matters': {
    seed: SAID,
    repositories: APP,
    thread: reviewer(
      { description: '', merged: { url: PULL, words: 'pull request #12', bringsBack: 'major' } } as Partial<ReviewThread>,
      [],
    ),
  },
  'a review of someone’s pull request': {
    seed: [...SAID, inputRow(2, { body: 'Look at the tests too' }), instructionRow('everywhere', 'Keep it short.')],
    repositories: APP,
    thread: lead({ request: 'Review it', review: REVIEWED, trust: null } as Partial<TaskThread>),
    why: START,
  },
  'a review of a pull request that merged': {
    seed: [bindingRow(1, { default_base_ref: 'main' }), locationRow(1, { path: '$FOLDER/app' }), folderRow(1, { access: 'read' })],
    repositories: APP,
    thread: lead({ review: { ...REVIEWED, merged: true, baseCommit: FIRST_COMMIT }, trust: 'safe' } as Partial<TaskThread>),
    why: START,
  },
  'a review of a stranger’s pull request, trusted': {
    repositories: APP,
    thread: lead({ review: { ...REVIEWED, member: false, outside: true, since: 'c'.repeat(40) }, trust: 'full' } as Partial<TaskThread>),
    why: START,
  },
  'a review of the team’s own pull request, with the repository’s instructions': {
    seed: [
      bindingRow(1, { default_base_ref: 'main' }),
      locationRow(1, { path: '$FOLDER/app' }),
      folderRow(1, { access: 'read', trust: 'full' }),
    ],
    repositories: { app: [...STARTED, ...committed('Say how', { 'REVIEW.md': 'Look at the totals first.\n' })] },
    thread: lead({ review: REVIEWED, trust: 'full' } as Partial<TaskThread>),
    why: START,
  },
  'a review of a pull request from a fork': {
    repositories: APP,
    thread: lead({ review: { ...REVIEWED, fork: ['someone', 'app'], outside: true }, trust: null } as Partial<TaskThread>),
    why: START,
  },
  'a reviewer after a compaction': { thread: reviewer(), asks: 'compaction' },
  'a review’s lead after a compaction': { thread: lead({ review: REVIEWED, trust: null } as Partial<TaskThread>), asks: 'compaction' },
}

const COPIED = {
  name: 'app',
  path: '$FOLDER/app',
  root: '$FOLDER/app',
  within: null,
  base: 'main',
  fetched: 'all' as const,
  lastFetched: null,
  hosted: true,
}

const PLANNED = {
  steps: [
    { key: 'implement', agentId: 'codex', model: 'large', effort: 'high', skipped: false },
    { key: 'review', agentId: 'claude', model: 'default', skipped: false },
  ],
  reason: null,
}

const leadSession = (n: number, thread: string, agent: string, model: string | null) =>
  row('provider_sessions', {
    id: idOf('sess', n),
    project_id: PROJECT,
    thread_id: thread,
    agent_id: agent,
    model,
    state: 'ready',
    started_at: at(-30),
  })

/** A task of the record's, with its thread, both numbered. */
const taskOf = (n: number, more: Readonly<Record<string, string | number | null>> = {}) => [
  taskRow(n, more),
  threadRow(100 + n, { task_id: idOf('task', n) }),
]

const reportOf = (n: number, summary: string | null, step = 'implement') =>
  itemRow(n, 'step_result', { summary }, { thread_id: idOf('thr', 100 + n), step })

const OPEN_TASKS = [
  ...ACTORS,
  // The base's task, whose lead isn't its plan's: under way on a step, with calls on the person.
  planRow(1, { parameters: JSON.stringify(PLANNED) }),
  runRow(1),
  ...stepRows(1, 'implement'),
  attentionRow(1, {
    payload: JSON.stringify({
      message: 'Answer these',
      fields: [{ question: 'Which one?' }, { question: '' }, {}, { question: 'And then?' }],
    }),
  }),
  attentionRow(2, { payload: JSON.stringify({ message: '‹Which one ×30›' }) }),
  attentionRow(3, { kind: 'stuck', payload: '{}' }),
  attentionRow(4, { kind: 'stuck', payload: JSON.stringify({ step: 'review', detail: 'its reviewer is out' }) }),
  row('permission_requests', {
    id: idOf('perm', 1),
    project_id: PROJECT,
    provider_session_id: idOf('sess', 1),
    tool_call_id: 'c1',
    tool_kind: 'execute',
    title: 'althar.propose_plan',
    action_digest: 'd',
    state: 'pending',
    received_at: at(-20),
  }),
  attentionRow(5, { kind: 'permission', permission_request_id: idOf('perm', 1) }),
  attentionRow(6, { kind: 'usage_limit' }),
  // One whose request is gone.
  attentionRow(8, { kind: 'permission', permission_request_id: idOf('perm', 2) }),
  attentionRow(7, { state: 'answered' }),
  // Drafted; planned and held; planned and counting down; an aside, never told.
  ...taskOf(2, { state: 'draft' }),
  ...taskOf(3, { state: 'draft' }),
  planRow(3, {
    task_id: idOf('task', 3),
    state: 'proposed',
    parameters: JSON.stringify({
      steps: [
        { key: 'implement', agentId: 'quiet', model: null, skipped: false },
        { key: 'review', agentId: 'codex', model: 'large', skipped: true },
      ],
      reason: null,
      end: 'draft',
    }),
  }),
  ...taskOf(4, { state: 'draft' }),
  planRow(4, {
    task_id: idOf('task', 4),
    state: 'proposed',
    starts_at: at(20),
    parameters: JSON.stringify({
      steps: [{ key: 'implement', agentId: 'gone', model: 'its-own', skipped: false }],
      reason: null,
      end: 'ready',
    }),
  }),
  ...taskOf(5, { shelf: 'scratch' }),
  // Open with nothing running, and what can't be read of its plan.
  ...taskOf(6),
  planRow(6, { task_id: idOf('task', 6), parameters: '{}' }),
  // Ready, with its last report; at work again; stopped; with no step under way.
  ...taskOf(7),
  runRow(7, { task_id: idOf('task', 7), state: 'succeeded' }),
  reportOf(7, ' It counts from zero.\nThe tests pass. '),
  ...taskOf(8),
  runRow(8, { task_id: idOf('task', 8), state: 'succeeded' }),
  reportOf(8, '‹It is long. ×60›', 'settle'),
  ...taskOf(9),
  runRow(9, { task_id: idOf('task', 9), state: 'cancelled' }),
  reportOf(9, null),
  ...taskOf(10),
  runRow(10, { task_id: idOf('task', 10), state: 'running' }),
  // Its lead now is the one its plan named, and one its plan named with no model asked for.
  planRow(10, { task_id: idOf('task', 10), parameters: JSON.stringify({ ...PLANNED, end: 'none' }) }),
  leadSession(10, idOf('thr', 110), 'codex', 'large'),
  ...taskOf(11),
  runRow(11, { task_id: idOf('task', 11), state: 'succeeded' }),
  planRow(11, { task_id: idOf('task', 11), parameters: JSON.stringify(PLANNED) }),
  leadSession(11, idOf('thr', 111), 'codex', 'small'),
  // Its pull requests: open with what isn't pushed to it, one a draft, one closed, one nobody saw the head of.
  bindingRow(1),
  folderRow(1, { task_id: idOf('task', 11) }),
  linkRow(1, { task_id: idOf('task', 11), snapshot: JSON.stringify({ state: 'open', headSha: FIRST_COMMIT }) }),
  linkRow(2, { task_id: idOf('task', 11), snapshot: JSON.stringify({ state: 'open', draft: true }) }),
  changeRow(2, { pull_request_url: 'https://github.com/acme/app/pull/2', head_commit: FIRST_COMMIT, folder_id: idOf('ws', 2) }),
  folderRow(2, { path: '$FOLDER/ahead', task_id: idOf('task', 11) }),
  linkRow(3, { task_id: idOf('task', 11), snapshot: JSON.stringify({ state: 'merged' }) }),
  linkRow(4, { task_id: idOf('task', 11), snapshot: JSON.stringify({ state: 'open' }) }),
  linkRow(5, { task_id: idOf('task', 11), snapshot: JSON.stringify({ state: 'open', headSha: 'e'.repeat(40) }) }),
]

const FINISHED = [
  ...taskOf(2, { state: 'done', settled_at: at(-10) }),
  reportOf(2, 'It counts from zero.\nThe tests pass.'),
  ...taskOf(3, { state: 'done', settled_at: at(-9) }),
  linkRow(3, { task_id: idOf('task', 3), state: 'merged' }),
  reportOf(3, '‹It is long. ×30›'),
  ...taskOf(4, { state: 'abandoned', settled_at: at(-8) }),
  reportOf(4, 'Never said'),
  ...taskOf(5, { state: 'done', settled_at: at(-7), shelf: 'scratch' }),
]

/** An item of the coordinator's conversation. */
const talkRow = (n: number, kind: string, content: unknown, more: Readonly<Record<string, string | number | null>> = {}) =>
  itemRow(n, kind, content, { thread_id: COORDINATOR, ...more })

/** So many messages of it, by turns, from item `from` on; the first of each long. */
const talk = (count: number, from = 1) =>
  Array.from({ length: count }, (_, n) => {
    const text = `${n % 2 === 0 ? 'Question' : 'Answer'} ${n} ‹of many words ×${n < 2 ? 60 : 1}›\nand more`
    return n % 2 === 0
      ? [
          inputRow(from + n, { thread_id: COORDINATOR }),
          talkRow(from + n, 'user_message', { text }, { user_input_id: idOf('input', from + n) }),
        ]
      : [talkRow(from + n, 'agent_message', { text })]
  }).flat()

const COORDINATORS: Readonly<Record<string, Case>> = {
  'a coordinator of nothing yet': { thread: coordinator(), seed: [`DELETE FROM tasks`, `DELETE FROM threads WHERE kind = 'task'`] },
  'a coordinator of a repository, with everything it is told': {
    seed: [
      ...ACTORS,
      policyRow(1, { source: 'person', worksIn: 'checkout', alwaysAsk: ['default-branch'], never: ['rm'] }),
      instructionRow('project', 'Run the tests first.'),
      noteRow(1, { body: 'Totals are in cents.' }),
      bindingRow(1, { display_name: 'app', default_base_ref: 'trunk', folder: 'packages/total', work_toward: 'release/1.0' }),
      locationRow(1),
      ...errandRows(1, { state: 'paused', reason: 'You said to wait' }, [{ head: 'a1b2c3' }]),
      ...talk(3, 50),
      ...FINISHED,
    ],
    repositories: { app: [...STARTED, ...committed('Say how', { 'AGENTS.md': 'Work in small steps.\n' })] },
    thread: coordinator([{ ...COPIED, hosted: false }]),
  },
  'a coordinator of several repositories': {
    seed: [
      bindingRow(1, { display_name: 'app', work_toward: 'release/1.0', default_base_ref: 'main' }),
      bindingRow(2, { display_name: 'api', role: 'backend' }),
      bindingRow(3, { display_name: 'gone', detached_at: at(-1) }),
      locationRow(1),
      locationRow(2),
      ...OPEN_TASKS.filter((statement) => !statement.startsWith('INSERT INTO repository_bindings')),
    ],
    repositories: { app: STARTED, ahead: [...STARTED, ...committed('Count from zero', { 'src/total.ts': 'export const total = 0\n' })] },
    thread: coordinator([
      { ...COPIED, within: 'packages/total', path: '$FOLDER/app/packages/total', hosted: false },
      { ...COPIED, name: 'api', path: '$FOLDER/api', root: '$FOLDER/api', hosted: false },
    ]),
    working: [idOf('thr', 108)],
  },
  'a coordinator whose models can’t be read': {
    seed: OPEN_TASKS,
    repositories: { app: [...STARTED, ...committed('One', { 'src/one.ts': '1\n' }), ...committed('Two', { 'src/two.ts': '2\n' })] },
    thread: coordinator([COPIED]),
    unnamed: true,
  },
  'a coordinator of more tasks than it is told whole': {
    seed: [
      ...ACTORS,
      ...Array.from({ length: 27 }, (_, n) => taskOf(n + 2)).flat(),
      planRow(1, { parameters: JSON.stringify(PLANNED) }),
      runRow(1),
      reportOf(2, 'Never said'),
      leadSession(12, idOf('thr', 103), 'claude', 'default'),
      ...Array.from({ length: 12 }, (_, n) => taskRow(n + 40, { state: 'done', settled_at: at(n) })),
      ...Array.from({ length: 12 }, (_, n) => threadRow(n + 140, { task_id: idOf('task', n + 40) })),
    ],
    thread: coordinator(),
  },
  'a coordinator whose session was lost': { seed: talk(40), thread: coordinator(), asks: 'handover' },
  'a coordinator whose session was lost early': { seed: talk(4), thread: coordinator(), asks: 'handover' },
  'a coordinator whose long conversation was lost': {
    seed: [
      ...Array.from({ length: 150 }, (_, n) => talkRow(n + 1, 'agent_message', { text: `Answer ${n} ‹of many words ×30›` })),
      talkRow(200, 'agent_message', { text: '‹the last of it ×1100›' }),
      talkRow(201, 'tool_call', { title: 'Read it', kind: 'read', status: 'completed' }, { tool_call_id: 'c1' }),
    ],
    thread: coordinator(),
    asks: 'handover',
  },
  'a coordinator with more of a conversation than it is told': {
    seed: [...talk(4), talkRow(9, 'agent_message', { text: '‹the middle ×5200›' }), talkRow(10, 'agent_message', { text: 'The last' })],
    thread: coordinator(),
  },
  'a coordinator told the last of one long message': {
    seed: [talkRow(1, 'agent_message', { text: '‹the one thing said ×9000›' })],
    thread: coordinator(),
  },
  'a coordinator whose repositories say how they are worked in': {
    repositories: {
      app: [
        ...STARTED,
        ['write', 'AGENTS.md', 'Work in small steps.\n@docs/agents.md\n@docs/none.md\n@../outside.md\n  @README.md  \nLast.\n'],
        ['write', 'docs/agents.md', 'From the docs.\n\n'],
        ['write', 'CLAUDE.md', '@AGENTS.md\n'],
        ['write', 'packages/total/AGENTS.md', '‹Mind the total. ×900›'],
        ['write', 'packages/total/CLAUDE.md', 'See also\n@AGENTS.md\n@../../docs/agents.md'],
      ],
      api: [
        ...STARTED,
        ['link', 'AGENTS.md', '../app/AGENTS.md'],
        ['link', 'linked', '../app/docs'],
        ['write', 'CLAUDE.md', '@linked/agents.md\n@docs\n‹And more. ×900›'],
        ['write', 'docs/one.md', 'One'],
      ],
      web: [...STARTED, ['write', 'AGENTS.md', 'Told whole: there is room'], ['write', 'CLAUDE.md', '\n  \n']],
    },
    thread: coordinator([
      { ...COPIED, within: 'packages/total', path: '$FOLDER/app/packages/total' },
      { ...COPIED, name: 'api', path: '$FOLDER/api', root: '$FOLDER/api' },
      { ...COPIED, name: 'web', path: '$FOLDER/web', root: '$FOLDER/web' },
      { ...COPIED, name: 'gone', path: '$FOLDER/gone', root: '$FOLDER/gone' },
    ]),
  },
  'a coordinator after a compaction': { seed: talk(4), thread: coordinator(), asks: 'compaction' },
}

const ALL: Readonly<Record<string, Case>> = { ...LEADS, ...GONE, ...HELPERS, ...QUICK, ...REVIEWS, ...COORDINATORS }

describe.skipIf(process.platform !== 'linux')('what a session is told as it starts', () => {
  const briefs = new Map<string, string | null>()
  const inputs = new Map<string, unknown>()

  for (const [name, one] of Object.entries(ALL))
    it.effect(name, () =>
      Effect.gen(function* () {
        const { unnamed = false, working = [], why = START, repositories = {}, asks } = one
        // What the lead's evidence said, which another part of the Rust writes: what it was asked for, and its words.
        let evidence: unknown = null
        const seed = one.seed ?? []
        const said = yield* overStore({ seed: BASE }, (folder) =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* sql.unsafe('PRAGMA foreign_keys = OFF')
            for (const statement of placed(seed, folder)) yield* sql.unsafe(statement)
            for (const [at_, steps] of Object.entries(repositories)) makeRepository(join(folder, at_), steps)
            const threads = new Map(working.map((id) => [id, { turnRunning: true } as Running]))
            const { afterCompaction, briefFor, handoverBrief, taskBrief } = makeSessionBriefs({
              instance: INSTANCE,
              policies: yield* Policies,
              threads,
            })
            const thread = placed(one.thread, folder)
            if (thread.role === 'reviewer' && thread.repositories[0] !== undefined) {
              const beside = join(dirname(thread.repositories[0].worktree), '.evidence')
              const away = thread.merged === undefined && seed.some((statement) => statement.includes('workerId'))
              evidence = { lead: THREAD, folder: beside, away, said: yield* evidenceForReview(THREAD, beside, away) }
            }
            const text =
              asks === 'compaction'
                ? yield* afterCompaction(thread)
                : asks === 'work'
                  ? yield* taskBrief(thread as TaskThread, START, false)
                  : asks === 'handover'
                    ? yield* handoverBrief(thread as CoordinatorThread)
                    : yield* briefFor(thread, why)
            return { evidence, text }
          }).pipe(
            Effect.provide(
              Layer.mergeAll(agents, models(unnamed), Policies.layer).pipe(Layer.provideMerge(Layer.succeed(Instance, INSTANCE))),
            ) as <A, E, R>(effect: Effect.Effect<A, E, R>) => Effect.Effect<A, E, Exclude<R, Store>>,
          ),
        )
        inputs.set(name, {
          seed,
          repositories,
          thread: one.thread,
          ...(asks === undefined ? { why } : { asks }),
          ...(working.length === 0 ? {} : { working }),
          ...(unnamed ? { unnamed } : {}),
          ...(said.evidence === null ? {} : { evidence: said.evidence }),
        })
        briefs.set(name, said.text === null ? null : shortened(said.text, JSON.stringify(seed)))
      }),
    )

  // A brief is kept by its paragraphs, those several share said once.
  afterAll(() => {
    const { kept, vector } = vectors(FILE)
    const counts = new Map<string, number>()
    for (const text of briefs.values()) for (const part of new Set(text?.split('\n\n') ?? [])) counts.set(part, (counts.get(part) ?? 0) + 1)
    const shared = [...counts].flatMap(([part, count]) => (count > 1 && part.length > 60 ? [part] : []))
    const at_ = new Map(shared.map((part, index) => [part, index]))
    vector('paragraphs', { base: BASE, agents: AGENTS }, shared)
    for (const [name, text] of briefs)
      vector(name, inputs.get(name), text === null ? null : text.split('\n\n').map((part) => at_.get(part) ?? part))
    kept()
  })
})
