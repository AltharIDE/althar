import { vectors } from '@althar/testing/vectors'
import { Database, Ledger } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer, ManagedRuntime } from 'effect'
import { SqlClient } from 'effect/sql'
import { afterAll, vi } from 'vitest'

import { AfterOpen } from '../../../../src/kit/background/startup'
import { git as runtimeGit } from '../../../../src/kit/git/git'
import { RuntimeConfig, WebCrypto } from '../../../../src/store/instance/config'
import { Instance } from '../../../../src/store/instance/instance'
import { findBasesAgain } from '../../../../src/workspace/worktrees/baseAgain'
import { bringBack } from '../../../../src/workspace/worktrees/bringBack'
import { branchOnFirstWrite, unbranched } from '../../../../src/workspace/worktrees/firstWrite'
import { WorktreeRepair } from '../../../../src/workspace/worktrees/repair'
import { type Call, type Case, type Functions, runCase, type Step } from './worktreeStage'

/*
 * What Althar does with a task's folders and keeps in the record at once, on real repositories and a profile's store, kept
 * for the Rust to do the same (apps/runtime/crates/place/tests/worktrees): links repaired, folders brought back, a quick
 * task's branch made as its lead first writes, and bases found again. The rows each leaves are read by the same queries.
 */

const asked = vi.hoisted((): Array<ReadonlyArray<string>> => [])

vi.mock('../../../../src/kit/machine/spawner', async (original) => {
  const spawner = await original<typeof import('../../../../src/kit/machine/spawner')>()
  return {
    ...spawner,
    startApart: (command: Parameters<typeof spawner.startApart>[0]) => (asked.push(command.args), spawner.startApart(command)),
  }
})

const id = (kind: string, number: number) => `${kind}_${String(number).padStart(32, '0')}`
const PERSON = id('act', 1)
const SYSTEM = id('act', 2)
const DEVICE = id('dev', 1)
const PROJECT = id('proj', 1)
const TASK = id('task', 1)
const OTHER = id('task', 2)
const AT = '2026-12-01T09:00:00.000Z'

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

const functionsOn = () => {
  let on: Launched | undefined
  const failed: Array<unknown> = []
  const within = <A, E>(effect: Effect.Effect<A, E, Layer.Success<ReturnType<typeof launch>>>) =>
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
    sweep: () =>
      within(
        Effect.gen(function* () {
          const done = yield* (yield* WorktreeRepair).sweep
          // Git tells of a repository's worktrees in no order.
          return done.map((one) => ({ ...one, words: one.words ?? null, said: one.said.includes('\n') ? null : one.said }))
        }),
      ),
    mend: (folder: string) => within(Effect.flatMap(WorktreeRepair, (repair) => repair.mend(folder))),
    /** Git as Althar runs it, a worktree whose link broke mended on the way. */
    git: (folder: string, args: ReadonlyArray<string>) => within(runtimeGit(folder, ...args)),
    bringBack: (task: string) => within(bringBack(task, PERSON as never)),
    unbranched: (task: string) => within(unbranched(task)),
    branchOnFirstWrite: (task: string, handed: ReadonlyArray<{ readonly worktree: string; readonly file: string }>, made: boolean) =>
      within(branchOnFirstWrite(task, handed, made)),
    findBasesAgain: (task: string | null, always: boolean) =>
      within(findBasesAgain({ deviceId: DEVICE as never, ...(task === null ? {} : { taskId: task }) }, PERSON as never, { always })),
  }
  return { functions: functions as unknown as Functions, failed, ended: () => on?.dispose() ?? Promise.resolve() }
}

/* ——— The record ——— */

const text = (value: string | number | null) =>
  value === null ? 'NULL' : typeof value === 'number' ? String(value) : `'${value.replaceAll("'", "''")}'`
const row = (table: string, values: Readonly<Record<string, string | number | null>>) =>
  `INSERT INTO ${table} (${Object.keys(values).join(', ')}) VALUES (${Object.values(values).map(text).join(', ')})`

const thread = (number: number, task: string) =>
  row('threads', { id: id('thr', number), project_id: PROJECT, kind: 'task', task_id: task, created_at: AT })
