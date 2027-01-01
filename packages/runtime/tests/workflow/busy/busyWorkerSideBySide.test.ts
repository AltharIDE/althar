import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import type { ProjectId } from '@althar/domain'
import { Deferred, Duration, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Busy } from '../../../src/workflow/busy/busy'
import type { RuntimeOptions } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import type { WorkerExecution } from '../../../src/store/plans/workerExecution'
import { workerDefault } from '../../../src/kit/machine/workerAtOnce'
import { onTestClock, repository, runtime, until } from '../../support/support'

/*
 * A worker that runs tasks side by side (DEV-289) takes as many of the workspace's tasks at once as its own number: a task
 * placed on it waits only while that many other tasks are at work there, never for a folder a finished task still has
 * open there.
 */

const attempt = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; holdReason: string | null }>`SELECT a.state, a.hold_reason FROM node_attempts a
      JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} ORDER BY a.rowid`
  })
const running = (id: string) => until(attempt(id), (rows) => rows.at(-1)?.state === 'running')
const queued = (id: string) => until(attempt(id), (rows) => rows.at(-1)?.state === 'held' && rows.at(-1)?.holdReason === 'machine_busy')

const start = (projectId: ProjectId, title: string, workerId: string) =>
  Effect.gen(function* () {
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description: 'Work on this. [lead:wait]',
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

const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      disposition: 'interrupt_and_continue',
    })
  })

/** A worker's agent: the fake agent in the task's folder there, as a worker runs it. */
const fakeWorker = (cwd: string) =>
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

