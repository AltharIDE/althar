import { PassThrough } from 'node:stream'

import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import type { AgentWorkerPool, WorkerAgentProcess, WorkerManagedProcess } from '@althar/worker-protocol/agent-runs'
import { assert, it } from '@effect/vitest'
import { Duration, Effect, Exit, Scope } from 'effect'

import { workerExecution } from '../src/workerHome/execution'
import type { WorkerOpening } from '../src/workerExecution'
import { repository, until } from './support'

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)
const workspaceId = 'ws_' + '3'.repeat(32)

/**
 * A worker that starts agents beside its run's own (or not, `shares`): what the home asks of it, recorded. Each run's own
 * agent, each helper and each command ends when the home stops it.
 */
const fakeWorker = (options: { readonly shares: boolean; readonly writes?: boolean }) => {
  const asked = {
    runs: [] as Array<{ providerId: string; skills: boolean; setup: boolean }>,
    stopped: 0,
    helpers: [] as Array<{ directory: string; providerId: string; skills: boolean }>,
    helpersStopped: 0,
    commands: [] as Array<{ directory: string; command: string }>,
    commandsStopped: 0,
    checkpoints: 0,
    written: [] as Array<{ path: string; text: string }>,
  }
  let reachable = true
  let current: { readonly ended: (exit: AgentRunExit) => void } | undefined
  const exitOf = (outcome: AgentRunOutcome): AgentRunExit => ({
    $typeName: 'althar.worker.v1.AgentRunExit',
    problem: '',
    workerBusy: false,
    runId: 'war_' + '4'.repeat(32),
    outcome,
  })
  const managed = (onStop: () => void, write?: (bytes: Uint8Array) => Promise<void>): WorkerManagedProcess => {
    let ended!: (exit: AgentManagedExit) => void
    const exit = new Promise<AgentManagedExit>((resolve) => {
      ended = resolve
    })
    return {
      exit,
      stop: async () => {
        onStop()
        ended({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.STOPPED })
      },
      ...(write === undefined ? {} : { write }),
    }
  }
  const pool: AgentWorkerPool = {
    connect: () => assert.fail('No transport fixture needed'),
    connectPreview: () => assert.fail('No transport fixture needed'),
    connected: () => [],
    openTools: () => undefined,
    history: () => undefined,
    remove: () => false,
    update: () => false,
    cancelUpdate: () => false,
    updateOf: () => undefined,
    retryUpdate: () => undefined,
    stopRun: () => false,
    list: () => [
      {
        workerId,
        busy: current !== undefined,
        capabilities: [
          { projectId, providerId: 'codex', helperAgents: options.shares, helperSkillFiles: options.shares, managedCommands: true },
        ],
      },
    ],
    start: async (_id, placement, start) => {
      if (current !== undefined) throw Object.assign(new Error('The worker is already running an agent.'), { workerBusy: true })
      asked.runs.push({ providerId: placement.providerId, skills: start?.skills !== undefined, setup: start?.setup !== undefined })
      let ended!: (exit: AgentRunExit) => void
      const exit = new Promise<AgentRunExit>((resolve) => {
        ended = resolve
      })
      current = { ended }
      let owns = true
      const agent: WorkerAgentProcess = {
        workspacePath: '/worker/task',
        toolPort: 4517,
        ...(start?.setup === undefined
          ? {}
          : {
              setup: {
                $typeName: 'althar.worker.v1.AgentWorkspaceSetupResult',
                exitCode: 0,
                timedOut: false,
                outputTail: Buffer.from('installed'),
                repositories: [],
              },
            }),
        output: new PassThrough(),
        exit,
        write: async () => undefined,
        stop: async () => {
          asked.stopped += 1
          owns = false
          current = undefined
          ended(exitOf(AgentRunOutcome.STOPPED))
          return exitOf(AgentRunOutcome.STOPPED)
        },
        ownsRun: () => owns,
        ...(options.writes === true
          ? {
              writeFile: async (path: string, bytes: Uint8Array) => {
                asked.written.push({ path, text: Buffer.from(bytes).toString() })
              },
            }
          : {}),
        readPatch: async (tree, head) => {
          asked.checkpoints += 1
          if (!reachable) throw new Error('Worker disconnected.')
          return { tree, head, patch: Buffer.alloc(0), commits: Buffer.alloc(0) }
        },
        startCommand: async ({ directory, command }) => {
          asked.commands.push({ directory, command })
          return managed(() => {
            asked.commandsStopped += 1
          })
        },
        startHelper: async ({ directory, providerId, skills }) => {
          asked.helpers.push({ directory, providerId, skills: skills !== undefined })
          return {
            ...managed(
              () => {
                asked.helpersStopped += 1
              },
              async () => undefined,
            ),
            ...(skills === undefined ? {} : { skillsPath: '/worker/.lead.skills' }),
          }
        },
      }
      return agent
    },
  }
  return {
    pool,
    asked,
    /** The worker drops out: its run is gone, and nothing it held can be read. */
    drop: () => {
      reachable = false
      current?.ended(exitOf(AgentRunOutcome.UNCONFIRMED))
      current = undefined
    },
    reconnect: () => {
      reachable = true
    },
  }
}

