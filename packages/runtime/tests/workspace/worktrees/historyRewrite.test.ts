import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import type { ProjectId } from '@althar/domain'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { baseFoundAgain, findBasesAgain } from '../../../src/workspace/worktrees/baseAgain'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, leadRests, notices, repository, runtime, until } from '../../support/support'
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
const rewrite = (root: string, worktree: string, onto: 'rebase' | 'reset', kept = false) => {
  const old = git(root, 'rev-parse', 'main')
  // Kept, a ref of the person's still reaches it, as a backup a rewrite leaves.
  if (kept) git(root, 'update-ref', 'refs/backup/main', old)
  git(root, 'commit', '-q', '--amend', '-m', 'Start, without what leaked')
  if (onto === 'rebase') git(worktree, 'rebase', '-q', '--onto', 'main', old)
  else git(worktree, 'reset', '-q', '--hard', 'main')
  for (const ref of git(root, 'for-each-ref', '--format=%(refname)', 'refs/althar', 'refs/remotes').split('\n'))
    if (ref !== '') git(root, 'update-ref', '-d', ref)
  git(worktree, 'update-ref', '-d', 'ORIG_HEAD')
  git(root, 'reflog', 'expire', '--expire=now', '--all')
  git(root, 'gc', '-q', '--prune=now')
  assert.strictEqual(has(root, old), kept, kept ? 'the old base is kept' : 'the old base is pruned')
  return old
}

const baseOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ baseCommit: string | null }>`SELECT base_commit FROM folders WHERE task_id = ${taskId}`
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
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      return { projectId: project.projectId, taskId: task.taskId, threadId: task.threadId, path: folder?.path ?? '' }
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
      // A fork's main has the task's commit already: never what the task works toward, so never where its base is found.
      git(working, 'update-ref', 'refs/remotes/fork/main', git(task.path, 'rev-parse', 'HEAD'))

      // The person opens its pull request: it opens, from the branch as rewritten.
      yield* (yield* Runs).publish(task.taskId, 'person')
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
      yield* sql`UPDATE folders SET held_at = ${new Date().toISOString()} WHERE task_id = ${task.taskId}`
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

  it.live('finds its base again as the person says to try publishing again', () => {
    const { working, bare, github } = onGitHub()
    github.failNext('openChange', 'rejected', undefined, 422)
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const projects = yield* Projects
      const plans = yield* Plans
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
        description: 'Add a retry. [lead:finish] [lead:edit]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: task.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: 'draft',
        held: true,
      })
      yield* plans.start(planId, instance.personId)
      // The host refuses to open it: its publish step waits on the person.
      const [call] = yield* until(
        sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck' AND state = 'open'`,
        (rows) => rows.length === 1,
      )
      assert.lengthOf(github.changes, 0)
      // Meanwhile the history is rewritten and force-pushed, the task's branch with it.
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      const path = folder?.path ?? ''
      const old = rewrite(working, path, 'rebase')
      git(working, 'push', '-q', '--force', bare, 'main')
      git(path, 'push', '-q', '--force', bare, `HEAD:refs/heads/${BRANCH}`)
      // Try again opens it, once its lead's turn is over.
      yield* leadRests(task.threadId)
      yield* (yield* Runs).answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'retry', agentId: 'codex' },
      })
      yield* until(
        Effect.sync(() => github.changes.length),
        (opened) => opened === 1,
      )
      assert.strictEqual(github.changes[0]?.source, BRANCH)
      assert.strictEqual(yield* baseOf(task.taskId), git(working, 'rev-parse', 'main'))
      assert.isTrue((yield* notices(task.threadId)).some((notice) => notice.title?.includes(`${old.slice(0, 7)}, is gone`)))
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
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      const queries = yield* Queries
      const mergedOf = Effect.map(queries.thread(task.threadId, {}), (snapshot) => snapshot.task.merged)
      assert.deepStrictEqual(yield* mergedOf, [])
      // It never started: after the rewrite its branch sits on the new main, with nothing of its own.
      rewrite(root, folder?.path ?? '', 'reset')
      assert.deepStrictEqual(yield* mergedOf, [])
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime()))))
  })

  /** A repository whose main follows a remote, opened as a project, with a task in it: the task, its worktree and its slug. */
  const followed = () =>
    Effect.gen(function* () {
      const root = repository()
      identify(root, 'Fake', 'fake@althar.test')
      const remote = mkdtempSync(join(tmpdir(), 'althar-remote-'))
      git(remote, 'init', '-q', '--bare', '-b', 'main')
      git(root, 'remote', 'add', 'origin', remote)
      git(root, 'push', '-q', '-u', 'origin', 'main')
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
      })
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ path: string; slug: string; repository: string }>`
        SELECT w.path, k.slug, b.slug AS repository FROM folders w JOIN tasks k ON k.id = w.task_id
        JOIN repository_bindings b ON b.id = w.binding_id WHERE w.task_id = ${task.taskId}`
      return {
        root,
        remote,
        projectId: project.projectId,
        task,
        path: row?.path ?? '',
        slug: row?.slug ?? '',
        repository: row?.repository ?? '',
      }
    })

  /** Commits a file in the worktree: its head. */
  const commit = (cwd: string) => {
    writeFileSync(join(cwd, 'retry.ts'), 'retry\n')
    git(cwd, 'add', '.')
    git(cwd, 'commit', '-q', '-m', 'Add a retry')
    return git(cwd, 'rev-parse', 'HEAD')
  }

  it.live('finds its base again before merging here, so what merged is still its own to push', () =>
    Effect.gen(function* () {
      const { root, remote, task, path, repository: slug } = yield* followed()
      commit(path)
      rewrite(root, path, 'rebase')
      git(root, 'push', '-q', '--force', 'origin', 'main')
      const changes = yield* Changes
      yield* changes.mergeHere(task.taskId, [{ repository: slug, head: git(path, 'rev-parse', 'HEAD') }])
      // Its base was found again before main moved: merged here, with its commit for the remote, which Push sends.
      assert.strictEqual(yield* baseOf(task.taskId), git(remote, 'rev-parse', 'main'))
      const merged = (yield* (yield* Queries).thread(task.threadId, {})).task.merged
      assert.deepStrictEqual(
        merged.map((one) => [one.branch, one.remote, one.ahead]),
        [['main', 'origin/main', 1]],
      )
      assert.deepStrictEqual(yield* changes.pushHere(task.taskId), [{ branch: 'main', remote: 'origin/main' }])
      assert.strictEqual(git(remote, 'rev-parse', 'main'), git(root, 'rev-parse', 'main'))
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('finds its base again on the person’s word where the old commit is still kept, its branch as it was', () =>
    Effect.gen(function* () {
      const { root, projectId, task, path, slug } = yield* followed()
      commit(path)
      const old = rewrite(root, path, 'rebase', true)
      const head = git(path, 'rev-parse', 'HEAD')
      // Still here, the old commit is never taken for gone: Ship and publishing leave it.
      assert.strictEqual(yield* baseOf(task.taskId), old)
      const coordinatorThread = yield* (yield* Coordinator).thread(projectId)
      const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId: coordinatorThread, taskId: null, sessionId: 'none' }
      const found = git(root, 'rev-parse', 'main')
      assert.strictEqual(
        yield* callTool(coordinator, 'find_base_again', { task: slug, why: 'the person asked' }),
        `${slug} starts from ${found.slice(0, 7)} in ${git(root, 'rev-parse', '--show-toplevel').split('/').at(-1)} (where it meets main, in place of ${old.slice(0, 7)}) now; its branch is as it was, and its thread says so.`,
      )
      assert.strictEqual(yield* baseOf(task.taskId), found)
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), head)
      assert.include(
        (yield* notices(task.threadId)).map((notice) => notice.title),
        `This task starts from ${found.slice(0, 7)} now, where its branch meets main, in place of ${old.slice(0, 7)}; its branch is as it was.`,
      )
      // Asked again, it starts there already.
      assert.match(yield* callTool(coordinator, 'find_base_again', { task: slug }), /^Nothing changed:/)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('finds its base again on the repository its work goes to now, not the fork it started from', () =>
    Effect.gen(function* () {
      const root = repository()
      identify(root, 'Fake', 'fake@althar.test')
      // A fork's clone, its parent as upstream.
      git(root, 'remote', 'add', 'origin', 'git@github.com:alice/api.git')
      git(root, 'remote', 'add', 'upstream', 'git@github.com:acme/api.git')
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: root })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
      })
      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      const path = folder?.path ?? ''
      // It started from the fork's main; since then the project sends a fork's pull requests to the repository it came from.
      yield* sql`UPDATE folders SET base_ref = 'origin/main' WHERE task_id = ${task.taskId}`
      yield* sql`UPDATE repository_bindings SET change_target = 'upstream'`
      commit(path)
      const old = rewrite(root, path, 'rebase')
      const own = git(path, 'rev-parse', 'HEAD')
      const parent = git(root, 'rev-parse', 'main')
      // Upstream's main is the rewritten start; the fork's has the task's commit already.
      git(root, 'update-ref', 'refs/remotes/upstream/main', parent)
      git(root, 'update-ref', 'refs/remotes/origin/main', own)
      const instance = yield* Instance
      const moved = yield* findBasesAgain({ deviceId: instance.deviceId, taskId: task.taskId }, instance.systemId)
      assert.deepStrictEqual(
        moved.map((one) => [one.was, one.base]),
        [[old, parent]],
      )
      assert.strictEqual(yield* baseOf(task.taskId), parent)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )
})

