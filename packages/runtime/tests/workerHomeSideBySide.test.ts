import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import type {
  AgentKeptRuns,
  AgentRunAssignment,
  AgentWorkerPool,
  WorkerAgentProcess,
  WorkerTerminalRequest,
} from '@althar/worker-protocol/agent-runs'
import { assert, it } from '@effect/vitest'
import { Duration, Effect, Exit, Scope } from 'effect'

import { mirrorCanvases, readHomeCanvases } from '../src/workerHome/canvasMirror'
import { workerExecution, type WorkerLedger } from '../src/workerHome/execution'
import type { WorkerOpening } from '../src/workerExecution'
import { repository, until } from './support'

/*
 * A worker of a release that runs tasks side by side (workerHome/execution.ts): each task's folder opens there with no
 * agent of its own, beside the others, kept by the worker through the home's absence and taken up again after it; with
 * terminals, and the canvases no checkout carries.
 */

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)

/** Waits until what is asked holds. */
const waitFor = (check: () => boolean) => until(Effect.sync(check), (holds) => holds, check.toString())

/** A newer worker: each start a run of its own, side by side; what the home asks of it, recorded. */
const newerWorker = () => {
  const asked = {
    runs: [] as Array<{ providerId: string; workspaceId: string; keep: boolean }>,
    stopped: [] as Array<string>,
    checkpoints: 0,
    terminals: [] as Array<{ directory: string; cols: number; rows: number }>,
    terminalsStopped: 0,
    written: [] as Array<{ path: string; workspaceId: string; text: string }>,
  }
  let kept: AgentKeptRuns | undefined
  let counter = 0
  /** The worker's canvases above a set's repositories, by path. */
  const rootFiles = new Map<string, string>()
  const agentOf = (runId: string, workspacePath: string): WorkerAgentProcess => {
    let ended!: (exit: AgentRunExit) => void
    const exit = new Promise<AgentRunExit>((resolve) => {
      ended = resolve
    })
    let owns = true
    const stopped: AgentRunExit = {
      $typeName: 'althar.worker.v1.AgentRunExit',
      problem: '',
      workerBusy: false,
      runId,
      outcome: AgentRunOutcome.STOPPED,
    }
    return {
      runId,
      workspacePath,
      toolPort: 4517,
      output: new PassThrough(),
      exit,
      write: async () => undefined,
      stop: async () => {
        asked.stopped.push(runId)
        owns = false
        ended(stopped)
        return stopped
      },
      ownsRun: () => owns,
      readPatch: async (tree, head) => {
        asked.checkpoints += 1
        return { tree, head, patch: Buffer.alloc(0), commits: Buffer.alloc(0) }
      },
      writeFile: async (path, bytes, workspaceId = '') => {
        asked.written.push({ path, workspaceId, text: Buffer.from(bytes).toString() })
        if (workspaceId === '') rootFiles.set(path, Buffer.from(bytes).toString())
      },
      readFile: async (path) => {
        const text = rootFiles.get(path)
        if (text === undefined) throw new Error('The file is unavailable in this worker checkout.')
        return { bytes: Buffer.from(text), sha256: '' }
      },
      listFiles: async (path) =>
        [...rootFiles.entries()]
          .filter(([at]) => at.startsWith(`${path}/`))
          .map(([at, text]) => ({ path: at.slice(path.length + 1), size: text.length })),
      startCommand: async () => {
        let done!: (exit: AgentManagedExit) => void
        const exited = new Promise<AgentManagedExit>((resolve) => {
          done = resolve
        })
        return {
          exit: exited,
          stop: async () => done({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.STOPPED }),
        }
      },
      startTerminal: async (request: WorkerTerminalRequest) => {
        asked.terminals.push({ directory: request.directory, cols: request.cols, rows: request.rows })
        request.front('bash')
        request.output(Buffer.from('$ '))
        let done!: (exit: AgentManagedExit) => void
        const exited = new Promise<AgentManagedExit>((resolve) => {
          done = resolve
        })
        return {
          exit: exited,
          write: async () => undefined,
          resize: () => undefined,
          hold: () => undefined,
          stop: async () => {
            asked.terminalsStopped += 1
            done({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.STOPPED })
          },
        }
      },
    }
  }
  const capabilities = [{ projectId, providerId: 'codex', helperAgents: true, managedCommands: true, folderRuns: true, terminals: true }]
  const pool: AgentWorkerPool = {
    connect: () => assert.fail('No transport fixture needed'),
    connectPreview: () => assert.fail('No transport fixture needed'),
    keepRuns: (handlers) => {
      kept = handlers
    },
    connected: () => [{ workerId, busy: false, sideBySide: true, running: asked.runs.length - asked.stopped.length, capabilities }],
    openTools: () => undefined,
    history: () => undefined,
    remove: () => false,
    update: () => false,
    cancelUpdate: () => false,
    updateOf: () => undefined,
    retryUpdate: () => undefined,
    stopRun: () => false,
    list: () => [{ workerId, busy: false, sideBySide: true, capabilities }],
    start: async (_id, placement, start) => {
      asked.runs.push({ providerId: placement.providerId, workspaceId: placement.workspaceId, keep: start?.keep === true })
      counter += 1
      return agentOf('war_' + counter.toString().repeat(32).slice(0, 32), `/worker/${placement.workspaceId}`)
    },
  }
  return { pool, asked, rootFiles, agentOf, kept: () => kept }
}

