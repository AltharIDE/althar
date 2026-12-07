import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'

import type { ActorId, ProjectId } from '@althar/domain'
import { fakeAgentMain } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { Busy } from '../../../src/workflow/busy/busy'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import type { BusyOptions, RuntimeOptions } from '../../../src/store/instance/config'
import type { WorkerExecution } from '../../../src/store/plans/workerExecution'
import type { PressureReading } from '../../../src/kit/machine/resourcePressure'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { callTool, repository, runtime, until } from '../../support/support'

/*
 * What a place is given by when no agent is at work on this computer (DEV-323, DEV-326, workflow/busy/busy.ts): the first
 * task in Up next starts, though what another task's agents left running still works and this computer's memory lets
 * fewer agents work than the number. What was left running counts beside an agent at work, and while memory lowers the
 * number it never takes the last place, which is an agent's. The place it kept is lent: its task's next work waits for
 * the next to free.
 */

const GB = 1024 ** 3

/** This computer's memory as a Mac's free pages alone would read it: all but full, with no pressure level said. */
const full: Effect.Effect<PressureReading> = Effect.map(Clock.currentTimeMillis, (at) => ({
  at,
  cores: { busy: at, total: at * 4, count: 4 },
  memory: { used: 99, total: 100 },
  pressure: null,
  contention: 0.5,
}))

/**
 * A machine that runs `n` at once by default, whose agents' left-running processes burn CPU (read every 50 ms), and whose
 * memory, where `strained`, reads all but full.
 */
const machine = (n: number, strained = false, workers?: RuntimeOptions['workers']) => {
  const cpu = { total: 0 }
  const cpuOf: NonNullable<BusyOptions['cpuOf']> = (agents) =>
    Effect.sync(() => {
      cpu.total += 1_000
      return new Map(agents.map((agent) => [agent.threadId, new Map([[1, cpu.total]])]))
    })
  return Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        {
          busy: {
            machine: { cores: Math.ceil(n * 2.5), memory: (4 + 3 * n) * GB },
            quick: 0,
            cpuOf,
            sample: Duration.millis(50),
            quiet: Duration.millis(1_000),
            pressure: strained ? { read: full, every: Duration.millis(50) } : false,
          },
          ...(workers === undefined ? {} : { workers }),
        },
      ),
    ),
  )
}

const opened = Effect.gen(function* () {
  const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return project.projectId as ProjectId
})

const person = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [row] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
  return (row?.id ?? '') as ActorId
})

/**
 * A task whose plan, its lead Codex with no review, the person starts now, on the home's worker where one is named: whether
 * its lead is on it, or it waits.
 */
const started = (projectId: ProjectId, title: string, description: string, workerId?: string) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description,
      draft: true,
    })
    const actor = yield* person
    const planId = yield* plans.propose({
      projectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: actor,
      end: null,
      held: true,
    })
    return { ...created, outcome: yield* plans.start(planId, actor, workerId) }
  })

/** A task under way whose lead's turn is over, a test run it left in the background still working: its task keeps a place by it. */
const leftRunning = (projectId: ProjectId, title: string) =>
  Effect.gen(function* () {
    const task = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description: 'Background work.',
      draft: true,
    })
    const sessions = yield* Sessions
    yield* sessions.start({ threadId: task.threadId, agentId: 'claude-code' })
    const body = 'Serve it. [lead:serve]'
    yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
      threadId: task.threadId,
      body,
      disposition: 'interrupt_and_continue',
    })
    yield* until(
      Effect.map(sessions.running(task.threadId), (live) => (Option.isSome(live) && !live.value.turnRunning ? live.value.background : [])),
      (left) => left.length === 1,
    )
    // Counted as it works: what holds its place now is only what it left running.
    yield* until(
      Effect.flatMap(Busy, (busy) => busy.now),
      (now) => now.holders.some((holder) => holder.taskId === task.taskId && holder.kept),
    )
    return task
  })

