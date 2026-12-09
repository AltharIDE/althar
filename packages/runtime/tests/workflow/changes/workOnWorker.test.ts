import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type ProjectWorker, readyText, readyWordOf } from '@althar/contracts'
import { AgentRequestFailed } from '@althar/provider-adapters'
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
import type { WorkerExecutionPlatform } from '../../../src/store/plans/workerExecution'
import { ask, cards, git, hostOf, mergeHere, opened, PASSED, taskBranch, worktreeOf } from '../../support/conflictsSupport'
import { fakeConnectors, hosted, repository, runtime, until } from '../../support/support'

/*
 * A task whose lead worked on a worker, with its last work still there: the
 * worker isn't connected, so it hasn't come back. Nothing of the workspace's copy
 * behind it ships, merges or is pushed, nor does its folder go once it is
 * finished, until it has; its card says why, and reads not ready to accept.
 * Once it has come back, each goes as it would.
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

/** What the workspace is told of a task's work its worker kept while it wasn't connected: why its last changes aren't here. */
const KEPT = 'hermes-box isn’t connected, so the task’s last work there hasn’t come back. Ship and Merge wait for it.'

/**
 * A worker that keeps the task's last work while it isn't connected, as the workspace's record of it says, and sends it
 * workspace once it is (`back`): until then, a checkpoint asked of it fails.
 */
const keeping = () => {
  let connected = false
  let asked = 0
  const platform: WorkerExecutionPlatform = {
    list: () => [hermes],
    open: () => Effect.die('Nothing opens on the worker here.'),
    checkpointWorktree: () =>
      Effect.suspend(() => {
        asked += 1
        return connected
          ? Effect.void
          : Effect.fail(
              new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: 'hermes-box isn’t connected.' }),
            )
      }),
    away: () => (connected ? undefined : { workerId, why: 'kept' }),
  }
  return {
    platform,
    back: () => void (connected = true),
    asked: () => asked,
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
  it.live('holds Ship, its card saying why and not ready to accept, and ships once the work has come back', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = keeping()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      // What the lead committed since its pull request opened came back with an earlier sync, and waits to go up.
      const { path } = yield* worktreeOf(taskId)
      const pushed = git(bare, 'rev-parse', taskBranch(bare) ?? '')
      writeFileSync(join(path, 'retry.txt'), 'twice\n')
      git(path, 'add', '-A')
      git(path, 'commit', '-q', '-m', 'Retry twice')
      const [held] = yield* cards(projectId)
      assert.strictEqual(held?.notInWorkspace, KEPT)
      assert.strictEqual(readyWordOf(held!), readyText.blocked)
      assert.deepStrictEqual(tagOf(yield* Effect.flip(ship(taskId))), ['NotInWorkspace', 'kept', 'hermes-box'])
      // Nothing of the workspace's copy went up.
      assert.strictEqual(git(bare, 'rev-parse', taskBranch(bare) ?? ''), pushed)
      worker.back()
      const [home] = yield* cards(projectId)
      assert.isUndefined(home?.notInWorkspace)
      assert.notStrictEqual(readyWordOf(home!), readyText.blocked)
      yield* ship(taskId)
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', taskBranch(bare) ?? '')]),
        ([there]) => there === git(path, 'rev-parse', 'HEAD'),
      )
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('holds the merge of its pull request, and merges once the work has come back', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = keeping()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      const [card] = yield* cards(projectId)
      const url = card?.change?.url ?? ''
      const head = git(bare, 'rev-parse', taskBranch(bare) ?? '')
      const changes = yield* Changes
      assert.deepStrictEqual(tagOf(yield* Effect.flip(changes.merge(taskId, head, url))), ['NotInWorkspace', 'kept', 'hermes-box'])
      assert.strictEqual((yield* cards(projectId))[0]?.change?.state, 'open')
      worker.back()
      yield* changes.merge(taskId, head, url)
      yield* until(cards(projectId), (all) => all[0]?.change?.state === 'merged')
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('holds its merge here, and merges once the work has come back', () => {
    const working = repository()
    const worker = keeping()
    return Effect.gen(function* () {
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]', true)
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = ready?.taskId ?? ''
      yield* placed(taskId, ready?.threadId ?? '')
      const main = git(working, 'rev-parse', 'main')
      assert.deepStrictEqual(tagOf(yield* Effect.flip(mergeHere(taskId))), ['NotInWorkspace', 'kept', 'hermes-box'])
      assert.strictEqual(git(working, 'rev-parse', 'main'), main)
      worker.back()
      yield* mergeHere(taskId)
      assert.notStrictEqual(git(working, 'rev-parse', 'main'), main)
      assert.isAbove(worker.asked(), 1)
    }).pipe(Effect.provide(onRuntime(worker.platform)))
  })

  it.live('keeps its folder once it is finished, by itself and by hand, and lets it go once the work has come back', () => {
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
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      const worktree = folder?.path ?? ''
      writeFileSync(join(worktree, 'retry.ts'), 'retry\n')
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'Add a retry')
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date(Date.now() - 86_400_000).toISOString()} WHERE id = ${task.taskId}`
      // As it finishes, by itself: it stays, as more of it is still to come into it.
      yield* cleanup.sweep
      assert.isTrue(existsSync(worktree))
      assert.deepStrictEqual((yield* cleanup.list).folders, [])
      const person = (yield* Instance).personId
      assert.deepStrictEqual(tagOf(yield* Effect.flip(cleanup.remove(task.taskId, null, person))), ['NotInWorkspace', 'kept', 'hermes-box'])
      assert.isTrue(existsSync(worktree))
      worker.back()
      yield* cleanup.sweep
      assert.isFalse(existsSync(worktree))
    }).pipe(Effect.provide(onRuntime(worker.platform)))
  })
})
