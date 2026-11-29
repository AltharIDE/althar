import { execFileSync } from 'node:child_process'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { Policies } from '../src/Policies'
import { Projects } from '../src/Projects'
import { Queries } from '../src/Queries'
import { Runs } from '../src/Runs'
import * as Runtime from '../src/Runtime'
import { Sessions } from '../src/Sessions'
import { fakeConnectors, HOST, hosted, notices, repository, runtime, until } from './support'
import { identify } from '@althar/testing'

/*
 * A repository whose history is rewritten and force-pushed, as `git
 * filter-repo` does to strip what should never have been committed: every
 * commit gets a new id, and the old ones are pruned. A task whose recorded
 * base was one of them finds its base again, where its branch meets the
 * branch it works toward, says so, and publishes; an empty branch isn't
 * taken for merged.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** Whether the repository still has the commit. */
const has = (cwd: string, commit: string) => {
  try {
    execFileSync('git', ['cat-file', '-e', `${commit}^{commit}`], { cwd, stdio: 'ignore' })
    return true
  } catch {
    return false
  }
}

/**
 * Rewrites `main`'s tip in `root` as a history rewrite would, and the task's branch with it: `onto` says how the branch moves onto
 * the new history. Then every ref of Althar's own and every reflog that still reaches the old commits goes, and they are pruned.
 * Its old tip, which the task recorded as its base.
 */
const rewrite = (root: string, worktree: string, onto: 'rebase' | 'reset') => {
  const old = git(root, 'rev-parse', 'main')
  git(root, 'commit', '-q', '--amend', '-m', 'Start, without what leaked')
  if (onto === 'rebase') git(worktree, 'rebase', '-q', '--onto', 'main', old)
  else git(worktree, 'reset', '-q', '--hard', 'main')
  for (const ref of git(root, 'for-each-ref', '--format=%(refname)', 'refs/althar', 'refs/remotes').split('\n'))
    if (ref !== '') git(root, 'update-ref', '-d', ref)
  git(worktree, 'update-ref', '-d', 'ORIG_HEAD')
  git(root, 'reflog', 'expire', '--expire=now', '--all')
  git(root, 'gc', '-q', '--prune=now')
  assert.isFalse(has(root, old), 'the old base is pruned')
  return old
}

const baseOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ baseCommit: string | null }>`SELECT base_commit FROM workspaces WHERE task_id = ${taskId}`
    return row?.baseCommit ?? null
  })

describe('a task after a history rewrite of its base', () => {
  const runtimeWith = (github: FakeService) =>
    Queries.layer.pipe(
      Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
    )

  /** A repository on the fake GitHub, its lead committing as the person does. */
  const onGitHub = () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    identify(working, 'Fake', 'fake@althar.test')
    return { working, bare, github }
  }

  const BRANCH = 'althar/add-a-retry'

  /** A planned task whose lead committed its part, ending on its branch with no pull request; done, and its lead idle. */
  const finished = (working: string) =>
    Effect.gen(function* () {
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      yield* (yield* Policies).set(project.projectId, { end: 'none' }, instance.personId)
      const coordinator = yield* Coordinator
      const threadId = yield* coordinator.thread(project.projectId)
      const body = 'Add a retry. [coordinator:plan-no-review] [lead:finish] [lead:edit]'
      yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
      const queries = yield* Queries
      const [card] = yield* until(
        Effect.map(queries.board(project.projectId), (board) => board.tasks),
        (tasks) => tasks[0]?.phase === 'ready',
      )
      const task = card ?? assert.fail('no card')
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.busy(task.threadId)),
        (busy) => !busy,
      )
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${task.taskId}`
      return { projectId: project.projectId, taskId: task.taskId, threadId: task.threadId, path: workspace?.path ?? '' }
    })

  it.live('finds its base again where its branch meets main, says so, and opens its pull request', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* finished(working)
      const committed = git(task.path, 'log', '-1', '--format=%s')
      const old = rewrite(working, task.path, 'rebase')
      // Force-pushed, the host has the new history, the task's branch on it too.
      git(working, 'push', '-q', '--force', bare, 'main')
      git(task.path, 'push', '-q', '--force', bare, `HEAD:refs/heads/${BRANCH}`)
      assert.strictEqual(yield* baseOf(task.taskId), old)

      // The person opens its pull request: it opens, from the branch as rewritten.
      yield* (yield* Runs).publish(task.taskId)
      assert.deepStrictEqual([github.changes[0]?.source, github.changes[0]?.target], [BRANCH, 'main'])
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD'))
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), committed)
      // Its base is where its branch meets main now, and its thread says why it moved.
      const found = git(working, 'rev-parse', 'main')
      assert.strictEqual(yield* baseOf(task.taskId), found)
      const said = (yield* notices(task.threadId)).map((notice) => notice.title)
      assert.include(
        said,
        `The commit this task started from, ${old.slice(0, 7)}, is gone from the repository, as after a history rewrite: it starts from ${found.slice(0, 7)} now, where its branch meets main.`,
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('finds its base again before Ship sends what waits', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* finished(working)
      // The person commits a tweak in its worktree after the plan, which waits for Ship.
      git(task.path, 'commit', '-q', '--allow-empty', '-m', 'Retry twice')
      yield* sql`UPDATE workspaces SET held_at = ${new Date().toISOString()} WHERE task_id = ${task.taskId}`
      const old = rewrite(working, task.path, 'rebase')
      git(working, 'push', '-q', '--force', bare, 'main')
      git(task.path, 'push', '-q', '--force', bare, `HEAD~1:refs/heads/${BRANCH}`)
      yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        Effect.sync(() => git(bare, 'rev-parse', BRANCH)),
        (there) => there === git(task.path, 'rev-parse', 'HEAD'),
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'Retry twice')
      assert.strictEqual(yield* baseOf(task.taskId), git(working, 'rev-parse', 'main'))
      assert.isTrue((yield* notices(task.threadId)).some((notice) => notice.title?.includes(old.slice(0, 7))))
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('never takes an empty branch moved onto the new history for merged here', () => {
    const root = repository()
    identify(root, 'Fake', 'fake@althar.test')
    return Effect.gen(function* () {
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
      })
      const sql = yield* SqlClient.SqlClient
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${task.taskId}`
      const queries = yield* Queries
      const mergedOf = Effect.map(queries.thread(task.threadId, {}), (snapshot) => snapshot.task.merged)
      assert.deepStrictEqual(yield* mergedOf, [])
      // It never started: after the rewrite its branch sits on the new main, with nothing of its own.
      rewrite(root, workspace?.path ?? '', 'reset')
      assert.deepStrictEqual(yield* mergedOf, [])
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime()))))
  })
})