/** The task's step attempts, oldest first. */
const attempts = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; holdReason: string | null }>`
      SELECT a.state, a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
      WHERE r.task_id = ${taskId} ORDER BY a.admitted_at, a.rowid`
  })

const working = (taskId: string) => until(attempts(taskId), (rows) => rows.at(-1)?.state === 'running')
const waiting = (taskId: string) =>
  until(attempts(taskId), (rows) => rows.at(-1)?.state === 'held' && rows.at(-1)?.holdReason === 'machine_busy')

/** The project's coordinator, as it calls Althar's tools. */
const coordinatorOf = (projectId: ProjectId) =>
  Effect.map(
    Effect.flatMap(Coordinator, (coordinator) => coordinator.thread(projectId)),
    (threadId): ToolAccess => ({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }),
  )

/** Althar tells the thread's agent something, quietly, as it does a check that failed: a task's work under way, not the person's. */
const tell = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const envelope = yield* Runtime.envelope('thread.send', { threadId, body }, undefined, (yield* Instance).systemId)
    yield* (yield* Sessions).send({ envelope, threadId, body, disposition: 'after_current', quiet: true })
  })

/** The turns asked of a thread's agent, oldest first. */
const turnsOn = (threadId: string) =>
  Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`)

/** Since when a turn on the thread waits for a place; null where none waits. */
const waitsOn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ since: string | null }>`SELECT waits_for_place AS since FROM threads WHERE id = ${threadId}`
    return row?.since ?? null
  })

/** What the task's card says it waits for. */
const queuedOf = (projectId: ProjectId, taskId: string) =>
  Effect.gen(function* () {
    const board = yield* Effect.orDie((yield* Queries).board(projectId))
    return board.tasks.find((task) => task.taskId === taskId)?.queued ?? null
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

describe('the first task in Up next, with no agent at work on this computer', () => {
  it.live('starts, though the only place is kept by a test run another task left working (DEV-326)', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      const busy = yield* Busy
      const first = yield* leftRunning(projectId, 'First')
      assert.deepInclude(yield* busy.now, { busy: 1, atOnce: 1 })
      // Nothing at work, the number one: it has the place all the same.
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      assert.strictEqual(second.outcome, 'running')
      yield* working(second.taskId)
      // With an agent at work, what was left running counts beside it again: the next waits, and says who holds the places.
      const third = yield* started(projectId, 'Third', 'Do it. [lead:finish]')
      assert.strictEqual(third.outcome, 'waiting')
      yield* waiting(third.taskId)
      const queued = yield* until(queuedOf(projectId, third.taskId), (now) => (now?.holders?.length ?? 0) === 2)
      assert.sameDeepMembers(
        (queued?.holders ?? []).map((holder) => [holder.title, holder.kept]),
        [
          ['First', true],
          ['Second', false],
        ],
      )
      assert.isTrue(first.threadId !== '')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('lends the place what was left running kept: its task’s next work waits for the next to free, never beside it (DEV-323)', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      const busy = yield* Busy
      const first = yield* leftRunning(projectId, 'First')
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      assert.strictEqual(second.outcome, 'running')
      yield* working(second.taskId)
      // Althar tells the first's lead something: its place went to the second, so it waits as work under way, not a second
      // agent at work at a number of one.
      const turns = (yield* turnsOn(first.threadId)).length
      yield* tell(first.threadId, 'The checks failed.')
      yield* until(waitsOn(first.threadId), (since) => since !== null)
      assert.lengthOf(yield* turnsOn(first.threadId), turns)
      assert.deepStrictEqual(
        (yield* busy.now).holders.filter((holder) => !holder.kept).map((holder) => holder.taskId),
        [second.taskId],
      )
      // Up next has it first, ahead of new work: the place the second frees is its.
      const third = yield* started(projectId, 'Third', 'Do it. [lead:finish]')
      assert.strictEqual(third.outcome, 'waiting')
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
      yield* until(turnsOn(first.threadId), (rows) => rows.length === turns + 1)
      yield* until(waitsOn(first.threadId), (since) => since === null)
      assert.notStrictEqual((yield* attempts(third.taskId)).at(-1)?.state, 'running')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('starts under memory pressure, which neither it nor what was left running is held back by (DEV-323, DEV-326)', () =>
    Effect.gen(function* () {
      const projectId = yield* opened
      const busy = yield* Busy
      yield* busy.set(3)
      yield* leftRunning(projectId, 'First')
      yield* until(busy.places, (places) => places.atOnce === 1 && places.why === 'memory')
      // Its lead set up and ready, nothing at work: memory lowered the number to one, and what was left running may not take it.
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      assert.strictEqual(second.outcome, 'running')
      yield* working(second.taskId)
      assert.isFalse((yield* busy.held).has(second.taskId))
      // An agent at work has the one place memory leaves: the next is held back until memory frees up, saying who holds it.
      const third = yield* started(projectId, 'Third', 'Do it. [lead:finish]')
      yield* waiting(third.taskId)
      yield* until(busy.held, (held) => held.get(third.taskId) === 'memory')
      const queued = yield* until(queuedOf(projectId, third.taskId), (now) => now?.held === 'memory')
      assert.includeMembers(
        (queued?.holders ?? []).map((holder) => holder.title),
        ['Second'],
      )
      // The coordinator reads the same: where it stands, what holds it back, and what holds each place.
      const read = yield* callTool(yield* coordinatorOf(projectId), 'read_task', { task: 'third' })
      assert.include(
        read,
        "It is first in Up next, held back until memory frees up: this computer lets 1 of the person's 3 at a time for now. ",
      )
      assert.match(read, /second's lead is (in a turn|starting) and first keeps a place only by what it left running \(.+\)\./)
      assert.include(read, 'It starts as that frees up; start_anyway starts it now.')
    }).pipe(Effect.provide(machine(4, true))),
  )

  it.live('starts a task placed on an idle worker at once, its folder set up, whatever holds this computer’s places (DEV-323)', () => {
    const workerId = 'wrk_' + '4'.repeat(32)
    const workerPath = repository()
    const readied: Array<string> = []
    const workers: NonNullable<RuntimeOptions['workers']> = {
      list: () => [
        {
          workerId,
          name: 'dev-vm',
          providers: ['codex'],
          busy: false,
          readiness: {
            sandbox: { starts: true },
            tools: [{ name: 'git', version: '2.43.0' }],
            models: [],
            agents: [{ providerId: 'codex', starts: true }],
          },
        },
      ],
      enrolled: () => [{ workerId, name: 'dev-vm', connected: true, busy: false, sideBySide: true, providers: ['codex'], projectIds: [] }],
      open: (request) =>
        Effect.gen(function* () {
          readied.push(request.workspaceId)
          const transport = yield* fakeWorker(workerPath)
          return { path: workerPath, toolPort: request.toolPort, transport, checkpoint: Effect.void }
        }),
    }
    return Effect.gen(function* () {
      const projectId = yield* opened
      const busy = yield* Busy
      yield* busy.set(2)
      yield* leftRunning(projectId, 'First')
      yield* until(busy.places, (places) => places.atOnce === 1 && places.why === 'memory')
      const placed = yield* started(projectId, 'On dev-vm', 'Work on it. [lead:wait]', workerId)
      assert.strictEqual(placed.outcome, 'running')
      yield* working(placed.taskId)
      yield* until(
        Effect.sync(() => readied.length),
        (n) => n === 1,
      )
      assert.isFalse((yield* busy.waitsForWorker).has(placed.taskId))
      assert.isNull(yield* queuedOf(projectId, placed.taskId))
    }).pipe(Effect.provide(machine(1, true, workers)))
  })
})
