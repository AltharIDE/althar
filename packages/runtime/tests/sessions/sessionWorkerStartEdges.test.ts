import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import type { ProjectId } from '@althar/domain'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Duration, Effect, Exit, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../src/store/instance/instance'
import { SessionFailed } from '../../src/kit/errors/errors'
import { Queries } from '../../src/read/queries/queries'
import { Plans } from '../../src/workflow/plans/plans'
import { Sessions } from '../../src/sessions/sessions'
import { workerStartWithin } from '../../src/sessions/sessionConnections'
import type { ProjectWorker } from '@althar/contracts'
import { REMOTE_FETCH_MS } from '@althar/worker-protocol/agent-runs'
import type { WorkerExecution, WorkerExecutionPlatform } from '../../src/store/plans/workerExecution'
import { WorkerTaken } from '../../src/store/plans/workerWait'
import { notices, repository, runtime, task, turns, until } from '../support/support'

const workerId = 'wrk_' + '7'.repeat(32)
const ready: ProjectWorker = {
  workerId,
  name: 'build-box',
  providers: ['codex'],
  busy: false,
  readiness: { sandbox: { starts: true }, tools: [], models: [], agents: [{ providerId: 'codex', starts: true }] },
}

const openAgent = (cwd: string) =>
  Effect.gen(function* () {
    const child = spawn('bun', [fakeAgentMain], { cwd, stdio: ['pipe', 'pipe', 'ignore'] })
    const exited = once(child, 'exit')
    const stop = Effect.promise(async () => {
      if (child.exitCode === null && child.signalCode === null) child.kill()
      await exited
    })
    yield* Effect.addFinalizer(() => stop)
    return {
      _tag: 'Remote',
      stdin: Writable.toWeb(child.stdin),
      stdout: Readable.toWeb(child.stdout) as ReadableStream<Uint8Array>,
      exited: Effect.promise(() => exited.then(([code, signal]) => ({ code: code as number | null, signal: signal as string | null }))),
      stop,
    } satisfies WorkerExecution['transport']
  })

/** A ready task, placed by its accepted plan before the person opens a follow-up session. */
const placed = Effect.gen(function* () {
  const { project, task: created } = yield* task('Check the worker’s build')
  const sql = yield* SqlClient.SqlClient
  const planId = yield* (yield* Plans).propose({
    projectId: project.projectId as ProjectId,
    taskId: created.taskId,
    steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
    reason: null,
    actorId: (yield* Instance).personId,
    end: null,
    held: true,
  })
  yield* sql`UPDATE task_plans
    SET state = 'accepted', parameters = json_set(parameters, '$.workerId', ${workerId})
    WHERE id = ${planId}`
  return { ...created, projectId: project.projectId }
})

const sessionRows = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; model: string | null; effort: string | null }>`
      SELECT state, model, effort FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY rowid`
  })

describe('a start on a worker', () => {
  it('waits as long as the fetches from the code host it may wait on: each repository’s as the folder opens, and a reviewer’s copy’s', () => {
    const quarter = 15 * 60_000
    const one = [{}]
    assert.strictEqual(Duration.toMillis(workerStartWithin({ role: 'task', repositories: one })), quarter + REMOTE_FETCH_MS)
    assert.strictEqual(Duration.toMillis(workerStartWithin({ role: 'task', repositories: [{}, {}] })), quarter + 2 * REMOTE_FETCH_MS)
    // Its folder opening, then its own copy of what the round reads: two fetches, each within the worker's hour.
    assert.strictEqual(Duration.toMillis(workerStartWithin({ role: 'reviewer', repositories: one })), quarter + 2 * REMOTE_FETCH_MS)
    // Never shorter than the worker's own hour for a fetch, however the thread names its repositories.
    assert.isAbove(Duration.toMillis(workerStartWithin({ role: 'task' })), REMOTE_FETCH_MS)
  })
})

