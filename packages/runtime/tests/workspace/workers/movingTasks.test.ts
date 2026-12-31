import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import type { ApiError, ProjectWorker } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { waitFor } from '@althar/testing'
import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import type { AgentWorkerPool, WorkerManagedProcess } from '@althar/worker-protocol/agent-runs'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Exit, Fiber, Option, Scope } from 'effect'
import { SqlClient } from 'effect/sql'

import { workerExecution } from '../../../src/api/workerWorkspace/execution'
import { Instance } from '../../../src/store/instance/instance'
import { type WorkerExecutionPlatform, WorkerPushFailed } from '../../../src/store/plans/workerExecution'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Runs } from '../../../src/workflow/runs/runs'
import { Busy } from '../../../src/workflow/busy/busy'
import { withLoads } from '../../../src/workspace/workers/workspaceWorkers'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { placesWaiting, rewritePlacement } from '../../../src/workspace/workers/taskPlaces'
import { ownedOf } from '../../../src/workspace/workers/workerFolders'
import { tasksOnWorker } from '../../../src/workspace/workers/workerTasks'
import { removeWorker } from '../../../src/workflow/runs/workerRemoval'
import { notices, runtime, tick, turns, until } from '../../support/support'
import { checkoutThere, withOrigin } from '../../support/workerPushes'

/*
 * A task under way moving between the workspace and its workers (workspace/workers/taskPlaces.ts): one move of it at a time,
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
 * The workspace's two workers, as a move reaches them: what each move asked of them, in order, by the worker's name; which are
 * connected now; what the next push of the task's branch from there does, going unless a test says; and what the next
 * close of its folder there says, nothing stopped unless a test says.
 */
