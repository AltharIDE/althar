import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import type { WorkerUpdate } from '@althar/contracts'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import type { ProjectId } from '@althar/domain'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Busy } from '../../../src/workflow/busy/busy'
import type { RuntimeOptions } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import type { WorkerExecution } from '../../../src/store/plans/workerExecution'
import { onTestClock, repository, runtime, until } from '../../support/support'

/*
 * A worker asked to update updates before its next task, and waits for nothing that can't end on its own: a lead at rest
 * there lets its session go. Its next message can reopen the folder while another task holds the update. A new task
 * waits until the update is over.
 */

const workerId = 'wrk_' + '8'.repeat(32)

const attempt = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; holdReason: string | null }>`SELECT a.state, a.hold_reason FROM node_attempts a
      JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} ORDER BY a.rowid`
  })
const queued = (id: string) => until(attempt(id), (rows) => rows.at(-1)?.state === 'held' && rows.at(-1)?.holdReason === 'machine_busy')

/** The lead's call waiting on the person is open: it asked, and its turn ended. */
const askedPerson = (taskId: string) =>
  until(
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ id: string }>`
        SELECT id FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'
          AND json_extract(payload, '$.why') = 'waiting_on_person'`,
    ),
    (rows) => rows.length > 0,
  )

const start = (projectId: ProjectId, title: string, description: string) =>
  Effect.gen(function* () {
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description,
      draft: true,
    })
    const plans = yield* Plans
    const actor = (yield* Instance).personId
    const plan = yield* plans.propose({
      projectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: actor,
      end: null,
      held: true,
    })
    yield* plans.start(plan, actor, workerId)
    return created
  })