const lead = (worktree: string) => ({ workerId, projectId, workspaceId, providerId: 'codex', worktree, toolPort: 3200 })
const opening = (worktree: string, recorded?: Array<unknown>): Effect.Effect<WorkerOpening> =>
  Effect.succeed({
    workspaceId,
    worktree,
    providerId: 'codex',
    toolPort: 3200,
    setup: { directory: '', commands: ['bun install'] },
    ...(recorded === undefined ? {} : { record: (opened) => Effect.sync(() => void recorded.push(opened.setup)) }),
  })
const command = (worktree: string, open?: Effect.Effect<WorkerOpening>) => ({
  workerId,
  projectId,
  worktree,
  id: 'proc_' + '5'.repeat(32),
  directory: '',
  command: 'bun run dev',
  output: () => undefined,
  ...(open === undefined ? {} : { opening: open }),
})

it.live('runs a task’s command on its worker with no lead there, and its lead joins that folder and leaves it running', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    const start = service.startCommand!
    const recorded: Array<unknown> = []
    // Nothing of the task open there: Run opens its folder as the lead's start would, setup and all.
    const run = yield* Scope.make()
    yield* start(command(worktree, opening(worktree, recorded))).pipe(Scope.provide(run))
    assert.deepStrictEqual(worker.asked.runs, [{ providerId: 'codex', skills: false, setup: true }])
    assert.deepStrictEqual(worker.asked.commands, [{ directory: '', command: 'bun run dev' }])
    assert.deepStrictEqual(recorded, [{ code: 0, timedOut: false, output: 'installed' }])
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    assert.deepStrictEqual(service.held?.(workerId), { workspaceId, agents: 0, commands: 1 })
    // The person writes to the lead: it joins the folder open there, beside the command, with its skills, and no setup again.
    const turn = yield* Scope.make()
    const running = yield* service
      .open({ ...lead(worktree), skills: [{ path: 'a/SKILL.md', executable: false, data: Buffer.from('x') }] })
      .pipe(Scope.provide(turn))
    assert.isTrue(running.joined)
    assert.isUndefined(running.setup)
    assert.strictEqual(running.path, '/worker/task')
    assert.strictEqual(running.skillsPath, '/worker/.lead.skills')
    assert.strictEqual(running.toolPort, 4517)
    assert.deepStrictEqual(worker.asked.helpers, [{ directory: '', providerId: 'codex', skills: true }])
    assert.strictEqual(worker.asked.runs.length, 1)
    assert.deepStrictEqual(service.held?.(workerId), { workspaceId, agents: 1, commands: 1 })
    // The lead stops: the command goes on, and the folder with it.
    yield* Scope.close(turn, Exit.void)
    assert.strictEqual(worker.asked.helpersStopped, 1)
    assert.strictEqual(worker.asked.commandsStopped, 0)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // Its work is read from the worker while the folder is open.
    yield* service.checkpointWorktree!({ workerId, projectId, worktree })
    // The person stops the run: the last of the task there, so its work comes home and the folder closes.
    const checked = worker.asked.checkpoints
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.commandsStopped, 1)
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
    assert.isAbove(worker.asked.checkpoints, checked)
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    assert.isUndefined(service.held?.(workerId))
    // Closed with all of it home, a checkpoint has nothing to bring, and nothing is said to be behind.
    yield* service.checkpointWorktree!({ workerId, projectId, worktree })
    assert.isUndefined(service.behind?.(worktree))
  }),
)

