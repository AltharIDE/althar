import type { ProjectWorker } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { type WorkerExecutionPlatform, WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { rewritePlacement } from '../../../src/workspace/workers/taskPlaces'
import { notices, runtime, tick, turns, until } from '../../support/support'
import { withOrigin } from '../../support/workerPushes'

/*
 * A task under way moving between the home and its workers (workspace/workers/taskPlaces.ts): one move of it at a time,
 * whoever asks; its lead held between turns while it moves, so what the person says meanwhile goes where it is after; a
 * move that waits for its lead's turn written once; where it is chosen to run following where it runs; and the work on
 * a connected worker, which goes up from there before the task moves, never left behind, whatever was said of its last turn.
 */

const RUNNER_1 = `wrk_${'5'.repeat(32)}`
const RUNNER_2 = `wrk_${'6'.repeat(32)}`
const NAMES: Readonly<Record<string, string>> = { [RUNNER_1]: 'runner-1', [RUNNER_2]: 'runner-2' }

const workerOf = (workerId: string): ProjectWorker => ({
  workerId,
  name: NAMES[workerId] ?? workerId,
  providers: ['codex'],
  signedIn: ['codex'],
  busy: false,
  capacity: { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 80_000 },
  readiness: {
    sandbox: { starts: true },
    tools: [{ name: 'git', version: '2.43.0' }],
    models: [],
    agents: [{ providerId: 'codex', starts: true }],
  },
})

/**
 * The home's two workers, as a move reaches them: what each move asked of them, in order, by the worker's name; which are
 * connected now; what the next push of the task's branch from there does, going unless a test says; and what the next
 * close of its folder there says, nothing stopped unless a test says.
 */
const fleet = () => {
  const asked: Array<string> = []
  const connected = new Set([RUNNER_1, RUNNER_2])
  const pushes: Array<Effect.Effect<'here', WorkerPushFailed>> = []
  const closes: Array<{ readonly stopped: number; readonly again?: boolean }> = []
  const named = (workerId: string | null) => (workerId === null ? 'home' : (NAMES[workerId] ?? workerId))
  const workers: WorkerExecutionPlatform = {
    open: () => Effect.die('No lead opens on a worker in these tests.'),
    list: () => [RUNNER_1, RUNNER_2].filter((one) => connected.has(one)).map(workerOf),
    pushFrom: (input) =>
      Effect.suspend(() => {
        asked.push(`push ${named(input.workerId)}`)
        return pushes.shift() ?? Effect.succeed('here' as const)
      }),
    closeFolder: (input) =>
      Effect.sync(() => {
        asked.push(`close ${named(input.workerId)}${input.fromLastCheckpoint === true ? ' from its last push' : ''}`)
        return closes.shift() ?? { stopped: 0 }
      }),
    bar: (input) => void asked.push(`bar ${named(input.workerId)}`),
    unbar: (input) => void asked.push(`unbar ${named(input.workerId)}`),
    placed: (input) => void asked.push(`placed ${named(input.workerId)}`),
  }
  /** The next push waits until the test lets it go, and says once it is under way. */
  const holdPush = Effect.gen(function* () {
    const reached = yield* Deferred.make<void>()
    const go = yield* Deferred.make<void>()
    pushes.push(Effect.andThen(Deferred.succeed(reached, undefined), Deferred.await(go)).pipe(Effect.as('here' as const)))
    return { reached: Deferred.await(reached), go: Deferred.succeed(go, undefined) }
  })
  /** The next push fails, as the worker says why. */
  const failPush = (why: WorkerPushFailed['why'], said: string) => pushes.push(Effect.fail(new WorkerPushFailed({ why, said })))
  /** The next push goes, as any does unless a test says: for one after it to fail. */
  const passPush = () => pushes.push(Effect.succeed('here' as const))
  return { workers, asked, connected, holdPush, failPush, passPush, closes }
}

/** A task its lead (Codex) is at work on, as `description` says, on the home; its first turn begun. */
const underWay = (description: string) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const projects = yield* Projects
    const plans = yield* Plans
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: withOrigin().working })
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title: 'Wander' }),
      projectId: project.projectId,
      title: 'Wander',
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: null,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    yield* until(turns(created.threadId), (all) => all.length > 0)
    return { taskId: created.taskId, threadId: created.threadId, planId }
  })

/** Its lead's turn over, and nothing more running in its thread. */
const between = (threadId: string) =>
  until(
    Effect.flatMap(Sessions, (sessions) => sessions.busy(threadId)),
    (busy) => !busy,
  )

/** Where its plan places it now, as a move rewrites it: on a worker, chosen to run where, and a move that waits. */
const placeOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ parameters: string }>`SELECT parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'`
    const parameters = JSON.parse(plan?.parameters ?? '{}') as { workerId?: string; runsOn?: string; movingTo?: { to: string } }
    return { workerId: parameters.workerId, runsOn: parameters.runsOn, movingTo: parameters.movingTo?.to }
  })

