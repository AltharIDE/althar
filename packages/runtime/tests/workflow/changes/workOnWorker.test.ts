import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type ProjectWorker, readyText, readyWordOf } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { FolderCleanup } from '../../../src/workflow/tasks/folderCleanup'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Runs } from '../../../src/workflow/runs/runs'
import { Sessions } from '../../../src/sessions/sessions'
import { type WorkerExecutionPlatform, WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { ask, cards, git, hostOf, mergeHere, opened, PASSED, taskBranch, worktreeOf } from '../../support/conflictsSupport'
import { fakeConnectors, hosted, repository, runtime, until } from '../../support/support'
import { checkoutThere, commitThere, pushedFrom, withOrigin, type WorkerPush } from '../../support/workerPushes'

/*
 * A task whose lead worked on a worker, with its last work still there: the worker's checkout is the task's own copy of
 * it, and the worker pushes its branch to the code host itself before the home ships, merges or pushes it. While the
 * worker isn't connected it can't, so nothing of the home's copy behind it ships, merges or is pushed, nor does its folder
 * go once it is finished; its card says why, and reads not ready to accept. Once the worker pushes, each goes as it
 * would, on what it pushed.
 */

const workerId = 'wrk_' + '7'.repeat(32)
const AGENTS = ['claude-code', 'codex', 'opencode', 'cursor', 'gemini', 'copilot']
const hermes: ProjectWorker = {
  workerId,
  name: 'hermes-box',
  providers: AGENTS,
  busy: false,
  readiness: {
    sandbox: { starts: true },
    tools: [],
    models: [],
    agents: AGENTS.map((providerId) => ({ providerId, starts: true })),
  },
}

/** What the task's card says while its worker isn't connected to push its work. */
const KEPT = 'hermes-box isn’t connected, so it can’t push the task’s branch now. Try again once it’s back.'

/**
 * A worker that keeps the task's checkout while it isn't connected, as the home's record of it says, and pushes its branch
 * from there once it is (`back`): until then, a push asked of it fails as one of a worker away does. Its checkout is made
 * from the home's copy as a start sends it (`checkoutOf`), where the lead's work since is.
 */
const keeping = () => {
  let connected = false
  let checkout: string | undefined
  const pushes: Array<{ readonly url: string; readonly branch: string }> = []
  const platform: WorkerExecutionPlatform = {
    list: () => [hermes],
    open: () => Effect.die('Nothing opens on the worker here.'),
    pushFrom: (input) =>
      Effect.suspend((): WorkerPush => {
        pushes.push({ url: input.url, branch: input.branch })
        if (!connected)
          return Effect.fail(
            new WorkerPushFailed({ why: 'away', said: 'hermes-box isn’t connected, so it can’t push the task’s branch now.' }),
          )
        return checkout === undefined ? Effect.succeed('here' as const) : pushedFrom(checkout, input)
      }),
    away: () => (connected ? undefined : { workerId, why: 'kept' }),
  }
  return {
    platform,
    back: () => void (connected = true),
    pushes,
    checkoutOf: (worktree: string) => (checkout ??= checkoutThere(worktree)),
  }
}

const onRuntime = (workers: WorkerExecutionPlatform, github?: ReturnType<typeof hostOf>) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        {
          workers,
          connectors: fakeConnectors(github === undefined ? {} : { github }),
          listenEvery: Duration.millis(100),
          idle: { quiet: Duration.millis(300) },
        },
      ),
    ),
  )