/** A worker's agent: the fake agent in the task's folder there, as a worker runs it; `stopped` counts each that ended. */
const fakeWorker = (cwd: string, stopped: { count: number }) =>
  Effect.gen(function* () {
    const child = spawn('bun', [fakeAgentMain], { cwd, stdio: ['pipe', 'pipe', 'ignore'] })
    const exited = once(child, 'exit').then((result) => {
      stopped.count += 1
      return result
    })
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

const capacity = {
  platform: 'linux',
  architecture: 'x64',
  cpuCores: 8,
  freeMemoryMib: 12 * 1024,
  freeDiskMib: 50 * 1024,
  totalMemoryMib: 16 * 1024,
} as const
const readiness = {
  sandbox: { starts: true },
  tools: [{ name: 'git', version: '2.43.0' }],
  models: [],
  agents: [{ providerId: 'codex', starts: true }],
} as const

describe('a worker asked to update', () => {
  it.effect('resumes an idle task after its stream closed while another task’s terminal holds the update', () => {
    // The pool reports a pending update while another task's terminal stays open.
    let update: WorkerUpdate | undefined
    const asked = () => update?.state === 'asked' || update?.state === 'waiting'
    const opened: Array<string> = []
    const stopped = { count: 0 }
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [{ workerId, providers: ['codex'], busy: asked(), sideBySide: true, capacity, readiness }],
      enrolled: () => [
        {
          workerId,
          name: 'hermes-box',
          connected: true,
          sideBySide: true,
          busy: asked(),
          ...(asked() ? { updating: true, updateWaitsFor: [{ worktree: 'another-task', why: 'commands' as const }] } : {}),
          ...(update === undefined ? {} : { update }),
          capacity,
          providers: ['codex'],
          projectIds: [],
        },
      ],
      // The release task ran here before. Its stream is gone, only the other task's terminal remains.
      resumeOf: (id, folder) => (id === workerId && opened.includes(folder) ? 'ready' : undefined),
      // Its work is here already, as its step finishes.
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          opened.push(request.folderId)
          const path = repository()
          const transport = yield* fakeWorker(path, stopped)
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const sessions = yield* Sessions
        const busy = yield* Busy

        // The release step finished. The task is still open, at rest between turns.
        const first = yield* start(projectId, 'Bump Althar desktop', 'Write release notes. [lead:finish]')
        yield* until(attempt(first.taskId), (rows) => rows.at(-1)?.state === 'succeeded')
        yield* until(sessions.onTasks, (all) => all.some((one) => one.threadId === first.threadId && !one.turnRunning))
        assert.lengthOf(opened, 1)

        // The person asks the worker to update. The lead at rest lets its session go.
        update = { state: 'waiting' }
        yield* until(sessions.running(first.threadId), Option.isNone)
        yield* until(
          Effect.sync(() => stopped.count),
          (count) => count === 1,
        )

        // A task started meanwhile waits for the worker: it updates before its next task.
        const second = yield* start(projectId, 'Second', 'Work on this. [lead:wait]')
        yield* queued(second.taskId)
        yield* until(busy.waitsForWorker, (now) => now.get(second.taskId) === workerId)
        assert.lengthOf(opened, 1, 'nothing new opens there while it waits to update')

        // No stream of this task remains. The other task's terminal could be open indefinitely.
        // A message must reach a fresh session in that same folder without a second update request.
        const body = 'Include the ACP bump in this release too.'
        yield* sessions.send({
          envelope: yield* Runtime.envelope('thread.send', { threadId: first.threadId, body }),
          threadId: first.threadId,
          body,
        })
        const sql = yield* SqlClient.SqlClient
        yield* until(
          sql<{ state: string }>`SELECT state FROM user_inputs WHERE thread_id = ${first.threadId} AND body = ${body}`,
          (rows) => rows[0]?.state === 'delivered',
        )
        assert.lengthOf(opened, 2)
        assert.strictEqual(opened[1], opened[0])
        assert.isTrue((yield* busy.waitsForWorker).has(second.taskId))

        // Once the update goes through, the new task gets its turn too.
        update = { state: 'done', version: '0.3.5' }
        yield* busy.wake
        yield* until(
          Effect.sync(() => opened.length),
          (count) => count === 3,
        )
        yield* until(busy.waitsForWorker, (now) => !now.has(second.taskId))
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(
                ':memory:',
                {},
                {
                  workers,
                  busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false, every: Duration.millis(200) },
                },
              ),
            ),
          ),
        ),
      ),
    )
  })

  it.effect('lets in what is said to a lead whose session there is still open, as the update waits for it anyway', () => {
    let update: WorkerUpdate | undefined
    const asked = () => update?.state === 'asked' || update?.state === 'waiting'
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [{ workerId, providers: ['codex'], busy: asked(), sideBySide: true, capacity, readiness }],
      enrolled: () => [
        {
          workerId,
          name: 'hermes-box',
          connected: true,
          sideBySide: true,
          busy: asked(),
          ...(asked() ? { updating: true } : {}),
          ...(update === undefined ? {} : { update }),
          capacity,
          providers: ['codex'],
          projectIds: [],
        },
      ],
      open: (request) =>
        Effect.gen(function* () {
          const path = repository()
          const transport = yield* fakeWorker(path, { count: 0 })
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const sessions = yield* Sessions
        const busy = yield* Busy
        const first = yield* start(projectId, 'Resolve the conflict', 'Merge main in. [lead:wait-for-person]')
        yield* askedPerson(first.taskId)
        const lead = yield* until(sessions.running(first.threadId), (one) => Option.isSome(one) && !one.value.turnRunning)
        if (Option.isNone(lead)) return yield* Effect.die('The lead is not running')

        // Asked to update, the worker waits for the lead's folder, there while its session is open: a turn of that session
        // goes on now, never waiting for an update that waits for it.
        update = { state: 'waiting' }
        const ran = yield* busy.turn(
          { taskId: first.taskId, threadId: first.threadId, sessionId: lead.value.sessionId, byPerson: true },
          () => Effect.void,
        )
        assert.isTrue(ran)
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(
                ':memory:',
                {},
                {
                  workers,
                  // Looked at seldom: nothing lets the lead go while its turn is asked for.
                  busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false, every: Duration.hours(1) },
                },
              ),
            ),
          ),
        ),
      ),
    )
  })
})
