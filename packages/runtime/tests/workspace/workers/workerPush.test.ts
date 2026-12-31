import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type ProjectWorker, readyText, readyWordOf } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import { Sessions } from '../../../src/sessions/sessions'
import { type WorkerExecutionPlatform, WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { fromWorker } from '../../../src/workspace/workers/workerPush'
import { ask, cards, git, hostOf, opened, PASSED, taskBranch, worktreeOf } from '../../support/conflictsSupport'
import { fakeConnectors, hosted, repository, runtime, settle, until } from '../../support/support'
import { checkoutThere, commitThere, pushedFrom, type WorkerPush } from '../../support/workerPushes'

/*
 * A task whose lead works on a worker has its work there, and the worker pushes the task's branch to the code host itself
 * (workspace/workers/workerPush.ts): the workspace's copy then takes what it pushed, and keeps what it had of its own. A push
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
 * A worker with the task's checkout, made from the workspace's copy as a start sends it, which pushes from there as asked; or,
 * where a test says, fails as it says, once each.
 */
const pushing = () => {
  let checkout: string | undefined
  // Until it is cleared, as a worker signed out or away stays so: a push the task's turn ending asks meanwhile fails too.
  let failing: WorkerPushFailed | undefined
  // What happens on this computer as the worker sends, once.
  let meanwhile: (() => void) | undefined
  const asked: Array<{ readonly projectId: string; readonly worktree: string }> = []
  const platform: WorkerExecutionPlatform = {
    list: () => [hermes],
    open: () => Effect.die('Nothing opens on the worker here.'),
    pushFrom: (input) =>
      Effect.suspend((): WorkerPush => {
        asked.push({ projectId: input.projectId, worktree: input.worktree })
        if (failing !== undefined) return Effect.fail(failing)
        const happens = meanwhile
        meanwhile = undefined
        happens?.()
        return checkout === undefined ? Effect.succeed('here' as const) : pushedFrom(checkout, input)
      }),
  }
  return {
    platform,
    asked,
    fails: (why: WorkerPushFailed['why'], said: string) => void (failing = new WorkerPushFailed({ why, said })),
    clears: () => void (failing = undefined),
    asItSends: (happens: () => void) => void (meanwhile = happens),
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
          // What a lead's end leaves to push is pushed once it has been done a moment, not two seconds: each test settles it.
          idle: { quiet: Duration.millis(300), reports: Duration.millis(100) },
        },
      ),
    ),
  )