const task = (key: string, slug: string, more = {}) =>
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
const binding = (number: number, slug: string, path: string, more = {}) => [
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
const folder = (number: number, path: string, more = {}) =>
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

const REPO = '<root>/repo'
const API = '<root>/api'
const TREES = '<root>/trees'
const TREE = `${TREES}/meridian/pay/repo`
const API_TREE = `${TREES}/meridian/pay/api`
const OTHER_TREE = `${TREES}/meridian/other/repo`

const PLACED = [
  row('actors', { id: PERSON, kind: 'person', display_name: 'You', created_at: AT }),
  row('actors', { id: SYSTEM, kind: 'system', display_name: 'Althar', created_at: AT }),
  row('devices', { id: DEVICE, name: 'Host', created_at: AT }),
  row('projects', { id: PROJECT, slug: 'meridian', name: 'Meridian', created_by_actor_id: PERSON, created_at: AT }),
  row('threads', { id: id('thr', 9), project_id: PROJECT, kind: 'coordinator', owner_actor_id: PERSON, created_at: AT }),
  ...binding(1, 'repo', REPO),
]
const PAY = [...PLACED, task(TASK, 'pay'), thread(1, TASK)]

const launched = (...rows: ReadonlyArray<string>): Call => ['launch', '<root>/record.sqlite', TREES, rows]
/** What the record holds after: the folders, what was recorded, the threads' items, the tasks and the feed. */
const RECORD: ReadonlyArray<Call> = [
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
const looked = (...folders: ReadonlyArray<string>) => folders.map((folder): Call => ['look', folder])
const step = (...taken: Step): Call => ['step', ...taken]

/* ——— The folders ——— */

const git = (cwd: string, ...args: ReadonlyArray<string>): Step => ['git', cwd, ...args]
const commit = (cwd: string, message: string): ReadonlyArray<Step> => [
  git(cwd, 'add', '-A'),
  git(cwd, 'commit', '-q', '--allow-empty', '-m', message),
]
const made = (repo: string): ReadonlyArray<Step> => [
  ['folder', repo],
  git(repo, 'init', '-q', '-b', 'main'),
  git(repo, 'config', 'maintenance.auto', 'false'),
  ['write', `${repo}/README.md`, '# Meridian\n'],
  ...commit(repo, 'Start'),
]
const ONE = made(REPO)
const onBranch = (tree: string, branch: string, repo = REPO) => git(repo, 'worktree', 'add', '-q', '-b', branch, tree, 'main')
const detached = (tree: string, repo = REPO) => git(repo, 'worktree', 'add', '-q', '--detach', tree, 'main')
/** A link's file written as a move leaves it. */
const relinked = (file: string, text: string): ReadonlyArray<Step> => [
  ['gone', file],
  ['write', file, text],
]

/* ——— Links repaired ——— */

const REVIEWED = `${TREES}/meridian/.review/pay/repo`
const NOWHERE = 'gitdir: /nowhere/profile/.git/worktrees/repo\n'

const REPAIRS: Readonly<Record<string, Case>> = {
  'links that are whole, and folders that aren’t there': {
    steps: [...ONE, onBranch(TREE, 'althar/pay')],
    calls: [
      launched(...PAY, folder(1, TREE), task(OTHER, 'other'), folder(2, OTHER_TREE, { task_id: OTHER })),
      ['sweep'],
      ['mend', TREE],
      ['mend', '/nowhere/at/all'],
      ['mend', REPO],
      ...RECORD,
    ],
  },
  'a .git that names a place that isn’t there, mended as git fails': {
    steps: [...ONE, onBranch(TREE, 'althar/pay'), ['write', `${TREE}/work.md`, 'not committed\n'], ...relinked(`${TREE}/.git`, NOWHERE)],
    calls: [
      launched(...PAY, folder(1, TREE)),
      ['git', TREE, ['status', '--porcelain']],
      ['git', TREE, ['rev-parse', '--abbrev-ref', 'HEAD']],
      ...RECORD,
      ...looked(TREE),
    ],
  },
  'a folder inside a worktree, mended from there': {
    steps: [...ONE, onBranch(TREE, 'althar/pay'), ['folder', `${TREE}/src/deep`], ...relinked(`${TREE}/.git`, NOWHERE)],
    calls: [launched(...PAY, folder(1, TREE)), ['git', `${TREE}/src/deep`, ['rev-parse', '--show-prefix']], ...RECORD],
  },
  'a worktree and the copy its reviews read': {
    steps: [
      ...ONE,
      onBranch(TREE, 'althar/pay'),
      git(TREE, 'worktree', 'add', '-q', '--detach', REVIEWED),
      ...relinked(`${REPO}/.git/worktrees/repo/gitdir`, '/nowhere/else/.git\n'),
      ...relinked(`${REVIEWED}/.git`, NOWHERE.replace('/repo\n', '/copy\n')),
    ],
    calls: [launched(...PAY, folder(1, TREE)), ['sweep'], ['sweep'], ...RECORD, ...looked(TREE, REVIEWED)],
  },
  'a copy its reviews read, alone': {
    steps: [
      ...ONE,
      onBranch(TREE, 'althar/pay'),
      git(TREE, 'worktree', 'add', '-q', '--detach', REVIEWED),
      ...relinked(`${REVIEWED}/.git`, NOWHERE),
    ],
    calls: [launched(...PAY, folder(1, TREE)), ['sweep'], ...RECORD],
  },
  'a repository moved, with every worktree of it': {
    steps: [...ONE, onBranch(TREE, 'althar/pay'), onBranch(OTHER_TREE, 'althar/other'), ['move', REPO, '<root>/moved']],
    calls: [
      launched(
        ...PAY,
        `UPDATE repository_locations SET path = '<root>/moved'`,
        task(OTHER, 'other'),
        thread(2, OTHER),
        folder(1, TREE),
        folder(2, OTHER_TREE, { task_id: OTHER, branch: 'althar/other' }),
      ),
      ['git', OTHER_TREE, ['status', '--porcelain']],
      ['git', TREE, ['status', '--porcelain']],
      ...RECORD,
      ...looked(TREE, OTHER_TREE),
    ],
  },
  'one whose record in the repository is gone: git can’t repair it, said once': {
    steps: [...ONE, onBranch(TREE, 'althar/pay'), ['write', `${TREE}/work.md`, 'not committed\n'], ['gone', `${REPO}/.git/worktrees/repo`]],
    calls: [
      launched(...PAY, folder(1, TREE)),
      ['git', TREE, ['status']],
      ['git', TREE, ['status']],
      ['sweep'],
      ...RECORD,
      launched(),
      ['sweep'],
      ...RECORD,
      ...looked(TREE),
    ],
  },
  'one whose record another task’s worktree took': {
    steps: [
      ...ONE,
      onBranch(TREE, 'althar/pay'),
      onBranch(OTHER_TREE, 'althar/other'),
      ['gone', `${REPO}/.git/worktrees/repo`],
      ...relinked(`${TREE}/.git`, 'gitdir: /nowhere/old/.git/worktrees/repo1\n'),
    ],
    calls: [
      launched(...PAY, task(OTHER, 'other'), folder(1, TREE), folder(2, OTHER_TREE, { task_id: OTHER, branch: 'althar/other' })),
      ['git', TREE, ['status']],
      ['sweep'],
      ...RECORD,
      ...looked(TREE, OTHER_TREE),
    ],
  },
  'one whose record is of another branch': {
    steps: [
      ...ONE,
      onBranch(TREE, 'althar/pay'),
      git(REPO, 'branch', 'other'),
      ['write', `${REPO}/.git/worktrees/repo/HEAD`, 'ref: refs/heads/other\n'],
      ...relinked(`${TREE}/.git`, NOWHERE),
    ],
    calls: [launched(...PAY, folder(1, TREE)), ['sweep'], ...RECORD],
  },
  'the person’s own checkout, one cleaned, and one of no task here': {
    steps: [
      ...ONE,
      onBranch(TREE, 'althar/pay'),
      onBranch(OTHER_TREE, 'althar/other'),
      ...relinked(`${TREE}/.git`, NOWHERE),
      ...relinked(`${OTHER_TREE}/.git`, NOWHERE),
    ],
    calls: [
      launched(
        ...PAY,
        folder(1, TREE, { state: 'cleaned', cleaned_at: AT }),
        folder(2, OTHER_TREE, { branch: 'althar/other', kind: 'checkout' }),
      ),
      ['sweep'],
      ['mend', TREE],
      ['mend', OTHER_TREE],
      ...RECORD,
    ],
  },
}

/* ——— Folders brought back ——— */

const KEEPS = (tree: string, number: number, repo = REPO): ReadonlyArray<Step> => [
  git(tree, 'update-ref', `refs/althar/kept/${id('ws', number)}`, 'HEAD'),
  git(repo, 'worktree', 'remove', '--force', tree),
]
const CLEANED = { state: 'cleaned', cleaned_at: AT, setup: '{"state":"done"}' }

const BACK: Readonly<Record<string, Case>> = {
  'nothing removed, and a task with no folder': {
    steps: [...ONE, onBranch(TREE, 'althar/pay')],
    calls: [launched(...PAY, folder(1, TREE)), ['bringBack', TASK], ['bringBack', OTHER], ...RECORD],
  },
  'a change’s, on its branch': {
    steps: [...ONE, onBranch(TREE, 'althar/pay'), ['write', `${TREE}/pay.md`, 'pay\n'], ...commit(TREE, 'Pay'), ...KEEPS(TREE, 1)],
    calls: [launched(...PAY, folder(1, TREE, CLEANED)), ['bringBack', TASK], ['bringBack', TASK], ...RECORD, ...looked(TREE)],
  },
  'a change’s, its branch gone: detached at the commit kept': {
    steps: [
      ...ONE,
      onBranch(TREE, 'althar/pay'),
      ['write', `${TREE}/pay.md`, 'pay\n'],
      ...commit(TREE, 'Pay'),
      ...KEEPS(TREE, 1),
      git(REPO, 'branch', '-q', '-D', 'althar/pay'),
    ],
    calls: [launched(...PAY, folder(1, TREE, CLEANED)), ['bringBack', TASK], ...RECORD, ...looked(TREE)],
  },
  'a quick task’s, detached where it was, with its scratch folder': {
    steps: [...ONE, detached(TREE), ['write', `${TREE}/look.md`, 'look\n'], ...commit(TREE, 'Look'), ...KEEPS(TREE, 1)],
    calls: [launched(...PAY, folder(1, TREE, { ...CLEANED, branched_at: null })), ['bringBack', TASK], ...RECORD, ...looked(TREE)],
  },
  'nothing kept: where it started, or refused': {
    steps: [...ONE, ['keep', 'start', REPO, 'HEAD'], ['write', `${REPO}/more.md`, 'more\n'], ...commit(REPO, 'More')],
    calls: [
      launched(
        ...PAY,
        folder(1, TREE, { ...CLEANED, branched_at: null, base_commit: '<start>' }),
        task(OTHER, 'other'),
        folder(2, OTHER_TREE, { ...CLEANED, task_id: OTHER }),
      ),
      ['bringBack', TASK],
      ['bringBack', OTHER],
      ...RECORD,
      ...looked(TREE, OTHER_TREE),
    ],
  },
  'deleted by hand: from its branch, and refused with its branch gone': {
    steps: [
      ...ONE,
      ['keep', 'start', REPO, 'HEAD'],
      onBranch(TREE, 'althar/pay'),
      ['write', `${TREE}/pay.md`, 'pay\n'],
      ...commit(TREE, 'Pay'),
      ['gone', TREE],
    ],
    calls: [
      launched(...PAY, folder(1, TREE, { base_commit: '<start>' })),
      ['bringBack', TASK],
      ...looked(TREE),
      step('gone', TREE),
      step('git', REPO, 'worktree', 'prune'),
      step('git', REPO, 'branch', '-q', '-D', 'althar/pay'),
      ['bringBack', TASK],
      ...RECORD,
    ],
  },
  'put back by hand already, and something else in its place': {
    steps: [...ONE, onBranch(TREE, 'althar/pay'), ['write', `${OTHER_TREE}/mine.md`, 'the person’s\n']],
    calls: [
      launched(...PAY, folder(1, TREE, CLEANED), task(OTHER, 'other'), folder(2, OTHER_TREE, { ...CLEANED, task_id: OTHER })),
      ['bringBack', TASK],
      ['bringBack', OTHER],
      ...RECORD,
      ...looked(TREE, OTHER_TREE),
    ],
  },
  'one another tool made and removed, in a folder of Althar’s own': {
    steps: [
      ...ONE,
      onBranch('<root>/conductor/pay', 'their-branch'),
      ['write', '<root>/conductor/pay/pay.md', 'pay\n'],
      ...commit('<root>/conductor/pay', 'Pay'),
      ...KEEPS('<root>/conductor/pay', 1),
    ],
    calls: [
      launched(...PAY, folder(1, '<root>/conductor/pay', { made_by: 'conductor', branch: 'their-branch' })),
      ['bringBack', TASK],
      ...RECORD,
      ...looked(TREE, '<root>/conductor/pay'),
    ],
  },
  'an aside brought in, made as it is first needed, with nothing said': {
    steps: [...ONE, ['keep', 'start', REPO, 'HEAD']],
    calls: [
      launched(
        ...PAY,
        folder(1, TREE, { branched_at: null, base_commit: '<start>' }),
        row('brought_in', { project_id: PROJECT, key: 'one', kind: 'conversation', tool: 'conductor', task_id: TASK, created_at: AT }),
      ),
      ['bringBack', TASK],
      ...RECORD,
      ...looked(TREE),
    ],
  },
  'several repositories, one refused after the other came back': {
    steps: [...ONE, ...made(API), onBranch(TREE, 'althar/pay'), ...KEEPS(TREE, 1)],
    calls: [
      launched(...PAY, ...binding(2, 'api', API), folder(1, TREE, CLEANED), folder(2, API_TREE, { ...CLEANED, binding_id: id('repo', 2) })),
      ['bringBack', TASK],
      ...RECORD,
      ...looked(TREE, API_TREE),
    ],
  },
  'the person’s own checkout never does': {
    steps: ONE,
    calls: [launched(...PAY, folder(1, '<root>/none', { kind: 'checkout' })), ['bringBack', TASK], ...RECORD],
  },
}

/* ——— A quick task’s first write ——— */

const QUICK = { branched_at: null, base_commit: '<start>' }
const quick: ReadonlyArray<Step> = [...ONE, ['keep', 'start', REPO, 'HEAD'], detached(TREE)]
const report = (number: number, content: unknown, kind = 'step_result') =>
  row('thread_items', {
    id: id('item', number),
    project_id: PROJECT,
    thread_id: id('thr', 1),
    sequence: number,
    kind,
    content: JSON.stringify(content),
    created_at: AT,
  })
const write = (taskId: string, handed: ReadonlyArray<unknown> = [], change = false): Call => ['branchOnFirstWrite', taskId, handed, change]

const FIRST: Readonly<Record<string, Case>> = {
  'nothing written, then a commit': {
    steps: quick,
    calls: [
      launched(...PAY, folder(1, TREE, QUICK)),
      ['unbranched', TASK],
      write(TASK),
      step('write', `${TREE}/.althar/scratch/.gitignore`, '*\n'),
      step('write', `${TREE}/.althar/scratch/note.md`, 'a note\n'),
      write(TASK),
      step('write', `${TREE}/pay.md`, 'pay\n'),
      step('git', TREE, 'add', '-A'),
      step('git', TREE, 'commit', '-q', '-m', 'Pay'),
      write(TASK),
      ['unbranched', TASK],
      write(TASK),
      ...RECORD,
      ...looked(TREE),
    ],
  },
  'work not committed, its planned name taken twice': {
    steps: [
      ...quick,
      git(REPO, 'branch', 'althar/pay'),
      git(REPO, 'branch', 'althar/pay-2'),
      ['write', `${TREE}/README.md`, 'changed\n'],
      ['write', `${TREE}/new.md`, 'new\n'],
    ],
    calls: [launched(...PAY, folder(1, TREE, QUICK)), write(TASK), ...RECORD, ...looked(TREE)],
  },
  'evidence it handed isn’t work, before or now': {
    steps: [...quick, ['write', `${TREE}/one.png`, 'one'], ['write', `${TREE}/two.png`, 'two'], ['write', `${TREE}/three.png`, 'three']],
    calls: [
      launched(
        ...PAY,
        folder(1, TREE, QUICK),
        report(1, { step: 'work', evidence: [{ kind: 'screenshot', caption: 'One', path: 'one.png', worktree: TREE }] }),
        report(2, { pictures: [{ caption: 'Two', path: 'two.png', worktree: null }] }, 'pictures'),
      ),
      write(TASK),
      write(TASK, [{ worktree: '<root>/elsewhere', file: 'three.png' }]),
      ...RECORD,
    ],
  },
  'evidence it hands now isn’t either': {
    steps: [...quick, ['write', `${TREE}/three.png`, 'three']],
    calls: [launched(...PAY, folder(1, TREE, QUICK)), write(TASK, [{ worktree: TREE, file: 'three.png' }]), ...RECORD],
  },
  'made a change, whatever it holds': {
    steps: quick,
    calls: [launched(...PAY, folder(1, TREE, QUICK)), write(TASK, [], true), ...RECORD],
  },
  'a chat on Scratch moves to the board': {
    steps: [...quick, ['write', `${TREE}/pay.md`, 'pay\n']],
    calls: [launched(...PAY, folder(1, TREE, QUICK), `UPDATE tasks SET shelf = 'scratch'`), write(TASK), ...RECORD],
  },
  'several repositories, one git can’t switch, tried again later': {
    steps: [
      ...quick,
      ...made(API),
      detached(API_TREE, API),
      ['write', `${TREE}/pay.md`, 'pay\n'],
      // A branch of this name leaves no room for one under it.
      git(API, 'branch', 'althar'),
    ],
    calls: [
      launched(
        ...PAY,
        ...binding(2, 'api', API),
        folder(1, TREE, QUICK),
        folder(2, API_TREE, { branched_at: null, binding_id: id('repo', 2) }),
      ),
      write(TASK),
      ...RECORD,
      step('git', API, 'branch', '-m', 'althar', 'another'),
      write(TASK),
      ...RECORD,
      ...looked(API_TREE),
    ],
  },
  'a folder that is gone, one that isn’t ready, and a review’s copy': {
    steps: [...ONE, detached(OTHER_TREE), ['write', `${OTHER_TREE}/pay.md`, 'pay\n']],
    calls: [
      launched(
        ...PAY,
        ...binding(2, 'api', API),
        folder(1, TREE, { branched_at: null }),
        folder(2, OTHER_TREE, { branched_at: null, state: 'preparing', branch: 'other', binding_id: id('repo', 2) }),
        folder(3, OTHER_TREE, { branched_at: null, access: 'read', branch: 'third' }),
      ),
      write(TASK),
      ['unbranched', TASK],
      ...RECORD,
    ],
  },
}

/* ——— Bases found again ——— */

const BASED: ReadonlyArray<Step> = [
  ...ONE,
  ['keep', 'start', REPO, 'HEAD'],
  onBranch(TREE, 'althar/pay'),
  ['write', `${TREE}/pay.md`, 'pay\n'],
  ...commit(TREE, 'Pay'),
]
const GONE = 'b'.repeat(40)

const BASES: Readonly<Record<string, Case>> = {
  'a base that is gone, and one that stands': {
    steps: BASED,
    calls: [
      launched(...PAY, folder(1, TREE, { base_commit: GONE })),
      ['findBasesAgain', OTHER, false],
      ['findBasesAgain', TASK, false],
      ['findBasesAgain', TASK, false],
      ['findBasesAgain', null, true],
      ...RECORD,
    ],
  },
  'on the person’s word, where its branch meets elsewhere now': {
    steps: [
      ...BASED,
      ['write', `${REPO}/more.md`, 'more\n'],
      ...commit(REPO, 'More'),
      ['keep', 'more', REPO, 'HEAD'],
      git(TREE, 'merge', '-q', '--no-edit', 'main'),
    ],
    calls: [
      launched(...PAY, folder(1, TREE, { base_commit: '<start>' })),
      ['findBasesAgain', TASK, false],
      ['findBasesAgain', TASK, true],
      ...RECORD,
    ],
  },
  'every one on this computer, of several repositories, and those that aren’t asked': {
    steps: [...BASED, ...made(API), onBranch(API_TREE, 'althar/pay', API), onBranch(OTHER_TREE, 'althar/other')],
    calls: [
      launched(
        ...PAY,
        ...binding(2, 'api', API),
        task(OTHER, 'other'),
        folder(1, TREE, { base_commit: GONE }),
        folder(2, API_TREE, { base_commit: GONE, binding_id: id('repo', 2) }),
        folder(3, OTHER_TREE, { base_commit: GONE, task_id: OTHER, branch: 'althar/other' }),
        folder(4, '<root>/none', { base_commit: GONE, task_id: OTHER, branch: 'gone' }),
        folder(5, OTHER_TREE, { base_commit: GONE, task_id: OTHER, branch: 'quick', branched_at: null }),
      ),
      ['findBasesAgain', null, false],
      ...RECORD,
    ],
  },
}

// The disk these cases are made on is Unix's: its modes and its links.
describe.skipIf(process.platform === 'win32')('a task’s folders and the record at once, held for the Rust', () => {
  const kept = vectors(new URL('../../../../../../apps/runtime/crates/place/tests/vectors/records.json', import.meta.url))
  afterAll(() => kept.kept())
  const cases = Object.entries({ ...REPAIRS, ...BACK, ...FIRST, ...BASES })

  it('names every function', () => {
    const named = new Set(cases.flatMap(([, one]) => one.calls.map(([fn]) => fn)))
    for (const fn of Object.keys(functionsOn().functions)) assert.isTrue(named.has(fn), fn)
  })

  for (const [name, one] of cases)
    it(name, async () => {
      const { functions, failed, ended } = functionsOn()
      const ran = await runCase(one, asked, functions, ended)
      assert.deepStrictEqual(failed, [])
      kept.vector(name, one, ran)
    })
})
