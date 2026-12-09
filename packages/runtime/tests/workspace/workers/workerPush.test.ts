import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type ProjectWorker, readyText, readyWordOf } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Queries } from '../../../src/read/queries/queries'
import { Sessions } from '../../../src/sessions/sessions'
import { type WorkerAway, type WorkerExecutionPlatform, WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { fromWorker } from '../../../src/workspace/workers/workerPush'
import { ask, cards, git, hostOf, opened, PASSED, taskBranch, worktreeOf } from '../../support/conflictsSupport'
import { fakeConnectors, hosted, repository, runtime, until } from '../../support/support'
import { checkoutThere, commitThere, pushedFrom, type WorkerPush } from '../../support/workerPushes'

/*
 * A task whose lead works on a worker has its work there, and the worker pushes the task's branch to the code host itself
 * (workspace/workers/workerPush.ts): the home's copy then takes what it pushed, and keeps what it had of its own. A push
 * that fails says why, in the host's own words, on the task's card, until one goes.
 */

const workerId = 'wrk_' + '8'.repeat(32)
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

/**
 * A worker with the task's checkout, made from the home's copy as a start sends it, which pushes from there as asked; or,
 * where a test says, fails as it says, once each.
 */
const pushing = () => {
  let checkout: string | undefined
  const failing: Array<WorkerPushFailed> = []
  const asked: Array<{ readonly projectId: string; readonly worktree: string; readonly url: string; readonly branch: string }> = []
  const platform: WorkerExecutionPlatform = {
    list: () => [hermes],
    open: () => Effect.die('Nothing opens on the worker here.'),
    pushFrom: (input) =>
      Effect.suspend((): WorkerPush => {
        asked.push({ projectId: input.projectId, worktree: input.worktree, url: input.url, branch: input.branch })
        const failure = failing.shift()
        if (failure !== undefined) return Effect.fail(failure)
        return checkout === undefined ? Effect.succeed('here' as const) : pushedFrom(checkout, input)
      }),
  }
  return {
    platform,
    asked,
    fails: (why: WorkerPushFailed['why'], said: string) => void failing.push(new WorkerPushFailed({ why, said })),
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

/** The task, its lead stopped, placed on the worker: its work is there from now on, as its plan says. */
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

/** A task with its pull request open, placed on the worker. */
const onWorker = (working: string) =>
  Effect.gen(function* () {
    const { projectId, taskId, threadId } = yield* opened(working, '')
    yield* placed(taskId, threadId)
    const { path } = yield* worktreeOf(taskId)
    return { projectId, taskId, path }
  })

const has = (cwd: string, ref: string) => {
  try {
    return git(cwd, 'rev-parse', '--verify', '-q', ref)
  } catch {
    return null
  }
}

describe('a task’s work pushed from its worker', () => {
  it.live(
    'has the worker push its branch, and moves the home’s copy to what it pushed, keeping what the home’s copy had of its own',
    () => {
      const { working, bare } = hosted()
      const github = hostOf(bare, () => PASSED)
      const worker = pushing()
      return Effect.gen(function* () {
        const { projectId, taskId, path } = yield* onWorker(working)
        const branch = taskBranch(bare) ?? ''
        // The lead's work on the worker since: a commit there only.
        const there = worker.checkoutOf(path)
        const retry = commitThere(there, 'retry.txt', 'twice\n', 'Retry twice')
        // And the home's copy, changed since on its own: a commit only here, and an edit not committed.
        writeFileSync(join(path, 'here.txt'), 'here only\n')
        git(path, 'add', 'here.txt')
        git(path, 'commit', '-q', '-m', 'Here only')
        const here = git(path, 'rev-parse', 'HEAD')
        writeFileSync(join(path, 'README.md'), '# Meridian, edited here\n')
        assert.isNull(yield* fromWorker(taskId))
        // The worker pushed its branch to the host the task's pull request is on, from the task's folder there.
        assert.deepStrictEqual(worker.asked, [{ projectId, worktree: path, url: bare, branch }])
        assert.strictEqual(git(bare, 'rev-parse', `refs/heads/${branch}`), retry)
        // The home's copy is at what it pushed, its files too, and knows it is on the host.
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
        assert.strictEqual(readFileSync(join(path, 'README.md'), 'utf8'), '# Meridian\n')
        assert.strictEqual(git(path, 'status', '--porcelain'), '')
        assert.strictEqual(has(path, `refs/althar/pushed/${branch}`), retry)
        assert.strictEqual(has(path, `refs/remotes/althar-worker/${branch}`), retry)
        // What it had of its own is kept, never lost: its commit, and its edit.
        assert.strictEqual(has(path, `refs/althar/left/${branch}/commits`), here)
        assert.strictEqual(git(path, 'show', `refs/althar/left/${branch}/files:README.md`), '# Meridian, edited here')
        // Pushed again with nothing new, nothing more is kept, and nothing moves.
        assert.isNull(yield* fromWorker(taskId))
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
        assert.strictEqual(has(path, `refs/althar/left/${branch}/commits`), here)
        assert.isUndefined((yield* cards(projectId))[0]?.notHome)
      }).pipe(Effect.provide(onRuntime(worker.platform, github)))
    },
  )

  it.live('says why its push failed, in the host’s words, on the task’s card until one goes', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = pushing()
    return Effect.gen(function* () {
      const { projectId, taskId, path } = yield* onWorker(working)
      const branch = taskBranch(bare) ?? ''
      const pushed = git(bare, 'rev-parse', `refs/heads/${branch}`)
      const there = worker.checkoutOf(path)
      commitThere(there, 'retry.txt', 'twice\n', 'Retry twice')
      const card = Effect.map(cards(projectId), ([one]) => one!)
      const said = (error: unknown) => {
        const refused = error as { readonly _tag?: string; readonly why?: string; readonly name?: string; readonly said?: string }
        return [refused._tag, refused.why, refused.name, refused.said]
      }
      // Not signed in to the host for git there: what git said, and what to do.
      const signedOut = "fatal: could not read Username for 'https://github.test': terminal prompts disabled"
      worker.fails('sign_in', signedOut)
      assert.deepStrictEqual(said(yield* fromWorker(taskId)), ['NotHome', 'sign_in', 'hermes-box', signedOut])
      assert.strictEqual(
        (yield* card).notHome,
        `hermes-box isn’t signed in to the code host for git, so it can’t push the task’s branch. ${signedOut}. Sign in there (gh auth login, then gh auth setup-git), then try again.`,
      )
      assert.strictEqual(readyWordOf(yield* card), readyText.blocked)
      // Away: it can't push now.
      worker.fails('away', 'hermes-box isn’t connected, so it can’t push the task’s branch now.')
      assert.deepStrictEqual(said(yield* fromWorker(taskId)).slice(0, 3), ['NotHome', 'kept', 'hermes-box'])
      assert.strictEqual(
        (yield* card).notHome,
        'hermes-box isn’t connected, so it can’t push the task’s branch now. Try again once it’s back.',
      )
      // Refused by the host, as where someone else pushed the branch meanwhile: in git's own words there.
      const elsewhere = mkdtempSync(join(tmpdir(), 'althar-elsewhere-'))
      git(elsewhere, 'clone', '-q', '-b', branch, bare, '.')
      commitThere(elsewhere, 'other.txt', 'someone else\n', 'Someone else')
      git(elsewhere, 'push', '-q', 'origin', branch)
      const refused = yield* fromWorker(taskId)
      assert.deepStrictEqual(said(refused).slice(0, 3), ['NotHome', 'push', 'hermes-box'])
      assert.include(said(refused)[3], '[rejected]')
      assert.include((yield* card).notHome, 'hermes-box couldn’t push the task’s branch.')
      assert.include((yield* card).notHome, '[rejected]')
      // Nothing of the home's copy moved behind it.
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), pushed)
      // Try again, as the card's press asks it: refused with why while the host still refuses.
      const changes = yield* Changes
      assert.deepStrictEqual(said(yield* Effect.flip(changes.pushFromWorker(taskId))).slice(0, 3), ['NotHome', 'push', 'hermes-box'])
      // The lead takes what was pushed meanwhile into its work there: tried again, it goes, and the card says nothing more of it.
      git(there, 'pull', '-q', '--no-rebase', '--no-edit', bare, branch)
      yield* changes.pushFromWorker(taskId)
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), git(there, 'rev-parse', 'HEAD'))
      assert.strictEqual(git(bare, 'rev-parse', `refs/heads/${branch}`), git(there, 'rev-parse', 'HEAD'))
      assert.isUndefined((yield* card).notHome)
      assert.notStrictEqual(readyWordOf(yield* card), readyText.blocked)
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('asks nothing of a project with no remote where the worker has nothing of the task, and says why where it has', () => {
    const working = repository()
    const worker = pushing()
    let there: WorkerAway | undefined
    const platform: WorkerExecutionPlatform = { ...worker.platform, away: () => there }
    return Effect.gen(function* () {
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]', true)
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = ready?.taskId ?? ''
      yield* placed(taskId, ready?.threadId ?? '')
      // Nothing of it there: the home's copy is all of its work, and nothing is to go anywhere.
      assert.isNull(yield* fromWorker(taskId))
      assert.deepStrictEqual(worker.asked, [])
      // Its folder open there: its work there has nowhere to go, which is said.
      there = { workerId, why: 'open' }
      const { path } = yield* worktreeOf(taskId)
      const refused = (yield* fromWorker(taskId)) as { readonly _tag?: string; readonly why?: string; readonly said?: string } | null
      assert.deepStrictEqual([refused?._tag, refused?.why], ['NotHome', 'push'])
      assert.strictEqual(
        refused?.said,
        `The project’s repository has no remote here for ${git(path, 'branch', '--show-current')} to go to.`,
      )
      assert.deepStrictEqual(worker.asked, [])
    }).pipe(Effect.provide(onRuntime(platform)))
  })

  it.live('says a worker whose release can’t push is to be updated, and pushes nothing of the home’s copy behind it', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const older: WorkerExecutionPlatform = { list: () => [hermes], open: () => Effect.die('Nothing opens on the worker here.') }
    return Effect.gen(function* () {
      const { projectId, taskId, path } = yield* onWorker(working)
      const pushed = git(path, 'rev-parse', 'HEAD')
      const refused = (yield* fromWorker(taskId)) as { readonly _tag?: string; readonly why?: string } | null
      assert.deepStrictEqual([refused?._tag, refused?.why], ['NotHome', 'old'])
      assert.strictEqual(
        (yield* cards(projectId))[0]?.notHome,
        'hermes-box runs an older release that can’t push the task’s branch. Update it in Settings › Computers.',
      )
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), pushed)
    }).pipe(Effect.provide(onRuntime(older, github)))
  })
})
