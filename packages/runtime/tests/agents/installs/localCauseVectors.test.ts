import { mkdirSync } from 'node:fs'
import { join } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { vectors } from '@althar/testing/vectors'
import { it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { afterAll, describe } from 'vitest'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Copilot } from '../../../src/agents/accounts/copilot'
import { causeGone, causeKnown, diagnose, localFoundIn, sessionLogs } from '../../../src/agents/installs/startCause'
import { Secrets } from '../../../src/connections/secrets'
import { Agents } from '../../../src/store/instance/config'
import { DEVICE, type Ground, overGround, PERSON } from '../../support/agentVectors'

/*
 * Why an agent couldn't start or carry on where the reason is on this computer, for the Rust to say it the same (apps/
 * runtime/crates/place/tests/agents/start_cause.rs): what agents said, read in a checkout or none; which causes a checkout
 * shows gone; and a task's agent's failure, its own log of the session read with it.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/start-cause.json', import.meta.url))

const AT = '2026-11-02T08:00:00.000Z'
const LATER = '2026-11-02T08:30:00.000Z'
const one = (prefix: string, n = 1) => `${prefix}_${String(n).padStart(32, '0')}`
const insert = (table: string, row: Readonly<Record<string, string | number>>) =>
  `INSERT INTO ${table} (${Object.keys(row).join(', ')}) VALUES (${Object.values(row)
    .map((value) => (typeof value === 'number' ? value : `'${value}'`))
    .join(', ')})`

const FILES = {
  'home/shop/.git/HEAD': 'ref: refs/heads/main\n',
  'home/shop/.codex': 'left here by something else\n',
  'home/shop/.claude/settings.json': '{',
  'home/shop/web/index.ts': '',
  'home/tidy/.git/HEAD': 'ref: refs/heads/main\n',
  'home/tidy/.codex/config.toml': '',
}

const SAID = [
  'stream error: 500 Internal Server Error',
  "EISDIR: illegal operation on a directory, read '/srv/p/.claude/settings.json'",
  "EISDIR: illegal operation on a directory, read '$FOLDER/home/shop/.claude'",
  'EISDIR: illegal operation on a directory',
  'EROFS: read-only file system',
  "EROFS: read-only file system, open '$FOLDER/home/shop/.claude/settings.json'",
  "EACCES: permission denied, open 'relative/file'",
  "EACCES: permission denied, open '$FOLDER/home/shop/.claude/settings.json'",
  "EACCES: permission denied, mkdir '$FOLDER/home/.cache/token=made-up-for-a-test'",
  'EACCES: permission denied',
  'failed to load workspace requirements: Not a directory (os error 20)',
  "ENOTDIR: not a directory, open '$FOLDER/home/shop/.codex/config.toml'",
  "ENOTDIR: not a directory, open '/elsewhere/.claude/settings.json'",
  "fatal: could not create leading directories of 'C:/elsewhere/worktrees/one/.git': Not a directory",
  'Error loading config.toml: invalid type: string, expected a table',
  'Failed to parse $FOLDER/home/shop/.claude/settings.json: Unexpected end of JSON input',
]
const FOLDERS = [null, '$FOLDER/home/shop', '$FOLDER/home/shop/web', '$FOLDER/home/tidy', '$FOLDER/home/gone']

const GONE: ReadonlyArray<readonly [string, string | null]> = [
  ['not_a_folder:.codex', '$FOLDER/home/shop/.codex'],
  ['not_a_folder:.codex', '~/shop/.codex'],
  // As a card on Windows keeps it.
  ['not_a_folder:.codex', '~\\shop/.codex'],
  ['not_a_folder:.codex', '$FOLDER/home/tidy/.codex'],
  ['not_a_folder:.codex', '$FOLDER/home/gone/.codex'],
  ['not_a_folder:.codex', null],
  ['is_a_folder:.codex', '$FOLDER/home/tidy/.codex'],
  ['is_a_folder:.codex', '$FOLDER/home/shop/.codex'],
  ['config:.codex/config.toml', '$FOLDER/home/gone/config.toml'],
  ['unknown:.codex', '$FOLDER/home/gone/.codex'],
]

const TASK = one('task')
const SESSION = { project_id: one('proj'), thread_id: one('thr'), state: 'completed', ended_at: LATER }
const TURN = { project_id: one('proj'), thread_id: one('thr'), controller_generation: 1, state: 'failed' }
const LOG = `CREATE TABLE logs (id INTEGER PRIMARY KEY, ts INTEGER, ts_nanos INTEGER, level TEXT, target TEXT, feedback_log_body TEXT, thread_id TEXT)`
const logged = (thread: string, at: string, said: string) =>
  insert('logs', {
    ts: Date.parse(at) / 1000,
    ts_nanos: 0,
    level: 'WARN',
    target: 'codex_core::responses_retry',
    feedback_log_body: said,
    thread_id: thread,
  })
const NOT_A_FOLDER = 'sampling_error=failed to load workspace requirements: not a directory'

/** Tasks whose agent failed: what each has here, and what its agent wrote to its own log, by the folder it is in. */
const TASKS: Readonly<
  Record<string, { readonly seed: ReadonlyArray<string>; readonly logs?: Readonly<Record<string, ReadonlyArray<string>>> }>
