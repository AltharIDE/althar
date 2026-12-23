import { execFileSync } from 'node:child_process'
import { createWriteStream, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { pipeline } from 'node:stream/promises'

import type { ProjectWorker } from '@althar/contracts'
import { fakeAgentStreams, played, type Script, script } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background } from '../../../src/kit/background/background'
import { Changes } from '../../../src/workflow/changes/changes'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { type WorkerExecutionPlatform, WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { prepareWorkerRefs } from '../../../src/api/workerWorkspace/workerFolder'
import { ask, cantOf, cards, git, mergeHere, moveMainOn, rounds, titled, worktreeOf } from '../../support/conflictsSupport'
import { fakeConnectors, notices, runtime, until } from '../../support/support'
import { pushedFrom, withOrigin, type WorkerPush } from '../../support/workerPushes'

/*
 * A task on a worker, its lead asked to bring its branch up to date with
 * main, by the person's Resolve now or unasked, and fetching a branch for
 * itself. Its checkout there shares none of the workspace's refs, as a worker's
 * doesn't: what the lead is to merge, and what it fetched, is brought there
 * from the workspace, a bundle of only what the checkout lacks, as its start was;
 * and what it merged the worker pushes from there, to the project's remote,
 * and the workspace takes, before Althar looks at the branch.
 */

const workerId = 'wrk_' + '6'.repeat(32)
/** The agents any lead here may run on, each started on the worker as its own check found. */
const AGENTS = ['claude-code', 'codex', 'opencode', 'cursor', 'gemini', 'copilot']
const ready: ProjectWorker = {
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
 * A worker as the workspace reaches it: the task's checkout there a repository of its own, made from the workspace's copy of the
 * task as a start sends it, with none of the workspace's refs; refs brought into it from a bundle the workspace makes, at once
 * where its folder is open, else as it next opens; and what the lead did there pushed from there as the workspace asks, its
 * checkout the task's own copy of it. A lead's tool brings nothing of it back.
 */
const worker = (
  lead: Script,
  /**
   * Its pushes fail, as where its connection to the home dropped; changed meanwhile, as its connection comes back. Held
   * (`hold`), each waits for it before it answers.
   */
  pushes: 'go' | 'fail' | { now: 'go' | 'fail'; asked?: number; hold?: Deferred.Deferred<void> | undefined } = 'go',
) => {
  let checkout: string | undefined
  const carried = new Map<string, string>()
  /** The refs it took, by name, at what commit, in order. */
  const took: Array<string> = []
  const bring = (worktree: string, there: string, refs: ReadonlyArray<{ readonly name: string; readonly commit: string }>) =>
    Effect.scoped(
      Effect.gen(function* () {
        const bundle = yield* prepareWorkerRefs(worktree, refs, [git(there, 'rev-parse', 'HEAD')])
        const file = join(mkdtempSync(join(tmpdir(), 'althar-worker-refs-')), 'refs.bundle')
        yield* Effect.promise(() => pipeline(bundle.contents(new AbortController().signal), createWriteStream(file)))
        git(there, 'fetch', '-q', '--no-write-fetch-head', file, ...refs.map((ref) => `+${ref.name}:${ref.name}`))
        for (const ref of refs) took.push(`${ref.name} ${git(there, 'rev-parse', `${ref.name}^{commit}`)}`)
      }),
    ).pipe(Effect.orDie)
  const platform: WorkerExecutionPlatform = {
    list: () => [ready],
    open: (input) =>
      Effect.gen(function* () {
        // Sent the workspace's copy of the task, as its start is: its commit and history, and none of the workspace's refs.
        const there = realPath(mkdtempSync(join(tmpdir(), 'althar-worker-checkout-')))
        git(there, 'init', '-q')
        git(there, 'fetch', '-q', input.worktree, 'HEAD')
        git(there, 'checkout', '-q', '-b', git(input.worktree, 'branch', '--show-current'), 'FETCH_HEAD')
        checkout = there
        if (carried.size > 0)
          yield* bring(
            input.worktree,
            there,
            [...carried].map(([name, commit]) => ({ name, commit })),
          )
        const streams = fakeAgentStreams({ script: lead })
        const stopped = yield* Deferred.make<{ readonly code: number | null; readonly signal: string | null }>()
        return {
          path: there,
          toolPort: input.toolPort,
          transport: {
            _tag: 'Remote',
            stdin: streams.stdin,
            // Its agent gone, as on a worker whose stream to the home drops, its process is over.
            stdout: streams.stdout.pipeThrough(
              new TransformStream({ flush: () => void Effect.runSync(Deferred.succeed(stopped, { code: null, signal: null })) }),
            ),
            exited: Deferred.await(stopped),
            stop: Deferred.succeed(stopped, { code: 0, signal: null }).pipe(Effect.asVoid),
          },
          checkpoint: Effect.void,
        }
      }),
    bringRefs: (input) =>
      Effect.gen(function* () {
        for (const ref of input.refs) carried.set(ref.name, ref.commit)
        if (checkout === undefined) return 'later' as const
        yield* bring(input.worktree, checkout, input.refs)
        return 'brought' as const
      }),
    pushFrom: (input) =>
      Effect.suspend((): WorkerPush => {
        if (typeof pushes !== 'string') pushes.asked = (pushes.asked ?? 0) + 1
        const held = typeof pushes === 'string' || pushes.hold === undefined ? Effect.void : Deferred.await(pushes.hold)
        if ((typeof pushes === 'string' ? pushes : pushes.now) === 'fail')
          return Effect.andThen(
            held,
            Effect.fail(
              new WorkerPushFailed({ why: 'away', said: 'hermes-box isn’t connected, so the lead’s work there can’t be reached.' }),
            ),
          )
        return checkout === undefined ? Effect.succeed('here' as const) : pushedFrom(checkout, input)
      }),
    // Connected: its agent runs there, whether or not what it did can come back.
    enrolled: () => [{ workerId, connected: true, busy: false, providers: [], projectIds: [] }],
  }
  return { platform, took, checkout: () => checkout }
}

/** The runtime the conflicts tests run on, its tasks' work going to this worker. */
const onRuntime = (workers: WorkerExecutionPlatform) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        { workers, connectors: fakeConnectors({}), listenEvery: Duration.millis(100), idle: { quiet: Duration.millis(300) } },
      ),
    ),
  )