/** The home's ledger as the worker port keeps it, the folders it keeps of each run included. */
const ledgerOf = () => {
  const folders = new Map<string, string>()
  const ledger: WorkerLedger = {
    workers: () => [{ workerId, projectIds: [projectId], name: 'hermes-box' }],
    revoke: () => undefined,
    outstanding: () => [],
    folders: {
      keep: (runId, record) => {
        folders.set(runId, record)
        return true
      },
      drop: (runId) => void folders.delete(runId),
      of: (_worker, runId) => folders.get(runId),
    },
  }
  return { ledger, folders }
}

const openingOf = (worktree: string, workspaceId: string, repositories?: WorkerOpening['repositories']): Effect.Effect<WorkerOpening> =>
  Effect.succeed({
    workspaceId,
    worktree,
    providerId: 'codex',
    toolPort: 3200,
    ...(repositories === undefined ? {} : { repositories }),
  })
const run = (worktree: string, workspaceId: string, id: string) => ({
  workerId,
  projectId,
  worktree,
  id,
  directory: '',
  command: 'bun run dev',
  output: () => undefined,
  opening: openingOf(worktree, workspaceId),
})

it.live('opens two tasks’ folders side by side on one worker, each with no agent of its own, kept through the home’s absence', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.hours(1),
    )
    const first = repository()
    const second = repository()
    const one = 'ws_' + 'a'.repeat(32)
    const two = 'ws_' + 'b'.repeat(32)
    yield* Effect.scoped(
      Effect.gen(function* () {
        // Both at once: neither waits for the other, as they would on a worker that runs one task at a time.
        yield* Effect.all(
          [
            service.startCommand!(run(first, one, 'proc_' + '1'.repeat(32))),
            service.startCommand!(run(second, two, 'proc_' + '2'.repeat(32))),
          ],
          { concurrency: 2 },
        )
        assert.deepStrictEqual(
          worker.asked.runs.map(({ providerId, keep }) => ({ providerId, keep })),
          [
            { providerId: '', keep: true },
            { providerId: '', keep: true },
          ],
        )
        assert.isTrue(service.holds!({ workerId, projectId, worktree: first }))
        assert.isTrue(service.holds!({ workerId, projectId, worktree: second }))
        // It takes another task whenever it is asked.
        assert.isFalse(service.list(projectId)[0]?.busy)
        assert.isTrue(service.list(projectId)[0]?.sideBySide)
        assert.isDefined(service.reserve!(workerId, 'ws_' + 'c'.repeat(32)))
        // What taking each up again after a restart needs is kept from the start.
        assert.strictEqual(folders.size, 2)
        const record = JSON.parse([...folders.values()][0] ?? '{}') as { entries: Array<{ worktree: string; base: { head: string } }> }
        assert.match(record.entries[0]?.base.head ?? '', /^[0-9a-f]{40}$/)
      }),
    )
    // Each run ended: nothing of either task holds the worker, and both folders closed there.
    yield* waitFor(() => worker.asked.stopped.length === 2)
  }),
)

