import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

import type { ActorId, CommandEnvelope } from '@althar/domain'
import { Commands } from '@althar/persistence-sqlite'
import { vectors } from '@althar/testing/vectors'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Layer, Result } from 'effect'
import { SqlClient } from 'effect/sql'

import { UndoRefused } from '../../../src/kit/errors/errors'
import { checkpointAfterTurn, checkpointBeforeTurn, recoverTurnUndo, undoConversation } from '../../../src/sessions/turns/undo'
import { Instance } from '../../../src/store/instance/instance'
import {
  ACTORS,
  attentionRow,
  committed,
  folderRow,
  helperRow,
  inputRow,
  INSTANCE,
  type Made,
  makeRepository,
  OTHER_TASK,
  OTHER_THREAD,
  runRow,
  STARTED,
  taskRow,
  threadRow,
  turnRow,
} from '../../support/sessionSeeds'
import {
  at,
  BASE,
  DEVICE,
  idOf,
  itemRow,
  overStore,
  PERSON,
  placed,
  PROJECT,
  readRows,
  row,
  TASK,
  THREAD,
} from '../../support/storeVectors'

/*
 * A turn undone, over a store and a repository the case makes, for the Rust to do the same
 * (apps/runtime/crates/sessions/tests/undo.rs): what goes back, what is refused and what the record then holds.
 */

const FILE = new URL('../../../../../apps/runtime/crates/sessions/tests/vectors/undo.json', import.meta.url)

const READS = {
  items: 'SELECT id, undone_at FROM thread_items ORDER BY sequence',
  turns: 'SELECT id, checkpoints, undone_at FROM turn_deliveries ORDER BY rowid',
  inputs: 'SELECT id, state FROM user_inputs ORDER BY id',
  calls: 'SELECT id, state FROM attention_requests ORDER BY id',
  recoveries: 'SELECT command_id, thread_id, plans, state FROM turn_undo_recoveries ORDER BY command_id',
  galleries: 'SELECT thread_id FROM evidence_galleries ORDER BY thread_id',
  threads: 'SELECT id, conversation_version, revision FROM threads ORDER BY id',
  facts: 'SELECT aggregate_id, aggregate_revision, type, actor_id, command_id, payload FROM record_events ORDER BY sequence',
  receipts: 'SELECT actor_id, command_id, command_type, payload_digest, project_id, aggregate_id, result FROM command_receipts',
  feed: 'SELECT aggregate_type, aggregate_id, aggregate_revision FROM change_log ORDER BY cursor',
  search: 'SELECT title, asked, summaries, refs, files FROM task_search_rows',
}

/** A turn of the thread's: the messages it took, and what was done in the folder in it. */
interface Turn {
  readonly n: number
  readonly takes: ReadonlyArray<number>
  /** What was done in the folder before it, by nobody of Althar's. */
  readonly before?: ReadonlyArray<Made>
  readonly edits?: ReadonlyArray<Made>
}

interface Case {
  readonly seed: ReadonlyArray<string>
  readonly turns: ReadonlyArray<Turn>
  /** What is written, and done in the folder, once they are over. */
  readonly rows?: ReadonlyArray<string>
  readonly since?: ReadonlyArray<Made>
  /** The messages undone from, each by the command it is asked with. */
  readonly asks: ReadonlyArray<{ readonly item: number; readonly command: number }>
}

const LOOKED = ['README.md', 'src/total.ts', 'added.txt', 'later.txt', 'note.txt', '.gitignore', '.env', 'out.txt']

