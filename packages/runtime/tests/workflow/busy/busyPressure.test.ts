import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import type { ProjectId } from '@althar/domain'
import { ApiError } from '@althar/contracts'
import { AgentStartFailed } from '@althar/provider-adapters'
import { Clock, Deferred, Duration, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Busy } from '../../../src/workflow/busy/busy'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Sessions } from '../../../src/sessions/sessions'
import type { WorkerExecution } from '../../../src/store/plans/workerExecution'
import type { RuntimeOptions } from '../../../src/store/instance/config'
import * as Runtime from '../../../src/runtime'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import type { PressureReading } from '../../../src/kit/machine/resourcePressure'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, onTestClock, repository, runtime, until } from '../../support/support'

const attempt = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; holdReason: string | null }>`SELECT a.state,a.hold_reason FROM node_attempts a
    JOIN nodes n ON n.id=a.node_id JOIN workflow_executions e ON e.id=n.execution_id
    JOIN runs r ON r.id=e.run_id WHERE r.task_id=${taskId} ORDER BY a.rowid`
  })
const start = (
  projectId: ProjectId,
  title: string,
  workerId?: string,
  /** Its lead's model, and when the person picked the workspace on its card before it started. */
  options: { readonly model?: string; readonly workspaceChosenAt?: number } = {},
) =>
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
      steps: [{ key: 'implement', agentId: 'codex', model: options.model ?? null, skipped: false }],
      reason: null,
      actorId: actor,
      end: null,
      held: true,
    })
    if (options.workspaceChosenAt !== undefined) yield* plans.place(plan, null, actor, options.workspaceChosenAt)
    yield* plans.start(plan, actor, workerId)
    return { ...created, planId: plan }
  })
/** The person says something to a thread's agent. */
const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      disposition: 'interrupt_and_continue',
    })
  })