describe('finding a base after history changes', () => {
  it.live('uses the oldest shared base when the fetched and remote-tracking refs disagree', () =>
    Effect.gen(function* () {
      const root = repository()
      identify(root, 'Test', 'test@althar.test')
      const first = git(root, 'rev-parse', 'HEAD')
      git(root, 'commit', '--allow-empty', '-qm', 'Prepare retries')
      const second = git(root, 'rev-parse', 'HEAD')
      git(root, 'update-ref', 'refs/remotes/origin/main', second)
      git(root, 'update-ref', 'refs/althar/base/main', first)
      const recorded = { baseCommit: 'f'.repeat(40), baseRef: 'origin/main', toward: null, changeTarget: null }
      assert.deepStrictEqual(yield* baseFoundAgain(root, recorded), { base: first, toward: 'main', gone: true })
      git(root, 'update-ref', 'refs/althar/base/main', second)
      assert.deepStrictEqual(yield* baseFoundAgain(root, recorded), { base: second, toward: 'main', gone: true })
      assert.isUndefined(yield* baseFoundAgain(root, { ...recorded, baseCommit: second }, true))
      assert.isUndefined(yield* baseFoundAgain(root, { ...recorded, baseRef: null }))
      assert.isUndefined(yield* baseFoundAgain(root, { ...recorded, baseRef: 'missing' }))
      assert.deepStrictEqual(yield* baseFoundAgain(root, { ...recorded, baseRef: 'main' }), { base: second, toward: 'main', gone: true })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('leaves a missing worktree alone when checking every task on this device', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Find the task’s starting point',
      })
      const original = yield* baseOf(task.taskId)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE folders SET path = ${join(tmpdir(), task.taskId, 'missing')} WHERE task_id = ${task.taskId}`
      const { deviceId, personId } = yield* Instance
      assert.deepStrictEqual(yield* findBasesAgain({ deviceId }, personId, { always: true }), [])
      assert.strictEqual(yield* baseOf(task.taskId), original)
      assert.deepStrictEqual(yield* notices(task.threadId), [])
    }).pipe(Effect.provide(runtime())),
  )
})
