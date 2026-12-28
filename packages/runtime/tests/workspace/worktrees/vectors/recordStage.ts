import { Database, Ledger } from '@althar/persistence-sqlite'
import { Effect, Layer, ManagedRuntime } from 'effect'
import { SqlClient } from 'effect/sql'

import { AfterOpen } from '../../../../src/kit/background/startup'
import { git as runtimeGit } from '../../../../src/kit/git/git'
import { RuntimeConfig, WebCrypto } from '../../../../src/store/instance/config'
import { Instance } from '../../../../src/store/instance/instance'
import { WorktreeRepair } from '../../../../src/workspace/worktrees/repair'
import type { Call, Functions, Step } from './worktreeStage'

/*
 * A case's profile, for what Althar does with a task's folders and keeps in the record at once: its store, the rows put there
 * first, and what each case's repository is made by.
 */

export const id = (kind: string, number: number) => `${kind}_${String(number).padStart(32, '0')}`
export const PERSON = id('act', 1)
export const SYSTEM = id('act', 2)
export const DEVICE = id('dev', 1)
export const PROJECT = id('proj', 1)
export const TASK = id('task', 1)
export const OTHER = id('task', 2)
export const AT = '2026-12-01T09:00:00.000Z'

/** A launch over a profile's store, its own look at the links left out: a case asks for it. */
const launch = (filename: string, worktreeRoot: string) =>
  WorktreeRepair.layer.pipe(
    Layer.provideMerge(Layer.succeed(Instance, { deviceId: DEVICE, personId: PERSON, systemId: SYSTEM } as never)),
    Layer.provideMerge(Ledger.layer),
    Layer.provideMerge(Database.layer({ filename })),
    Layer.provideMerge(WebCrypto),
    Layer.provideMerge(Layer.succeed(RuntimeConfig, { worktreeRoot, appVersion: 'test', deviceName: 'Host' })),
    Layer.provide(Layer.succeed(AfterOpen, Effect.never)),
  )

type Launched = ManagedRuntime.ManagedRuntime<Layer.Success<ReturnType<typeof launch>>, unknown>

/** Runs something in the launch a case is on. */
export type Within = <A, E>(effect: Effect.Effect<A, E, Layer.Success<ReturnType<typeof launch>>>) => Effect.Effect<A, unknown>

/** The functions of a case: a launch over its store, and those `more` names. */
export const functionsOn = (more: (within: Within) => Readonly<Record<string, unknown>>) => {
  let on: Launched | undefined
  const failed: Array<unknown> = []
  const within: Within = (effect) =>
    Effect.flatMap(
      Effect.promise(() => on!.context()),
      (context) => Effect.provideContext(effect, context),
    )
  const functions = {
    /** Starts over a store, the one before it ended, with rows put there. */
    launch: (filename: string, worktreeRoot: string, rows: ReadonlyArray<string>) =>
      Effect.gen(function* () {
        if (on !== undefined) yield* Effect.promise(() => on!.dispose())
        on = ManagedRuntime.make(launch(filename, worktreeRoot))
        const put = Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          for (const row of rows) yield* sql.unsafe(row)
        })
        // A case whose record can't be made says nothing of what Althar does.
        yield* Effect.catch(within(put), (error) => Effect.sync(() => (failed.push(error), null)))
        return null
      }),
    rows: (query: string) =>
      within(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const rows = yield* sql.unsafe<{ row: string }>(query)
          return rows.map(({ row }) => JSON.parse(row) as unknown)
        }),
      ),
    /** Git as Althar runs it, a worktree whose link broke mended on the way. */
    git: (folder: string, args: ReadonlyArray<string>) => within(runtimeGit(folder, ...args)),
    ...more(within),
  }
  return { functions: functions as unknown as Functions, failed, ended: () => on?.dispose() ?? Promise.resolve() }
}

/* ——— The record ——— */

export const text = (value: string | number | null) =>
  value === null ? 'NULL' : typeof value === 'number' ? String(value) : `'${value.replaceAll("'", "''")}'`
export const row = (table: string, values: Readonly<Record<string, string | number | null>>) =>
  `INSERT INTO ${table} (${Object.keys(values).join(', ')}) VALUES (${Object.values(values).map(text).join(', ')})`

export const thread = (number: number, task: string) =>
  row('threads', { id: id('thr', number), project_id: PROJECT, kind: 'task', task_id: task, created_at: AT })
export const task = (key: string, slug: string, more = {}) =>
  row('tasks', {
    id: key,
    project_id: PROJECT,
    title: `The ${slug}`,
    slug,
    state: 'open',
    created_by_actor_id: PERSON,
    created_at: AT,
    ...more,
  })
