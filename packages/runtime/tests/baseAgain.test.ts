import { execFileSync } from 'node:child_process'
import { join } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { baseFoundAgain, findBasesAgain } from '../src/baseAgain'
import { Instance } from '../src/Instance'
import { Projects } from '../src/Projects'
import * as Runtime from '../src/Runtime'
import { notices, repository, runtime, task } from './support'

/*
 * Where a worktree's branch starts once its recorded base is gone (DEV-312):
 * its merge base with the branch it works toward, by whichever refs name
 * that branch here, the oldest where they say otherwise, and nothing where
 * git can't say. Each repository is made by the test in a folder of its own.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** A commit on what `cwd` has checked out, its id. */
const commit = (cwd: string, message: string) => {
  git(cwd, 'commit', '-q', '--allow-empty', '-m', message)
  return git(cwd, 'rev-parse', 'HEAD')
}

/** A commit id no repository here has. */
const GONE = 'f'.repeat(40)

/** A repository on `work`, two commits past `main`'s start: its start, and where `main` went on to. */
const branched = () => {
  const root = repository()
  const start = git(root, 'rev-parse', 'HEAD')
  const later = commit(root, 'Later on main')
  git(root, 'checkout', '-q', '-b', 'work')
  commit(root, 'The task’s own')
  return { root, start, later }
}

describe('a worktree’s base found again', () => {
  it.live('is left where its recorded base is still here, unless the person asks', () =>
    Effect.gen(function* () {
      const { root, start, later } = branched()
      const recorded = { baseCommit: start, baseRef: 'main', toward: null, changeTarget: null }
      assert.isUndefined(yield* baseFoundAgain(root, recorded))
      assert.deepStrictEqual(yield* baseFoundAgain(root, recorded, true), { base: later, toward: 'main', gone: false })
      // Asked where it starts already, it needn't move.
      assert.isUndefined(yield* baseFoundAgain(root, { ...recorded, baseCommit: later }, true))
    }),
  )

  it.live('takes the branch it works toward from the ref it started from where nothing names it', () =>
    Effect.gen(function* () {
      const { root, later } = branched()
      // Started from a remote's branch: found there, by its remote.
      git(root, 'update-ref', 'refs/remotes/origin/main', later)
      assert.deepStrictEqual(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/main', toward: null, changeTarget: null }), {
        base: later,
        toward: 'main',
        gone: true,
      })
      // Started from a local branch: found as it is here.
      assert.deepStrictEqual(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'main', toward: null, changeTarget: null }), {
        base: later,
        toward: 'main',
        gone: true,
      })
      // Nothing it started from on record, and no branch named: git can't say.
      assert.isUndefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: null, toward: null, changeTarget: null }))
      // A branch named that this repository has nowhere.
      assert.isUndefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/main', toward: 'release', changeTarget: null }))
    }),
  )

  it.live('starts from the oldest where the branch’s refs meet it at different commits', () =>
    Effect.gen(function* () {
      const { root, start, later } = branched()
      // The remote's main as last fetched is behind the one Althar last fetched for a pull request.
      git(root, 'update-ref', 'refs/remotes/origin/main', start)
      git(root, 'update-ref', 'refs/althar/base/main', later)
      assert.deepStrictEqual(
        yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/main', toward: 'main', changeTarget: null }),
        {
          base: start,
          toward: 'main',
          gone: true,
        },
      )
      // Both at the same commit, it is one place it meets the branch.
      git(root, 'update-ref', 'refs/remotes/origin/main', later)
      assert.deepStrictEqual(
        yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/main', toward: 'main', changeTarget: null }),
        {
          base: later,
          toward: 'main',
          gone: true,
        },
      )
    }),
  )

  it.live('says nothing where the branch shares no history with what it works toward', () =>
    Effect.gen(function* () {
      const root = repository()
      git(root, 'checkout', '-q', '--orphan', 'elsewhere')
      commit(root, 'Unrelated')
      git(root, 'branch', '-q', 'apart')
      // A branch of its own entirely: no merge base with main.
      assert.isUndefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'main', toward: null, changeTarget: null }))
      // A merge of two histories that meets its refs at commits with nothing in common.
      git(root, 'merge', '-q', '--allow-unrelated-histories', '-m', 'Both', 'main')
      git(root, 'update-ref', 'refs/remotes/origin/main', git(root, 'rev-parse', 'main'))
      git(root, 'update-ref', 'refs/althar/base/main', git(root, 'rev-parse', 'apart'))
      assert.isUndefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/main', toward: 'main', changeTarget: null }))
    }),
  )

  it.live('takes a failing git for git failing, not for a base gone', () =>
    Effect.gen(function* () {
      const { root } = branched()
      // Not a repository at all: rev-parse fails with more than 1.
      const nowhere = repository()
      removeTreeSync(join(nowhere, '.git'))
      assert.isUndefined(yield* baseFoundAgain(nowhere, { baseCommit: GONE, baseRef: 'main', toward: null, changeTarget: null }))
      assert.isDefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'main', toward: null, changeTarget: null }))
    }),
  )
})

describe('every worktree’s base found again on this device', () => {
  it.live('moves each whose base is gone, names the repository among several, and leaves one whose folder went', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const projects = yield* Projects
      const { project, task: first } = yield* task('Add a retry')
      const create = (title: string) =>
        Effect.flatMap(Runtime.envelope('task.create', { title }), (envelope) =>
          projects.createTask({ envelope, projectId: project.projectId, title }),
        )
      const second = yield* create('Tidy the logs')
      const third = yield* create('Drop the cache')
      const pathOf = (taskId: string) =>
        Effect.map(sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${taskId}`, (rows) => rows[0]?.path ?? '')
      const main = git(yield* pathOf(first.taskId), 'rev-parse', 'main')
      // The second's worktree is the first's too: the first works in two repositories here.
      yield* sql`UPDATE workspaces SET task_id = ${first.taskId} WHERE task_id = ${second.taskId}`
      const gone = yield* pathOf(third.taskId)
      removeTreeSync(gone)
      yield* sql`UPDATE workspaces SET base_commit = ${GONE}`
      const [binding] = yield* sql<{ name: string }>`SELECT display_name AS name FROM repository_bindings`
      const moved = yield* findBasesAgain({ deviceId: instance.deviceId }, instance.systemId)
      assert.lengthOf(moved, 2)
      for (const one of moved) {
        assert.strictEqual(one.was, GONE)
        assert.strictEqual(one.base, main)
        assert.strictEqual(one.toward, 'main')
      }
      const said = (yield* notices(first.threadId)).map((notice) => notice.title)
      assert.include(
        said,
        `${binding?.name}: The commit this task started from, ${GONE.slice(0, 7)}, is gone from the repository, as after a history rewrite: it starts from ${main.slice(0, 7)} now, where its branch meets main.`,
      )
      // The one whose folder went keeps what it recorded.
      const [left] = yield* sql<{ baseCommit: string }>`SELECT base_commit FROM workspaces WHERE task_id = ${third.taskId}`
      assert.strictEqual(left?.baseCommit, GONE)
    }).pipe(Effect.provide(runtime())),
  )
})
