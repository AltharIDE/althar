import { existsSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'

import { type ProjectWorker, readyText, readyWordOf } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background } from '../../../src/kit/background/background'
import { Changes } from '../../../src/workflow/changes/changes'
import { gitOutcome } from '../../../src/kit/git/git'
import { FolderCleanup } from '../../../src/workflow/tasks/folderCleanup'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Runs } from '../../../src/workflow/runs/runs'
import { Sessions } from '../../../src/sessions/sessions'
import { type WorkerExecutionPlatform, WorkerPushFailed, type WorkerSetAside } from '../../../src/store/plans/workerExecution'
import { ask, cards, git, hostOf, mergeHere, opened, PASSED, taskBranch, worktreeOf } from '../../support/conflictsSupport'
import { fakeConnectors, hosted, repository, runtime, until } from '../../support/support'
import { checkoutThere, commitThere, pushedFrom, withOrigin, type WorkerPush } from '../../support/workerPushes'

/*
 * A task whose lead worked on a worker, with its last work still there: the worker's checkout is the task's own copy of
 * it, and the worker sends its commits back over its own connection before the workspace ships, merges or pushes it. While the
 * worker isn't connected it can't, so nothing of the workspace's copy behind it ships, merges or is pushed, nor does its folder
 * go once it is finished; its card says why, and reads not ready to accept. Once the worker sends, each goes as it would,
 * on what it sent, from the workspace's copy.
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
const KEPT = 'hermes-box isn’t connected. The lead’s work there comes in once it’s back.'

/**
 * A worker that keeps the task's checkout while it isn't connected, as the workspace's record of it says, and pushes its branch
 * from there once it is (`back`): until then, a push asked of it fails as one of a worker away does. Its checkout is made
 * from the workspace's copy as a start sends it (`checkoutOf`), where the lead's work since is.
 */