export const binding = (number: number, slug: string, path: string, more = {}) => [
  row('repository_bindings', {
    id: id('repo', number),
    project_id: PROJECT,
    slug,
    role: 'primary',
    display_name: `The ${slug}`,
    default_base_ref: 'main',
    created_at: AT,
    ...more,
  }),
  row('repository_locations', {
    id: id('loc', number),
    project_id: PROJECT,
    binding_id: id('repo', number),
    device_id: DEVICE,
    kind: 'existing',
    path,
    state: 'ready',
    created_at: AT,
  }),
]
/** A folder as the record keeps it: a task's worktree on its branch, unless `more` says otherwise. */
export const folder = (number: number, path: string, more = {}) =>
  row('folders', {
    id: id('ws', number),
    project_id: PROJECT,
    task_id: TASK,
    binding_id: id('repo', 1),
    device_id: DEVICE,
    access: 'write',
    path,
    base_ref: 'main',
    base_commit: null,
    branch: 'althar/pay',
    state: 'ready',
    created_at: AT,
    branched_at: AT,
    ...more,
  })

export const REPO = '<root>/repo'
export const API = '<root>/api'
export const TREES = '<root>/trees'
export const TREE = `${TREES}/meridian/pay/repo`
export const API_TREE = `${TREES}/meridian/pay/api`
export const OTHER_TREE = `${TREES}/meridian/other/repo`

export const PLACED = [
  row('actors', { id: PERSON, kind: 'person', display_name: 'You', created_at: AT }),
  row('actors', { id: SYSTEM, kind: 'system', display_name: 'Althar', created_at: AT }),
  row('devices', { id: DEVICE, name: 'Host', created_at: AT }),
  row('projects', { id: PROJECT, slug: 'meridian', name: 'Meridian', created_by_actor_id: PERSON, created_at: AT }),
  row('threads', { id: id('thr', 9), project_id: PROJECT, kind: 'coordinator', owner_actor_id: PERSON, created_at: AT }),
  ...binding(1, 'repo', REPO),
]
export const PAY = [...PLACED, task(TASK, 'pay'), thread(1, TASK)]

export const launched = (...rows: ReadonlyArray<string>): Call => ['launch', '<root>/record.sqlite', TREES, rows]
/** What the record holds after: the folders, what was recorded, the threads' items, the tasks and the feed. */
export const RECORD: ReadonlyArray<Call> = [
  [
    'rows',
    `SELECT json_array(id, state, path, branch, branched_at IS NOT NULL, cleaned_at IS NOT NULL, setup, base_commit, made_by, revision) AS row FROM folders ORDER BY id`,
  ],
  [
    'rows',
    `SELECT json_array(type, project_id, aggregate_type, aggregate_id, aggregate_revision,
      CASE WHEN instr(payload ->> 'said', char(10)) > 0 THEN json_remove(payload, '$.said') ELSE json(payload) END, actor_id, command_id) AS row FROM record_events ORDER BY sequence`,
  ],
  [
    'rows',
    `SELECT json_array(thread_id, sequence, kind, json(content), subject_id, step) AS row FROM thread_items ORDER BY thread_id, sequence`,
  ],
  ['rows', `SELECT json_array(id, shelf, state, revision) AS row FROM tasks ORDER BY id`],
  [
    'rows',
    `SELECT json_array(project_id, aggregate_type, CASE aggregate_type WHEN 'thread_item' THEN NULL ELSE aggregate_id END, aggregate_revision) AS row FROM change_log ORDER BY cursor`,
  ],
]
export const looked = (...folders: ReadonlyArray<string>) => folders.map((folder): Call => ['look', folder])
export const step = (...taken: Step): Call => ['step', ...taken]

/* ——— The folders ——— */

export const git = (cwd: string, ...args: ReadonlyArray<string>): Step => ['git', cwd, ...args]
export const commit = (cwd: string, message: string): ReadonlyArray<Step> => [
  git(cwd, 'add', '-A'),
  git(cwd, 'commit', '-q', '--allow-empty', '-m', message),
]
export const made = (repo: string): ReadonlyArray<Step> => [
  ['folder', repo],
  git(repo, 'init', '-q', '-b', 'main'),
  git(repo, 'config', 'maintenance.auto', 'false'),
  ['write', `${repo}/README.md`, '# Meridian\n'],
  ...commit(repo, 'Start'),
]
export const ONE = made(REPO)
export const onBranch = (tree: string, branch: string, repo = REPO) => git(repo, 'worktree', 'add', '-q', '-b', branch, tree, 'main')
export const detached = (tree: string, repo = REPO) => git(repo, 'worktree', 'add', '-q', '--detach', tree, 'main')
/** A link's file written as a move leaves it. */
export const relinked = (file: string, text: string): ReadonlyArray<Step> => [
  ['gone', file],
  ['write', file, text],
]