const realPath = (path: string) => execFileSync('realpath', [path]).toString().trim()

/** The task, ready on the home, then placed on the worker with its lead stopped: its next lead starts there. */
const onWorker = (working: string, resolveConflicts: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const projectId = yield* ask(
      working,
      'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]',
      resolveConflicts,
    )
    const [task] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready')
    const taskId = task?.taskId ?? ''
    const threadId = task?.threadId ?? ''
    yield* sessions.stop(threadId)
    yield* until(
      Effect.map(sessions.running(threadId), (running) => (Option.isNone(running) ? [true] : [])),
      (none) => none.length === 1,
    )
    yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.workerId', ${workerId})
      WHERE task_id = ${taskId} AND state = 'accepted'`
    return { projectId, taskId, threadId }
  })

describe('a task on a worker bringing its branch up to date', () => {
  it.live(
    'has main brought to its checkout there when it is asked unasked to merge it, and what it merged looked at on the workspace',
    () => {
      const { working, origin } = withOrigin()
      const lead = script({ lead: [[{ merge: 'main' }]] })
      const { platform, took, checkout } = worker(lead)
      return Effect.gen(function* () {
        const { taskId, threadId } = yield* onWorker(working, true)
        moveMainOn(working)
        const main = git(working, 'rev-parse', 'main')
        assert.deepStrictEqual(cantOf(yield* Effect.flip(mergeHere(taskId))).slice(0, 2), ['CantMerge', 'resolving'])
        yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt')
        // Brought as the lead's folder there opened, before it was asked: main, at the commit the workspace has it at.
        assert.deepStrictEqual(took, [`refs/heads/main ${main}`])
        assert.strictEqual(git(checkout() ?? '', 'rev-parse', 'main'), main)
        // Its merge went up from there to Althar's own ref and came into the workspace's copy, and is what Althar looked at: one round,
        // resolved the first time. The branch itself goes up from the workspace's copy, as a task's here does.
        const { path } = yield* worktreeOf(taskId)
        const merged = git(checkout() ?? '', 'rev-parse', 'HEAD')
        assert.strictEqual(git(origin, 'for-each-ref', '--format=%(refname)', 'refs/althar'), '')
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), merged)
        assert.strictEqual(git(path, 'merge-base', '--is-ancestor', main, 'HEAD'), '')
        assert.deepStrictEqual(
          (yield* rounds(taskId)).map((round) => [round.state, round.attempt]),
          [['resolved', 1]],
        )
        assert.isFalse((yield* notices(threadId)).some((notice) => notice.title?.includes('couldn’t bring') === true))
        played(lead)
      }).pipe(Effect.provide(onRuntime(platform)))
    },
  )

  it.live('has main brought there too when the person presses Resolve now', () => {
    const { working } = withOrigin()
    const lead = script({ lead: [[{ merge: 'main' }]] })
    const { platform, took } = worker(lead)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* onWorker(working, false)
      moveMainOn(working)
      const main = git(working, 'rev-parse', 'main')
      // Left for the person, as the project says: nothing is asked or brought until they press.
      assert.deepStrictEqual(cantOf(yield* Effect.flip(mergeHere(taskId))).slice(0, 2), ['CantMerge', 'conflicts'])
      assert.deepStrictEqual(took, [])
      yield* (yield* Changes).resolveNow({ taskId }, true)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt')
      assert.deepStrictEqual(took, [`refs/heads/main ${main}`])
      const { path } = yield* worktreeOf(taskId)
      assert.strictEqual(git(path, 'merge-base', '--is-ancestor', main, 'HEAD'), '')
      played(lead)
    }).pipe(Effect.provide(onRuntime(platform)))
  })

  it.live('has a branch its lead fetches brought to its checkout there, as the workspace fetched it', () => {
    // The project's remote, with a branch the task's lead wants and the workspace doesn't have yet.
    const { working, origin } = withOrigin()
    const lead = script({ lead: [[{ call: 'fetch_from_remote', input: { branch: 'feature/rates' } }]] })
    const { platform, took, checkout } = worker(lead)
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const { threadId } = yield* onWorker(working, false)
      const other = realPath(mkdtempSync(join(tmpdir(), 'althar-other-')))
      git(other, 'clone', '-q', origin, '.')
      git(other, 'checkout', '-q', '-b', 'feature/rates')
      git(other, 'commit', '-q', '--allow-empty', '-m', 'Rates')
      git(other, 'push', '-q', 'origin', 'feature/rates')
      const feature = git(other, 'rev-parse', 'HEAD')
      const body = 'Fetch feature/rates.'
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body })
      yield* sessions.startLast(threadId)
      yield* until(
        Effect.sync(() => lead.answered),
        (all) => all.length > 0,
      )
      const [answer] = lead.answered
      assert.isFalse(answer?.refused, answer?.answer)
      assert.include(answer?.answer, 'in your checkout on the worker')
      assert.deepStrictEqual(took, [`refs/remotes/origin/feature/rates ${feature}`])
      assert.strictEqual(git(checkout() ?? '', 'rev-parse', 'origin/feature/rates'), feature)
      played(lead)
    }).pipe(Effect.provide(onRuntime(platform)))
  })

  it.live('asks the lead again, not counting it, where its agent went partway, as on a worker whose connection dropped', () => {
    const { working } = withOrigin()
    const lead = script({ lead: [[{ fail: 'gone' }], [{ merge: 'main' }]] })
    const { platform } = worker(lead)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* onWorker(working, true)
      moveMainOn(working)
      const main = git(working, 'rev-parse', 'main')
      assert.deepStrictEqual(cantOf(yield* Effect.flip(mergeHere(taskId))).slice(0, 2), ['CantMerge', 'resolving'])
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt')
      const titles = (yield* notices(threadId)).map((notice) => notice.title ?? '')
      assert.include(titles, 'The lead stopped before it resolved the conflict with main, in change.txt.')
      // Still its first try: going on its own wasn't the lead's.
      assert.deepStrictEqual(
        (yield* rounds(taskId)).map((round) => [round.state, round.attempt]),
        [['resolved', 1]],
      )
      const { path } = yield* worktreeOf(taskId)
      assert.strictEqual(git(path, 'merge-base', '--is-ancestor', main, 'HEAD'), '')
      played(lead)
    }).pipe(Effect.provide(onRuntime(platform)))
  })

  // As #1380's did: its lead merged main on the worker, its work couldn't come back, and the lead was asked again and again,
  // each round failing, for work it had done.
  it.live('waits for the lead’s work on the worker to go up, said once, never asking it again, and settles once it has', () => {
    const { working } = withOrigin()
    const lead = script({ lead: [[{ merge: 'main' }]] })
    const pushes = { now: 'go' as 'go' | 'fail', asked: 0 }
    const { platform, checkout } = worker(lead, pushes)
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* onWorker(working, true)
      moveMainOn(working)
      const main = git(working, 'rev-parse', 'main')
      assert.deepStrictEqual(cantOf(yield* Effect.flip(mergeHere(taskId))).slice(0, 2), ['CantMerge', 'resolving'])
      // Its lead asked, the worker drops out: what it merges there can't go up.
      pushes.now = 'fail'
      // The workspace's copy has a merge of main of its own, made once the lead's folder opened there: it passes, but it isn't the
      // branch as the worker has it.
      const { path } = yield* worktreeOf(taskId)
      yield* until(
        Effect.sync(() => [checkout()]),
        ([there]) => there !== undefined,
      )
      git(path, 'merge', '-q', '-X', 'theirs', '-m', 'Merge main here', 'main')
      const ownMerge = git(path, 'rev-parse', 'HEAD')
      const waiting = 'The lead’s work on its worker hasn’t come in yet.'
      yield* titled(threadId, waiting)
      const waits = (yield* notices(threadId)).filter((notice) => notice.title === waiting)
      assert.lengthOf(waits, 1)
      assert.include(waits[0]?.description, 'hermes-box isn’t connected.')
      // Nothing settled on the workspace's copy, and its card says why, not that it is being resolved.
      assert.deepStrictEqual(
        (yield* rounds(taskId)).map((round) => [round.state, round.attempt]),
        [['resolving', 1]],
      )
      // Looked at again while it still can't go: nothing more is said, nor asked.
      const asked = pushes.asked
      yield* (yield* Changes).resolveNow({ taskId }, true)
      yield* until(
        Effect.sync(() => pushes.asked),
        (now) => now > asked,
      )
      assert.lengthOf(
        (yield* notices(threadId)).filter((notice) => notice.title === waiting),
        1,
      )
      assert.isFalse((yield* notices(threadId)).some((notice) => notice.title?.includes('trying once more') === true))
      // Back: its work goes up and into the workspace's copy, which keeps its own merge aside, and the round is settled on the
      // lead's at the next look.
      pushes.now = 'go'
      yield* (yield* Changes).resolveNow({ taskId }, true)
      yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt')
      assert.strictEqual(git(path, 'rev-parse', 'HEAD'), git(checkout() ?? '', 'rev-parse', 'HEAD'))
      assert.strictEqual(git(path, 'rev-parse', `refs/althar/left/${git(path, 'branch', '--show-current')}/commits`), ownMerge)
      assert.strictEqual(git(path, 'merge-base', '--is-ancestor', main, 'HEAD'), '')
      assert.deepStrictEqual(
        (yield* rounds(taskId)).map((round) => [round.state, round.attempt]),
        [['resolved', 1]],
      )
      played(lead)
    }).pipe(Effect.provide(onRuntime(platform)))
  })

  // #1380's: its conflict round waited for the lead's work on its worker, and its card said so, beside Look again, after
  // the worker was back; Look again showed nothing, as the next read said the same until the look had ended.
  it.live(
    'looks again at a round waiting for its worker once it is back, unasked, and says nothing of it while a pressed look runs',
    () => {
      const { working } = withOrigin()
      const lead = script({ lead: [[{ merge: 'main' }]] })
      const pushes: { now: 'go' | 'fail'; asked: number; hold?: Deferred.Deferred<void> | undefined } = { now: 'go', asked: 0 }
      const { platform, checkout } = worker(lead, pushes)
      return Effect.gen(function* () {
        const { projectId, taskId, threadId } = yield* onWorker(working, true)
        moveMainOn(working)
        const main = git(working, 'rev-parse', 'main')
        assert.deepStrictEqual(cantOf(yield* Effect.flip(mergeHere(taskId))).slice(0, 2), ['CantMerge', 'resolving'])
        pushes.now = 'fail'
        const waiting = 'The lead’s work on its worker hasn’t come in yet.'
        yield* titled(threadId, waiting)
        const unchecked = () => Effect.map(cards(projectId), ([card]) => [card?.conflictUnchecked])
        yield* until(unchecked(), ([why]) => why?.startsWith(waiting) === true, 'its card saying the round waits for its worker')
        // Pressed while a look is slow to answer: its card says nothing of what kept the last one from the press's answer on,
        // and says it again once this look finds it still does.
        const hold = yield* Deferred.make<void>()
        pushes.hold = hold
        yield* (yield* Changes).resolveNow({ taskId }, true)
        assert.isUndefined((yield* unchecked())[0])
        yield* Deferred.succeed(hold, undefined)
        pushes.hold = undefined
        yield* until(unchecked(), ([why]) => why?.startsWith(waiting) === true, 'its card saying again that the round waits')
        // Back: its work comes back at the next look for it, and the round is settled on the lead's merge, with nothing pressed.
        pushes.now = 'go'
        yield* (yield* Background).tick('Changes.workComesBack')
        // Settled by that look, not a later one.
        assert.deepStrictEqual(
          (yield* rounds(taskId)).map((round) => [round.state, round.attempt]),
          [['resolved', 1]],
        )
        yield* titled(threadId, 'The lead resolved the conflict with main, in change.txt')
        const { path } = yield* worktreeOf(taskId)
        assert.strictEqual(git(path, 'rev-parse', 'HEAD'), git(checkout() ?? '', 'rev-parse', 'HEAD'))
        assert.strictEqual(git(path, 'merge-base', '--is-ancestor', main, 'HEAD'), '')
        assert.deepStrictEqual(
          (yield* rounds(taskId)).map((round) => [round.state, round.attempt]),
          [['resolved', 1]],
        )
        yield* until(
          Effect.map(cards(projectId), ([card]) => [card?.conflictUnchecked, card?.notInWorkspace]),
          ([why, notInWorkspace]) => why === undefined && notInWorkspace === undefined,
          'its card saying nothing of its worker',
        )
        played(lead)
      }).pipe(Effect.provide(onRuntime(platform)))
    },
  )
})