it.live('keeps a lead’s folder open for a command started beside it, after the lead stops', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    const turn = yield* Scope.make()
    const running = yield* service.open(lead(worktree)).pipe(Scope.provide(turn))
    // The lead opened it: it is the one helper, in the run's own folder beside its idle agent, and says what opening found.
    assert.isUndefined(running.joined)
    assert.deepStrictEqual(running.sent, { bytes: running.sent?.bytes ?? 0, thin: false, keeps: false })
    assert.deepStrictEqual(worker.asked.runs, [{ providerId: 'codex', skills: false, setup: false }])
    assert.deepStrictEqual(worker.asked.helpers, [{ directory: '', providerId: 'codex', skills: false }])
    // A command started while it runs needs no opening: it runs in the same folder.
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree)).pipe(Scope.provide(run))
    yield* Scope.close(turn, Exit.void)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // A helper of a lead started again keeps it open too, and the folder closes only after both.
    const again = yield* Scope.make()
    yield* service.open(lead(worktree)).pipe(Scope.provide(again))
    const helper = yield* Scope.make()
    yield* service.openHelper!({ ...lead(worktree), directory: 'web' }).pipe(Scope.provide(helper))
    yield* Scope.close(again, Exit.void)
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.stopped, 0)
    yield* Scope.close(helper, Exit.void)
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
  }),
)

it.live('says the home’s copy is behind where the worker dropped out with the task’s folder open', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    worker.drop()
    yield* until(
      Effect.sync(() => service.holds?.({ workerId, projectId, worktree })),
      (open) => open === false,
    )
    yield* Scope.close(run, Exit.void)
    const behind = service.behind?.(worktree)
    assert.include(behind, 'went offline before the task’s last changes there came home')
    assert.strictEqual((yield* Effect.flip(service.checkpointWorktree!({ workerId, projectId, worktree }))).message, behind)
    // Back, the home's copy goes to it again, and the worker's is that once more.
    worker.reconnect()
    yield* Effect.scoped(service.open(lead(worktree)))
    assert.isUndefined(service.behind?.(worktree))
  }),
)

it.live('says the worker’s release is what keeps a command from running there without its lead', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: false })
    const service = workerExecution(() => worker.pool)
    const failed = yield* Effect.scoped(Effect.flip(service.startCommand!(command(worktree, opening(worktree)))))
    assert.include(failed.reason, 'Update the worker to run this task’s commands while its lead isn’t running')
    assert.deepStrictEqual(worker.asked.runs, [])
    // Beside a lead the run's own agent still is, it runs there as before.
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.open(lead(worktree))
        yield* service.startCommand!(command(worktree))
        assert.deepStrictEqual(worker.asked.helpers, [])
        assert.deepStrictEqual(worker.asked.commands, [{ directory: '', command: 'bun run dev' }])
      }),
    )
    assert.strictEqual(worker.asked.stopped, 1)
  }),
)

it.live('brings an open folder’s work home as it goes, so the task’s changes read as they are on the worker', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool, undefined, undefined, Duration.millis(20))
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.startCommand!(command(worktree, opening(worktree)))
        // Nothing asked for it: the folder's work comes home by itself while it is open.
        yield* until(
          Effect.sync(() => worker.asked.checkpoints),
          (checkpoints) => checkpoints >= 2,
        )
      }),
    )
  }),
)

it.live('puts a canvas’s files in the task’s folder open on its worker, and says where its release can’t take them', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const files = [{ path: '.althar/canvases/flow/index.html', bytes: Buffer.from('<p>v1</p>') }]
    // Nothing of the task open there: nothing to put it in.
    const idle = workerExecution(() => fakeWorker({ shares: true, writes: true }).pool)
    yield* idle.putFiles!({ workerId, projectId, worktree, files })
    const worker = fakeWorker({ shares: true, writes: true })
    const service = workerExecution(() => worker.pool)
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.open(lead(worktree))
        yield* service.putFiles!({ workerId, projectId, worktree, files })
      }),
    )
    assert.deepStrictEqual(worker.asked.written, [{ path: '.althar/canvases/flow/index.html', text: '<p>v1</p>' }])
    const older = workerExecution(() => fakeWorker({ shares: true }).pool)
    const refused = yield* Effect.scoped(
      Effect.gen(function* () {
        yield* older.open(lead(worktree))
        return yield* Effect.flip(older.putFiles!({ workerId, projectId, worktree, files }))
      }),
    )
    assert.include(refused.message, 'Update the worker to put a canvas’s files')
  }),
)