/** As the person put it there before: its plan and run say it runs on that worker, chosen there. */
const placedOn = (taskId: string, workerId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* sql.withTransaction(rewritePlacement(taskId, (now) => ({ ...now, workerId, runsOn: workerId }), instance.personId))
  })

/** How many times its plan and run were rewritten: each a revision, and a fact said of it. */
const rewrites = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ count: number }>`
      SELECT count(*) AS count FROM record_events WHERE type IN ('task_plan.changed', 'run.plan_changed')
        AND aggregate_id IN (SELECT id FROM task_plans WHERE task_id = ${taskId} UNION ALL SELECT id FROM runs WHERE task_id = ${taskId})`
    return row?.count ?? 0
  })

const move = (taskId: string, to: string, more: { readonly fromLastTurn?: boolean } = {}) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    return yield* runs.place({ envelope: yield* Runtime.envelope('task.place', { taskId, to }), taskId, to, ...more })
  })

const refusal = (taskId: string, to: string, more: { readonly fromLastTurn?: boolean } = {}) =>
  Effect.map(Effect.flip(move(taskId, to, more)), (error) => (error as { message: string }).message)

describe('a task moving between the home and its workers', () => {
  it.live('refuses Local for a task on a worker, whose work is there: it comes to the home first', () => {
    const { workers, asked } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      const runs = yield* Runs
      const envelope = yield* Runtime.envelope('task.move', { taskId: task.taskId, to: 'checkout' })
      const refused = yield* Effect.flip(runs.move({ envelope, taskId: task.taskId, to: 'checkout' }))
      assert.include((refused as { message: string }).message, 'This task runs on runner-1. Move it to')
      assert.include((refused as { message: string }).message, 'first, then to Local.')
      // Nothing of it moved: it still runs there, its folder untouched.
      assert.deepStrictEqual(asked, [])
      assert.strictEqual((yield* placeOf(task.taskId)).workerId, RUNNER_1)
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('keeps a task on a connected worker whose work couldn’t go up, even asked to move from its last turn', () => {
    const { workers, asked, connected, failPush } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      // Connected, but the host refuses its push: its folder there is the task's newest work.
      const stays = 'runner-1 has work that hasn’t come home yet, so the task stays there with it'
      failPush('refused', '! [rejected] HEAD -> althar/wander (fetch first)')
      assert.strictEqual(
        yield* refusal(task.taskId, 'home', { fromLastTurn: true }),
        `${stays}: runner-1 couldn’t send the task’s work here. ! [rejected] HEAD -> althar/wander (fetch first).`,
      )
      // Its folder there is never closed, so the worker keeps it, and it may open there again.
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1', 'unbar runner-1'])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_1, runsOn: RUNNER_1, movingTo: undefined })
      // Asked again without it, the same, as where it isn't signed in to the host there.
      failPush('sign_in', 'fatal: Authentication failed')
      assert.include(yield* refusal(task.taskId, 'home'), stays)
      assert.notInclude(asked.join('\n'), 'close')
      // Not connected, it can't push at all: only then does its branch as it was last pushed do, as the person said.
      connected.delete(RUNNER_1)
      asked.length = 0
      failPush('away', 'runner-1 isn’t connected, so it can’t send the task’s work here now.')
      assert.include(yield* refusal(task.taskId, 'home'), 'couldn’t bring its work home just now, so it stays there.')
      failPush('away', 'runner-1 isn’t connected, so it can’t send the task’s work here now.')
      const moved = yield* move(task.taskId, 'home', { fromLastTurn: true })
      assert.strictEqual(moved.kind, 'placed')
      assert.include(asked, 'close runner-1 from its last push')
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('never closes a connected worker’s folder from its last push, though asked, once its push went', () => {
    const { workers, asked } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      // Its push goes; its folder then closes with all of its work up, or not at all.
      assert.strictEqual((yield* move(task.taskId, 'home', { fromLastTurn: true })).kind, 'placed')
      assert.include(asked, 'push runner-1')
      assert.include(asked, 'close runner-1')
      assert.notInclude(asked, 'close runner-1 from its last push')
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('moves a task off a worker where something ran in its folder the first time: what ran stops, and its work goes up again', () => {
    const { workers, asked, closes, failPush, passPush } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      // A command ran in its folder as its work went up: the close stops it, and asks for its work once more.
      closes.push({ stopped: 1, again: true })
      assert.strictEqual((yield* move(task.taskId, 'home')).kind, 'placed')
      assert.deepStrictEqual(asked, [
        'bar runner-1',
        'push runner-1',
        'close runner-1',
        'push runner-1',
        'close runner-1',
        'placed home',
        'unbar runner-1',
      ])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.isTrue(
        (yield* notices(task.threadId)).some(
          (notice) =>
            notice['title'] ===
            'Moved to this home: its lead carries on there. What it ran on runner-1 stopped with the move: run it again where it is now.',
        ),
      )
      // Where that second push can't go, the task stays there with its work, its folder not closed.
      yield* placedOn(task.taskId, RUNNER_1)
      asked.length = 0
      closes.push({ stopped: 1, again: true })
      passPush()
      failPush('refused', '! [rejected] HEAD -> althar/wander (fetch first)')
      assert.include(yield* refusal(task.taskId, 'home'), 'runner-1 has work that hasn’t come home yet, so the task stays there with it')
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1', 'close runner-1', 'push runner-1', 'unbar runner-1'])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_1, runsOn: RUNNER_1, movingTo: undefined })
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('holds what the person says while the task moves, and takes it up where the task is once it has', () => {
    const { workers, asked, holdPush } = fleet()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      const [before] = yield* turns(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      const push = yield* holdPush
      const moving = yield* Effect.forkChild(move(task.taskId, 'home'))
      yield* push.reached
      // Barred there before its work goes up: nothing opens its folder there again while it moves.
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1'])
      // Its lead is held between turns meanwhile: a message waits, as the window shows it as it sends.
      assert.strictEqual(yield* sessions.placement(task.threadId), 'queued')
      const body = 'Where are you now? [lead:finish]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* push.go
      assert.strictEqual((yield* Fiber.join(moving)).kind, 'placed')
      // Taken up once the move is over, by its lead started afresh where the task is now: not by the session it had there.
      const sql = yield* SqlClient.SqlClient
      const [taken] = yield* until(
        sql<{ providerSessionId: string; state: string }>`
          SELECT d.provider_session_id, d.state FROM turn_deliveries d JOIN turn_delivery_inputs i ON i.delivery_id = d.id
          JOIN user_inputs u ON u.id = i.user_input_id WHERE u.body = ${body}`,
        (rows) => rows.some((row) => row.state !== 'pending' && row.state !== 'delivered'),
      )
      assert.notStrictEqual(taken?.providerSessionId, before?.providerSessionId)
      assert.isTrue((yield* notices(task.threadId)).some((notice) => notice['title'] === 'Moved to this home: its lead carries on there.'))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('moves a task one move at a time: one asked meanwhile goes once the first is over, from where it left it', () => {
    const { workers, asked, holdPush } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      const push = yield* holdPush
      const home = yield* Effect.forkChild(move(task.taskId, 'home'))
      yield* push.reached
      // Nothing more reaches the worker while the first is under way.
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1'])
      // The person's own, asked meanwhile, goes once the first is over, from where that left it: the home.
      const elsewhere = yield* Effect.forkChild(move(task.taskId, RUNNER_2))
      yield* push.go
      assert.strictEqual((yield* Fiber.join(home)).kind, 'placed')
      assert.strictEqual((yield* Fiber.join(elsewhere)).kind, 'placed')
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1', 'close runner-1', 'placed home', 'unbar runner-1', 'placed runner-2'])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_2, runsOn: RUNNER_2, movingTo: undefined })
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('writes a move that waits for its lead’s turn once, however often it is asked again or looked at', () => {
    const { workers, asked } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:wait]')
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.running(task.threadId)),
        (lead) => Option.isSome(lead) && lead.value.turnRunning,
      )
      const before = yield* rewrites(task.taskId)
      const waits = { kind: 'waits' as const, why: 'Moves to runner-1 once its lead’s turn ends.' }
      assert.deepStrictEqual(yield* move(task.taskId, RUNNER_1), waits)
      // Its plan and its run, each once.
      const written = yield* rewrites(task.taskId)
      assert.strictEqual(written, before + 2)
      // Asked again by the person, and tried again as the checkouts are looked at while the turn goes on: nothing new.
      assert.deepStrictEqual(yield* move(task.taskId, RUNNER_1), waits)
      yield* tick('Runs.checkouts')
      yield* tick('Runs.checkouts')
      assert.strictEqual(yield* rewrites(task.taskId), written)
      assert.strictEqual((yield* placeOf(task.taskId)).movingTo, RUNNER_1)
      // Elsewhere is another move: written, once.
      assert.deepStrictEqual(yield* move(task.taskId, RUNNER_2), {
        kind: 'waits' as const,
        why: 'Moves to runner-2 once its lead’s turn ends.',
      })
      yield* tick('Runs.checkouts')
      assert.strictEqual(yield* rewrites(task.taskId), written + 2)
      assert.deepStrictEqual(asked, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('chooses where the task runs as it moves, so held and started again it starts where it went', () => {
    const { workers } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      assert.strictEqual((yield* move(task.taskId, 'home')).kind, 'placed')
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.strictEqual((yield* move(task.taskId, RUNNER_2)).kind, 'placed')
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_2, runsOn: RUNNER_2, movingTo: undefined })
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })
})