const keeping = () => {
  let connected = false
  let checkout: string | undefined
  const pushes: Array<{ readonly worktree: string }> = []
  const platform: WorkerExecutionPlatform = {
    list: () => [hermes],
    open: () => Effect.die('Nothing opens on the worker here.'),
    pushFrom: (input) =>
      Effect.suspend((): WorkerPush => {
        pushes.push({ worktree: input.worktree })
        if (!connected)
          return Effect.fail(
            new WorkerPushFailed({ why: 'away', said: 'hermes-box isn’t connected, so the lead’s work there can’t be reached.' }),
          )
        return checkout === undefined ? Effect.succeed('here' as const) : pushedFrom(checkout, input)
      }),
    away: () => (connected ? undefined : { workerId, why: 'kept' }),
    enrolled: () => [{ workerId, connected, busy: false, providers: [], projectIds: [] }],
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

/**
 * A worker that keeps the task's own folder, made from the workspace's copy as a start sends it (`checkoutOf`), where the lead's
 * work since is: it sends that workspace before the workspace ships, and pushes the task's branch to its code host from there
 * (`pushBranch`). Each push asked of it is kept; `refuse` has the next ones refused there, in git's words.
 */
const owning = () => {
  let checkout: string | undefined
  const pushes: Array<Parameters<NonNullable<WorkerExecutionPlatform['pushBranch']>>[0]> = []
  let refusing: string | undefined
  let setAside: ((kept: WorkerSetAside) => Promise<void>) | undefined
  const platform: WorkerExecutionPlatform = {
    list: () => [hermes],
    open: () => Effect.die('Nothing opens on the worker here.'),
    setAsideOn: (tell) => void (setAside = tell),
    pushFrom: (input) => (checkout === undefined ? Effect.succeed('here' as const) : pushedFrom(checkout, input)),
    pushBranch: (input) =>
      Effect.suspend(() => {
        pushes.push(input)
        if (refusing !== undefined) return Effect.fail(new WorkerPushFailed({ why: 'refused', said: refusing }))
        git(checkout ?? '', 'push', '-q', input.url, `${input.commit}:refs/heads/${input.branch}`)
        return Effect.succeed('pushed' as const)
      }),
  }
  return {
    platform,
    pushes,
    refuse: (said: string) => void (refusing = said),
    /** What the workspace tells the runtime as the task's folder there opens with work set aside. */
    setAside: (kept: WorkerSetAside) => setAside?.(kept) ?? Promise.reject(new Error('The runtime hears nothing set aside.')),
    checkoutOf: (worktree: string) => (checkout ??= checkoutThere(worktree)),
  }
}

describe('a task on a worker that keeps its folder', () => {
  it.live('ships its branch from its folder there, with the sign-in the workspace has to lend, none where it has none', () => {
    const { working, bare } = hosted()
    // A file's address as git and a worker take it, on Windows too (file:///D:/…).
    const address = pathToFileURL(bare).href
    const github = hostOf(
      bare,
      () => PASSED,
      () => {},
      { pushUrl: address },
    )
    const worker = owning()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      const { path } = yield* worktreeOf(taskId)
      const branch = taskBranch(bare) ?? ''
      // What the lead committed there since its pull request opened: it comes back, then goes up from there.
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      yield* ship(taskId)
      // Ship's run publishes it, after Ship has answered: the branch there, and Althar's own ref of what it pushed, as for a
      // push from here.
      yield* until(
        Effect.map(gitOutcome(path, 'rev-parse', '--verify', '--quiet', `refs/althar/pushed/${branch}`), (pushed) => [
          git(bare, 'rev-parse', branch),
          pushed.stdout,
        ]),
        ([there, pushed]) => there === retry && pushed === retry,
        'the branch pushed, and kept as pushed',
      )
      // Asked of the worker the task is on, from its folder there: the address as it is, and no sign-in, as a file has none.
      assert.deepStrictEqual(worker.pushes, [{ workerId, projectId, worktree: path, url: address, commit: retry, branch }])
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('pushes from the workspace where its worker can’t sign in to the host, and not where the host refuses what it pushed', () => {
    const { working, bare } = hosted()
    const github = hostOf(
      bare,
      () => PASSED,
      () => {},
      { pushUrl: pathToFileURL(bare).href },
    )
    const worker = owning()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      const { path } = yield* worktreeOf(taskId)
      const branch = taskBranch(bare) ?? ''
      const before = git(bare, 'rev-parse', branch)
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      const changes = yield* Changes
      const url = (yield* cards(projectId))[0]?.change?.url ?? ''
      // The host refuses what went up there: so it would from here, and nothing goes from the workspace behind it.
      worker.refuse(' ! [remote rejected] HEAD -> branch (pre-receive hook declined)')
      assert.deepStrictEqual(tagOf(yield* Effect.flip(changes.push(taskId, retry, url))), ['PushRefused', 'refused', 'PushRefused'])
      assert.strictEqual(git(bare, 'rev-parse', branch), before)
      // Nothing lent, the worker's own git can't sign in there: the workspace's, as the person's own, pushes the same commit.
      worker.refuse('git@github.com: Permission denied (publickey).')
      yield* changes.push(taskId, retry, url)
      // Each asked of the worker first, Althar's own push of what the lead committed among them.
      assert.isTrue(worker.pushes.every((one) => one.workerId === workerId && one.commit === retry))
      assert.strictEqual(git(bare, 'rev-parse', branch), retry)
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('says in its thread what its folder there set aside as it opened again, and how to bring it back', () => {
    const { working, bare } = hosted()
    const github = hostOf(
      bare,
      () => PASSED,
      () => {},
    )
    const worker = owning()
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* opened(working, '')
      const { path } = yield* worktreeOf(taskId)
      const ref = `refs/althar/set-aside/war_${'1'.repeat(32)}`
      yield* Effect.promise(() => worker.setAside({ workerId, worktree: path, directory: '', ref, came: true }))
      yield* Effect.promise(() => worker.setAside({ workerId, worktree: path, directory: 'web', ref, came: { why: 'It was too large.' } }))
      const sql = yield* SqlClient.SqlClient
      const notices = yield* sql<{ severity: string; description: string }>`
        SELECT json_extract(content, '$.severity') AS severity, json_extract(content, '$.description') AS description
        FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice'
          AND json_extract(content, '$.title') = 'Work only hermes-box had was set aside' ORDER BY rowid`
      assert.deepStrictEqual(
        notices.map(({ severity }) => severity),
        ['warning', 'warning'],
      )
      // Come here, it is kept on both computers; else only there, and it says why.
      assert.include(
        notices[0]?.description,
        `All of them are kept, here and there, at ${ref}: run git stash apply ${ref} in the task’s folder`,
      )
      assert.include(notices[1]?.description, `kept there, at ${ref}: run git stash apply ${ref} in the task’s web folder on hermes-box`)
      assert.include(notices[1]?.description, 'They couldn’t come here: It was too large.')
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })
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
      // Its turn's end asks it for its work already, where the project pushes by itself: away, nothing comes.
      assert.deepStrictEqual(tagOf(yield* Effect.flip(ship(taskId))), ['NotInWorkspace', 'kept', 'hermes-box'])
      // Asked to send its work from the task's folder there, over its own connection.
      assert.deepInclude(worker.pushes, { worktree: path })
      const [held] = yield* cards(projectId)
      assert.strictEqual(held?.notInWorkspace, KEPT)
      assert.strictEqual(readyWordOf(held!), readyText.blocked)
      // Nothing of the workspace's copy went up.
      assert.strictEqual(git(bare, 'rev-parse', taskBranch(bare) ?? ''), pushed)
      worker.back()
      yield* ship(taskId)
      // The worker sent its work over its own connection, and the workspace's copy is at it; Ship publishes the branch from there,
      // as for a task here, and what went is all of it.
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
      yield* until(
        Effect.sync(() => git(bare, 'rev-parse', taskBranch(bare) ?? '')),
        (head) => head === retry,
      )
      const [home] = yield* cards(projectId)
      assert.isUndefined(home?.notInWorkspace)
      assert.notStrictEqual(readyWordOf(home!), readyText.blocked)
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  // #1380's card said its worker wasn't connected, beside Try again, long after its update's restart was over.
  it.live('brings its work back by itself once its worker is back, its card saying nothing of it then, with nothing pressed', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = keeping()
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* opened(working, '')
      yield* placed(taskId, threadId)
      const { path } = yield* worktreeOf(taskId)
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      assert.deepStrictEqual(tagOf(yield* Effect.flip(ship(taskId))), ['NotInWorkspace', 'kept', 'hermes-box'])
      // Away: said once, as coming in by itself, with nothing to try.
      const [away] = yield* cards(projectId)
      assert.strictEqual(away?.notInWorkspace, KEPT)
      assert.isString(away?.notInWorkspaceAwaySince)
      // Still away, it's looked for and stays as it was.
      const background = yield* Background
      yield* background.tick('Changes.workComesBack')
      assert.strictEqual((yield* cards(projectId))[0]?.notInWorkspace, KEPT)
      // Back: brought back at its next look, and its card says nothing of it.
      worker.back()
      yield* background.tick('Changes.workComesBack')
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
      yield* until(
        Effect.map(cards(projectId), ([card]) => [card?.notInWorkspace]),
        ([notInWorkspace]) => notInWorkspace === undefined,
        'its card no longer saying its worker is away',
      )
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
      assert.deepStrictEqual(tagOf(yield* Effect.flip(changes.merge(taskId, seen, url))), ['NotInWorkspace', 'kept', 'hermes-box'])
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
      assert.deepStrictEqual(tagOf(yield* Effect.flip(mergeHere(taskId))), ['NotInWorkspace', 'kept', 'hermes-box'])
      assert.strictEqual(git(working, 'rev-parse', 'main'), main)
      worker.back()
      yield* mergeHere(taskId)
      // The worker sent its work first, over its own connection, nothing of it to the project's remote, and the workspace took it:
      // nothing of the lead's work there is left behind. What the person saw merged.
      assert.strictEqual(git(origin, 'for-each-ref', '--format=%(refname)', 'refs/althar'), '')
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
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      const worktree = folder?.path ?? ''
      writeFileSync(join(worktree, 'retry.ts'), 'retry\n')
      git(worktree, 'add', '.')
      git(worktree, 'commit', '-q', '-m', 'Add a retry')
      yield* sql`UPDATE tasks SET state = 'done', settled_at = ${new Date(Date.now() - 86_400_000).toISOString()} WHERE id = ${task.taskId}`
      // As it finishes, by itself: it stays, as its worker still keeps work of it that may not have gone up.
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