describe('a worker that runs tasks side by side', () => {
  it.effect('starts two tasks together on one worker, and a third waits only while the worker is full', () => {
    const workerId = 'wrk_' + '7'.repeat(32)
    // Each task's folder opened there, kept open after its lead is done, as a side-by-side worker keeps it.
    const opened: Array<string> = []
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
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [{ workerId, providers: ['codex'], busy: false, sideBySide: true, capacity, readiness }],
      enrolled: () => [
        {
          workerId,
          name: 'hermes-box',
          connected: true,
          sideBySide: true,
          // It holds every folder it opened, finished tasks' too: none of them is what a start waits for.
          busy: opened.length > 0,
          ...(opened[0] === undefined ? {} : { folderId: opened[0] }),
          capacity,
          providers: ['codex'],
          projectIds: [],
        },
      ],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          opened.push(request.folderId)
          const path = repository()
          const transport = yield* fakeWorker(path)
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        // Its default comes from its own 8 cores and 16 GB, as this computer's would: 3 at once.
        assert.strictEqual(workerDefault(capacity).count, 3)
        assert.strictEqual((yield* busy.workers).get(workerId)?.atOnce.count, 3)
        // The person sets it to two.
        yield* busy.setWorker(workerId, 2)
        assert.deepInclude((yield* busy.workers).get(workerId)?.atOnce, { count: 2, own: 2 })
        // This computer takes one at a time: what runs on the worker takes none of its places.
        yield* busy.set(1)

        const first = yield* start(projectId, 'First', workerId)
        const second = yield* start(projectId, 'Second', workerId)
        // Two tasks start together on the one worker.
        yield* running(first.taskId)
        yield* running(second.taskId)
        assert.lengthOf(opened, 2)
        yield* until(busy.workers, (now) => now.get(workerId)?.running.length === 2)
        assert.isTrue((yield* busy.workers).get(workerId)?.full)

        // A third waits: the worker is at its number.
        const third = yield* start(projectId, 'Third', workerId)
        yield* queued(third.taskId)
        yield* until(busy.waitsForWorker, (now) => now.get(third.taskId) === workerId)
        assert.lengthOf(opened, 2, 'never sent to the full worker')
        const queries = yield* Queries
        const card = (taskId: string) =>
          Effect.map(Effect.orDie(queries.board(projectId)), (board) => board.tasks.find((one) => one.taskId === taskId)?.queued)
        assert.deepInclude(yield* card(third.taskId), { worker: 'hermes-box', busy: 2, atOnce: 2 })

        // The first's lead is done. Its folder stays open on the worker, which takes nothing from the third: it starts.
        yield* say(first.threadId, '[lead:finish]')
        yield* until(attempt(first.taskId), (rows) => rows.at(-1)?.state === 'succeeded')
        yield* running(third.taskId)
        assert.lengthOf(opened, 3)
        assert.strictEqual(opened[0], workers.enrolled?.()?.[0]?.folderId, 'the finished task’s folder is still open there')
        yield* until(busy.waitsForWorker, (now) => !now.has(third.taskId))
        yield* until(busy.workers, (now) => now.get(workerId)?.running.length === 2)

        // A fourth waits for it in turn; raising its number starts it at once, without waiting for either.
        const fourth = yield* start(projectId, 'Fourth', workerId)
        yield* until(busy.waitsForWorker, (now) => now.get(fourth.taskId) === workerId)
        yield* busy.setWorker(workerId, 3)
        yield* running(fourth.taskId)
        yield* until(busy.workers, (now) => now.get(workerId)?.running.length === 3)
        assert.isTrue((yield* busy.workers).get(workerId)?.full)
        // Back to its default, the same three here.
        yield* busy.setWorker(workerId, null)
        assert.deepInclude((yield* busy.workers).get(workerId)?.atOnce, { count: 3, own: null })
        yield* TestClock.adjust(Duration.seconds(1))
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(':memory:', {}, { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false } }),
            ),
          ),
        ),
      ),
    )
  })

  it.effect('places a task left to any free worker on one with room, never on one at its number with more memory free', () => {
    const roomy = 'wrk_' + 'a'.repeat(32)
    const full = 'wrk_' + 'b'.repeat(32)
    const capacityOf = (freeGb: number) =>
      ({
        platform: 'linux',
        architecture: 'x64',
        cpuCores: 8,
        freeMemoryMib: freeGb * 1024,
        freeDiskMib: 50 * 1024,
        totalMemoryMib: 32 * 1024,
      }) as const
    // The full one reports more memory free, which the pick of any free worker would otherwise prefer.
    const capacity = new Map([
      [roomy, capacityOf(8)],
      [full, capacityOf(24)],
    ])
    const readiness = {
      sandbox: { starts: true },
      tools: [{ name: 'git', version: '2.43.0' }],
      models: [],
      agents: [{ providerId: 'codex', starts: true }],
    } as const
    const openedOn: Array<string> = []
    const ids = [roomy, full]
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () =>
        ids.map((workerId) => ({
          workerId,
          providers: ['codex'],
          busy: false,
          sideBySide: true,
          capacity: capacity.get(workerId)!,
          readiness,
        })),
      enrolled: () =>
        ids.map((workerId) => ({
          workerId,
          connected: true,
          sideBySide: true,
          busy: false,
          capacity: capacity.get(workerId)!,
          providers: ['codex'],
          projectIds: [],
        })),
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          openedOn.push(request.workerId)
          const path = repository()
          const transport = yield* fakeWorker(path)
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        yield* busy.setWorker(full, 1)
        yield* busy.setWorker(roomy, 1)
        // One task at work on the full one, picked by name.
        const there = yield* start(projectId, 'On the full one', full)
        yield* running(there.taskId)
        yield* until(busy.workers, (now) => now.get(full)?.full === true)
        // Left to any free worker, the next goes where there is room, though the full one has more memory free.
        const next = yield* start(projectId, 'Anywhere free', 'auto')
        yield* running(next.taskId)
        assert.deepStrictEqual(openedOn, [full, roomy])
        yield* until(busy.workers, (now) => now.get(roomy)?.full === true)
        // With both full, none is free: a pick of any free worker is refused, as Runs on says None free.
        const exit = yield* Effect.exit(start(projectId, 'None free', 'auto'))
        assert.isTrue(exit._tag === 'Failure', 'no worker is free for it')
        assert.deepStrictEqual(openedOn, [full, roomy])
      }).pipe(
        Effect.provide(
          runtime(':memory:', {}, { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false } }),
        ),
      ),
    )
  })

  it.effect('holds a burst at the default a worker’s one report of free memory gives, however many start against it', () => {
    const workerId = 'wrk_' + 'c'.repeat(32)
    // 16 cores, and 6 GB free said once, with no total: two at once, by memory.
    const capacity = { platform: 'linux', architecture: 'x64', cpuCores: 16, freeMemoryMib: 6 * 1024, freeDiskMib: 50 * 1024 } as const
    const readiness = {
      sandbox: { starts: true },
      tools: [{ name: 'git', version: '2.43.0' }],
      models: [],
      agents: [{ providerId: 'codex', starts: true }],
    } as const
    const opened: Array<string> = []
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [{ workerId, providers: ['codex'], busy: false, sideBySide: true, capacity, readiness }],
      enrolled: () => [{ workerId, connected: true, sideBySide: true, busy: false, capacity, providers: ['codex'], projectIds: [] }],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          opened.push(request.folderId)
          const path = repository()
          const transport = yield* fakeWorker(path)
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        assert.strictEqual((yield* busy.workers).get(workerId)?.atOnce.count, 2)
        const tasks = yield* Effect.forEach(['One', 'Two', 'Three', 'Four'], (title) => start(projectId, title, workerId))
        yield* until(busy.workers, (now) => now.get(workerId)?.running.length === 2)
        yield* until(busy.waitsForWorker, (now) => tasks.filter((task) => now.get(task.taskId) === workerId).length === 2)
        yield* TestClock.adjust(Duration.seconds(10))
        assert.lengthOf(opened, 2, 'the burst stops at two')
        assert.strictEqual((yield* busy.workers).get(workerId)?.atOnce.count, 2, 'what started never raised it')
      }).pipe(
        Effect.provide(
          runtime(':memory:', {}, { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false } }),
        ),
      ),
    )
  })

  it.effect('a follow-up to a task at rest waits for a full worker, its lead’s session still open or closed', () => {
    const workerId = 'wrk_' + 'd'.repeat(32)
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
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [{ workerId, providers: ['codex'], busy: false, sideBySide: true, capacity, readiness }],
      enrolled: () => [{ workerId, connected: true, sideBySide: true, busy: false, capacity, providers: ['codex'], projectIds: [] }],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          const path = repository()
          const transport = yield* fakeWorker(path)
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        const sessions = yield* Sessions
        yield* busy.setWorker(workerId, 1)
        const done = (taskId: string) => until(attempt(taskId), (rows) => rows.at(-1)?.state === 'succeeded')
        const idle = (threadId: string) =>
          until(sessions.running(threadId), (one) => Option.isSome(one) && !one.value.turnRunning).pipe(
            Effect.map((one) => Option.getOrThrow(one).sessionId),
          )
        // Two tasks at rest on the worker: one's lead session still open, the other's closed.
        const open = yield* start(projectId, 'At rest, session open', workerId)
        yield* running(open.taskId)
        yield* say(open.threadId, '[lead:finish]')
        yield* done(open.taskId)
        const closed = yield* start(projectId, 'At rest, session closed', workerId)
        yield* running(closed.taskId)
        yield* say(closed.threadId, '[lead:finish]')
        yield* done(closed.taskId)
        assert.isTrue(yield* sessions.retireIdle(closed.threadId, yield* idle(closed.threadId)))
        yield* idle(open.threadId)
        // A third takes the worker's one place: neither at rest holds it.
        const third = yield* start(projectId, 'At work', workerId)
        yield* running(third.taskId)
        yield* until(busy.workers, (now) => now.get(workerId)?.full === true)
        // The person follows both up: each waits for the worker, the open session as the closed one.
        yield* say(open.threadId, 'One more thing. [lead:wait]')
        yield* say(closed.threadId, 'One more thing. [lead:wait]')
        yield* until(busy.waitsForWorker, (now) => now.get(open.taskId) === workerId && now.get(closed.taskId) === workerId)
        yield* TestClock.adjust(Duration.seconds(5))
        assert.deepStrictEqual((yield* busy.workers).get(workerId)?.running, [third.taskId], 'the limit holds')
        // The third done, one of them takes its place, and the other waits on.
        yield* say(third.threadId, '[lead:finish]')
        yield* until(busy.workers, (now) => {
          const there = now.get(workerId)?.running ?? []
          return there.length === 1 && there[0] !== third.taskId
        })
        yield* TestClock.adjust(Duration.seconds(5))
        assert.lengthOf((yield* busy.workers).get(workerId)?.running ?? [], 1)
        assert.strictEqual([...(yield* busy.waitsForWorker).values()].filter((one) => one === workerId).length, 1)
      }).pipe(
        Effect.provide(
          runtime(':memory:', {}, { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false } }),
        ),
      ),
    )
  })

  it.effect('gives a worker’s last place to one of a follow-up and a restart asking at once, never to both', () => {
    const workerId = 'wrk_' + 'e'.repeat(32)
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
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [{ workerId, providers: ['codex'], busy: false, sideBySide: true, capacity, readiness }],
      enrolled: () => [{ workerId, connected: true, sideBySide: true, busy: false, capacity, providers: ['codex'], projectIds: [] }],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          const path = repository()
          const transport = yield* fakeWorker(path)
          return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    // The follow-up, held just as it is let in, before it holds its place.
    let holding: { readonly taskId: string; readonly reached: Deferred.Deferred<void>; readonly go: Deferred.Deferred<void> } | undefined
    const letIn = (taskId: string) => {
      const hold = holding
      if (hold?.taskId !== taskId) return Effect.void
      holding = undefined
      return Effect.andThen(Deferred.succeed(hold.reached, undefined), Deferred.await(hold.go))
    }
    // What each lead's start was told of its worker, once the race begins: let start there, or not.
    const decided: Array<{ readonly taskId: string; readonly admitted: boolean }> = []
    let racing = false
    const gated = (taskId: string, admitted: boolean) => Effect.sync(() => void (racing && decided.push({ taskId, admitted })))
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        const sessions = yield* Sessions
        yield* busy.setWorker(workerId, 1)
        const done = (taskId: string) => until(attempt(taskId), (rows) => rows.at(-1)?.state === 'succeeded')
        const idle = (threadId: string) =>
          until(sessions.running(threadId), (one) => Option.isSome(one) && !one.value.turnRunning).pipe(
            Effect.map((one) => Option.getOrThrow(one).sessionId),
          )
        const open = yield* start(projectId, 'Session open', workerId)
        yield* running(open.taskId)
        yield* say(open.threadId, '[lead:finish]')
        yield* done(open.taskId)
        const closed = yield* start(projectId, 'Session closed', workerId)
        yield* running(closed.taskId)
        yield* say(closed.threadId, '[lead:finish]')
        yield* done(closed.taskId)
        assert.isTrue(yield* sessions.retireIdle(closed.threadId, yield* idle(closed.threadId)))
        yield* idle(open.threadId)
        yield* until(busy.workers, (now) => now.get(workerId)?.running.length === 0)
        // The one place free: the follow-up is let in and held there; the restart asks meanwhile.
        const reached = yield* Deferred.make<void>()
        const go = yield* Deferred.make<void>()
        holding = { taskId: open.taskId, reached, go }
        racing = true
        yield* say(open.threadId, 'One more thing. [lead:wait]')
        yield* Deferred.await(reached)
        // The window starts the closed task's lead as the person sends to it, which asks its worker apart from the queue.
        const restarting = yield* Effect.forkChild(Effect.exit(sessions.start({ threadId: closed.threadId, agentId: 'codex' })))
        yield* say(closed.threadId, 'One more thing. [lead:wait]')
        yield* Effect.sleep(Duration.millis(500))
        yield* Deferred.succeed(go, undefined)
        yield* Fiber.join(restarting)
        // Asked while the follow-up held the last place, the restart was told the worker has no room, never let start too.
        assert.deepStrictEqual(
          decided.filter((one) => one.taskId === closed.taskId).map((one) => one.admitted),
          [false],
        )
        // The follow-up has the place; the restart waits for it.
        yield* until(busy.workers, (now) => (now.get(workerId)?.running ?? []).includes(open.taskId))
        yield* until(busy.waitsForWorker, (now) => now.get(closed.taskId) === workerId)
        yield* TestClock.adjust(Duration.seconds(5))
        yield* Effect.sleep(Duration.millis(500))
        assert.deepStrictEqual((yield* busy.workers).get(workerId)?.running, [open.taskId], 'never both')
      }).pipe(
        Effect.provide(
          runtime(
            ':memory:',
            {},
            { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false, letIn, gated } },
          ),
        ),
      ),
    )
  })

  it('works its default out from its own cores and memory, and from what is free where it says no more', () => {
    const at = { platform: 'linux', architecture: 'arm64', cpuCores: 16, freeMemoryMib: 8 * 1024, freeDiskMib: 1 } as const
    // 16 cores and 32 GB: 6 by cores, 9 by memory.
    assert.strictEqual(workerDefault({ ...at, totalMemoryMib: 32 * 1024 }).count, 6)
    // An older worker says only what is free: its default comes from the most it has said free, never from what runs there.
    assert.strictEqual(workerDefault(at).count, 2)
    assert.strictEqual(workerDefault(at, 14 * 1024).count, 4)
    assert.strictEqual(workerDefault({ ...at, freeMemoryMib: 2 * 1024 }, 8 * 1024).count, 2, 'what it said free at most stays')
    // One that says nothing of itself takes one.
    assert.strictEqual(workerDefault(undefined).count, 1)
  })
})