/** The task, its lead stopped, placed on the worker: its last work there, as its plan says. */
const placed = (taskId: string, threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    yield* sessions.stop(threadId)
    yield* until(
      Effect.map(sessions.running(threadId), (running) => (Option.isNone(running) ? [true] : [])),
      (none) => none.length === 1,
    )
    yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.workerId', ${workerId})
      WHERE task_id = ${taskId} AND state = 'accepted'`
  })

const tagOf = (error: unknown) => {
  const said = error as { readonly _tag?: string; readonly why?: string; readonly name?: string }
  return [said._tag, said.why, said.name]
}

const ship = (taskId: string) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    const route = { review: false, far: 'push' } as const
    return yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId, route }), taskId, route })
  })

describe('a task whose last work is still on its worker', () => {
  it.live('holds Ship while its worker can’t push, its card saying why, and ships what the worker pushes once it can', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = keeping()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      // What the lead committed on the worker since its pull request opened: there only, and waiting to go up.
      const { path } = yield* worktreeOf(taskId)
      const pushed = git(bare, 'rev-parse', taskBranch(bare) ?? '')
      const there = worker.checkoutOf(path)
      const retry = commitThere(there, 'retry.txt', 'twice\n', 'Retry twice')
      // Nothing said of it before anything asks it to push.
      assert.isUndefined((yield* cards(projectId))[0]?.notHome)
      assert.deepStrictEqual(tagOf(yield* Effect.flip(ship(taskId))), ['NotHome', 'kept', 'hermes-box'])
      // Asked to push its branch to the host the task's pull request is on, as the home would.
      assert.deepInclude(worker.pushes, { url: bare, branch: taskBranch(bare) ?? '' })
      const [held] = yield* cards(projectId)
      assert.strictEqual(held?.notHome, KEPT)
      assert.strictEqual(readyWordOf(held!), readyText.blocked)
      // Nothing of the home's copy went up.
      assert.strictEqual(git(bare, 'rev-parse', taskBranch(bare) ?? ''), pushed)
      worker.back()
      yield* ship(taskId)
      // The worker pushed its work to Althar's own ref, and the home's copy is at it; Ship publishes the branch from there, as
      // for a task here, and what went is all of it.
      assert.strictEqual(git(bare, 'rev-parse', `refs/althar/work/${taskBranch(bare) ?? ''}`), retry)
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
      yield* until(
        Effect.sync(() => git(bare, 'rev-parse', taskBranch(bare) ?? '')),
        (head) => head === retry,
      )
      const [home] = yield* cards(projectId)
      assert.isUndefined(home?.notHome)
      assert.notStrictEqual(readyWordOf(home!), readyText.blocked)
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('holds the merge of its pull request, and merges what the worker pushed once it can', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = keeping()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      const [card] = yield* cards(projectId)
      const url = card?.change?.url ?? ''
      const { path } = yield* worktreeOf(taskId)
      const seen = git(bare, 'rev-parse', taskBranch(bare) ?? '')
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      const changes = yield* Changes
      assert.deepStrictEqual(tagOf(yield* Effect.flip(changes.merge(taskId, seen, url))), ['NotHome', 'kept', 'hermes-box'])
      assert.strictEqual((yield* cards(projectId))[0]?.change?.state, 'open')
      assert.strictEqual(git(bare, 'rev-parse', taskBranch(bare) ?? ''), seen)
      worker.back()
      // What the person saw isn't all of it: the worker's push went first, and the pull request's head moved on with it.
      assert.strictEqual(tagOf(yield* Effect.flip(changes.merge(taskId, seen, url)))[0], 'ChangedSinceSeen')
      assert.strictEqual(git(bare, 'rev-parse', taskBranch(bare) ?? ''), retry)
      assert.notStrictEqual((yield* cards(projectId))[0]?.change?.state, 'merged')
      yield* changes.merge(taskId, retry, url)
      yield* until(cards(projectId), (all) => all[0]?.change?.state === 'merged')
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('holds its merge here, and merges once the worker has pushed its work', () => {
    const { working, origin } = withOrigin()
    const worker = keeping()
    return Effect.gen(function* () {
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]', true)
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = ready?.taskId ?? ''
      yield* placed(taskId, ready?.threadId ?? '')
      const { path } = yield* worktreeOf(taskId)
      const seen = git(path, 'rev-parse', 'HEAD')
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      const main = git(working, 'rev-parse', 'main')
      assert.deepStrictEqual(tagOf(yield* Effect.flip(mergeHere(taskId))), ['NotHome', 'kept', 'hermes-box'])
      assert.strictEqual(git(working, 'rev-parse', 'main'), main)
      worker.back()
      yield* mergeHere(taskId)
      // The worker pushed its branch first, to Althar's own ref on the project's remote as the person's git reaches it, and the
      // home took it: nothing of the lead's work there is left behind. What the person saw merged.
      assert.strictEqual(git(origin, 'rev-parse', `refs/althar/work/${git(path, 'branch', '--show-current')}`), retry)
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
      assert.notStrictEqual(git(working, 'rev-parse', 'main'), main)
      assert.strictEqual(git(working, 'merge-base', '--is-ancestor', seen, 'main'), '')
      assert.isAbove(worker.pushes.length, 1)
    }).pipe(Effect.provide(onRuntime(worker.platform)))
  })

  it.live('keeps its folder once it is finished, by itself and by hand, and lets it go once the worker has none of it', () => {
    const worker = keeping()
    return Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const cleanup = yield* FolderCleanup
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Add a retry',
      })
      const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${task.taskId}`
      const worktree = workspace?.path ?? ''
      writeFileSync(join(worktree, 'retry.ts'), 'retry\n')
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'Add a retry')
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date(Date.now() - 86_400_000).toISOString()} WHERE id = ${task.taskId}`
      // As it finishes, by itself: it stays, as its worker still keeps work of it that may not have gone up.
      yield* cleanup.sweep
      assert.isTrue(existsSync(worktree))
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
      const person = (yield* Instance).personId
      assert.deepStrictEqual(tagOf(yield* Effect.flip(cleanup.remove(task.taskId, null, person))), ['NotHome', 'kept', 'hermes-box'])
      assert.isTrue(existsSync(worktree))
      worker.back()
      yield* cleanup.sweep
      assert.isFalse(existsSync(worktree))
    }).pipe(Effect.provide(onRuntime(worker.platform)))
  })
})