/** The task, its lead stopped and what follows from that over, placed on the worker: its work is there from now on, as its plan says. */
const placed = (taskId: string, threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    yield* sessions.stop(threadId)
    yield* until(
      Effect.map(sessions.running(threadId), (running) => (Option.isNone(running) ? [true] : [])),
      (none) => none.length === 1,
    )
    // What follows from its session's end is over first: what it committed pushed, once it is done (`Changes.afterEnd`).
    // Left going, it reads the worker's work and pushes it mid-test, as the lead's own would.
    yield* settle()
    yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.workerId', ${workerId})
      WHERE task_id = ${taskId} AND state = 'accepted'`
  })

/** A task with its pull request open, placed on the worker, with its thread. */
const onWorkerWith = (working: string) =>
  Effect.gen(function* () {
    const { projectId, taskId, threadId } = yield* opened(working, '')
    yield* placed(taskId, threadId)
    const { path } = yield* worktreeOf(taskId)
    return { projectId, taskId, threadId, path }
  })

/** A task with its pull request open, placed on the worker. */
const onWorker = (working: string) => Effect.map(onWorkerWith(working), ({ projectId, taskId, path }) => ({ projectId, taskId, path }))

/** A commit the person makes by hand in the workspace's copy, dated outside every turn of its lead's, as that says whose it is. */
const byHand = (path: string, file: string) => {
  writeFileSync(join(path, file), 'by hand\n')
  git(path, 'add', file)
  const at = '2020-01-01T00:00:00Z'
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '-m', 'By hand'], {
    cwd: path,
    env: { ...process.env, GIT_AUTHOR_DATE: at, GIT_COMMITTER_DATE: at },
  })
  return git(path, 'rev-parse', 'HEAD')
}

const has = (cwd: string, ref: string) => {
  try {
    return git(cwd, 'rev-parse', '--verify', '-q', ref)
  } catch {
    return null
  }
}

describe('a task’s work pushed from its worker', () => {
  it.live(
    'has the worker send its work, nothing to the host, and moves the workspace’s copy to it, keeping what the copy had, staged and not',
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
        // And the workspace's copy, changed since on its own: a commit only here, an edit not committed, and a file git doesn't
        // track yet where the worker's commit puts one.
        writeFileSync(join(path, 'here.txt'), 'here only\n')
        git(path, 'add', 'here.txt')
        git(path, 'commit', '-q', '-m', 'Here only')
        const here = git(path, 'rev-parse', 'HEAD')
        // What is staged here differs from what its files have since: one version of README staged, another in the file; a
        // file staged, then gone from the disk.
        writeFileSync(join(path, 'README.md'), '# Meridian, staged here\n')
        writeFileSync(join(path, 'staged-only.txt'), 'staged, then removed\n')
        git(path, 'add', 'README.md', 'staged-only.txt')
        rmSync(join(path, 'staged-only.txt'))
        writeFileSync(join(path, 'README.md'), '# Meridian, edited here\n')
        writeFileSync(join(path, 'retry.txt'), 'the workspace’s own, untracked\n')
        const published = git(bare, 'rev-parse', `refs/heads/${branch}`)
        assert.isNull(yield* fromWorker(taskId))
        // The worker sent it from the task's folder there, over its own connection: nothing went to the code host, and the
        // branch the pull request follows hasn't moved, as nothing is published by reading the worker's work.
        assert.deepStrictEqual(worker.asked, [{ projectId, worktree: path }])
        assert.strictEqual(git(bare, 'for-each-ref', '--format=%(refname)', 'refs/althar'), '')
        assert.strictEqual(git(bare, 'rev-parse', `refs/heads/${branch}`), published)
        assert.throws(() => git(bare, 'cat-file', '-e', `${retry}^{commit}`))
        // The workspace's copy is at what it pushed, its files too, and isn't taken to be published.
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
        assert.strictEqual(readFileSync(join(path, 'README.md'), 'utf8'), '# Meridian\n')
        assert.strictEqual(readFileSync(join(path, 'retry.txt'), 'utf8').trim(), 'twice')
        assert.strictEqual(git(path, 'status', '--porcelain'), '')
        assert.notStrictEqual(has(path, `refs/althar/pushed/${branch}`), retry)
        assert.strictEqual(has(path, `refs/remotes/althar-worker/${branch}`), retry)
        // What it had of its own is kept, never lost: its commit, its edit, and the untracked file the move wrote over.
        assert.strictEqual(has(path, `refs/althar/left/${branch}/commits`), here)
        assert.strictEqual(git(path, 'show', `refs/althar/left/${branch}/files:README.md`), '# Meridian, edited here')
        // What was staged, apart from its files: its own version of README, and the file staged then removed.
        assert.strictEqual(git(path, 'show', `refs/althar/left/${branch}/staged:README.md`), '# Meridian, staged here')
        assert.strictEqual(git(path, 'show', `refs/althar/left/${branch}/staged:staged-only.txt`), 'staged, then removed')
        assert.throws(() => git(path, 'show', `refs/althar/left/${branch}/files:staged-only.txt`))
        assert.strictEqual(git(path, 'show', `refs/althar/left/${branch}/files:retry.txt`), 'the workspace’s own, untracked')
        // Pushed again with nothing new, nothing more is kept, and nothing moves.
        assert.isNull(yield* fromWorker(taskId))
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
        assert.strictEqual(has(path, `refs/althar/left/${branch}/commits`), here)
        assert.isUndefined((yield* cards(projectId))[0]?.notInWorkspace)
      }).pipe(Effect.provide(onRuntime(worker.platform, github)))
    },
  )

  it.live('keeps the workspace’s branch on the squash-merge its next pull request is built on, taking only what the worker adds', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = pushing()
    return Effect.gen(function* () {
      const { taskId, path } = yield* onWorker(working)
      const branch = git(path, 'branch', '--show-current')
      const there = worker.checkoutOf(path)
      // The lead's last commit on the worker, taken back; then its pull request squash-merged, as #1380 did.
      const honest = commitThere(there, 'load.txt', 'honest\n', 'A worker’s load reads honestly')
      assert.isNull(yield* fromWorker(taskId))
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), honest)
      // The task carries on: its branch starts again from the squash's commit, its last commit made again on it, as #1500's.
      const squash = git(path, 'commit-tree', `${honest}~1^{tree}`, '-p', git(working, 'rev-parse', 'HEAD'), '-m', 'Its load (#1380)')
      const next = git(path, 'commit-tree', `${honest}^{tree}`, '-p', squash, '-m', 'A worker’s load reads honestly')
      git(path, 'checkout', '-q', '-B', branch, next)
      // The worker, still on the history before, sends what the workspace has already: nothing moves, nothing is set aside.
      assert.isNull(yield* fromWorker(taskId))
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), next)
      assert.isNull(has(path, `refs/althar/left/${branch}/commits`))
      // Its lead commits there again: only that comes, made again on the new history, with its words and files.
      const waiting = commitThere(there, 'update.txt', 'waiting\n', 'A worker with an update waiting says so')
      // Git can't keep what the workspace's copy has first, its index for that taken by another: nothing moves, and the send
      // is taken in again from where the workspace was once git is free, not counted as taken already.
      const lock = `${git(path, 'rev-parse', '--path-format=absolute', '--git-path', 'althar-left-files')}.lock`
      writeFileSync(lock, '')
      try {
        const refused = (yield* fromWorker(taskId)) as { readonly _tag?: string; readonly why?: string } | null
        assert.deepStrictEqual([refused?._tag, refused?.why], ['NotInWorkspace', 'push'])
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), next)
        assert.strictEqual(has(path, `refs/althar/left/${branch}/sent`), waiting)
      } finally {
        rmSync(lock)
      }
      assert.isNull(yield* fromWorker(taskId))
      assert.strictEqual(git(path, 'rev-parse', 'HEAD~1'), next)
      assert.strictEqual(git(path, 'rev-parse', 'HEAD^{tree}'), git(there, 'rev-parse', `${waiting}^{tree}`))
      assert.strictEqual(git(path, 'log', '-1', '--format=%s'), 'A worker with an update waiting says so')
      assert.strictEqual(readFileSync(join(path, 'update.txt'), 'utf8'), 'waiting\n')
      assert.strictEqual(git(path, 'status', '--porcelain'), '')
      assert.isNull(has(path, `refs/althar/left/${branch}/commits`))
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live(
    'carries a task on after its pull request is squash-merged: the next goes up from the new history, and the worker’s later commits follow it there',
    () => {
      const { working, bare } = hosted()
      // Each pull request's head as the host has it: its own branch's.
      const github = makeFakeService({
        pushUrl: () => bare,
        headOf: (number) => has(bare, `refs/heads/${github.changes[number - 1]?.source ?? ''}`),
        checksFor: () => PASSED,
      })
      github.addRepository(['meridian', 'api'])
      const worker = pushing()
      return Effect.gen(function* () {
        const { projectId, taskId, threadId, path } = yield* onWorkerWith(working)
        const branch = git(path, 'branch', '--show-current')
        const there = worker.checkoutOf(path)
        // The lead's commit on the worker goes up in its pull request, which the host squashes into main.
        const load = commitThere(there, 'load.txt', 'its load\n', 'A worker’s row shows its load')
        assert.isNull(yield* fromWorker(taskId))
        yield* (yield* Changes).pushNow({ projectId })
        yield* until(
          Effect.sync(() => has(bare, `refs/heads/${branch}`)),
          (head) => head === load,
        )
        const host = mkdtempSync(join(tmpdir(), 'althar-merge-'))
        execFileSync('git', ['clone', '-q', bare, host])
        const by = ['-c', 'user.name=Someone', '-c', 'user.email=someone@althar.test']
        execFileSync('git', [...by, 'merge', '-q', '--squash', `origin/${branch}`], { cwd: host })
        execFileSync('git', [...by, 'commit', '-q', '-m', 'A worker’s row shows its load (#1)'], { cwd: host })
        // And someone else's change lands on main after it, which the worker's checkout never sees.
        writeFileSync(join(host, 'theirs.txt'), 'someone else’s\n')
        execFileSync('git', [...by, 'add', 'theirs.txt'], { cwd: host })
        execFileSync('git', [...by, 'commit', '-q', '-m', 'Someone else’s change'], { cwd: host })
        execFileSync('git', ['push', '-q', 'origin', 'main'], { cwd: host })
        const main = git(host, 'rev-parse', 'HEAD')
        github.mergeByHand(1)
        yield* (yield* Changes).refresh(taskId)
        yield* until(cards(projectId), (all) => all[0]?.phase === 'settled')
        // The task carries on there, on the history the squash replaced; its next pull request opens from main as it is.
        commitThere(there, 'load.txt', 'its load\nread honestly\n', 'A worker’s load reads honestly')
        assert.isNull(yield* fromWorker(taskId))
        yield* until(cards(projectId), (all) => all[0]?.unshipped != null)
        yield* (yield* Runs).publish(taskId, 'person')
        yield* until(
          Effect.sync(() => github.changes),
          (all) => all.length === 2,
        )
        const next = `${branch}-2`
        assert.strictEqual(git(path, 'branch', '--show-current'), next)
        assert.strictEqual(git(path, 'rev-parse', 'HEAD~1'), main)
        const opened = git(path, 'rev-parse', 'HEAD')
        assert.strictEqual(has(bare, `refs/heads/${next}`), opened)
        // The worker, still on the history before, commits again: only that comes, onto the new branch, someone else's
        // change kept; nothing set aside, nothing parted.
        commitThere(there, 'update.txt', 'waiting\n', 'A worker with an update waiting says so')
        assert.isNull(yield* fromWorker(taskId))
        assert.strictEqual(git(path, 'branch', '--show-current'), next)
        assert.strictEqual(git(path, 'rev-parse', 'HEAD~1'), opened)
        assert.strictEqual(git(path, 'log', '-1', '--format=%s'), 'A worker with an update waiting says so')
        assert.strictEqual(readFileSync(join(path, 'theirs.txt'), 'utf8'), 'someone else’s\n')
        assert.strictEqual(readFileSync(join(path, 'update.txt'), 'utf8'), 'waiting\n')
        assert.strictEqual(git(path, 'status', '--porcelain'), '')
        assert.isNull(has(path, `refs/althar/left/${branch}/commits`))
        assert.isNull(has(path, `refs/althar/left/${next}/commits`))
        const [card] = yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 1)
        assert.isNull(card?.change?.diverged)
        // Its change is its pull request's alone: what the squash took and what main took since are in neither its files
        // nor the file it opens.
        const queries = yield* Queries
        assert.deepStrictEqual(
          (yield* queries.thread(threadId)).task.files.map((file) => file.path),
          ['load.txt', 'update.txt'],
        )
        const diff = yield* queries.fileDiff(taskId, 'load.txt')
        assert.deepStrictEqual(
          diff.lines.flatMap((line) => (line.kind === 'added' || line.kind === 'removed' ? [`${line.kind} ${line.text}`] : [])),
          ['added read honestly'],
        )
        // And it goes up plainly, onto the pull request's head.
        yield* (yield* Changes).push(taskId, git(path, 'rev-parse', 'HEAD'))
        const up = git(path, 'rev-parse', 'HEAD')
        assert.strictEqual(has(bare, `refs/heads/${next}`), up)
        // By itself too, but not on top of what the person commits here by hand as the worker sends: both wait, for Ship.
        commitThere(there, 'later.txt', 'later\n', 'A worker sends later')
        let mine: string | undefined
        worker.asItSends(() => void (mine = byHand(path, 'mine.txt')))
        const changes = yield* Changes
        yield* changes.pushNow({ projectId })
        yield* until(
          Effect.sync(() => git(path, 'log', '-1', '--format=%s')),
          (subject) => subject === 'A worker sends later',
        )
        yield* changes.exclusive(taskId, Effect.void)
        assert.strictEqual(git(path, 'rev-parse', 'HEAD~1'), mine)
        assert.strictEqual(has(bare, `refs/heads/${next}`), up)
        yield* changes.pushNow({ projectId })
        yield* until(changes.holds(taskId), (held) => held.length === 1)
        yield* changes.exclusive(taskId, Effect.void)
        assert.strictEqual(has(bare, `refs/heads/${next}`), up)
      }).pipe(Effect.provide(onRuntime(worker.platform, github)))
    },
  )

  it.live('moves nothing of the workspace’s copy where what it has that isn’t committed can’t be kept, and says so', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = pushing()
    return Effect.gen(function* () {
      const { projectId, taskId, path } = yield* onWorker(working)
      commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      const before = git(path, 'rev-parse', 'HEAD')
      // A file of the workspace's own, and git unable to keep it, its index for that taken by another: the copy isn't moved over it.
      const own = join(path, 'own.txt')
      writeFileSync(own, 'the workspace’s own\n')
      const lock = `${git(path, 'rev-parse', '--path-format=absolute', '--git-path', 'althar-left-files')}.lock`
      writeFileSync(lock, '')
      try {
        const refused = (yield* fromWorker(taskId)) as { readonly _tag?: string; readonly why?: string; readonly said?: string } | null
        assert.deepStrictEqual([refused?._tag, refused?.why], ['NotInWorkspace', 'push'])
        assert.include(refused?.said, 'couldn’t be kept, so it wasn’t moved')
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), before)
        assert.include((yield* cards(projectId))[0]?.notInWorkspace, 'couldn’t be kept')
      } finally {
        rmSync(lock)
      }
      // Git free again: it is kept, and the copy moves.
      assert.isNull(yield* fromWorker(taskId))
      assert.notStrictEqual(git(path, 'rev-parse', 'HEAD'), before)
      assert.strictEqual(readFileSync(own, 'utf8'), 'the workspace’s own\n')
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('pushes by itself, where the project does, a commit only on the worker, though this Mac is at what went up last', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = pushing()
    return Effect.gen(function* () {
      const { projectId, taskId, path } = yield* onWorker(working)
      const branch = taskBranch(bare) ?? ''
      // This Mac's copy is at the pull request's head; the lead's new commit is on the worker only.
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), git(bare, 'rev-parse', `refs/heads/${branch}`))
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      // What the lead left goes up as the project's rules push it, read from the worker first: the pull request has it.
      yield* (yield* Changes).pushNow({ projectId })
      yield* until(
        Effect.sync(() => git(bare, 'rev-parse', `refs/heads/${branch}`)),
        (head) => head === retry,
      )
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
      assert.isNull(yield* fromWorker(taskId))
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('pushes by itself what the worker sent, and nothing the person commits here by hand while it sends', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const worker = pushing()
    return Effect.gen(function* () {
      const { projectId, taskId, path } = yield* onWorker(working)
      const branch = taskBranch(bare) ?? ''
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      let mine: string | undefined
      worker.asItSends(() => void (mine = byHand(path, 'mine.txt')))
      const changes = yield* Changes
      yield* changes.pushNow({ projectId })
      yield* until(
        Effect.sync(() => git(bare, 'rev-parse', `refs/heads/${branch}`)),
        (head) => head === retry,
      )
      // Theirs is kept here, as anything the worker's copy doesn't have is.
      assert.isDefined(mine)
      assert.strictEqual(has(path, `refs/althar/left/${branch}/commits`), mine)
      // Nothing waits for the lead's next look: its card has nothing left to send.
      yield* changes.exclusive(taskId, Effect.void)
      yield* until(cards(projectId), (all) => (all[0]?.change?.unpushed ?? 0) === 0)
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('says why its send failed, in git’s words there, on the task’s card until one comes', () => {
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
      assert.deepStrictEqual(said(yield* fromWorker(taskId)), ['NotInWorkspace', 'sign_in', 'hermes-box', signedOut])
      assert.strictEqual(
        (yield* card).notInWorkspace,
        `hermes-box isn’t signed in to the code host for git, so it can’t push the task’s branch. ${signedOut}. Sign in there (gh auth login, then gh auth setup-git), then try again.`,
      )
      assert.strictEqual(readyWordOf(yield* card), readyText.blocked)
      // Away: it can't push now.
      worker.fails('away', 'hermes-box isn’t connected, so the lead’s work there can’t be reached.')
      assert.deepStrictEqual(said(yield* fromWorker(taskId)).slice(0, 3), ['NotInWorkspace', 'kept', 'hermes-box'])
      // Its card says it comes in once it's back: nothing for the person to try.
      assert.strictEqual((yield* card).notInWorkspace, 'hermes-box isn’t connected. The lead’s work there comes in once it’s back.')
      assert.isString((yield* card).notInWorkspaceAwaySince)
      // Back, but git there can't make what it sends: in git's own words there.
      worker.fails('refused', 'fatal: bad object HEAD')
      const refused = yield* fromWorker(taskId)
      assert.deepStrictEqual(said(refused).slice(0, 3), ['NotInWorkspace', 'push', 'hermes-box'])
      assert.include(said(refused)[3], 'fatal: bad object HEAD')
      assert.include((yield* card).notInWorkspace, 'Couldn’t get the lead’s work from hermes-box.')
      assert.include((yield* card).notInWorkspace, 'fatal: bad object HEAD')
      // Nothing of the workspace's copy moved behind it.
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), pushed)
      // Try again, as the card's press asks it: refused with why while it still fails there.
      const changes = yield* Changes
      assert.deepStrictEqual(said(yield* Effect.flip(changes.pushFromWorker(taskId))).slice(0, 3), ['NotInWorkspace', 'push', 'hermes-box'])
      // Put right there: tried again, it comes, and the card says nothing more of it. The pull request's branch is the workspace's
      // to publish, after what holds it.
      worker.clears()
      yield* changes.pushFromWorker(taskId)
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), git(there, 'rev-parse', 'HEAD'))
      assert.strictEqual(git(bare, 'rev-parse', `refs/heads/${branch}`), pushed)
      assert.isUndefined((yield* card).notInWorkspace)
      assert.notStrictEqual(readyWordOf(yield* card), readyText.blocked)
    }).pipe(Effect.provide(onRuntime(worker.platform, github)))
  })

  it.live('brings a task’s work back in a project with no remote: nothing of it needs a code host', () => {
    const working = repository()
    const worker = pushing()
    return Effect.gen(function* () {
      const projectId = yield* ask(working, 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]', true)
      const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
      const taskId = ready?.taskId ?? ''
      yield* placed(taskId, ready?.threadId ?? '')
      const { path } = yield* worktreeOf(taskId)
      const retry = commitThere(worker.checkoutOf(path), 'retry.txt', 'twice\n', 'Retry twice')
      // Its folder there sends it over the worker's own connection: it comes, with no remote to go through.
      assert.isNull(yield* fromWorker(taskId))
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
      assert.deepStrictEqual(worker.asked, [{ projectId, worktree: path }])
      // Sent again with nothing new: the workspace has its head, so nothing comes, and nothing moves.
      assert.isNull(yield* fromWorker(taskId))
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), retry)
    }).pipe(Effect.provide(onRuntime(worker.platform)))
  })

  it.live('says a worker whose release can’t send is to be updated, and pushes nothing of the workspace’s copy behind it', () => {
    const { working, bare } = hosted()
    const github = hostOf(bare, () => PASSED)
    const older: WorkerExecutionPlatform = { list: () => [hermes], open: () => Effect.die('Nothing opens on the worker here.') }
    return Effect.gen(function* () {
      const { projectId, taskId, path } = yield* onWorker(working)
      const pushed = git(path, 'rev-parse', 'HEAD')
      const refused = (yield* fromWorker(taskId)) as { readonly _tag?: string; readonly why?: string } | null
      assert.deepStrictEqual([refused?._tag, refused?.why], ['NotInWorkspace', 'old'])
      assert.strictEqual(
        (yield* cards(projectId))[0]?.notInWorkspace,
        'hermes-box runs an older release, so the lead’s work there can’t be reached. Update it in Settings › Computers.',
      )
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), pushed)
    }).pipe(Effect.provide(onRuntime(older, github)))
  })
})