it.live('takes up a folder its worker kept while the home restarted: its work comes home, and it closes once nothing joins it', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const workspaceId = 'ws_' + 'd'.repeat(32)
    // Before the restart: the folder opened for a command, which is still going as the home goes.
    const before = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.hours(1),
    )
    const scope = yield* Scope.make()
    yield* before.startCommand!(run(worktree, workspaceId, 'proc_' + '3'.repeat(32))).pipe(Scope.provide(scope))
    const [runId] = [...folders.keys()]
    assert.isDefined(runId)
    const assignment: AgentRunAssignment = { runId: runId!, projectId, workspaceId, providerId: '' }
    // The home restarts: a new one, its tools' port said, and the worker's stream gives it the folder it kept.
    const after = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.hours(1),
      Duration.millis(200),
    )
    const kept = after.kept!
    assert.isUndefined(kept.wants(workerId, assignment), 'Not without its tools’ port')
    after.homeTools!(3200)
    assert.deepStrictEqual(kept.wants(workerId, assignment), { toolPort: 3200 })
    // One whose worktree here is gone, the home doesn't take up: it is reconciled, so stopped.
    assert.isUndefined(kept.wants(workerId, { ...assignment, runId: 'war_' + 'f'.repeat(32) }))
    const checkpoints = worker.asked.checkpoints
    kept.taken(workerId, assignment, worker.agentOf(runId!, '/worker/kept'))
    yield* waitFor(() => after.holds!({ workerId, projectId, worktree }))
    // Its work comes home at once.
    yield* waitFor(() => worker.asked.checkpoints > checkpoints)
    // A command run again joins it as it was: no new folder there.
    const runs = worker.asked.runs.length
    yield* Effect.scoped(after.startCommand!(run(worktree, workspaceId, 'proc_' + '4'.repeat(32))))
    assert.strictEqual(worker.asked.runs.length, runs)
    // With nothing using it, it closes after a while.
    yield* waitFor(() => worker.asked.stopped.includes(runId!))
    assert.isFalse(after.holds!({ workerId, projectId, worktree }))
    yield* Scope.close(scope, Exit.void)
  }),
)

it.live('says the home’s copy is behind where its worker stopped keeping a folder before the home took it up', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + 'e'.repeat(32)
    folders.set(
      runId,
      JSON.stringify({
        projectId,
        workspaceId: 'ws_' + 'e'.repeat(32),
        entries: [{ worktree, directory: '', base: { head: 'a'.repeat(40), tree: 'b'.repeat(40) } }],
      }),
    )
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    service.kept!.lost(workerId, runId)
    assert.include(service.behind!(worktree), 'stopped keeping the task’s folder')
  }),
)

it.live('opens a terminal in a task’s folder on its worker, opening the folder for it, and closes it with its scope', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const workspaceId = 'ws_' + '9'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.hours(1),
    )
    const printed: string[] = []
    const fronts: string[] = []
    yield* Effect.scoped(
      Effect.gen(function* () {
        const terminal = yield* service.openTerminal!({
          workerId,
          projectId,
          worktree,
          directory: 'web',
          cols: 120,
          rows: 40,
          output: (bytes) => printed.push(Buffer.from(bytes).toString()),
          front: (name) => fronts.push(name),
          opening: openingOf(worktree, workspaceId),
        })
        assert.strictEqual(terminal.path, `/worker/${workspaceId}/web`)
        assert.deepStrictEqual(worker.asked.terminals, [{ directory: 'web', cols: 120, rows: 40 }])
        assert.deepStrictEqual(printed, ['$ '])
        assert.deepStrictEqual(fronts, ['bash'])
        assert.isTrue(service.holds!({ workerId, projectId, worktree }))
      }),
    )
    assert.strictEqual(worker.asked.terminalsStopped, 1)
    yield* waitFor(() => worker.asked.stopped.length === 1)
  }),
)

