import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotARepository } from '../../../src/kit/errors/errors'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { repository, runtime } from '../../support/support'

/*
 * What a task's screens read from git where its repository isn't as Althar
 * set it up: a branch started over on a history of its own, a default
 * branch the person renamed, and one merged here that follows a remote
 * branch this Mac never fetched; where its branch would be pushed among
 * several remotes, none of them origin. And a project opened from a folder
 * that isn't a repository's root.
 */

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

const commit = (cwd: string, file: string, text: string) => {
  writeFileSync(join(cwd, file), text)
  git(cwd, 'add', '.')
  git(cwd, 'commit', '-q', '-m', `Write ${file}`)
  return git(cwd, 'rev-parse', 'HEAD')
}

/** A project of a repository, at `root`, and a task in it: its thread and its worktree. */
const taskIn = (root: string, worksIn?: 'checkout') =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const sql = yield* SqlClient.SqlClient
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Add a retry',
      ...(worksIn === undefined ? {} : { worksIn }),
    })
    const [folder] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM folders WHERE task_id = ${task.taskId}`
    return { threadId: task.threadId, worktree: folder?.path ?? '', branch: folder?.branch ?? '' }
  })

const shownOf = (threadId: string) =>
  Effect.flatMap(Queries, (queries) =>
    Effect.map(queries.thread(threadId, {}), (snapshot) => ({
      files: snapshot.task.files.map((file) => [file.path, file.status]),
      commits: snapshot.task.commits,
      here: snapshot.task.here.map((one) => one.branch),
      merged: snapshot.task.merged,
    })),
  )

describe('what a task’s screens read from git', () => {
  it.live('counts a branch started over on a history of its own from where its worktree started', () =>
    Effect.gen(function* () {
      const { threadId, worktree, branch } = yield* taskIn(repository())
      // The lead starts its branch over with no history in common with main, keeping the files it has.
      git(worktree, 'checkout', '-q', '--orphan', 'fresh')
      commit(worktree, 'retry.ts', 'retry\n')
      git(worktree, 'branch', '-q', '-M', branch)
      assert.deepStrictEqual(yield* shownOf(threadId), { files: [['retry.ts', 'added']], commits: 1, here: ['main'], merged: [] })
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('counts what a task changed from where it started once the person renames the default branch', () =>
    Effect.gen(function* () {
      const root = repository()
      const { threadId, worktree } = yield* taskIn(root)
      commit(worktree, 'retry.ts', 'retry\n')
      git(root, 'branch', '-q', '-m', 'main', 'trunk')
      assert.deepInclude(yield* shownOf(threadId), { files: [['retry.ts', 'added']], commits: 1 })
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('counts nothing as merged, or to merge, of a Local task that has not begun', () =>
    Effect.gen(function* () {
      const root = repository()
      const { threadId } = yield* taskIn(root, 'checkout')
      assert.deepStrictEqual(yield* shownOf(threadId), { files: [], commits: 0, here: [], merged: [] })
      // The person's own work in their checkout isn't the task's either.
      git(root, 'checkout', '-q', '-b', 'theirs')
      commit(root, 'theirs.ts', 'theirs\n')
      assert.deepStrictEqual(yield* shownOf(threadId), { files: [], commits: 0, here: [], merged: [] })
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('says a task merged here is ahead of nothing on a remote branch this Mac never fetched', () =>
    Effect.gen(function* () {
      const root = repository()
      const bare = mkdtempSync(join(tmpdir(), 'althar-remote-'))
      git(bare, 'init', '-q', '--bare', '-b', 'main')
      git(root, 'remote', 'add', 'origin', bare)
      git(root, 'config', 'branch.main.remote', 'origin')
      git(root, 'config', 'branch.main.merge', 'refs/heads/main')
      const { threadId, worktree } = yield* taskIn(root)
      const head = commit(worktree, 'retry.ts', 'retry\n')
      git(root, 'merge', '-q', '--ff-only', head)
      const shown = yield* shownOf(threadId)
      assert.deepStrictEqual(shown.here, [])
      assert.deepStrictEqual(
        shown.merged.map((one) => [one.branch, one.remote, one.ahead]),
        [['main', 'origin/main', 0]],
      )
    }).pipe(Effect.provide(withQueries())),
  )
})

/**
 * A repository whose main follows a remote that has moved on since this Mac's own main: the person's checkout is behind,
 * as it is when they never pull, and a task starts from the remote's main, as Althar starts every task. Git's answer to
 * "is it merged" is the default branch as the remote has it (T3 Code and Orca ask it so), not this Mac's copy of it.
 */
const behindItsRemote = () => {
  const root = repository()
  const bare = mkdtempSync(join(tmpdir(), 'althar-remote-'))
  git(bare, 'init', '-q', '--bare', '-b', 'main')
  git(root, 'remote', 'add', 'origin', bare)
  git(root, 'push', '-q', '-u', 'origin', 'main')
  const elsewhere = mkdtempSync(join(tmpdir(), 'althar-elsewhere-'))
  git(elsewhere, 'clone', '-q', bare, '.')
  commit(elsewhere, 'later.ts', 'later\n')
  git(elsewhere, 'push', '-q', 'origin', 'main')
  return { root, elsewhere }
}

describe('a task in a repository whose main here is behind its remote', () => {
  it.live('offers no merge here for a repository the task changed nothing in', () =>
    Effect.gen(function* () {
      const { root } = behindItsRemote()
      const { threadId } = yield* taskIn(root)
      const shown = yield* shownOf(threadId)
      assert.deepStrictEqual([shown.here, shown.merged], [[], []])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('offers no merge here once its work is on the remote’s main, merged there', () =>
    Effect.gen(function* () {
      const { root, elsewhere } = behindItsRemote()
      const { threadId, worktree } = yield* taskIn(root)
      const head = commit(worktree, 'retry.ts', 'retry\n')
      // Merged on the host (a pull request, or pushed from another computer), and fetched here as Althar's reads find it.
      git(worktree, 'push', '-q', 'origin', `${head}:refs/heads/landed`)
      git(elsewhere, 'pull', '-q', '--ff-only')
      git(elsewhere, 'merge', '-q', '--no-edit', 'origin/landed')
      git(elsewhere, 'push', '-q', 'origin', 'main')
      git(root, 'fetch', '-q', 'origin')
      const shown = yield* shownOf(threadId)
      assert.deepStrictEqual([shown.here, shown.merged], [[], []])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('still offers it for work of its own the remote doesn’t have', () =>
    Effect.gen(function* () {
      const { root } = behindItsRemote()
      const { threadId, worktree } = yield* taskIn(root)
      commit(worktree, 'retry.ts', 'retry\n')
      assert.deepStrictEqual((yield* shownOf(threadId)).here, ['main'])
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('where a task’s branch would be pushed', () => {
  it.live(
    'is nowhere Althar can tell in a repository of several remotes, none of them origin, that its default branch follows none of',
    () =>
      Effect.gen(function* () {
        const root = repository()
        git(root, 'remote', 'add', 'github', 'https://github.com/meridian/api.git')
        git(root, 'remote', 'add', 'gitlab', 'https://gitlab.com/meridian/api.git')
        const { threadId, worktree } = yield* taskIn(root)
        commit(worktree, 'retry.ts', 'retry\n')
        const here = (yield* (yield* Queries).thread(threadId, {})).task.here
        assert.deepStrictEqual(
          here.map((one) => [one.branch, one.remote]),
          [['main', null]],
        )
      }).pipe(Effect.provide(withQueries())),
  )
})

describe('a project opened with repositories named', () => {
  it.live('takes none that is a folder inside a repository rather than its root', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const root = repository()
      const inside = join(root, 'src')
      mkdirSync(inside)
      const folder = mkdtempSync(join(tmpdir(), 'althar-folder-'))
      const refused = yield* Effect.flip(
        projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folder, repositories: [inside] }),
      )
      assert.instanceOf(refused, NotARepository)
      // Named with its root, the root is taken, once.
      const opened = yield* projects.open({
        envelope: yield* Runtime.envelope('project.open', {}),
        path: folder,
        repositories: [inside, root, root],
      })
      assert.lengthOf(yield* projects.repositories(opened.projectId), 1)
    }).pipe(Effect.provide(runtime())),
  )
})