const said = (n: number, content: unknown = { text: `Words ${n}` }) => [
  inputRow(n, { state: 'delivered' }),
  itemRow(n, 'user_message', content, { user_input_id: idOf('input', n) }),
]
const FOLDER = folderRow(1, { branch: 'main' })
const ONE = { seed: [FOLDER, ...said(1)], asks: [{ item: 1, command: 1 }] }
const wrote = (path: string, words: string): Made => ['write', path, words]
const TOTAL = { n: 1, takes: [1], edits: [wrote('src/total.ts', 'export const total = 2\n'), wrote('added.txt', 'Added\n')] }
const TWICE = {
  seed: [FOLDER, ...said(1), ...said(2)],
  asks: [{ item: 1, command: 1 }],
}
const PICTURE = { digest: 'a'.repeat(64), mediaType: 'image/png', bytes: 1, width: 1, height: null, name: 'screen.png', unkept: null }
const SENT = { id: 'f1', name: 'a.txt', kind: 'file', mediaType: 'text/plain', bytes: 2, entries: null, path: '/sent/a.txt' }

const COMMENT = {
  id: 'c1',
  path: 'src/total.ts',
  side: 'new',
  start: 1,
  end: 1,
  code: [{ kind: 'added', text: 'total' }],
  note: 'Name it',
}