it.live('keeps the canvases above a task’s repositories in step: the home’s go there as it opens, the worker’s come home', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const root = mkdtempSync(join(tmpdir(), 'althar-set-'))
    const api = join(root, 'api')
    const web = join(root, 'web')
    for (const [at, from] of [
      [api, repository()],
      [web, repository()],
    ] as const)
      cpSync(from, at, { recursive: true })
    mkdirSync(join(root, '.althar/canvases/flow'), { recursive: true })
    writeFileSync(join(root, '.althar/canvases/flow/index.html'), '<p>home</p>')
    const repositories = [
      { workspaceId: 'ws_' + '5'.repeat(32), worktree: api, directory: 'api' },
      { workspaceId: 'ws_' + '6'.repeat(32), worktree: web, directory: 'web' },
    ]
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.hours(1),
    )
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.startCommand!({
          ...run(api, 'ws_' + '5'.repeat(32), 'proc_' + '7'.repeat(32)),
          opening: openingOf(api, 'ws_' + '5'.repeat(32), repositories),
        })
        // The home's went to the folder above its repositories there.
        assert.deepStrictEqual(worker.asked.written, [{ path: '.althar/canvases/flow/index.html', workspaceId: '', text: '<p>home</p>' }])
        // The lead changes it there, and draws another: a checkpoint brings both home, as a tool asks before it acts.
        worker.rootFiles.set('.althar/canvases/flow/index.html', '<p>worker</p>')
        worker.rootFiles.set('.althar/canvases/chart/index.html', '<p>chart</p>')
        yield* service.checkpointWorktree!({ workerId, projectId, worktree: api })
        assert.strictEqual(readFileSync(join(root, '.althar/canvases/flow/index.html'), 'utf8'), '<p>worker</p>')
        assert.strictEqual(readFileSync(join(root, '.althar/canvases/chart/index.html'), 'utf8'), '<p>chart</p>')
        // One it removed there goes here too.
        worker.rootFiles.delete('.althar/canvases/chart/index.html')
        yield* service.checkpointWorktree!({ workerId, projectId, worktree: api })
        assert.isFalse(existsSync(join(root, '.althar/canvases/chart/index.html')))
      }),
    )
  }),
)

it.live('makes the home’s canvases the worker’s, and never through a link', () =>
  Effect.gen(function* () {
    const folder = mkdtempSync(join(tmpdir(), 'althar-mirror-'))
    yield* Effect.promise(() => mirrorCanvases(folder, new Map([['.althar/canvases/flow/index.html', Buffer.from('<p>one</p>')]])))
    assert.deepStrictEqual(
      (yield* Effect.promise(() => readHomeCanvases(folder))).map(({ path }) => path),
      ['.althar/canvases/flow/index.html'],
    )
    // Outside the canvases' folder, nothing is written.
    yield* Effect.flip(Effect.tryPromise(() => mirrorCanvases(folder, new Map([['src/app.ts', Buffer.from('x')]]))))
    // A link where a canvas's folder goes: refused, and what it points at untouched.
    const elsewhere = mkdtempSync(join(tmpdir(), 'althar-elsewhere-'))
    symlinkSync(elsewhere, join(folder, '.althar/canvases/linked'))
    yield* Effect.flip(Effect.tryPromise(() => mirrorCanvases(folder, new Map([['.althar/canvases/linked/index.html', Buffer.from('x')]]))))
    assert.isFalse(existsSync(join(elsewhere, 'index.html')))
  }),
)