const fleet = () => {
  const asked: Array<string> = []
  const connected = new Set([RUNNER_1, RUNNER_2])
  const pushes: Array<Effect.Effect<'here', WorkerPushFailed>> = []
  const closes: Array<{ readonly stopped: number; readonly again?: boolean }> = []
  const named = (workerId: string | null) => (workerId === null ? 'workspace' : (NAMES[workerId] ?? workerId))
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

/**
 * runner-1 as it really has a task's folder: a git checkout there of the task's branch (`there`), where each command runs
 * as a process of its own, until it ends or the workspace stops it, the script that sends the task's work back among them. The
 * workspace reaches it as it does any worker that starts agents beside its run's own (api/workerWorkspace's execution), so whether a
 * move's push took all of the work is the workspace's own count of what runs there, not a test's word. Once the first send
 * has gone (`afterFirstSend`), what the test says happens there, before the workspace hears it ended.
 */
const workerThere = () => {
  const asked = { opened: 0, stopped: 0, sends: 0 }
  let projectId = ''
  let there = ''
  let afterFirstSend: () => Promise<void> = async () => undefined
  const exitOf = (outcome: AgentRunOutcome): AgentRunExit => ({
    $typeName: 'althar.worker.v1.AgentRunExit',
    problem: '',
    workerBusy: false,
    runId: `war_${'7'.repeat(32)}`,
    outcome,
  })
  /** A command run there, its output said as it comes, ended by the workspace's stop or by itself. */
  const run = (
    directory: string,
    command: string,
    output: (bytes: Uint8Array) => void,
    then: () => Promise<void> = async () => undefined,
  ): WorkerManagedProcess => {
    const child = spawn('sh', ['-c', command], { cwd: join(there, directory), detached: true, stdio: ['ignore', 'pipe', 'pipe'] })
    child.stdout.on('data', (bytes: Buffer) => output(bytes))
    child.stderr.on('data', (bytes: Buffer) => output(bytes))
    let stopped = false
    const exit = new Promise<AgentManagedExit>((resolve) =>
      child.on('close', (code) => {
        const ended: AgentManagedExit = {
          $typeName: 'althar.worker.v1.AgentManagedExit',
          ...(stopped ? { outcome: AgentRunOutcome.STOPPED } : { outcome: AgentRunOutcome.EXITED, exitCode: code ?? 1 }),
        }
        void (stopped ? Promise.resolve() : then()).then(() => resolve(ended))
      }),
    )
    return {
      exit,
      stop: async () => {
        stopped = true
        if (child.exitCode === null && child.pid !== undefined) process.kill(-child.pid, 'SIGTERM')
        await exit
      },
    }
  }
  const pool: AgentWorkerPool = {
    connect: () => assert.fail('No transport fixture needed'),
    connectPreview: () => assert.fail('No transport fixture needed'),
    wantAgents: () => {},
    wantServerPrograms: () => {},
    serverPrograms: () => undefined,
    relayNames: () => {},
    homeAddresses: () => {},
    connected: () => [],
    openTools: () => undefined,
    history: () => undefined,
    keepFolders: async () => ({ dropped: [], torn: [] }),
    checkRepository: () => Promise.reject(new Error('Not asked here.')),
    remove: () => false,
    update: () => false,
    cancelUpdate: () => false,
    updateOf: () => undefined,
    refusedFor: () => undefined,
    retryUpdate: () => undefined,
    holdUpdatesWhile: () => undefined,
    release: undefined,
    stopRun: () => false,
    keepRuns: () => undefined,
    list: () => [
      {
        workerId: RUNNER_1,
        busy: false,
        capabilities: [{ projectId, providerId: 'codex', helperAgents: true, helperSkillFiles: true, managedCommands: true }],
      },
    ],
    start: async () => {
      asked.opened += 1
      let ended!: (exit: AgentRunExit) => void
      const exit = new Promise<AgentRunExit>((resolve) => {
        ended = resolve
      })
      let owns = true
      return {
        runId: `war_${'7'.repeat(32)}`,
        workspacePath: there,
        toolPort: 4517,
        output: new PassThrough(),
        exit,
        write: async () => undefined,
        stop: async () => {
          asked.stopped += 1
          owns = false
          ended(exitOf(AgentRunOutcome.STOPPED))
          return exitOf(AgentRunOutcome.STOPPED)
        },
        ownsRun: () => owns,
        away: () => false,
        readPatch: async () => assert.fail('Nothing of a task’s work comes back as a patch.'),
        startCommand: async ({ directory, command, output }) => {
          if (!command.includes('althar-sent')) return run(directory, command, output)
          asked.sends += 1
          return run(directory, command, output, asked.sends === 1 ? afterFirstSend : undefined)
        },
      }
    },
  }
  return {
    workers: workerExecution(() => pool),
    asked,
    /** The task's checkout there, made from the workspace's copy of it, for the project it is of. */
    checkout: (worktree: string, project: string) => {
      projectId = project
      there = checkoutThere(worktree)
      return there
    },
    afterFirstSend: (then: () => Promise<void>) => {
      afterFirstSend = then
    },
  }
}

/** A task its lead (Codex) is at work on, as `description` says, on the workspace; its first turn begun. */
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

describe('a task moving between the workspace and its workers', () => {
  it.live('refuses Local for a task on a worker, whose work is there: it comes to the workspace first', () => {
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
      const stays = 'runner-1 has work that hasn’t come back yet, so the task stays there with it'
      failPush('refused', '! [rejected] HEAD -> althar/wander (fetch first)')
      assert.strictEqual(
        yield* refusal(task.taskId, 'workspace', { fromLastTurn: true }),
        `${stays}: Couldn’t get the lead’s work from runner-1. ! [rejected] HEAD -> althar/wander (fetch first).`,
      )
      // Its folder there is never closed, so the worker keeps it, and it may open there again.
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1', 'unbar runner-1'])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_1, runsOn: RUNNER_1, movingTo: undefined })
      // Asked again without it, the same, as where it isn't signed in to the host there.
      failPush('sign_in', 'fatal: Authentication failed')
      assert.include(yield* refusal(task.taskId, 'workspace'), stays)
      assert.notInclude(asked.join('\n'), 'close')
      // Not connected, it can't push at all: only then does its branch as it was last pushed do, as the person said.
      connected.delete(RUNNER_1)
      asked.length = 0
      failPush('away', 'runner-1 isn’t connected, so the lead’s work there can’t be reached.')
      assert.include(yield* refusal(task.taskId, 'workspace'), 'couldn’t bring its work back just now, so it stays there.')
      failPush('away', 'runner-1 isn’t connected, so the lead’s work there can’t be reached.')
      const moved = yield* move(task.taskId, 'workspace', { fromLastTurn: true })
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
      assert.strictEqual((yield* move(task.taskId, 'workspace', { fromLastTurn: true })).kind, 'placed')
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
      assert.strictEqual((yield* move(task.taskId, 'workspace')).kind, 'placed')
      assert.deepStrictEqual(asked, [
        'bar runner-1',
        'push runner-1',
        'close runner-1',
        'push runner-1',
        'close runner-1',
        'placed workspace',
        'unbar runner-1',
      ])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.isTrue(
        (yield* notices(task.threadId)).some(
          (notice) =>
            notice['title'] ===
            'Moved to this workspace: its lead carries on there. What it ran on runner-1 stopped with the move: run it again where it is now.',
        ),
      )
      // Where that second push can't go, the task stays there with its work, its folder not closed.
      yield* placedOn(task.taskId, RUNNER_1)
      asked.length = 0
      closes.push({ stopped: 1, again: true })
      passPush()
      failPush('refused', '! [rejected] HEAD -> althar/wander (fetch first)')
      assert.include(
        yield* refusal(task.taskId, 'workspace'),
        'runner-1 has work that hasn’t come back yet, so the task stays there with it',
      )
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1', 'close runner-1', 'push runner-1', 'unbar runner-1'])
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_1, runsOn: RUNNER_1, movingTo: undefined })
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  // A worker runs on Linux or macOS, where its commands are process groups the workspace's stop ends whole: Windows has none.
  it.live.skipIf(process.platform === 'win32')(
    'moves a task off a worker whose command commits after the move’s first push: the same move stops it, brings that commit workspace, and closes the folder',
    () => {
      const worker = workerThere()
      const head = (cwd: string) => execFileSync('git', ['rev-parse', 'HEAD'], { cwd }).toString().trim()
      return Effect.gen(function* () {
        const task = yield* underWay('[lead:finish]')
        yield* between(task.threadId)
        const sql = yield* SqlClient.SqlClient
        const [folder] = yield* sql<{ id: string; path: string; projectId: string }>`
          SELECT id, path, project_id FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
        assert.isDefined(folder)
        const { path: worktree, projectId } = folder!
        const there = worker.checkout(worktree, projectId)
        yield* placedOn(task.taskId, RUNNER_1)
        // A command the person ran in its folder there, which writes and commits once it is told to, and runs on.
        const marks = mkdtempSync(join(tmpdir(), 'althar-marks-'))
        const ran = yield* Scope.make()
        yield* worker.workers.startCommand!({
          workerId: RUNNER_1,
          projectId,
          worktree,
          id: `proc_${'5'.repeat(32)}`,
          directory: '',
          command: [
            `while [ ! -e '${marks}/go' ]; do sleep 0.05; done`,
            "printf 'later' > later.txt",
            'git add later.txt',
            'git -c user.name=Worker -c user.email=worker@althar.test commit -qm Later',
            `echo $$ > '${marks}/committed'`,
            'exec sleep 600',
          ].join('\n'),
          output: () => undefined,
          opening: Effect.succeed({ folderId: folder!.id, worktree, providerId: 'codex', toolPort: 3200 }),
        }).pipe(Scope.provide(ran))
        // It commits just as the move's first push has gone: that push took the work as it was before.
        worker.afterFirstSend(async () => {
          writeFileSync(join(marks, 'go'), '')
          await waitFor(() => existsSync(join(marks, 'committed')))
        })
        const before = head(worktree)
        assert.strictEqual((yield* move(task.taskId, 'workspace')).kind, 'placed')
        // The move stopped it, sent the work again with nothing running there, and so brought its last commit workspace.
        assert.strictEqual(worker.asked.sends, 2)
        const last = head(there)
        assert.notStrictEqual(last, before)
        assert.strictEqual(head(worktree), last)
        assert.strictEqual(readFileSync(join(worktree, 'later.txt'), 'utf8'), 'later')
        const pid = Number(readFileSync(join(marks, 'committed'), 'utf8').trim())
        assert.throws(() => process.kill(pid, 0))
        // Then the folder closed there, and the task runs here.
        yield* until(
          Effect.sync(() => worker.asked.stopped),
          (stopped) => stopped === 1,
        )
        assert.isFalse(worker.workers.holds?.({ workerId: RUNNER_1, projectId, worktree }))
        assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
        assert.isTrue((yield* notices(task.threadId)).some((notice) => String(notice['title']).includes('stopped with the move')))
        yield* Scope.close(ran, Exit.void)
      }).pipe(Effect.provide(runtime(':memory:', {}, { workers: worker.workers })))
    },
  )

  it.live('holds what the person says while the task moves, and takes it up where the task is once it has', () => {
    const { workers, asked, holdPush } = fleet()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      const [before] = yield* turns(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      const push = yield* holdPush
      const moving = yield* Effect.forkChild(move(task.taskId, 'workspace'))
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
      assert.isTrue(
        (yield* notices(task.threadId)).some((notice) => notice['title'] === 'Moved to this workspace: its lead carries on there.'),
      )
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('moves a task one move at a time: one asked meanwhile goes once the first is over, from where it left it', () => {
    const { workers, asked, holdPush } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_1)
      const push = yield* holdPush
      const home = yield* Effect.forkChild(move(task.taskId, 'workspace'))
      yield* push.reached
      // Nothing more reaches the worker while the first is under way.
      assert.deepStrictEqual(asked, ['bar runner-1', 'push runner-1'])
      // The person's own, asked meanwhile, goes once the first is over, from where that left it: the workspace.
      const elsewhere = yield* Effect.forkChild(move(task.taskId, RUNNER_2))
      yield* push.go
      assert.strictEqual((yield* Fiber.join(home)).kind, 'placed')
      assert.strictEqual((yield* Fiber.join(elsewhere)).kind, 'placed')
      assert.deepStrictEqual(asked, [
        'bar runner-1',
        'push runner-1',
        'close runner-1',
        'placed workspace',
        'unbar runner-1',
        'placed runner-2',
      ])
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
      assert.strictEqual((yield* move(task.taskId, 'workspace')).kind, 'placed')
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.strictEqual((yield* move(task.taskId, RUNNER_2)).kind, 'placed')
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: RUNNER_2, runsOn: RUNNER_2, movingTo: undefined })
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('names a task’s folder for its worker to keep while its plan places it there, and no longer once it went elsewhere', () => {
    const { workers } = fleet()
    return Effect.gen(function* () {
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      const sql = yield* SqlClient.SqlClient
      const [project] = yield* sql<{ id: string }>`SELECT project_id AS id FROM tasks WHERE id = ${task.taskId}`
      const [folder] = yield* sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
      // On the workspace, it owns no folder on either worker; every project of the workspace's is named all the same.
      assert.deepStrictEqual(yield* ownedOf(RUNNER_1), { projectIds: [project!.id], folders: [] })
      yield* placedOn(task.taskId, RUNNER_1)
      assert.deepStrictEqual((yield* ownedOf(RUNNER_1)).folders, [{ projectId: project!.id, folderId: folder!.id }])
      assert.deepStrictEqual((yield* ownedOf(RUNNER_2)).folders, [])
      // Placed on the other since: its work went there, and the first lets its folder go.
      yield* placedOn(task.taskId, RUNNER_2)
      assert.deepStrictEqual((yield* ownedOf(RUNNER_1)).folders, [])
      assert.deepStrictEqual((yield* ownedOf(RUNNER_2)).folders, [{ projectId: project!.id, folderId: folder!.id }])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })
})

/*
 * Removing a worker (workflow/runs/workerRemoval.ts) brings its tasks home through the same moves first: one planned
 * there as its card's Runs on places it, one placed there as Move to the home moves it; only then is it taken out.
 */
describe('removing a worker', () => {
  /** runner-1 enrolled and connected, as the home's own list has it, and what was taken out. */
  const enrolling = () => {
    const { workers, asked, connected, closes, failPush, holdPush } = fleet()
    const revoked: Array<string> = []
    const enrolled: WorkerExecutionPlatform = {
      ...workers,
      // Revoked, no longer enrolled.
      enrolled: () =>
        [RUNNER_1, RUNNER_2]
          .filter((workerId) => !revoked.includes(workerId))
          .map((workerId) => ({
            workerId,
            name: NAMES[workerId] ?? workerId,
            connected: connected.has(workerId),
            busy: false,
            providers: ['codex'],
            projectIds: [],
          })),
      revoke: (workerId) => Effect.sync(() => void revoked.push(workerId)),
    }
    return { workers: enrolled, asked, connected, closes, failPush, holdPush, revoked }
  }

  /** A task whose plan, held and not begun, is chosen to run on runner-1. */
  const plannedOn = (workerId: string) =>
    Effect.gen(function* () {
      const instance = yield* Instance
      const projects = yield* Projects
      const plans = yield* Plans
      const sql = yield* SqlClient.SqlClient
      const [project] = yield* sql<{ id: ProjectId }>`SELECT id FROM projects LIMIT 1`
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Later' }),
        projectId: project!.id,
        title: 'Later',
        description: '[lead:finish]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project!.id,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
        held: true,
      })
      yield* plans.place(planId, workerId, instance.personId)
      return { taskId: created.taskId, planId }
    })

  /** Where a plan says it runs: on a worker, and chosen to run where. */
  const planOf = (planId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [plan] = yield* sql<{ state: string; parameters: string }>`SELECT state, parameters FROM task_plans WHERE id = ${planId}`
      const parameters = JSON.parse(plan?.parameters ?? '{}') as { workerId?: string; runsOn?: string }
      return { state: plan?.state, workerId: parameters.workerId, runsOn: parameters.runsOn }
    })

  const remove = (workerId: string, stopWork = false, fromLastTurn = false) =>
    Effect.gen(function* () {
      const instance = yield* Instance
      const services = { sessions: yield* Sessions, runs: yield* Runs, plans: yield* Plans, busy: yield* Busy }
      return yield* removeWorker(services, { workerId, stopWork, fromLastTurn, actorId: instance.personId })
    })

  it.live('moves home a task planned on it and one placed on it, then takes it out', () => {
    const { workers, asked, revoked } = enrolling()
    return Effect.gen(function* () {
      const placed = yield* underWay('[lead:finish]')
      yield* between(placed.threadId)
      yield* placedOn(placed.taskId, RUNNER_1)
      const planned = yield* plannedOn(RUNNER_1)
      // Remove names both: the one placed there first.
      assert.deepStrictEqual(
        (yield* tasksOnWorker(RUNNER_1)).map((task) => [task.taskId, task.on]),
        [
          [placed.taskId, 'placed'],
          [planned.taskId, 'planned'],
        ],
      )
      yield* remove(RUNNER_1)
      // The placed one came back with its work, as Move to the workspace brings it; the planned one plans to start on the workspace.
      assert.deepStrictEqual(yield* placeOf(placed.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.includeMembers(asked, ['push runner-1', 'close runner-1', 'placed workspace'])
      assert.deepStrictEqual(yield* planOf(planned.planId), { state: 'proposed', workerId: undefined, runsOn: undefined })
      assert.deepStrictEqual(yield* tasksOnWorker(RUNNER_1), [])
      assert.isTrue(
        (yield* notices(placed.threadId)).some((notice) => notice['title'] === 'Moved to this workspace: its lead carries on there.'),
      )
      // Only then taken out.
      assert.deepStrictEqual(revoked, [RUNNER_1])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('keeps a worker whose task’s work couldn’t come home, and says which', () => {
    const { workers, failPush, revoked } = enrolling()
    return Effect.gen(function* () {
      const placed = yield* underWay('[lead:finish]')
      yield* between(placed.threadId)
      yield* placedOn(placed.taskId, RUNNER_1)
      // Its push refused while it is connected: the task stays there with its work, and so does the worker.
      failPush('refused', '! [rejected] HEAD -> althar/wander (fetch first)')
      const refused = yield* Effect.flip(remove(RUNNER_1))
      assert.strictEqual(
        (refused as { message: string }).message,
        '“Wander” couldn’t come back from runner-1, so runner-1 stays: runner-1 has work that hasn’t come back yet, so the task stays there with it: Couldn’t get the lead’s work from runner-1. ! [rejected] HEAD -> althar/wander (fetch first).',
      )
      assert.strictEqual((yield* placeOf(placed.taskId)).workerId, RUNNER_1)
      assert.deepStrictEqual(revoked, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('moves a task off a worker gone offline from its last turn only where the person was told so', () => {
    const { workers, asked, connected, failPush, revoked } = enrolling()
    return Effect.gen(function* () {
      const placed = yield* underWay('[lead:finish]')
      yield* between(placed.threadId)
      yield* placedOn(placed.taskId, RUNNER_1)
      // Shown connected as Remove was asked, offline by the time its task moves: refused, nothing moved, the worker stays.
      connected.delete(RUNNER_1)
      const refused = yield* Effect.flip(remove(RUNNER_1))
      assert.deepStrictEqual((refused as ApiError).code, { _tag: 'WorkerRemoveRefused', why: 'offline', name: 'runner-1' })
      assert.deepStrictEqual(yield* placeOf(placed.taskId), { workerId: RUNNER_1, runsOn: RUNNER_1, movingTo: undefined })
      assert.notInclude(asked.join('\n'), 'close')
      assert.deepStrictEqual(revoked, [])
      // Told it is offline, and asked again: its task comes home as its last turn there left it, and the worker goes.
      failPush('away', 'runner-1 isn’t connected, so the lead’s work there can’t be reached.')
      yield* remove(RUNNER_1, false, true)
      assert.include(asked, 'close runner-1 from its last push')
      assert.deepStrictEqual(yield* placeOf(placed.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.deepStrictEqual(revoked, [RUNNER_1])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('refuses a worker whose task’s lead is at work there, and stops that work where the person says to', () => {
    const { workers, revoked } = enrolling()
    return Effect.gen(function* () {
      const placed = yield* underWay('[lead:hang]')
      yield* placedOn(placed.taskId, RUNNER_1)
      yield* until(
        Effect.map(
          Effect.flatMap(Sessions, (sessions) => sessions.running(placed.threadId)),
          (lead) => Option.isSome(lead) && lead.value.turnRunning,
        ),
        (running) => running,
      )
      const refused = yield* Effect.flip(remove(RUNNER_1))
      assert.strictEqual((refused as { message: string }).message, 'runner-1 is at work on a task. Stop its work to remove it.')
      // Nothing moved, and the worker stays.
      assert.strictEqual((yield* placeOf(placed.taskId)).workerId, RUNNER_1)
      assert.deepStrictEqual(revoked, [])
      // Asked to stop its work: the lead's turn stops, its task comes home, and the worker goes.
      yield* remove(RUNNER_1, true)
      assert.deepStrictEqual(yield* placeOf(placed.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.deepStrictEqual(revoked, [RUNNER_1])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('closes the worker while it is removed: nothing is placed on it meanwhile, and what is found on it later comes home too', () => {
    const { workers, holdPush, revoked } = enrolling()
    return Effect.gen(function* () {
      const instance = yield* Instance
      const plans = yield* Plans
      const busy = yield* Busy
      const sql = yield* SqlClient.SqlClient
      const placed = yield* underWay('[lead:finish]')
      yield* between(placed.threadId)
      yield* placedOn(placed.taskId, RUNNER_1)
      const push = yield* holdPush
      const removing = yield* Effect.forkChild(remove(RUNNER_1))
      yield* push.reached
      // Its first task on its way home: a held plan put on it by name now is refused, and Runs on doesn't offer it.
      const elsewhere = yield* plannedOn(RUNNER_2)
      const refused = yield* Effect.flip(plans.place(elsewhere.planId, RUNNER_1, instance.personId))
      assert.strictEqual((refused as { message: string }).message, 'runner-1 isn’t connected to this project now.')
      assert.deepStrictEqual(
        withLoads(workers.list(''), yield* busy.workers).map((one) => one.workerId),
        [RUNNER_2],
      )
      // One that reached it anyway, after the removal first looked, is found as it looks again before taking it out.
      const slipped = yield* plannedOn(RUNNER_2)
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.runsOn', ${RUNNER_1}) WHERE id = ${slipped.planId}`
      yield* push.go
      yield* Fiber.join(removing)
      assert.deepStrictEqual(yield* planOf(slipped.planId), { state: 'proposed', workerId: undefined, runsOn: undefined })
      assert.deepStrictEqual(yield* planOf(elsewhere.planId), { state: 'proposed', workerId: undefined, runsOn: RUNNER_2 })
      assert.deepStrictEqual(yield* tasksOnWorker(RUNNER_1), [])
      assert.deepStrictEqual(revoked, [RUNNER_1])
      // Open again once the removal is over, however it went.
      assert.isFalse(busy.isLeaving(RUNNER_1))
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('refuses a plan proposed to run on it once its removal began, though its worker was picked before', () => {
    const { workers, holdPush, revoked } = enrolling()
    return Effect.gen(function* () {
      const instance = yield* Instance
      const plans = yield* Plans
      const sql = yield* SqlClient.SqlClient
      const proposeOn = (title: string) =>
        Effect.gen(function* () {
          const [project] = yield* sql<{ id: ProjectId }>`SELECT id FROM projects LIMIT 1`
          const created = yield* (yield* Projects).createTask({
            envelope: yield* Runtime.envelope('task.create', { title }),
            projectId: project!.id,
            title,
            description: '[lead:finish]',
            draft: true,
          })
          // runner-1 picked by name before, as the coordinator picks it, and proposed now.
          return yield* plans.propose({
            projectId: project!.id,
            taskId: created.taskId,
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
            reason: null,
            actorId: instance.personId,
            end: null,
            held: true,
            runsOn: RUNNER_1,
          })
        })
      const placed = yield* underWay('[lead:finish]')
      yield* between(placed.threadId)
      yield* placedOn(placed.taskId, RUNNER_1)
      const push = yield* holdPush
      const removing = yield* Effect.forkChild(remove(RUNNER_1))
      yield* push.reached
      // Being removed: refused.
      const meanwhile = yield* Effect.flip(proposeOn('Meanwhile'))
      assert.strictEqual((meanwhile as { message: string }).message, 'runner-1 isn’t connected to this project now.')
      yield* push.go
      yield* Fiber.join(removing)
      assert.deepStrictEqual(revoked, [RUNNER_1])
      // Removed: refused too, and nothing on it.
      const after = yield* Effect.flip(proposeOn('After'))
      assert.strictEqual((after as ApiError).code?._tag, 'PlacementRefused')
      assert.deepStrictEqual(yield* tasksOnWorker(RUNNER_1), [])
      const [stranded] = yield* sql<{ count: number }>`
        SELECT count(*) AS count FROM task_plans WHERE json_extract(parameters, '$.runsOn') = ${RUNNER_1}`
      assert.strictEqual(stranded?.count, 0)
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('waits for a task on its way to it before it looks, and brings that one home too', () => {
    const { workers, holdPush, revoked } = enrolling()
    return Effect.gen(function* () {
      const busy = yield* Busy
      const task = yield* underWay('[lead:finish]')
      yield* between(task.threadId)
      yield* placedOn(task.taskId, RUNNER_2)
      // Moving to runner-1, its push from runner-2 held: nothing of it says runner-1 yet.
      const push = yield* holdPush
      const moving = yield* Effect.forkChild(move(task.taskId, RUNNER_1))
      yield* push.reached
      assert.strictEqual(busy.arrivingAt(RUNNER_1), 1)
      const removing = yield* Effect.forkChild(remove(RUNNER_1))
      // Closed, and waiting for the move: not taken out while it is on its way.
      yield* until(
        Effect.sync(() => busy.isLeaving(RUNNER_1)),
        (closed) => closed,
      )
      assert.deepStrictEqual(revoked, [])
      yield* push.go
      assert.strictEqual((yield* Fiber.join(moving)).kind, 'placed')
      yield* Fiber.join(removing)
      // Written there, then found and brought home before runner-1 went.
      assert.deepStrictEqual(yield* placeOf(task.taskId), { workerId: undefined, runsOn: undefined, movingTo: undefined })
      assert.deepStrictEqual(revoked, [RUNNER_1])
      assert.strictEqual(busy.arrivingAt(RUNNER_1), 0)
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('leaves no move home behind it where it is refused, so a task waiting for its lead’s turn stays with the worker', () => {
    const { workers, revoked } = enrolling()
    return Effect.gen(function* () {
      const instance = yield* Instance
      const sessions = yield* Sessions
      const placed = yield* underWay('[lead:hang]')
      yield* placedOn(placed.taskId, RUNNER_1)
      yield* until(
        Effect.map(sessions.running(placed.threadId), (lead) => Option.isSome(lead) && lead.value.turnRunning),
        (running) => running,
      )
      // Its turn missed as Remove looks, as one that starts in between: its move home waits for that turn, each round.
      const missed: Sessions['Service'] = {
        ...sessions,
        running: (threadId) =>
          Effect.map(sessions.running(threadId), (lead) => Option.map(lead, (one) => ({ ...one, turnRunning: false }))),
      }
      const services = { sessions: missed, runs: yield* Runs, plans: yield* Plans, busy: yield* Busy }
      const refused = yield* Effect.flip(
        removeWorker(services, { workerId: RUNNER_1, stopWork: false, fromLastTurn: false, actorId: instance.personId }),
      )
      assert.strictEqual((refused as { message: string }).message, 'runner-1 is at work on a task. Stop its work to remove it.')
      assert.deepStrictEqual(revoked, [])
      // Refused, it calls off the move it left waiting: nothing comes home once the turn ends, from a worker that stays.
      assert.deepStrictEqual(yield* placeOf(placed.taskId), { workerId: RUNNER_1, runsOn: RUNNER_1, movingTo: undefined })
      // What the checkout watcher tries again as a turn ends: nothing of this task.
      assert.deepStrictEqual(
        (yield* placesWaiting).filter((one) => one.taskId === placed.taskId),
        [],
      )
      yield* sessions.interrupt(placed.threadId, 'task_stop').pipe(Effect.ignore)
      yield* sessions.untilIdle(placed.threadId, Duration.seconds(30))
      assert.strictEqual((yield* placeOf(placed.taskId)).workerId, RUNNER_1)
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })

  it.live('never stops a lead the person didn’t say to, though it starts after Remove looked', () => {
    const { workers, revoked } = enrolling()
    return Effect.gen(function* () {
      const instance = yield* Instance
      const sessions = yield* Sessions
      const placed = yield* underWay('[lead:finish]')
      yield* between(placed.threadId)
      yield* placedOn(placed.taskId, RUNNER_1)
      // Its lead idle as Remove first looks, at work by the time its task is moved.
      let looks = 0
      const interrupted: Array<string> = []
      const later: Sessions['Service'] = {
        ...sessions,
        running: (threadId) =>
          Effect.map(sessions.running(threadId), (lead) => Option.map(lead, (one) => ({ ...one, turnRunning: ++looks > 1 }))),
        interrupt: (threadId, why) =>
          Effect.andThen(
            Effect.sync(() => void interrupted.push(threadId)),
            sessions.interrupt(threadId, why),
          ),
      }
      const services = { sessions: later, runs: yield* Runs, plans: yield* Plans, busy: yield* Busy }
      const refused = yield* Effect.flip(
        removeWorker(services, { workerId: RUNNER_1, stopWork: false, fromLastTurn: false, actorId: instance.personId }),
      )
      assert.isAbove(looks, 1)
      assert.strictEqual((refused as { message: string }).message, 'runner-1 is at work on a task. Stop its work to remove it.')
      assert.deepStrictEqual(interrupted, [])
      assert.strictEqual((yield* placeOf(placed.taskId)).workerId, RUNNER_1)
      assert.deepStrictEqual(revoked, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { workers })))
  })
})