const CASES: Readonly<Record<string, Case>> = {
  'a turn, and asked again': {
    ...ONE,
    turns: [TOTAL],
    asks: [
      { item: 1, command: 1 },
      { item: 1, command: 1 },
      { item: 1, command: 2 },
    ],
  },
  'its command with another message': {
    ...TWICE,
    turns: [
      { n: 1, takes: [1] },
      { ...TOTAL, n: 2, takes: [2] },
    ],
    asks: [
      { item: 2, command: 1 },
      { item: 1, command: 1 },
    ],
  },
  'the turns after it too, each file as it was first': {
    ...TWICE,
    turns: [
      TOTAL,
      {
        n: 2,
        takes: [2],
        before: [wrote('note.txt', 'Kept, of nobody’s turn\n')],
        edits: [wrote('src/total.ts', 'export const total = 3\n'), wrote('later.txt', 'Later\n'), ['remove', 'README.md']],
      },
    ],
  },
  'a turn after others, which stay': {
    ...TWICE,
    turns: [TOTAL, { n: 2, takes: [2], edits: [wrote('src/total.ts', 'export const total = 3\n')] }],
    asks: [{ item: 2, command: 1 }],
  },
  'messages taken together, from its last': {
    ...TWICE,
    turns: [{ ...TOTAL, takes: [1, 2] }],
    asks: [{ item: 2, command: 1 }],
  },
  'a turn that committed': {
    ...ONE,
    turns: [{ ...TOTAL, edits: [...TOTAL.edits, ...committed('Total', {})] }],
  },
  'nothing changed': { ...ONE, turns: [{ n: 1, takes: [1] }] },
  'everything a message was sent with': {
    ...ONE,
    seed: [
      FOLDER,
      ...said(1, { text: 'Look', links: [], pictures: [PICTURE], files: [SENT], comments: [COMMENT] }),
      ...said(2, { text: 'And', links: [] }),
    ],
    turns: [TOTAL, { n: 2, takes: [2] }],
  },
  'what waited on it': {
    seed: [
      FOLDER,
      ...said(1),
      ...said(2),
      inputRow(3, { state: 'queued' }),
      inputRow(4, { state: 'noted' }),
      inputRow(5, { state: 'superseded', superseded_by_input_id: idOf('input', 4) }),
      attentionRow(1, { thread_id: THREAD }),
      attentionRow(2, { thread_id: THREAD, state: 'answered' }),
      attentionRow(3, { thread_id: OTHER_THREAD }),
      attentionRow(4, { thread_id: OTHER_THREAD }),
      itemRow(6, 'question', { text: 'Which?', attentionId: idOf('attn', 3) }, { subject_id: idOf('attn', 3) }),
      itemRow(7, 'agent_message', { text: 'Done' }),
      row('evidence_galleries', { thread_id: THREAD, scope: 'task', through_sequence: 1, handoff: 0, shots: '[]' }),
    ],
    turns: [
      { n: 1, takes: [1] },
      { ...TOTAL, n: 2, takes: [2] },
    ],
    asks: [{ item: 2, command: 1 }],
  },
  'a message accepted as the files go back': {
    ...ONE,
    turns: [TOTAL],
    rows: [
      `CREATE TRIGGER meanwhile AFTER INSERT ON turn_undo_recoveries BEGIN
        ${[inputRow(2, { state: 'queued' }), itemRow(2, 'user_message', { text: 'And this' }, { user_input_id: idOf('input', 2) })].join(';\n        ')};
        END`,
    ],
  },
  'one held for the person since before it': {
    seed: [
      FOLDER,
      ...said(1),
      inputRow(2, { state: 'queued', held_for_person: 1 }),
      itemRow(2, 'user_message', { text: 'Held' }, { user_input_id: idOf('input', 2) }),
      ...said(3),
    ],
    turns: [
      { n: 1, takes: [1] },
      { ...TOTAL, n: 2, takes: [3] },
    ],
    asks: [{ item: 3, command: 1 }],
  },
  'a message that doesn’t read': { ...ONE, seed: [FOLDER, ...said(1, { said: 'Words' })], turns: [TOTAL] },
  'an interrupted one put back first': {
    ...ONE,
    turns: [TOTAL],
    rows: [
      row('turn_undo_recoveries', { command_id: idOf('cmd', 9), thread_id: THREAD, plans: '[]', state: 'prepared' }),
      row('turn_undo_recoveries', { command_id: idOf('cmd', 8), thread_id: OTHER_THREAD, plans: '[]', state: 'prepared' }),
    ],
  },

  'what the turn took out of the ignore rules, which was there before': {
    ...ONE,
    turns: [
      {
        n: 1,
        takes: [1],
        before: [wrote('.gitignore', '.env\n'), ...committed('Ignores', {}), wrote('.env', 'The person’s own\n')],
        edits: [wrote('.gitignore', ''), wrote('added.txt', 'Added\n')],
      },
    ],
  },
  'rules one turn wrote and a file they hid that another made': {
    ...TWICE,
    turns: [
      {
        n: 1,
        takes: [1],
        before: [wrote('.gitignore', 'out.txt\n'), ...committed('Ignores', {})],
        edits: [wrote('.gitignore', '')],
      },
      { n: 2, takes: [2], edits: [wrote('out.txt', 'Made\n')] },
    ],
  },
  'an interrupted one, its folder that can’t go back with the one that can, and only what was begun': {
    ...ONE,
    turns: [TOTAL],
    // `one` can't go back, on a branch it isn't on; `two` was never begun; the last can.
    rows: [
      row('turn_undo_recoveries', {
        command_id: idOf('cmd', 9),
        thread_id: THREAD,
        plans: JSON.stringify([]),
        state: 'prepared',
      }),
      `UPDATE turn_undo_recoveries SET plans = (SELECT json_array(
        json_object('cwd', c.value ->> 'path', 'before', json(c.value -> 'before'), 'recovery', json(c.value -> 'after'),
          'paths', json('["src/total.ts"]'), 'begun', json('true')),
        json_object('cwd', c.value ->> 'path', 'before', json(c.value -> 'before'),
          'recovery', json_set(c.value -> 'after', '$.branch', 'refs/heads/gone'), 'paths', json('["added.txt"]'), 'begun', json('false')),
        json_object('cwd', c.value ->> 'path', 'before', json(c.value -> 'before'),
          'recovery', json_set(c.value -> 'after', '$.branch', 'refs/heads/gone'), 'paths', json('["added.txt"]')))
        FROM turn_deliveries d, json_each(d.checkpoints) c)`,
    ],
    since: [wrote('src/total.ts', 'export const total = 1\n')],
  },
  'a call set aside by a session of the thread’s': {
    ...ONE,
    turns: [TOTAL],
    rows: [
      ...[2, 3].map((n) =>
        row('provider_sessions', {
          id: idOf('sess', n),
          project_id: PROJECT,
          thread_id: n === 2 ? THREAD : OTHER_THREAD,
          agent_id: 'codex',
          state: 'completed',
          started_at: at(-5),
        }),
      ),
      ...[2, 3].map((n) =>
        row('permission_requests', {
          id: idOf('perm', n),
          project_id: PROJECT,
          provider_session_id: idOf('sess', n),
          tool_call_id: `call-${n}`,
          tool_kind: 'execute',
          title: 'Run it',
          raw_input: '{}',
          options: '[]',
          action_digest: 'digest',
          state: 'open',
          received_at: at(-4),
        }),
      ),
      ...[2, 3].map((n) => attentionRow(n, { kind: 'permission', permission_request_id: idOf('perm', n), payload: '{"setAside":true}' })),
    ],
  },

  'an agent’s message': {
    ...ONE,
    seed: [FOLDER, itemRow(1, 'agent_message', { text: 'Done' })],
    turns: [],
  },
  'a task that is over': { ...ONE, turns: [TOTAL], rows: [`UPDATE tasks SET state = 'done' WHERE id = '${TASK}'`] },
  'a message not read yet': { ...ONE, turns: [] },
  'a turn with no checkpoint': { ...ONE, turns: [TOTAL], rows: ['UPDATE turn_deliveries SET checkpoints = NULL'] },
  'a checkpoint of nothing': { ...ONE, turns: [TOTAL], rows: [`UPDATE turn_deliveries SET checkpoints = '[]'`] },
  'a checkpoint that never ended': {
    ...ONE,
    turns: [TOTAL],
    rows: [`UPDATE turn_deliveries SET checkpoints = json_remove(checkpoints, '$[0].after')`],
  },
  'folders that moved between': {
    ...TWICE,
    turns: [TOTAL, { n: 2, takes: [2] }],
    rows: [`UPDATE turn_deliveries SET checkpoints = json_set(checkpoints, '$[0].path', '$FOLDER/moved') WHERE id = '${idOf('turn', 2)}'`],
  },
  'a folder that moved since': { ...ONE, turns: [TOTAL], rows: [`UPDATE folders SET path = '$FOLDER/moved'`] },
  'a folder it no longer writes in': { ...ONE, turns: [TOTAL], rows: [`UPDATE folders SET access = 'read'`] },
  'a file edited between': {
    ...TWICE,
    turns: [
      TOTAL,
      {
        n: 2,
        takes: [2],
        before: [wrote('src/total.ts', 'export const total = 20\n')],
        edits: [wrote('src/total.ts', 'export const total = 3\n')],
      },
    ],
  },
  'a file edited since': { ...ONE, turns: [TOTAL], since: [wrote('src/total.ts', 'export const total = 20\n')] },
  'a file staged since': { ...ONE, turns: [TOTAL], since: [['git', 'add', 'src/total.ts']] },
  'a commit since': { ...ONE, turns: [TOTAL], since: committed('Since', {}) },
  'another branch since': { ...ONE, turns: [TOTAL], since: [['git', 'switch', '-qc', 'other']] },

  'a run that goes on': { ...ONE, turns: [TOTAL], rows: [runRow(1)] },
  'a helper at work': { ...ONE, turns: [TOTAL], rows: [helperRow(1, { state: 'working' })] },
  'a Local checkout': { ...ONE, turns: [TOTAL], rows: [`UPDATE folders SET kind = 'checkout'`] },
  'a worktree on its way': { ...ONE, turns: [TOTAL], rows: [`UPDATE folders SET moving_to = 'checkout'`] },
  'another session of the task’s': {
    ...ONE,
    turns: [TOTAL],
    rows: [
      threadRow(3, { kind: 'step', node_key: 'helper', task_id: TASK, execution_id: idOf('wexe', 1) }),
      row('provider_sessions', {
        id: idOf('sess', 2),
        project_id: PROJECT,
        thread_id: OTHER_THREAD,
        agent_id: 'codex',
        state: 'active',
        started_at: at(-5),
      }),
    ],
  },
  'a helper’s that is done and kept': {
    ...ONE,
    turns: [TOTAL],
    rows: [
      threadRow(3, { kind: 'step', node_key: 'helper', task_id: TASK, execution_id: idOf('wexe', 1) }),
      helperRow(1, { thread_id: OTHER_THREAD, state: 'done' }),
      row('provider_sessions', {
        id: idOf('sess', 2),
        project_id: PROJECT,
        thread_id: OTHER_THREAD,
        agent_id: 'codex',
        state: 'active',
        started_at: at(-5),
      }),
    ],
  },
  ...Object.fromEntries(
    Object.entries({
      'another task’s folder that is its own': '$FOLDER/app',
      'another task’s folder inside it': '$FOLDER/app/nested',
      'another task’s folder around it': '$FOLDER',
      'another task’s folder beside it, named alike': '$FOLDER/app-two',
    }).map(([name, path]) => [
      name,
      { ...ONE, turns: [TOTAL], rows: [taskRow(2), folderRow(2, { task_id: OTHER_TASK, path })] } satisfies Case,
    ]),
  ),
}