> = {
  'a session of the usual account, its log since the turn began': {
    seed: [
      insert('provider_sessions', { id: one('sess'), ...SESSION, agent_id: 'codex', external_session_id: 'before', started_at: AT }),
      insert('provider_sessions', {
        id: one('sess', 2),
        ...SESSION,
        agent_id: 'codex',
        external_session_id: 'thread-1',
        started_at: LATER,
      }),
      insert('turn_deliveries', { id: one('turn'), ...TURN, provider_session_id: one('sess', 2), requested_at: AT }),
      insert('turn_deliveries', { id: one('turn', 2), ...TURN, provider_session_id: one('sess', 2), requested_at: LATER }),
    ],
    logs: { 'home/.codex': [logged('before', LATER, 'EROFS: read-only file system'), logged('thread-1', LATER, NOT_A_FOLDER)] },
  },
  'a log that says it of an earlier turn alone': {
    seed: [
      insert('provider_sessions', { id: one('sess'), ...SESSION, agent_id: 'codex', external_session_id: 'thread-1', started_at: AT }),
      insert('turn_deliveries', { id: one('turn'), ...TURN, provider_session_id: one('sess'), requested_at: LATER }),
    ],
    logs: { 'home/.codex': [logged('thread-1', AT, NOT_A_FOLDER)] },
  },
  'a session of an account of its own': {
    seed: [
      insert('agent_accounts', {
        id: one('acc'),
        device_id: DEVICE,
        agent_id: 'codex',
        name: 'Work',
        home: '$FOLDER/work',
        position: 1,
        created_at: AT,
      }),
      insert('provider_sessions', {
        id: one('sess'),
        ...SESSION,
        agent_id: 'codex',
        account_id: one('acc'),
        external_session_id: 'thread-1',
        started_at: AT,
      }),
      insert('turn_deliveries', { id: one('turn'), ...TURN, provider_session_id: one('sess'), requested_at: AT }),
    ],
    logs: { work: [logged('thread-1', LATER, NOT_A_FOLDER)], 'home/.codex': [logged('thread-1', LATER, 'EROFS: read-only file system')] },
  },
  'a session of an agent that keeps no log': {
    seed: [
      insert('provider_sessions', {
        id: one('sess'),
        ...SESSION,
        agent_id: 'claude-code',
        external_session_id: 'thread-1',
        started_at: AT,
      }),
    ],
  },
  'a task with no session': { seed: [] },
}

const placed = (words: string, folder: string) => words.replaceAll('$FOLDER', folder)

// What agents said here names Linux's paths, and Althar's TypeScript reads its home as Linux does.
describe.skipIf(process.platform === 'win32')('why an agent couldn’t start here, as vectors', () => {
  afterAll(kept)

  it.effect('what each says, in each checkout', () =>
    Effect.gen(function* () {
      const ground: Ground = { files: FILES }
      const asked = ['codex', 'claude-code', 'opencode'].flatMap((agentId) =>
        SAID.flatMap((said) => FOLDERS.map((folder) => ({ agentId, said, folder }))),
      )
      const output = yield* overGround(ground, (at) =>
        Effect.promise(async () => {
          const found = []
          for (const { agentId, said, folder } of asked)
            found.push((await localFoundIn(agentId, placed(said, at), folder === null ? null : placed(folder, at))) ?? null)
          return found
        }),
      )
      vector('what each says, in each checkout', { ground, asked }, output)
    }),
  )

  it.effect('what a checkout shows gone', () =>
    Effect.gen(function* () {
      const ground: Ground = { files: FILES }
      const output = yield* overGround(ground, (at) =>
        Effect.forEach(GONE, ([key, path]) =>
          Effect.map(causeGone(key, path === null ? undefined : placed(path, at)), (gone) => ({ known: causeKnown(key), gone })),
        ),
      )
      vector('what a checkout shows gone', { ground, gone: GONE }, output)
    }),
  )

  for (const [name, { seed, logs }] of Object.entries(TASKS))
    it.effect(name, () =>
      Effect.gen(function* () {
        const ground: Ground = {
          files: FILES,
          seed: [
            insert('projects', { id: one('proj'), name: 'Shop', slug: 'shop', created_by_actor_id: PERSON, created_at: AT }),
            insert('tasks', {
              id: TASK,
              project_id: one('proj'),
              title: 'Tidy',
              slug: 'tidy',
              state: 'running',
              created_by_actor_id: PERSON,
              created_at: AT,
            }),
            insert('threads', {
              id: one('thr'),
              project_id: one('proj'),
              task_id: TASK,
              kind: 'task',
              created_at: AT,
            }),
            insert('folders', {
              id: one('ws'),
              project_id: one('proj'),
              task_id: TASK,
              binding_id: one('repo'),
              device_id: DEVICE,
              access: 'write',
              path: '$FOLDER/home/shop',
              base_ref: 'main',
              branch: 'tidy',
              state: 'ready',
              created_at: AT,
            }),
            ...seed,
          ],
        }
        const asked = ['codex', 'claude-code', 'nobody'].flatMap((agentId) =>
          ['Codex encountered an internal error', '', "EROFS: read-only file system, open '/elsewhere/file'"].map((said) => ({
            agentId,
            said,
          })),
        )
        const output = yield* overGround(ground, (at) =>
          Effect.gen(function* () {
            for (const [folder, statements] of Object.entries(logs ?? {})) {
              mkdirSync(join(at, folder), { recursive: true })
              const log = new DatabaseSync(join(at, folder, 'logs_2.sqlite'))
              for (const statement of [LOG, ...statements]) log.exec(statement)
              log.close()
            }
            const logOf = sessionLogs(yield* Accounts, yield* Agents)
            return yield* Effect.forEach(asked, ({ agentId, said }) =>
              Effect.map(diagnose({ taskId: TASK, agentId, deviceId: DEVICE, said, logOf }), (found) => found ?? null),
            )
          }).pipe(Effect.provide(Accounts.layer.pipe(Layer.provide(Copilot.layer().pipe(Layer.provide(Secrets.memory())))))),
        )
        vector(name, { ground, ...(logs === undefined ? {} : { log: LOG, logs }), task: TASK, asked }, output)
      }),
    )
})