/** A worker's agent: the fake agent in the worker's folder, as a worker runs it; `ended` once it is gone. */
const fakeWorker = (cwd: string, ended: () => void) =>
  Effect.gen(function* () {
    const child = spawn('bun', [fakeAgentMain], { cwd, stdio: ['pipe', 'pipe', 'ignore'] })
    const exited = once(child, 'exit').then((result) => {
      ended()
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

const running = (id: string) => until(attempt(id), (rows) => rows.at(-1)?.state === 'running')
const queued = (id: string) => until(attempt(id), (rows) => rows.at(-1)?.state === 'held' && rows.at(-1)?.holdReason === 'machine_busy')

describe('pressure and the real admission queue', () => {
  it.effect('holds a task when its enrolled worker is busy preparing a folder the workspace cannot identify', () => {
    const workerId = 'wrk_' + '6'.repeat(32)
    const workerPath = repository()
    let reportedBusy = true
    let folderId: string | undefined
    const opened: string[] = []
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [
        {
          workerId,
          providers: ['codex'],
          busy: reportedBusy,
          readiness: {
            sandbox: { starts: true },
            tools: [{ name: 'git', version: '2.43.0' }],
            models: [],
            agents: [{ providerId: 'codex', starts: true }],
          },
        },
      ],
      enrolled: () => [
        {
          workerId,
          name: 'build-box',
          connected: true,
          busy: reportedBusy,
          ...(folderId === undefined ? {} : { folderId }),
          providers: ['codex'],
          projectIds: [],
        },
      ],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          opened.push(request.folderId)
          const transport = yield* fakeWorker(workerPath, () => {})
          return { path: workerPath, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        const task = yield* start(projectId, 'Wait for an enrolled worker', workerId)
        yield* queued(task.taskId)
        yield* until(busy.waitsForWorker, (now) => now.get(task.taskId) === workerId)
        assert.deepStrictEqual(opened, [])
        // Its lead reads why: the worker runs one task at a time, and says it is busy with none of this workspace's.
        const lead: ToolAccess = { role: 'lead', projectId, threadId: task.threadId, sessionId: 'none', taskId: task.taskId }
        assert.include(
          yield* callTool(lead, 'read_task', { task: task.taskId }),
          "waiting for build-box, an older release that runs one task at a time: it says it is busy, though with none of this workspace's tasks.",
        )
        folderId = 'unrecognised-workspace'
        yield* busy.set(2)
        yield* TestClock.adjust(Duration.seconds(2))
        assert.strictEqual((yield* busy.waitsForWorker).get(task.taskId), workerId)
        assert.deepStrictEqual(opened, [])
        reportedBusy = false
        yield* busy.set(3)
        yield* running(task.taskId)
        assert.lengthOf(opened, 1)
        assert.isFalse((yield* busy.waitsForWorker).has(task.taskId))
      }).pipe(Effect.provide(runtime(':memory:', {}, { workers, busy: { pressure: false } }))),
    )
  })

  it.effect('returns to the configured capacity when the host stops reporting pressure', () => {
    let readable = true
    let failures = 0
    const read = Effect.gen(function* () {
      if (!readable) {
        failures += 1
        return yield* Effect.die(new Error('Host pressure probe unavailable'))
      }
      const at = yield* Clock.currentTimeMillis
      return {
        at,
        cores: { busy: at, total: at * 4, count: 4 },
        memory: { used: 50, total: 100 },
        pressure: 'critical',
        contention: 0.5,
      } satisfies PressureReading
    })
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        yield* busy.set(2)
        yield* running((yield* start(projectId, 'Already running')).taskId)
        yield* TestClock.adjust(Duration.seconds(5))
        yield* until(busy.places, (places) => places.atOnce === 1 && places.why === 'memory')
        const waiting = yield* start(projectId, 'Waiting for capacity')
        yield* queued(waiting.taskId)
        readable = false
        yield* TestClock.adjust(Duration.seconds(5))
        yield* running(waiting.taskId)
        assert.deepInclude(yield* busy.places, { configured: 2, atOnce: 2, why: null, waiting: 0 })
        yield* TestClock.adjust(Duration.seconds(5))
        yield* until(
          Effect.sync(() => failures),
          (count) => count >= 2,
        )
        assert.deepInclude(yield* busy.places, { atOnce: 2, why: null })
      }).pipe(
        Effect.provide(runtime(':memory:', {}, { busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: { read } } })),
      ),
    )
  })

  it.effect('says which waiting tasks are held back, and starts one anyway as the person’s own start', () => {
    const read = Effect.gen(function* () {
      const at = yield* Clock.currentTimeMillis
      return {
        at,
        cores: { busy: at, total: at * 4, count: 4 },
        memory: { used: 50, total: 100 },
        pressure: 'critical',
        contention: 0.5,
      } satisfies PressureReading
    })
    return onTestClock(
      Effect.gen(function* () {
        const projects = yield* Projects
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        yield* busy.set(3)
        const first = yield* start(projectId, 'First')
        yield* running(first.taskId)
        yield* TestClock.adjust(Duration.seconds(5))
        yield* until(busy.now, (value) => value.atOnce === 1)
        const second = yield* start(projectId, 'Second')
        const third = yield* start(projectId, 'Third')
        const fourth = yield* start(projectId, 'Fourth')
        for (const task of [second, third, fourth]) yield* queued(task.taskId)
        // With the person's 3, two more would be at work: the first two in line are held back by memory; the third waits anyway.
        const held = yield* until(busy.held, (now) => now.size === 2)
        assert.deepStrictEqual(
          [...held],
          [
            [second.taskId, 'memory'],
            [third.taskId, 'memory'],
          ],
        )
        // The board's cards say so, and why: the window reads it there.
        const cards = (yield* Effect.orDie((yield* Queries).board(projectId))).tasks
        const heldOf = (taskId: string) => cards.find((card) => card.taskId === taskId)?.queued?.held
        assert.deepStrictEqual([heldOf(second.taskId), heldOf(third.taskId), heldOf(fourth.taskId)], ['memory', 'memory', undefined])
        // Started anyway, it takes a place past the lowered number at once; the next in line is the one held back now.
        assert.isTrue(yield* busy.startNow(second.taskId))
        yield* running(second.taskId)
        yield* until(busy.held, (now) => now.size === 1 && now.get(third.taskId) === 'memory')
        assert.strictEqual((yield* attempt(fourth.taskId)).at(-1)?.state, 'held', 'what would wait anyway still waits')
        // Nothing of it waits any more: nothing to start.
        assert.isFalse(yield* busy.startNow(second.taskId))
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(':memory:', {}, { busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: { read } } }),
            ),
          ),
        ),
      ),
    )
  })

  it.effect('moves a task held back for this computer’s memory to the worker the person picks, where it starts at once', () => {
    const read = Effect.gen(function* () {
      const at = yield* Clock.currentTimeMillis
      return {
        at,
        cores: { busy: at, total: at * 4, count: 4 },
        memory: { used: 50, total: 100 },
        pressure: 'critical',
        contention: 0.5,
      } satisfies PressureReading
    })
    const workerId = 'wrk_' + '7'.repeat(32)
    const workerPath = repository()
    const opened: Array<string> = []
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [
        {
          workerId,
          name: 'build-box',
          providers: ['codex'],
          busy: false,
          readiness: {
            sandbox: { starts: true },
            tools: [{ name: 'git', version: '2.43.0' }],
            models: [{ providerId: 'codex', models: [{ id: 'gpt-new', name: 'GPT New' }] }],
            agents: [{ providerId: 'codex', starts: true }],
          },
        },
      ],
      enrolled: () => [{ workerId, name: 'build-box', connected: true, busy: false, providers: ['codex'], projectIds: [] }],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          opened.push(request.folderId)
          const transport = yield* fakeWorker(workerPath, () => {})
          return { path: workerPath, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        const plans = yield* Plans
        const actor = (yield* Instance).personId
        const sql = yield* SqlClient.SqlClient
        yield* busy.set(3)
        yield* running((yield* start(projectId, 'First')).taskId)
        yield* TestClock.adjust(Duration.seconds(5))
        yield* until(busy.now, (value) => value.atOnce === 1)
        const waiting = yield* start(projectId, 'Held back')
        yield* queued(waiting.taskId)
        yield* until(busy.held, (now) => now.get(waiting.taskId) === 'memory')
        const cardOf = Effect.gen(function* () {
          const cards = (yield* Effect.orDie((yield* Queries).board(projectId))).tasks
          return cards.find((one) => one.taskId === waiting.taskId)
        })
        assert.deepInclude((yield* cardOf)?.queued, { held: 'memory' })
        // A worker the workspace has none of turns it down as a start would, and it waits here as it did.
        const refused = yield* Effect.flip(plans.place(waiting.planId, 'wrk_' + '0'.repeat(32), actor))
        assert.instanceOf(refused, ApiError)
        assert.strictEqual((yield* attempt(waiting.taskId)).at(-1)?.holdReason, 'machine_busy')
        assert.strictEqual((yield* busy.held).get(waiting.taskId), 'memory')
        // Picked on its card, the worker with room takes it: it leaves this computer's line and starts there now.
        assert.isFalse(yield* plans.place(waiting.planId, workerId, actor, 1))
        yield* running(waiting.taskId)
        const [folder] = yield* sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${waiting.taskId}`
        assert.deepStrictEqual(opened, [folder?.id])
        yield* until(busy.held, (now) => !now.has(waiting.taskId))
        assert.deepStrictEqual(
          (yield* attempt(waiting.taskId)).map((row) => row.state),
          ['running'],
          'the step that waited here is the one that runs on the worker: only where it runs changed, in one write',
        )
        assert.isNull((yield* cardOf)?.queued ?? null)
        // Under way, where it runs no longer changes.
        assert.instanceOf(yield* Effect.flip(plans.place(waiting.planId, workerId, actor, 2)), ApiError)
        const placement = (planId: string) =>
          Effect.map(
            sql<{ parameters: string }>`SELECT parameters FROM task_plans WHERE id = ${planId}`,
            ([row]) => JSON.parse(row?.parameters ?? '{}') as { workerId?: string; steps: Array<{ key: string; model: string | null }> },
          )
        // The person picked the worker, then This Mac, as it counted down: the later pick started it here, and the earlier,
        // reaching the workspace after, moves nothing.
        const kept = yield* start(projectId, 'Kept here', undefined, { workspaceChosenAt: 5 })
        yield* queued(kept.taskId)
        yield* until(busy.held, (now) => now.get(kept.taskId) === 'memory')
        assert.isFalse(yield* plans.place(kept.planId, workerId, actor, 3))
        assert.isUndefined((yield* placement(kept.planId)).workerId)
        assert.strictEqual((yield* attempt(kept.taskId)).at(-1)?.holdReason, 'machine_busy')
        assert.strictEqual((yield* busy.held).get(kept.taskId), 'memory')
        // A lead held back here asks to run on the worker itself (change_part): it goes there, as the card sends it, on the
        // model it names, the one the worker offers, rather than the one it was planned on, which the worker doesn't.
        const also = yield* start(projectId, 'Also held back', undefined, { model: 'gpt-old' })
        yield* queued(also.taskId)
        yield* until(busy.held, (now) => now.get(also.taskId) === 'memory')
        const lead: ToolAccess = { role: 'lead', projectId, threadId: also.threadId, sessionId: 'none', taskId: also.taskId }
        assert.include(
          yield* callTool(lead, 'change_part', { part: 'folder', runs_on: 'build-box', why: 'Room there.' }),
          'doesn’t offer gpt-old',
        )
        assert.isUndefined((yield* placement(also.planId)).workerId)
        assert.include(
          yield* callTool(lead, 'change_part', { part: 'folder', runs_on: 'build-box', model: 'gpt-new', why: 'Room there.' }),
          'it goes to build-box now',
        )
        const moved = yield* placement(also.planId)
        assert.strictEqual(moved.workerId, workerId)
        assert.strictEqual(moved.steps.find((step) => step.key === 'implement')?.model, 'gpt-new')
        const [run] = yield* sql<{ parameters: string }>`SELECT parameters FROM runs WHERE task_id = ${also.taskId} AND state = 'running'`
        assert.strictEqual(
          (JSON.parse(run?.parameters ?? '{}') as typeof moved).steps.find((step) => step.key === 'implement')?.model,
          'gpt-new',
          'its lead opens there on the model named',
        )
        // The worker runs one task at a time and has the first: it waits for the worker now, never for this computer's memory.
        yield* until(busy.waitsForWorker, (now) => now.get(also.taskId) === workerId)
        yield* until(busy.held, (now) => !now.has(also.taskId))
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(':memory:', {}, { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: { read } } }),
            ),
          ),
        ),
      ),
    )
  })

  it.effect(
    'a step moved to a full worker after this computer’s line let it in waits for the worker, then starts there on the model named',
    () => {
      const workerId = 'wrk_' + '8'.repeat(32)
      const workers: NonNullable<RuntimeOptions['workers']> = {
        list: () => [
          {
            workerId,
            name: 'build-box',
            providers: ['codex'],
            busy: false,
            readiness: {
              sandbox: { starts: true },
              tools: [{ name: 'git', version: '2.43.0' }],
              models: [{ providerId: 'codex', models: [{ id: 'large', name: 'Large' }] }],
              agents: [{ providerId: 'codex', starts: true }],
            },
          },
        ],
        enrolled: () => [{ workerId, name: 'build-box', connected: true, busy: false, providers: ['codex'], projectIds: [] }],
        pushFrom: () => Effect.succeed('here'),
        open: (request) =>
          Effect.gen(function* () {
            const path = repository()
            const transport = yield* fakeWorker(path, () => {})
            return { path, toolPort: request.toolPort, transport, checkpoint: Effect.void }
          }),
      }
      // The waiting step's start, held once this computer's line has let it in, before it takes the room.
      let holding: { readonly taskId: string; readonly reached: Deferred.Deferred<void>; readonly go: Deferred.Deferred<void> } | undefined
      const starting = (taskId: string) => {
        const hold = holding
        if (hold?.taskId !== taskId) return Effect.void
        holding = undefined
        return Effect.andThen(Deferred.succeed(hold.reached, undefined), Deferred.await(hold.go))
      }
      return onTestClock(
        Effect.gen(function* () {
          const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
          const projectId = project.projectId as ProjectId
          const busy = yield* Busy
          const sql = yield* SqlClient.SqlClient
          yield* busy.set(1)
          yield* busy.setWorker(workerId, 1)
          yield* running((yield* start(projectId, 'First')).taskId)
          const onWorker = yield* start(projectId, 'On the worker', workerId)
          yield* running(onWorker.taskId)
          const waits = yield* start(projectId, 'Waits here', undefined, { model: 'gpt-old' })
          yield* queued(waits.taskId)
          // Room here for it now: the line lets it in, and its start is held there.
          const reached = yield* Deferred.make<void>()
          const go = yield* Deferred.make<void>()
          holding = { taskId: waits.taskId, reached, go }
          yield* busy.set(2)
          yield* Deferred.await(reached)
          // Meanwhile its lead sends it to the worker on the one model it offers there.
          const lead: ToolAccess = { role: 'lead', projectId, threadId: waits.threadId, sessionId: 'none', taskId: waits.taskId }
          assert.include(
            yield* callTool(lead, 'change_part', { part: 'folder', runs_on: 'build-box', model: 'large', why: 'Room there.' }),
            'it goes to build-box now',
          )
          yield* Deferred.succeed(go, undefined)
          // The room it was let into here isn't where it runs now, and the worker has none: it waits for the worker, never
          // taking this computer's room nor running past the worker's.
          yield* until(busy.waitsForWorker, (now) => now.get(waits.taskId) === workerId)
          assert.strictEqual((yield* attempt(waits.taskId)).at(-1)?.holdReason, 'machine_busy')
          assert.isFalse((yield* busy.now).holders.some((holder) => holder.taskId === waits.taskId))
          // The worker's task stopped, it has room: it starts there, on the model named.
          yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: onWorker.taskId })
          yield* running(waits.taskId)
          const now = yield* until(busy.now, (value) => value.holders.some((holder) => holder.taskId === waits.taskId))
          assert.strictEqual(now.holders.find((holder) => holder.taskId === waits.taskId)?.workerId, workerId)
          assert.strictEqual(now.busy, 1, 'only the first task takes this computer’s room')
          assert.deepStrictEqual(
            (yield* attempt(waits.taskId)).map((row) => row.state),
            ['running'],
          )
          const sessions = yield* sql<{ model: string | null }>`
          SELECT s.model FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.task_id = ${waits.taskId}`
          assert.deepStrictEqual(
            sessions.map((one) => one.model),
            ['large'],
          )
        }).pipe(
          Effect.provide(
            runtime(
              ':memory:',
              {},
              { workers, busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: false, starting } },
            ),
          ),
        ),
      )
    },
  )

  it.effect('starts work placed on a worker at once under this computer’s memory pressure, and holds back what runs here', () => {
    const read = Effect.gen(function* () {
      const at = yield* Clock.currentTimeMillis
      return {
        at,
        cores: { busy: at, total: at * 4, count: 4 },
        memory: { used: 50, total: 100 },
        pressure: 'critical',
        contention: 0.5,
      } satisfies PressureReading
    })
    const workerId = 'wrk_' + '5'.repeat(32)
    const workerPath = repository()
    // The worker runs one task at a time: it holds a task's folder from the session it opens for it until that session ends,
    // and refuses another while it readies one. Readying can be held (`readying`), as a slow worker's is: until it is done the
    // worker says it is free, as the real one does until it is asked.
    const opened: Array<string> = []
    let holds: string | null = null
    let preparing = false
    let readying: Deferred.Deferred<void> | undefined
    // A lead's start can be held just after it is let start on the worker, before it asks the worker for anything
    // (`claiming`): the moment two leads let start at once would both find it free.
    let claiming: { readonly taskId: string; readonly reached: Deferred.Deferred<void>; readonly go: Deferred.Deferred<void> } | undefined
    // A lead's start the busy worker turned away can be held there too, under its thread's lock, before it keeps what it was
    // asked for (`refusing`).
    let refusing: { readonly taskId: string; readonly reached: Deferred.Deferred<void>; readonly go: Deferred.Deferred<void> } | undefined
    // A finished lead's release can be held just before its session stops (`releasing`), as a race test does.
    let releasing:
      | { readonly threadId: string; readonly reached: Deferred.Deferred<void>; readonly go: Deferred.Deferred<void> }
      | undefined
    const workers: NonNullable<RuntimeOptions['workers']> = {
      // Checked already: its sandbox starts, it has git, and the lead's agent started there once.
      list: () => [
        {
          workerId,
          providers: ['codex'],
          busy: holds !== null,
          readiness: {
            sandbox: { starts: true },
            tools: [{ name: 'git', version: '2.43.0' }],
            models: [],
            agents: [{ providerId: 'codex', starts: true }],
          },
        },
      ],
      enrolled: () => [
        {
          workerId,
          name: 'build-box',
          connected: true,
          busy: holds !== null,
          ...(holds === null ? {} : { folderId: holds }),
          providers: ['codex'],
          projectIds: [],
        },
      ],
      pushFrom: () => Effect.succeed('here'),
      open: (request) =>
        Effect.gen(function* () {
          if (preparing || (holds !== null && holds !== request.folderId))
            return yield* new AgentStartFailed({ command: 'codex', reason: 'This worker is preparing another task.' })
          preparing = true
          const held = readying
          if (held !== undefined) yield* Deferred.await(held).pipe(Effect.ensuring(Effect.sync(() => void (preparing = false))))
          preparing = false
          opened.push(request.folderId)
          holds = request.folderId
          const transport = yield* fakeWorker(workerPath, () => {
            if (holds === request.folderId) holds = null
          })
          return { path: workerPath, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return onTestClock(
      Effect.gen(function* () {
        const projects = yield* Projects
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const projectId = project.projectId as ProjectId
        const busy = yield* Busy
        const sql = yield* SqlClient.SqlClient
        const folderOf = (taskId: string) =>
          Effect.map(sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${taskId}`, (rows) => rows.map((row) => row.id))
        yield* busy.set(3)
        const first = yield* start(projectId, 'First')
        yield* running(first.taskId)
        yield* TestClock.adjust(Duration.seconds(5))
        yield* until(busy.now, (value) => value.atOnce === 1)
        // Placed on the worker, its lead starts at once: this computer's one place is taken and its memory is short, but
        // neither is the worker's.
        const remote = yield* start(projectId, 'On the worker', workerId)
        yield* running(remote.taskId)
        assert.deepStrictEqual(opened, yield* folderOf(remote.taskId))
        assert.notInclude(
          (yield* attempt(remote.taskId)).map((row) => row.holdReason),
          'machine_busy',
          'it never waited for a place here',
        )
        // It takes none of this computer's places, which says it runs apart.
        yield* until(busy.places, (places) => places.onWorkers === 1)
        assert.deepInclude(yield* busy.places, { busy: 1, configured: 3, atOnce: 1, why: 'memory', onWorkers: 1 })
        // A review runs here: following its lead, it takes that lead's place only where the lead held one here. The worker
        // lead's place is no place here, which is full; the lead here hands its own on.
        const after = (taskId: string) =>
          busy.enter(taskId, (room) => Effect.succeed(room), { review: true, after: 'lead', order: 'underway' })
        assert.isFalse(yield* after(remote.taskId), 'a lead’s place on a worker is no place here for its review')
        assert.isTrue(yield* after(first.taskId), 'a lead’s place here is its review’s')
        // Work here is held back as before.
        const home = yield* start(projectId, 'Here')
        yield* queued(home.taskId)
        yield* until(busy.held, (now) => now.get(home.taskId) === 'memory')
        // Picked by name though the worker is at work on another task, the next takes it, and waits for it, not for this
        // computer: the worker runs one task at a time.
        const next = yield* start(projectId, 'Also on the worker', workerId)
        yield* queued(next.taskId)
        yield* until(busy.waitsForWorker, (now) => now.get(next.taskId) === workerId)
        assert.isFalse((yield* busy.held).has(next.taskId), 'never held back for this computer’s memory')
        const cards = (yield* Effect.orDie((yield* Queries).board(projectId))).tasks
        const card = (taskId: string) => cards.find((one) => one.taskId === taskId)?.queued
        // Its card names the worker and the task that has it; the one here says it is held back by memory.
        assert.deepInclude(card(next.taskId), { worker: 'build-box', busy: 1, atOnce: 1 })
        assert.deepStrictEqual(
          card(next.taskId)?.holders?.map((holder) => holder.title),
          ['On the worker'],
        )
        assert.isUndefined(card(next.taskId)?.held)
        assert.deepInclude(card(home.taskId), { held: 'memory' })
        assert.isUndefined(card(home.taskId)?.worker)
        assert.deepStrictEqual(
          card(home.taskId)?.holders?.map((holder) => holder.title),
          ['First'],
          'what holds the places here leaves out what runs on the worker',
        )
        // The first on the worker finishes. Its idle lead still holds the worker's folder, so the next waits on: then its
        // finished session lets the worker go, and the next starts there.
        yield* say(remote.threadId, '[lead:finish]')
        yield* until(attempt(remote.taskId), (rows) => rows.at(-1)?.state === 'succeeded')
        yield* running(next.taskId)
        assert.deepStrictEqual(opened.slice(1), yield* folderOf(next.taskId))
        assert.strictEqual(holds, opened[1] ?? null, 'the worker holds the next task’s folder now')
        assert.isFalse((yield* busy.waitsForWorker).has(next.taskId))
        assert.deepInclude(card(home.taskId), { held: 'memory' }, 'what runs here is held back still')
        // Only the same session goes, looked at under its lock: another one's id lets nothing go.
        assert.isFalse(yield* (yield* Sessions).retireIdle(next.threadId, 'another-session'))
        // Said something now, the first's lead starts again on its worker, which the next has: it waits for the worker,
        // never started into it.
        yield* say(remote.threadId, 'One more thing. [lead:finish]')
        yield* until(busy.waitsForWorker, (now) => now.get(remote.taskId) === workerId)
        // The window starts the lead as it sends, with a model the person picked: no session yet, and the worker isn't asked.
        // (The pick made after it, below, is the one that starts.)
        const sessions = yield* Sessions
        assert.strictEqual(yield* sessions.start({ threadId: remote.threadId, agentId: 'codex', model: 'large', effort: 'high' }), '')
        assert.strictEqual(opened.length, 2, 'the worker was never asked for a second session while it runs one')
        const told = Effect.map(
          sql<{ n: number }>`SELECT count(*) AS n FROM user_inputs WHERE thread_id = ${remote.threadId} AND state = 'queued'`,
          ([row]) => row?.n ?? 0,
        )
        assert.strictEqual(yield* told, 1, 'what was said waits')
        // The person picks again while a start from what was kept is on its way: it read the first pick, and waits for the
        // thread while the window's start, turned away by the busy worker, keeps the new one. The worker frees before it
        // goes on, and the new pick is what starts.
        const turnedAway = { taskId: remote.taskId, reached: yield* Deferred.make<void>(), go: yield* Deferred.make<void>() }
        refusing = turnedAway
        const picking = yield* Effect.forkChild(
          sessions.start({ threadId: remote.threadId, agentId: 'codex', model: 'small', effort: 'high' }),
        )
        yield* Deferred.await(turnedAway.reached)
        refusing = undefined
        const retrying = yield* Effect.forkChild(Effect.exit(sessions.startLast(remote.threadId)))
        yield* Effect.sleep(Duration.millis(300))
        // The next finishes and lets the worker go: the first's lead starts there again, and what was said reaches it.
        yield* say(next.threadId, '[lead:finish]')
        yield* until(
          Effect.sync(() => holds),
          (now) => now === null,
        )
        yield* Deferred.succeed(turnedAway.go, undefined)
        assert.strictEqual(yield* Fiber.join(picking), '', 'the new pick waited for the worker')
        yield* until(
          Effect.sync(() => opened.length),
          (n) => n === 3,
        )
        assert.strictEqual(opened[2], opened[0], 'the first task’s folder, back on the worker')
        yield* until(told, (n) => n === 0)
        yield* until(busy.waitsForWorker, (now) => !now.has(remote.taskId))
        // It starts with the lead the person picked as it waited, not the one before.
        const lastLead = (threadId: string) =>
          Effect.map(
            sql<{ model: string | null; effort: string | null }>`
              SELECT model, effort FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`,
            ([row]) => row,
          )
        yield* Fiber.join(retrying)
        assert.deepStrictEqual(yield* lastLead(remote.threadId), { model: 'small', effort: 'high' }, 'the pick made last')
        assert.isEmpty(yield* sql`SELECT 1 FROM settings WHERE key LIKE 'lead.waits:%'`, 'taken up, nothing is kept')
        const live = (threadId: string) =>
          until(sessions.running(threadId), (one) => Option.isSome(one) && !one.value.turnRunning).pipe(
            Effect.map((one) => Option.getOrThrow(one).sessionId),
          )

        // Let go while something is said to it: held just before its session stops, the first's lead is told something.
        // What was said reaches the lead it starts again, once.
        const reached = yield* Deferred.make<void>()
        const go = yield* Deferred.make<void>()
        releasing = { threadId: remote.threadId, reached, go }
        const letting = yield* Effect.forkChild(sessions.retireIdle(remote.threadId, yield* live(remote.threadId)))
        yield* Deferred.await(reached)
        const said = 'Said as it goes. [lead:finish]'
        yield* say(remote.threadId, said)
        yield* Deferred.succeed(go, undefined)
        assert.isTrue(yield* Fiber.join(letting), 'past its last look, it goes')
        releasing = undefined
        const deliveries = Effect.map(
          sql<{ n: number }>`
            SELECT count(*) AS n FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
            JOIN user_inputs u ON u.id = di.user_input_id
            WHERE u.thread_id = ${remote.threadId} AND u.body = ${said} AND d.delivered_at IS NOT NULL`,
          ([row]) => row?.n ?? 0,
        )
        yield* until(deliveries, (n) => n === 1)
        yield* until(told, (n) => n === 0)
        assert.strictEqual(opened.length, 4, 'it started again on its worker')
        yield* live(remote.threadId)
        assert.strictEqual(yield* deliveries, 1, 'once, never to the session let go as well')

        // Two finished tasks' leads start at once on the worker as it frees: one is let start there, and the other waits for
        // it in Up next rather than being sent to it too, both before either has asked it for anything, or while it readies
        // the first.
        assert.isTrue(yield* sessions.retireIdle(remote.threadId, yield* live(remote.threadId)))
        yield* until(
          Effect.sync(() => holds),
          (now) => now === null,
        )
        const claimedNow = { taskId: remote.taskId, reached: yield* Deferred.make<void>(), go: yield* Deferred.make<void>() }
        claiming = claimedNow
        const starting = yield* Effect.forkChild(sessions.start({ threadId: remote.threadId, agentId: 'codex' }))
        yield* Deferred.await(claimedNow.reached)
        claiming = undefined
        assert.deepStrictEqual(
          yield* sessions.start({ threadId: next.threadId, agentId: 'codex' }).pipe(Effect.timeoutOption(Duration.seconds(10))),
          Option.some(''),
          'the second waits',
        )
        const ready = yield* Deferred.make<void>()
        readying = ready
        yield* Deferred.succeed(claimedNow.go, undefined)
        yield* until(
          Effect.sync(() => preparing),
          (now) => now,
        )
        assert.deepStrictEqual(
          yield* sessions.start({ threadId: next.threadId, agentId: 'codex' }).pipe(Effect.timeoutOption(Duration.seconds(10))),
          Option.some(''),
          'and waits as it readies',
        )
        yield* until(busy.waitsForWorker, (now) => now.get(next.taskId) === workerId)
        readying = undefined
        yield* Deferred.succeed(ready, undefined)
        assert.notStrictEqual(yield* Fiber.join(starting), '')
        assert.strictEqual(opened.length, 5)
        assert.strictEqual(opened[4], opened[0], 'the first’s lead has the worker')
        // The first's finished lead is let go for the one that waits, which starts there then.
        yield* until(
          Effect.sync(() => opened.length),
          (n) => n === 6,
        )
        assert.strictEqual(opened[5], opened[1], 'the second’s lead, on the worker once it is free')
        yield* until(busy.waitsForWorker, (now) => !now.has(next.taskId))
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(
                ':memory:',
                {},
                {
                  busy: {
                    machine: { cores: 8, memory: 16 * 2 ** 30 },
                    quick: 0,
                    pressure: { read },
                    gated: (taskId, admitted) => {
                      const hold = admitted ? claiming : refusing
                      return hold?.taskId === taskId
                        ? Effect.andThen(Deferred.succeed(hold.reached, undefined), Deferred.await(hold.go))
                        : Effect.void
                    },
                  },
                  workers,
                  idle: {
                    beforeCoordinatorStop: (threadId) =>
                      releasing?.threadId === threadId
                        ? Effect.andThen(Deferred.succeed(releasing.reached, undefined), Deferred.await(releasing.go))
                        : Effect.void,
                  },
                },
              ),
            ),
          ),
        ),
      ),
    )
  })

  for (const recover of ['healthy', 'unavailable'] as const) {
    it.effect(`keeps running work, direct actions and stop intact, then wakes queued work when pressure becomes ${recover}`, () => {
      let level: 'critical' | 'normal' | 'unavailable' = 'critical'
      let reads = 0
      const read = Effect.gen(function* () {
        const at = yield* Clock.currentTimeMillis
        reads++
        if (level === 'unavailable') return yield* Effect.fail(new Error('pressure sensor unavailable'))
        return {
          at,
          cores: { busy: at, total: at * 4, count: 4 },
          memory: { used: 50, total: 100 },
          pressure: level,
          contention: 0.5,
        } satisfies PressureReading
      })
      const tick = Effect.gen(function* () {
        const before = reads
        yield* TestClock.adjust(Duration.seconds(5))
        yield* until(
          Effect.sync(() => reads),
          (count) => count > before,
        )
      })
      return onTestClock(
        Effect.gen(function* () {
          const projects = yield* Projects
          const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
          const busy = yield* Busy
          yield* busy.set(5)
          const first = yield* start(project.projectId as ProjectId, 'First')
          yield* running(first.taskId)
          yield* tick
          yield* until(busy.now, (value) => value.atOnce === 1)
          assert.strictEqual((yield* busy.now).configured, 5)
          assert.strictEqual((yield* busy.atOnce).own, 5, 'pressure leaves the saved limit intact')
          // The window hears how many may work for now, and why.
          assert.deepInclude(yield* busy.places, { busy: 1, configured: 5, atOnce: 1, why: 'memory' })
          const second = yield* start(project.projectId as ProjectId, 'Second')
          const cancelled = yield* start(project.projectId as ProjectId, 'Cancelled')
          yield* queued(second.taskId)
          yield* queued(cancelled.taskId)
          let direct = false
          assert.isTrue(
            yield* busy.turn(
              { taskId: first.taskId, threadId: first.threadId, sessionId: 'direct-action', review: false, byPerson: true },
              (begun) =>
                Effect.andThen(
                  Effect.sync(() => {
                    direct = true
                  }),
                  begun,
                ),
            ),
          )
          assert.isTrue(direct)
          yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: cancelled.taskId })
          level = recover === 'healthy' ? 'normal' : 'unavailable'
          if (recover === 'healthy') for (let n = 0; n < 7; n++) yield* tick
          else yield* tick
          yield* running(second.taskId)
          assert.strictEqual((yield* busy.now).atOnce, recover === 'healthy' ? 2 : 5)
          assert.strictEqual((yield* busy.places).why, recover === 'healthy' ? 'memory' : null, 'memory until every place is back')
          const sql = yield* SqlClient.SqlClient
          const sessions = yield* sql`SELECT id FROM provider_sessions WHERE thread_id=${cancelled.threadId}`
          assert.strictEqual(sessions.length, 0, 'cancelled work never starts when capacity returns')
          assert.strictEqual((yield* attempt(first.taskId)).at(-1)?.state, 'running', 'pressure never kills the current build')
        }).pipe(
          Effect.provide(runtime(':memory:', {}, { busy: { machine: { cores: 8, memory: 16 * 2 ** 30 }, quick: 0, pressure: { read } } })),
        ),
      )
    })
  }
})