const envelope = (item: number, command: number) =>
  ({
    commandId: idOf('cmd', command),
    commandType: 'thread.undo_turn',
    schemaVersion: 1,
    actorId: PERSON as ActorId,
    deviceId: DEVICE,
    issuedAt: at(),
    payload: { itemId: idOf('item', item) },
  }) as unknown as CommandEnvelope

describe.skipIf(process.platform === 'win32')('turns undone, for the Rust', () => {
  const { vector, kept } = vectors(FILE)
  afterAll(kept)

  for (const [name, one] of Object.entries(CASES))
    it.effect(name, () =>
      Effect.gen(function* () {
        const input = { base: [...BASE, ...ACTORS], repositories: { app: STARTED }, ...one, looked: LOOKED, reads: READS }
        const run = (folder: string) =>
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* sql.unsafe('PRAGMA foreign_keys = OFF')
            const write = (rows: ReadonlyArray<string>) => Effect.forEach(placed(rows, folder), (statement) => sql.unsafe(statement))
            const app = join(folder, 'app')
            yield* write(one.seed)
            makeRepository(app, STARTED)
            for (const { n, takes, before = [], edits = [] } of one.turns) {
              yield* write([
                turnRow(n),
                ...takes.map((took, position) =>
                  row('turn_delivery_inputs', {
                    project_id: PROJECT,
                    delivery_id: idOf('turn', n),
                    user_input_id: idOf('input', took),
                    position: position + 1,
                  }),
                ),
              ])
              makeRepository(app, before)
              yield* checkpointBeforeTurn(THREAD, idOf('turn', n))
              makeRepository(app, edits)
              yield* checkpointAfterTurn(idOf('turn', n))
            }
            yield* write(one.rows ?? [])
            makeRepository(app, one.since ?? [])
            const answers: Array<unknown> = []
            for (const { item, command } of one.asks) {
              const recovered = yield* Effect.result(recoverTurnUndo(THREAD))
              if (Result.isFailure(recovered)) {
                answers.push(
                  recovered.failure instanceof UndoRefused
                    ? { why: recovered.failure.code?.why, files: recovered.failure.files }
                    : { failed: (recovered.failure as { readonly _tag: string })._tag },
                )
                continue
              }
              const asked = { envelope: envelope(item, command), itemId: idOf('item', item) }
              const answer = yield* Effect.result(undoConversation(asked))
              answers.push(
                Result.isSuccess(answer)
                  ? answer.success
                  : answer.failure instanceof UndoRefused
                    ? { why: answer.failure.code?.why, files: answer.failure.files }
                    : { failed: (answer.failure as { readonly _tag: string })._tag },
              )
            }
            const files = LOOKED.map((path) => {
              const file = join(app, path)
              return existsSync(file) ? readFileSync(file, 'utf8') : null
            })
            return { answers, files, rows: yield* readRows(READS) }
          }).pipe(Effect.provide(Layer.succeed(Instance, INSTANCE)), Effect.provide(Commands.layer)) as Effect.Effect<
            unknown,
            unknown,
            never
          >
        const done = yield* overStore({ seed: [...BASE, ...ACTORS] }, run)
        vector(name, input, done)
      }),
    )
})