describe('reopening a lead on its worker', () => {
  it.live('releases a reservation on a taken race and retries without showing an unsent failure', () => {
    const remote = repository()
    const reservations: Array<{ workerId: string; folderId: string }> = []
    let releases = 0
    let starts = 0
    const workers: WorkerExecutionPlatform = {
      list: () => [ready],
      reserve: (workerId, folderId) => {
        reservations.push({ workerId, folderId })
        return () => {
          releases += 1
        }
      },
      open: (input) =>
        Effect.gen(function* () {
          starts += 1
          if (starts === 1) return yield* new WorkerTaken({ workerId, reason: 'Another session took the worker.' })
          return {
            path: remote,
            toolPort: input.toolPort,
            transport: yield* openAgent(remote),
            checkpoint: Effect.void,
            joined: true,
            sent: { bytes: 4_096, thin: true, keeps: true },
          }
        }),
    }
    return Effect.gen(function* () {
      const { threadId } = yield* placed
      const sessions = yield* Sessions
      yield* sessions.start({ threadId, agentId: 'codex', model: 'large' })
      yield* until(turns(threadId), (rows) => rows.some((row) => row.state === 'completed'))
      assert.deepEqual(
        (yield* sessionRows(threadId)).map((one) => one.state),
        ['failed', 'active'],
      )
      assert.strictEqual(reservations.length, 2)
      assert.deepEqual(reservations[0], reservations[1])
      assert.strictEqual(releases, 2)
      assert.isFalse((yield* notices(threadId)).some((notice) => notice.startFailed !== undefined))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('stops a start waiting on an unnamed job and retries the same model and effort once the worker is free', () => {
    const remote = repository()
    let busy = true
    let opened = 0
    let inspected = 0
    const workers: WorkerExecutionPlatform = {
      list: () => [{ ...ready, busy }],
      settle: () => {
        inspected += 1
        return false
      },
      open: (input) =>
        Effect.gen(function* () {
          opened += 1
          return { path: remote, toolPort: input.toolPort, transport: yield* openAgent(remote), checkpoint: Effect.void }
        }),
    }
    return Effect.gen(function* () {
      const { threadId } = yield* placed
      const sessions = yield* Sessions
      // Asked for by what waits for it to start, a stop is told from a failure of its own.
      const asked = yield* Effect.forkChild(Effect.flip(sessions.start({ threadId, agentId: 'codex' })))
      yield* until(
        Effect.sync(() => inspected),
        (n) => n > 0,
      )
      yield* sessions.stop(threadId)
      const stopped = yield* Fiber.join(asked)
      assert.isTrue(stopped instanceof SessionFailed && stopped.stopped === true)
      inspected = 0
      const waiting = yield* sessions.start({ threadId, agentId: 'codex', model: 'large', effort: 'high', waitsAside: true })
      assert.strictEqual(waiting, '')
      assert.strictEqual(opened, 0)
      yield* until(
        Effect.sync(() => inspected),
        (n) => n > 0,
      )
      yield* sessions.stop(threadId)
      yield* until(notices(threadId), (rows) => rows.some((notice) => notice.description === 'Stopped while it waited for its worker.'))
      assert.isTrue(yield* sessions.retryable(threadId))
      assert.isEmpty(yield* sessionRows(threadId))
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))

      busy = false
      assert.isTrue(yield* sessions.tryAgain(threadId, true))
      yield* until(turns(threadId), (rows) => rows.some((row) => row.state === 'completed'))
      assert.strictEqual(opened, 1)
      assert.deepEqual(yield* sessionRows(threadId), [{ state: 'active', model: 'large', effort: 'high' }])
      assert.strictEqual(yield* sessions.untilIdle(threadId, Duration.seconds(1)), 'idle')
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })
})

/** The setups the task's thread shows, as their items say them. */
const setupItems = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      content: string
    }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'setup' ORDER BY sequence`
    return rows.map((row) => JSON.parse(row.content) as { readonly command: string; readonly ended: { readonly stopped: boolean } | null })
  })

describe('a lead’s start that waits on its worker’s setup', () => {
  it.live('says so on its card as it starts there, and a stop cuts it short at once, its setup said stopped', () => {
    let letGo = false
    // A worker whose setup never ends, as an install that hangs there: its folder never opens.
    const workers: WorkerExecutionPlatform = {
      list: () => [ready],
      open: (input) =>
        Effect.gen(function* () {
          if (input.setupBegins !== undefined) yield* input.setupBegins
          return yield* Effect.never
        }).pipe(
          Effect.onInterrupt(() =>
            Effect.sync(() => {
              letGo = true
            }),
          ),
        ),
    }
    return Effect.gen(function* () {
      const { threadId, taskId, projectId } = yield* placed
      const sql = yield* SqlClient.SqlClient
      // The setup kept for the repository, which every worker runs before its lead starts there.
      yield* sql`UPDATE repository_bindings SET run_setup = 'make deps' WHERE project_id = ${projectId}`
      const sessions = yield* Sessions
      const starting = yield* Effect.forkChild(sessions.start({ threadId, agentId: 'codex', model: 'large' }))
      // Under way there: its thread shows the setup running, and its card says it sets up rather than that its lead thinks.
      yield* until(setupItems(threadId), (items) => items.length === 1 && items[0]?.ended === null)
      const board = yield* Effect.orDie((yield* Queries).board(projectId))
      assert.strictEqual(board.tasks.find((one) => one.taskId === taskId)?.settingUp, 'kept')

      // The stop answers without waiting on the setup, which would never end.
      yield* sessions.stop(threadId)
      const started = yield* Fiber.await(starting)
      assert.isTrue(Exit.isFailure(started))
      const failure = Exit.isFailure(started) ? Option.getOrUndefined(Cause.findErrorOption(started.cause)) : undefined
      assert.instanceOf(failure, SessionFailed)
      assert.strictEqual((failure as SessionFailed).reason, 'Stopped before it started.')
      // What it waited on there was let go, and nothing started.
      assert.isTrue(letGo)
      assert.deepEqual(
        (yield* sessionRows(threadId)).map((one) => one.state),
        ['failed'],
      )
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
      assert.isEmpty(yield* turns(threadId))
      // Said as stopped, not as a start that failed: the setup's item ends stopped, and no notice offers to try again.
      assert.deepEqual(
        (yield* setupItems(threadId)).map((item) => item.ended?.stopped),
        [true],
      )
      assert.isFalse((yield* notices(threadId)).some((notice) => notice.startFailed !== undefined))
      const after = yield* Effect.orDie((yield* Queries).board(projectId))
      assert.isUndefined(after.tasks.find((one) => one.taskId === taskId)?.settingUp)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { workers })))))
  })
  it.live('says so on its card as it is resumed on its worker after a turn, its folder there set up again', () => {
    const remote = repository()
    let opens = 0
    // Its first open goes, as its folder there was set up before; the next, as the task is resumed, sets it up again, and hangs.
    const workers: WorkerExecutionPlatform = {
      list: () => [ready],
      open: (input) =>
        Effect.gen(function* () {
          opens += 1
          if (opens === 1)
            return { path: remote, toolPort: input.toolPort, transport: yield* openAgent(remote), checkpoint: Effect.void, joined: true }
          if (input.setupBegins !== undefined) yield* input.setupBegins
          return yield* Effect.never
        }),
    }
    return Effect.gen(function* () {
      const { threadId, taskId, projectId } = yield* placed
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      yield* sessions.start({ threadId, agentId: 'codex', model: 'large' })
      yield* until(turns(threadId), (rows) => rows.some((row) => row.state === 'completed'))
      yield* sessions.stop(threadId)
      yield* sql`UPDATE repository_bindings SET run_setup = 'make deps' WHERE project_id = ${projectId}`

      // Resumed: its lead has had a turn, and its next waits on the setup, which the card says.
      const starting = yield* Effect.forkChild(sessions.start({ threadId, agentId: 'codex', model: 'large' }))
      yield* until(setupItems(threadId), (items) => items.some((item) => item.ended === null))
      const board = yield* Effect.orDie((yield* Queries).board(projectId))
      const card = board.tasks.find((one) => one.taskId === taskId)
      assert.strictEqual(card?.settingUp, 'kept')
      assert.notStrictEqual(card?.phase, 'stopped')

      yield* sessions.stop(threadId)
      assert.isTrue(Exit.isFailure(yield* Fiber.await(starting)))
      const after = yield* Effect.orDie((yield* Queries).board(projectId))
      assert.isUndefined(after.tasks.find((one) => one.taskId === taskId)?.settingUp)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { workers })))))
  })
})
