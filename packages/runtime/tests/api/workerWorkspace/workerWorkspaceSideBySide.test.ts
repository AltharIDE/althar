import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { PassThrough } from 'node:stream'

import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import { KEPT_RUN_GONE, WorkerGone } from '@althar/worker-protocol/agent-runs'
import type {
  AgentKeptRuns,
  AgentRunAssignment,
  AgentWorkerPool,
  WorkerAgentProcess,
  WorkerBranchPush,
  WorkerTeardown,
  WorkerTorn,
  WorkerTerminalRequest,
} from '@althar/worker-protocol/agent-runs'
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'

import { AgentRequestFailed } from '@althar/provider-adapters'
import { assert, it } from '@effect/vitest'
import { Duration, Effect, Exit, Fiber, Scope } from 'effect'

import { mirrorCanvases, readHomeCanvases } from '../../../src/api/workerWorkspace/canvasMirror'
import { workerExecution, type WorkerLedger } from '../../../src/api/workerWorkspace/execution'
import { heldCommits } from '../../../src/api/workerWorkspace/workerFolder'
import { type WorkerOpening, WorkerPushFailed, type WorkerSetAside } from '../../../src/store/plans/workerExecution'
import { holdOn } from '../../../src/store/plans/workerWait'
import { repository, until } from '../../support/support'

/*
 * A worker of a release that runs tasks side by side (api/workerWorkspace/execution.ts): each task's folder opens there with no
 * agent of its own, beside the others, kept by the worker through the workspace's absence and taken up again after it, and open
 * there, its checkout the task's own copy of its work, until a push takes it all or its task settles; with terminals, and
 * the canvases no checkout carries.
 */

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)

/** Waits until what is asked holds. */
const waitFor = (check: () => boolean) => until(Effect.sync(check), (holds) => holds)

/** A newer worker: each start a run of its own, side by side, the task's own folder where it keeps them; what the workspace asks of it, recorded. */
const newerWorker = (options: { readonly keepsFolders?: boolean } = {}) => {
  const asked = {
    runs: [] as Array<{ providerId: string; folderId: string; keep: boolean; taskFolder: boolean; teardown?: WorkerTeardown }>,
    /** Each time the workspace told it which task folders to keep. */
    keeps: [] as Array<{ projectIds: ReadonlyArray<string>; folders: ReadonlyArray<{ projectId: string; folderId: string }> }>,
    stopped: [] as Array<string>,
    /** Each push of a task's branch, by the run whose folder it ran in. */
    pushes: [] as Array<string>,
    /** Each push of a task's branch to its code host from its own folder there, by the run whose folder it is. */
    branchPushes: [] as Array<{ runId: string } & WorkerBranchPush>,
    /** The refs the workspace brought into a folder there, by name. */
    brought: [] as Array<ReadonlyArray<string>>,
    terminals: [] as Array<{ directory: string; cols: number; rows: number }>,
    terminalsStopped: 0,
    commandsStopped: 0,
    helpers: [] as Array<{ providerId: string; directory: string }>,
    written: [] as Array<{ path: string; folderId: string; text: string }>,
    /** What the workspace said it has of where each folder it opened may be at, by start. */
    known: [] as Array<ReadonlyArray<string>>,
  }
  /**
   * A folder there, a real repository, that set aside what it had as it opened: each start says what it has set aside
   * (its refs, or `listed`), and the workspace's commands for them run in it.
   */
  const aside = {
    in: undefined as string | undefined,
    listed: undefined as Array<{ readonly runId: string; readonly commit: string }> | undefined,
  }
  let kept: AgentKeptRuns | undefined
  let counter = 0
  /** A canvas file it lists, it can't send, and one it is sent, it can't keep; what runs in a folder it can't confirm stopped; repositories with work not committed. */
  const failing = {
    reads: new Set<string>(),
    writes: new Set<string>(),
    stops: false,
    dirtyIn: new Set<string>(),
    push: undefined as string | undefined,
  }
  /** How the teardowns it runs as it next lets task folders go go. */
  const tearing: WorkerTorn[] = []
  /** Why the next times it is told which folders to keep are lost. */
  const losing: Array<Error> = []
  /** The worker's canvases above a set's repositories, by path. */
  const rootFiles = new Map<string, string>()
  /** How each run ends without its workspace asking, as when the worker drops out. */
  const ends = new Map<string, () => void>()
  /** Runs whose connection dropped, held by the workspace for the worker to come back with them. */
  const away = new Set<string>()
  /** How each helper is lost without its workspace asking, as when its worker comes back without it. */
  const helpersLost: Array<(error: Error) => void> = []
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
    ends.set(runId, () => {
      owns = false
      ended({ ...stopped, outcome: AgentRunOutcome.UNCONFIRMED })
    })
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
      ownsRun: () => owns && !away.has(runId),
      release: () => void away.add(runId),
      away: () => away.has(runId),
      // Its task's own folder, kept there: the workspace brings refs into it, and the task's branch goes up from it.
      ...(options.keepsFolders === true
        ? {
            bringRefs: async (refs: ReadonlyArray<{ readonly name: string }>) => {
              asked.brought.push(refs.map((ref) => ref.name))
            },
            pushBranch: async (push: WorkerBranchPush) => {
              asked.branchPushes.push({ runId, ...push })
              if (failing.push !== undefined) throw new Error(failing.push)
            },
          }
        : {}),
      readPatch: async () => assert.fail('Nothing of a task’s work comes back as a patch.'),
      writeFile: async (path, bytes, folderId = '') => {
        if (failing.writes.has(path)) throw new Error('The worker did not keep the file.')
        asked.written.push({ path, folderId, text: Buffer.from(bytes).toString() })
        if (folderId === '') rootFiles.set(path, Buffer.from(bytes).toString())
      },
      readFile: async (path) => {
        if (failing.reads.has(path)) throw new Error('The worker did not return the requested file.')
        const text = rootFiles.get(path)
        if (text === undefined) throw new Error('The file is unavailable in this worker checkout.')
        return { bytes: Buffer.from(text), sha256: 'sha' }
      },
      readFilePart: async (path, offset, length) => {
        if (failing.reads.has(path)) throw new Error('The worker did not return the requested file.')
        const text = rootFiles.get(path)
        if (text === undefined) return null
        return { bytes: Buffer.from(text).subarray(offset, offset + length), total: Buffer.byteLength(text), version: 'part' }
      },
      listFiles: async (path) =>
        [...rootFiles.entries()]
          .filter(([at]) => at.startsWith(`${path}/`))
          .map(([at, text]) => ({ path: at.slice(path.length + 1), size: text.length })),
      startCommand: async ({ command, output, directory }) => {
        // A send of what the folder set aside: run in the repository that stands for it, as the worker runs it there.
        if (command.includes('refs/althar/set-aside/') && aside.in !== undefined) {
          let code = 0
          try {
            output(execFileSync('sh', ['-c', command], { cwd: aside.in, stdio: ['ignore', 'pipe', 'pipe'] }))
          } catch (error) {
            code = 1
            output((error as { stdout?: Buffer }).stdout ?? Buffer.alloc(0))
          }
          return {
            exit: Promise.resolve({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.EXITED, exitCode: code }),
            stop: async () => undefined,
          }
        }
        // A push of the task's branch from the folder: it goes, all of it committed there unless said otherwise.
        if (command.includes('althar-sent')) {
          asked.pushes.push(runId)
          output(Buffer.from(`althar-sent ${'c'.repeat(40)} none${failing.dirtyIn.has(directory) ? ' dirty' : ''}\n`))
          return {
            exit: Promise.resolve({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.EXITED, exitCode: 0 }),
            stop: async () => undefined,
          }
        }
        let done!: (exit: AgentManagedExit) => void
        const exited = new Promise<AgentManagedExit>((resolve) => {
          done = resolve
        })
        return {
          exit: exited,
          stop: async () => {
            if (failing.stops) throw new Error('The worker could not confirm that the command stopped.')
            asked.commandsStopped += 1
            done({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.STOPPED })
          },
        }
      },
      startHelper: async ({ providerId, directory }) => {
        asked.helpers.push({ providerId, directory })
        let done!: (exit: AgentManagedExit) => void
        const exited = new Promise<AgentManagedExit>((resolve, reject) => {
          done = resolve
          helpersLost.push(reject)
        })
        return {
          exit: exited,
          write: async () => undefined,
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
    wantAgents: () => {},
    wantServerPrograms: () => {},
    serverPrograms: () => undefined,
    relayNames: () => {},
    homeAddresses: () => {},
    keepRuns: (handlers) => {
      kept = handlers
    },
    connected: () => [
      {
        workerId,
        busy: false,
        sideBySide: true,
        running: asked.runs.length - asked.stopped.length,
        capabilities,
        ...(options.keepsFolders === true ? { keepsTaskFolders: true } : {}),
      },
    ],
    openTools: () => undefined,
    history: () => undefined,
    keepFolders: async (_worker, projectIds, folders) => {
      asked.keeps.push({ projectIds, folders })
      const lost = losing.shift()
      if (lost !== undefined) throw lost
      return { dropped: [], torn: tearing.splice(0) }
    },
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
    list: () => [
      {
        workerId,
        busy: false,
        sideBySide: true,
        capabilities,
        readiness: { sandbox: { starts: true }, tools: [], models: [], agents: [{ providerId: 'codex', starts: true }] },
      },
    ],
    start: async (_id, placement, start) => {
      asked.runs.push({
        providerId: placement.providerId,
        folderId: placement.folderId,
        keep: start?.keep === true,
        taskFolder: start?.taskFolder === true,
        ...(start?.teardown === undefined ? {} : { teardown: start.teardown }),
      })
      counter += 1
      asked.known.push(start?.checkout?.known ?? [])
      const runId = 'war_' + counter.toString().repeat(32).slice(0, 32)
      const agent = agentOf(runId, `/worker/${placement.folderId}`)
      if (aside.in === undefined) return agent
      const listed =
        aside.listed ??
        execFileSync('git', ['for-each-ref', '--format=%(refname) %(objectname)', 'refs/althar/set-aside/'], { cwd: aside.in })
          .toString()
          .split('\n')
          .filter((line) => line !== '')
          .map((line) => {
            const [name = '', commit = ''] = line.split(' ')
            return { runId: name.slice('refs/althar/set-aside/'.length), commit }
          })
      return listed.length === 0 ? agent : { ...agent, setAside: listed }
    },
  }
  return { pool, asked, rootFiles, agentOf, failing, ends, away, helpersLost, aside, losing, tearing, kept: () => kept }
}

/** The workspace's ledger as the worker port keeps it, the folders it keeps of each run included. */
const ledgerOf = (outstanding: Array<{ runId: string; folderId: string }> = []) => {
  const folders = new Map<string, string>()
  const lost = new Set<string>()
  const ledger: WorkerLedger = {
    workers: () => [{ workerId, projectIds: [projectId], name: 'hermes-box' }],
    revoke: () => undefined,
    outstanding: () => outstanding,
    folders: {
      keep: (runId, record) => {
        folders.set(runId, record)
        return true
      },
      drop: (runId) => void folders.delete(runId),
      of: (_worker, runId) => (lost.has(runId) ? undefined : folders.get(runId)),
      lose: (runId) => void lost.add(runId),
      lost: () =>
        [...lost].flatMap((runId) => {
          const record = folders.get(runId)
          return record === undefined ? [] : [{ runId, workerId, record }]
        }),
      forget: (runId) => {
        lost.delete(runId)
        folders.delete(runId)
      },
    },
  }
  return { ledger, folders, lost }
}

const openingOf = (
  worktree: string,
  folderId: string,
  repositories?: WorkerOpening['repositories'],
  teardown?: WorkerTeardown,
): Effect.Effect<WorkerOpening> =>
  Effect.succeed({
    folderId,
    worktree,
    providerId: 'codex',
    toolPort: 3200,
    ...(repositories === undefined ? {} : { repositories }),
    ...(teardown === undefined ? {} : { teardown }),
  })
/** The task's branch pushed from its folder on the worker, as the workspace asks before it ships, merges or moves it. */
const push = (worktree: string) => ({
  workerId,
  projectId,
  worktree,
  known: [],
})
const run = (worktree: string, folderId: string, id: string) => ({
  workerId,
  projectId,
  worktree,
  id,
  directory: '',
  command: 'bun run dev',
  output: () => undefined,
  opening: openingOf(worktree, folderId),
})

it.live('opens two tasks’ folders side by side on one worker, each with no agent of its own, kept through the workspace’s absence', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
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
        const record = JSON.parse([...folders.values()][0] ?? '{}') as {
          workspaceId?: string
          folderId?: string
          entries: Array<{ worktree: string; base: { head: string } }>
          pushed?: true
        }
        assert.match(record.entries[0]?.base.head ?? '', /^[0-9a-f]{40}$/)
        // Its folder's id under the key every release keeps it by, so a release before or after this one takes it up.
        assert.include([one, two], record.workspaceId)
        assert.isUndefined(record.folderId)
        // What ran there since isn't pushed: as the workspace keeps it, taken up again it stays open until a push.
        assert.isUndefined(record.pushed)
      }),
    )
    // Each run ended: both folders stay open there, idle, each checkout the task's own copy of what ran in it.
    assert.deepStrictEqual(worker.asked.stopped, [])
    assert.isTrue(service.holds!({ workerId, projectId, worktree: first }))
    assert.isTrue(service.holds!({ workerId, projectId, worktree: second }))
    // Each pushed from there, all of it: nothing of either task holds the worker, and both folders closed there.
    yield* service.pushFrom!(push(first))
    yield* service.pushFrom!(push(second))
    yield* waitFor(() => worker.asked.stopped.length === 2)
    assert.strictEqual(worker.asked.pushes.length, 2)
  }),
)

it.live('opens a task’s own folder on a worker that keeps them, and tells it which to keep as the task opens there and settles', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const { ledger } = ledgerOf()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    // Another task of the project placed there, its folder closed: the runtime finds it so.
    const elsewhere = [{ projectId, folderId: 'ws_' + 'e'.repeat(32) }]
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: elsewhere }))
    const worktree = repository()
    const folderId = 'ws_' + 'd'.repeat(32)
    yield* Effect.scoped(service.startCommand!(run(worktree, folderId, 'proc_' + '1'.repeat(32))))
    assert.isTrue(worker.asked.runs[0]?.taskFolder)
    // Open there, it keeps the task's folder with those of the tasks placed there.
    yield* waitFor(() => worker.asked.keeps.length === 1)
    assert.deepStrictEqual(worker.asked.keeps[0], { projectIds: [projectId], folders: [...elsewhere, { projectId, folderId }] })
    // Settled, its run there stops, and the worker keeps only the others: it lets the task's folder go.
    service.settleFolders!([worktree])
    yield* waitFor(() => worker.asked.stopped.length === 1 && worker.asked.keeps.length === 2)
    assert.deepStrictEqual(worker.asked.keeps[1], { projectIds: [projectId], folders: elsewhere })
  }),
)

it.live('tells a worker again which folders to keep where its connection went before it answered', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const { ledger } = ledgerOf()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    worker.losing.push(new WorkerGone('The worker’s connection ended.'))
    service.settleFolders!([])
    yield* waitFor(() => worker.asked.keeps.length === 2)
  }),
)

it.live('sends a task’s folder its teardown as it opens, and hears how it went as the worker lets the folder go', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const { ledger } = ledgerOf()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    const said: Array<{ workerId: string; torn: ReadonlyArray<WorkerTorn> }> = []
    service.tornOn!(async (from, torn) => void said.push({ workerId: from, torn }))
    const worktree = repository()
    const folderId = 'ws_' + 'd'.repeat(32)
    const teardown = { directory: '', commands: ['docker compose down --volumes'] }
    yield* Effect.scoped(
      service.startCommand!({
        ...run(worktree, folderId, 'proc_' + '1'.repeat(32)),
        opening: openingOf(worktree, folderId, undefined, teardown),
      }),
    )
    // The teardown recorded now goes with the folder: the worker keeps the latest it is sent.
    assert.deepStrictEqual(worker.asked.runs[0]?.teardown, teardown)
    yield* waitFor(() => worker.asked.keeps.length === 1)
    // Settled, the worker lets it go, torn down first: the runtime hears how it went.
    const torn = { projectId, folderId, repositories: [{ folderId, code: 1, timedOut: false, printed: 'no such service' }] }
    worker.tearing.push(torn)
    service.settleFolders!([worktree])
    yield* waitFor(() => said.length === 1)
    assert.deepStrictEqual(said, [{ workerId, torn: [torn] }])
  }),
)

/** The task's branch to go up to its code host, with the sign-in the workspace lends for it. */
const shipping = (worktree: string, commit: string) => ({
  workerId,
  projectId,
  worktree,
  url: 'https://github.com/meridian/api.git',
  header: 'Authorization: Basic eDp5',
  commit,
  branch: 'althar/retry-checkout',
})
const head = (worktree: string) => execFileSync('git', ['rev-parse', 'HEAD'], { cwd: worktree }).toString().trim()

it.live('pushes a task’s branch from its own folder on the worker that keeps it, what the workspace made of it brought there first', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const service = workerExecution(
      () => worker.pool,
      () => ledgerOf().ledger,
    )
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    const worktree = repository()
    const folderId = 'ws_' + 'd'.repeat(32)
    yield* Effect.scoped(service.startCommand!(run(worktree, folderId, 'proc_' + '1'.repeat(32))))
    const runId = 'war_' + '1'.repeat(32)
    // What the folder there has already goes up from it as it is: nothing is brought.
    const sent = head(worktree)
    assert.strictEqual(yield* service.pushBranch!(shipping(worktree, sent)), 'pushed')
    assert.deepStrictEqual(worker.asked.brought, [])
    const { workerId: _worker, projectId: _project, worktree: _worktree, ...asked } = shipping(worktree, sent)
    assert.deepStrictEqual(worker.asked.branchPushes, [{ runId, ...asked }])
    // The workspace credits its commits, which rewrites them: the new commit goes there first, then up from there, leased.
    execFileSync('git', ['-c', 'user.name=Althar', '-c', 'user.email=althar@althar.test', 'commit', '-q', '--amend', '-m', 'Retry'], {
      cwd: worktree,
    })
    const credited = head(worktree)
    assert.strictEqual(yield* service.pushBranch!({ ...shipping(worktree, credited), lease: sent }), 'pushed')
    assert.deepStrictEqual(worker.asked.brought, [['refs/althar/pushing/althar/retry-checkout']])
    assert.deepInclude(worker.asked.branchPushes[1], { runId, commit: credited, lease: sent })
    // Refused there, it says so in git's words: nothing goes up from the workspace behind it.
    worker.failing.push = '! [rejected] althar/retry-checkout -> althar/retry-checkout (fetch first)'
    const refused = yield* Effect.flip(service.pushBranch!(shipping(worktree, credited)))
    assert.instanceOf(refused, WorkerPushFailed)
    assert.strictEqual(refused.why, 'refused')
    assert.include(refused.said, 'fetch first')
    // The folder stays open for its task, idle: a push neither holds it nor lets it go.
    assert.isTrue(service.holds!({ workerId, projectId, worktree }))
  }),
)

it.live('opens a task’s folder its worker keeps for a push where nothing of the task is open there, and lets it go after', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const service = workerExecution(
      () => worker.pool,
      () => ledgerOf().ledger,
    )
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    const worktree = repository()
    const folderId = 'ws_' + 'd'.repeat(32)
    // The runtime finds how the task's folder opens there, as a command's would; none for a task it doesn't know.
    service.openingOn!(async (asked) => (asked === worktree ? Effect.runPromise(openingOf(worktree, folderId)) : null))
    assert.strictEqual(yield* service.pushBranch!(shipping(repository(), 'a'.repeat(40))), 'here')
    assert.deepStrictEqual(worker.asked.runs, [])
    assert.strictEqual(yield* service.pushBranch!(shipping(worktree, head(worktree))), 'pushed')
    assert.deepStrictEqual(
      worker.asked.runs.map(({ folderId, taskFolder }) => ({ folderId, taskFolder })),
      [{ folderId, taskFolder: true }],
    )
    assert.strictEqual(worker.asked.branchPushes.length, 1)
    // Opened for the push alone, from the workspace's copy: it has nothing more, so it closes once the push is done.
    yield* waitFor(() => worker.asked.stopped.length === 1)
    assert.isFalse(service.holds!({ workerId, projectId, worktree }))
  }),
)

it.live('brings back what a task’s folder on its worker set aside, deletes it there once here, and says where it is kept', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const service = workerExecution(
      () => worker.pool,
      () => ledgerOf().ledger,
    )
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    const told: Array<WorkerSetAside> = []
    service.setAsideOn!(async (kept) => void told.push(kept))
    const gitIn = (cwd: string, ...args: Array<string>) =>
      execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })
        .toString()
        .trim()
    // The workspace's copy, on the task's branch, and the last it took from the folder there, which it had moved past.
    const worktree = repository()
    gitIn(worktree, 'checkout', '-q', '-b', 'althar/retry-checkout')
    const came = gitIn(worktree, 'commit-tree', `${head(worktree)}^{tree}`, '-p', head(worktree), '-m', 'Came from there')
    gitIn(worktree, 'update-ref', 'refs/remotes/althar-worker/althar/retry-checkout', came)
    // The folder there, as the worker left it after a crash: a file changed and one new, set aside by an earlier run that
    // stopped before it was ready, so never came back.
    const there = repository()
    writeFileSync(join(there, 'README.md'), '# Changed there\n')
    writeFileSync(join(there, 'lost.txt'), 'only there\n')
    gitIn(there, 'add', '--all')
    const ref = `refs/althar/set-aside/war_${'a'.repeat(32)}`
    const kept = gitIn(there, 'stash', 'create')
    gitIn(there, 'update-ref', ref, kept)
    worker.aside.in = there
    yield* Effect.scoped(service.startCommand!(run(worktree, 'ws_' + 'd'.repeat(32), 'proc_' + '1'.repeat(32))))
    // The workspace named what it has of where the folder may be: its own head, and the last it took from there.
    assert.deepStrictEqual(worker.asked.known, [[head(worktree), came]])
    // What was set aside there is here, under the same ref, all of it; and only then is it deleted there.
    assert.strictEqual(gitIn(worktree, 'rev-parse', ref), kept)
    assert.strictEqual(gitIn(worktree, 'show', `${ref}:lost.txt`), 'only there')
    assert.deepStrictEqual(told, [{ workerId, worktree, directory: '', ref, came: true }])
    assert.strictEqual(gitIn(there, 'for-each-ref', 'refs/althar/set-aside/'), '')
    // Said again as the folder opens, as where the worker stopped before it was deleted there: here already, it is only
    // deleted there, and nothing more is said.
    gitIn(there, 'update-ref', ref, kept)
    const beside = join(mkdtempSync(join(tmpdir(), 'althar-beside-')), 'copy')
    gitIn(worktree, 'worktree', 'add', '-q', '-b', 'beside', beside)
    yield* Effect.scoped(service.startCommand!(run(beside, 'ws_' + 'f'.repeat(32), 'proc_' + '3'.repeat(32))))
    assert.lengthOf(told, 1)
    assert.strictEqual(gitIn(there, 'for-each-ref', 'refs/althar/set-aside/'), '')
    // One that can't come says why, and stays there.
    const other = repository()
    worker.aside.listed = [{ runId: 'war_' + '2'.repeat(32), commit: 'f'.repeat(40) }]
    yield* Effect.scoped(service.startCommand!(run(other, 'ws_' + 'e'.repeat(32), 'proc_' + '2'.repeat(32))))
    assert.lengthOf(told, 2)
    assert.deepInclude(told[1], { worktree: other, ref: `refs/althar/set-aside/war_${'2'.repeat(32)}` })
    assert.notStrictEqual(told[1]?.came, true)
    assert.strictEqual(gitIn(other, 'for-each-ref', 'refs/althar/set-aside/'), '')
  }),
)

it.live('leaves the push of a task’s branch to the workspace where its worker doesn’t keep task folders, and refuses it while away', () =>
  Effect.gen(function* () {
    const older = newerWorker()
    const service = workerExecution(
      () => older.pool,
      () => ledgerOf().ledger,
    )
    const worktree = repository()
    yield* Effect.scoped(service.startCommand!(run(worktree, 'ws_' + 'd'.repeat(32), 'proc_' + '1'.repeat(32))))
    // A run's own folder there isn't the task's: the workspace's copy, which has all of its work by then, goes up.
    assert.strictEqual(yield* service.pushBranch!(shipping(worktree, head(worktree))), 'here')
    const keeping = newerWorker({ keepsFolders: true })
    const other = workerExecution(
      () => keeping.pool,
      () => ledgerOf().ledger,
    )
    other.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    yield* Effect.scoped(other.startCommand!(run(worktree, 'ws_' + 'd'.repeat(32), 'proc_' + '1'.repeat(32))))
    // Away, it can't push from there now; the runtime says what then.
    keeping.away.add('war_' + '1'.repeat(32))
    const away = yield* Effect.flip(other.pushBranch!(shipping(worktree, head(worktree))))
    assert.strictEqual(away.why, 'away')
    assert.deepStrictEqual(keeping.asked.branchPushes, [])
  }),
)

it.live('opens a run’s own folder on a worker that doesn’t keep task folders, and tells it none to keep', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const service = workerExecution(
      () => worker.pool,
      () => ledgerOf().ledger,
    )
    service.ownedOn!(async () => ({ projectIds: [projectId], folders: [] }))
    const worktree = repository()
    yield* Effect.scoped(service.startCommand!(run(worktree, 'ws_' + 'd'.repeat(32), 'proc_' + '1'.repeat(32))))
    service.settleFolders!([worktree])
    yield* waitFor(() => worker.asked.stopped.length === 1)
    assert.isFalse(worker.asked.runs[0]?.taskFolder)
    assert.deepStrictEqual(worker.asked.keeps, [])
  }),
)

it.live(
  'takes up a folder its worker kept while the workspace restarted, its work still there, and closes it once a push takes it all',
  () =>
    Effect.gen(function* () {
      const worker = newerWorker()
      const { ledger, folders } = ledgerOf()
      const worktree = repository()
      const folderId = 'ws_' + 'd'.repeat(32)
      // Before the restart: the folder opened for a command, which is still going as the workspace goes.
      const before = workerExecution(
        () => worker.pool,
        () => ledger,
      )
      const scope = yield* Scope.make()
      yield* before.startCommand!(run(worktree, folderId, 'proc_' + '3'.repeat(32))).pipe(Scope.provide(scope))
      const [runId] = [...folders.keys()]
      assert.isDefined(runId)
      const assignment: AgentRunAssignment = { runId: runId!, projectId, folderId, providerId: '' }
      // The workspace restarts: a new one, its tools' port said, and the worker's stream gives it the folder it kept.
      const after = workerExecution(
        () => worker.pool,
        () => ledger,
        undefined,
        Duration.millis(200),
      )
      const kept = after.kept!
      assert.strictEqual(kept.wants(workerId, assignment), 'wait', 'Not without its tools’ port, and not stopped meanwhile')
      after.workspaceTools!(3200)
      assert.deepStrictEqual(kept.wants(workerId, assignment), { toolPort: 3200 })
      // One whose worktree here is gone, the workspace doesn't take up: it is reconciled, so stopped.
      assert.isUndefined(kept.wants(workerId, { ...assignment, runId: 'war_' + 'f'.repeat(32) }))
      kept.taken(workerId, assignment, worker.agentOf(runId!, '/worker/kept'))
      yield* waitFor(() => after.holds!({ workerId, projectId, worktree }))
      // A command run again joins it as it was: no new folder there.
      const runs = worker.asked.runs.length
      yield* Effect.scoped(after.startCommand!(run(worktree, folderId, 'proc_' + '4'.repeat(32))))
      assert.strictEqual(worker.asked.runs.length, runs)
      // With nothing using it, it stays all the same: its work there isn't pushed, and the worker's checkout has it (that a
      // folder stays open until a push takes its work is held in workerWorkspaceHold's tests).
      assert.notInclude(worker.asked.stopped, runId!)
      assert.isTrue(after.holds!({ workerId, projectId, worktree }))
      // Pushed from there, all of it: it closes.
      yield* after.pushFrom!(push(worktree))
      assert.deepStrictEqual(worker.asked.pushes, [runId!])
      yield* waitFor(() => worker.asked.stopped.includes(runId!))
      assert.isFalse(after.holds!({ workerId, projectId, worktree }))
      yield* Scope.close(scope, Exit.void)
    }),
)

/** A change to a worktree's README as a worker sends it: its patch against `from` (its HEAD's tree), and the tree after. */
const changeOf = (worktree: string, text: string, from?: string) => {
  const git = (args: Array<string>, env: Record<string, string> = {}) =>
    execFileSync('git', args, { cwd: worktree, env: { ...process.env, ...env } })
      .toString()
      .trim()
  const base = { head: git(['rev-parse', 'HEAD']), tree: from ?? git(['rev-parse', 'HEAD^{tree}']) }
  const index = join(mkdtempSync(join(tmpdir(), 'althar-index-')), 'index')
  const blob = execFileSync('git', ['hash-object', '-w', '--stdin'], { cwd: worktree, input: text }).toString().trim()
  git(['read-tree', base.tree], { GIT_INDEX_FILE: index })
  git(['update-index', '--cacheinfo', `100644,${blob},README.md`], { GIT_INDEX_FILE: index })
  const tree = git(['write-tree'], { GIT_INDEX_FILE: index })
  const patch = execFileSync('git', ['diff', '--binary', base.tree, tree], { cwd: worktree })
  return { base, tree, patch }
}
/** What came of a checkout, whole, as the worker pool hands it on. */
const broughtOf = (change: ReturnType<typeof changeOf>, folderId = '') => ({
  folderId,
  tree: change.tree,
  head: change.base.head,
  patch: change.patch,
  commits: Buffer.alloc(0),
  release: () => undefined,
})
/** A kept folder's record, as the workspace keeps it, of one repository or a set's. */
const recordOf = (entries: ReadonlyArray<Record<string, unknown>>) =>
  JSON.stringify({ projectId, workspaceId: 'ws_' + 'a'.repeat(32), entries })
const headOf = (worktree: string) => ({
  head: execFileSync('git', ['rev-parse', 'HEAD'], { cwd: worktree }).toString().trim(),
  tree: execFileSync('git', ['rev-parse', 'HEAD^{tree}'], { cwd: worktree }).toString().trim(),
})

it.live(
  'brings a task’s last changes back as its worker reconciles the folder it came back without, before the task opens there again',
  () =>
    Effect.gen(function* () {
      const worker = newerWorker()
      const { ledger, folders, lost } = ledgerOf()
      const worktree = repository()
      const folderId = 'ws_' + 'b'.repeat(32)
      const service = workerExecution(
        () => worker.pool,
        () => ledger,
        undefined,
        Duration.hours(1),
      )
      const scope = yield* Scope.make()
      yield* service.startCommand!(run(worktree, folderId, 'proc_' + '6'.repeat(32))).pipe(Scope.provide(scope))
      const [runId] = [...folders.keys()]
      // Mid-turn, the worker restarts: its folder's run there ends without the workspace asking.
      worker.ends.get(runId!)?.()
      // Gone: the workspace says its copy is behind the folder its worker keeps.
      yield* waitFor(() => service.behind!(worktree) !== undefined)
      const change = changeOf(worktree, '# Meridian\nEdited on the worker before it restarted.\n')
      // Back without it: as the worker reconciles the run, the workspace asks for its checkout from what it last took of it.
      const pending = service.kept!.bringBack!(workerId, runId!)
      // As the worker pool says it lost the run: not while its changes are on their way.
      service.kept!.lost(workerId, runId!)
      assert.strictEqual(lost.size, 0)
      const bringing = yield* Effect.promise(() => Promise.resolve(pending))
      assert.deepStrictEqual(bringing?.asked, [
        { folderId: '', directory: '', baseTree: change.base.tree, baseHead: change.base.head, holds: yield* heldCommits(worktree) },
      ])
      assert.isUndefined(bringing?.canvases)
      // The task opening there again meanwhile waits for them: its lead starts from all its work.
      const runs = worker.asked.runs.length
      const reopening = Effect.runFork(Effect.scoped(service.startCommand!(run(worktree, folderId, 'proc_' + '7'.repeat(32)))))
      for (let turn = 0; turn < 50; turn += 1) yield* Effect.yieldNow
      assert.strictEqual(worker.asked.runs.length, runs)
      let released = false
      const workspace = yield* Effect.promise(() =>
        bringing!.take({
          kind: 'whole',
          checkouts: [
            {
              ...broughtOf(change),
              release: () => {
                released = true
              },
            },
          ],
        }),
      )
      // All of it back: its end may be recorded, and the worker remove the folder.
      assert.isTrue(workspace)
      assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nEdited on the worker before it restarted.\n')
      assert.isTrue(released)
      assert.isUndefined(service.behind!(worktree))
      assert.strictEqual(lost.size, 0)
      yield* Fiber.join(reopening)
      assert.strictEqual(worker.asked.runs.length, runs + 1)
      yield* Scope.close(scope, Exit.void)
    }),
)

it.live('keeps a task’s last changes on its worker where they don’t all come, asks for them again, and says so meanwhile', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders, lost } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '5'.repeat(32)
    const base = headOf(worktree)
    folders.set(runId, recordOf([{ worktree, directory: '', base }]))
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const first = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    service.kept!.lost(workerId, runId)
    // Damaged, unavailable, or the stream ended first: its end isn't recorded, and nothing is said lost.
    assert.isFalse(yield* Effect.promise(() => first!.take({ kind: 'short', why: 'The changes the worker sent arrived damaged.' })))
    assert.strictEqual(lost.size, 0)
    assert.isTrue(folders.has(runId))
    assert.include(service.behind!(worktree), 'arrived damaged')
    assert.include(service.behind!(worktree), 'come back as it reconnects')
    // Asked for again, as the worker comes back: this time they come.
    const change = changeOf(worktree, '# Meridian\nAt last.\n')
    const again = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    assert.deepStrictEqual(again?.asked, [
      { folderId: '', directory: '', baseTree: base.tree, baseHead: base.head, holds: yield* heldCommits(worktree) },
    ])
    assert.isTrue(yield* Effect.promise(() => again!.take({ kind: 'whole', checkouts: [broughtOf(change)] })))
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nAt last.\n')
    assert.isUndefined(service.behind!(worktree))
  }),
)

it.live('keeps a task’s last changes beside its checkout where that moved on meanwhile, and says where', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '4'.repeat(32)
    folders.set(runId, recordOf([{ worktree, directory: '', base: headOf(worktree) }]))
    const change = changeOf(worktree, '# Meridian\nEdited on the worker.\n')
    // The person edited the task here meanwhile.
    writeFileSync(join(worktree, 'README.md'), '# Meridian\nEdited on the workspace.\n')
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    // Kept in its repository rather than lost: its end may be recorded.
    assert.isTrue(yield* Effect.promise(() => bringing!.take({ kind: 'whole', checkouts: [broughtOf(change)] })))
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nEdited on the workspace.\n')
    const ref = `refs/althar/kept/${runId}`
    assert.strictEqual(
      execFileSync('git', ['show', `${ref}:README.md`], { cwd: worktree }).toString(),
      '# Meridian\nEdited on the worker.\n',
    )
    assert.include(service.behind!(worktree), ref)
    // Settled: asked for again, it isn't.
    const again = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    assert.isUndefined(again)
  }),
)

it.live('asks from where a sync the workspace was taking in as it went got to', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '3'.repeat(32)
    const base = headOf(worktree)
    // A sync's files landed here as the workspace went, before it could say so: its record still says pending.
    const synced = changeOf(worktree, '# Meridian\nSynced.\n')
    writeFileSync(join(worktree, 'README.md'), '# Meridian\nSynced.\n')
    folders.set(runId, recordOf([{ worktree, directory: '', base, pending: { head: base.head, tree: synced.tree } }]))
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    assert.deepStrictEqual(bringing?.asked, [
      { folderId: '', directory: '', baseTree: synced.tree, baseHead: base.head, holds: yield* heldCommits(worktree) },
    ])
    // What the worker did after that comes back on it.
    const change = changeOf(worktree, '# Meridian\nSynced, then more.\n', synced.tree)
    assert.isTrue(yield* Effect.promise(() => bringing!.take({ kind: 'whole', checkouts: [broughtOf(change)] })))
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nSynced, then more.\n')
  }),
)

it.live('doesn’t take a sync refused before it wrote, or an edit here since, for one that landed', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '8'.repeat(32)
    const base = headOf(worktree)
    // A sync kept as pending, then refused or cut short before it wrote, and the person's edit here instead.
    const synced = changeOf(worktree, '# Meridian\nSynced.\n')
    writeFileSync(join(worktree, 'README.md'), '# Meridian\nEdited on the workspace.\n')
    folders.set(runId, recordOf([{ worktree, directory: '', base, pending: { head: base.head, tree: synced.tree } }]))
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    // Asked from what the workspace last took: the worker's changes since then all come.
    assert.deepStrictEqual(bringing?.asked, [
      { folderId: '', directory: '', baseTree: base.tree, baseHead: base.head, holds: yield* heldCommits(worktree) },
    ])
    const change = changeOf(worktree, '# Meridian\nSynced, then more.\n')
    assert.isTrue(yield* Effect.promise(() => bringing!.take({ kind: 'whole', checkouts: [broughtOf(change)] })))
    // Not over the person's edit: beside it, whole.
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nEdited on the workspace.\n')
    assert.strictEqual(
      execFileSync('git', ['show', `refs/althar/kept/${runId}:README.md`], { cwd: worktree }).toString(),
      '# Meridian\nSynced, then more.\n',
    )
  }),
)

it.live('keeps a task’s last changes on its worker, not beside its checkout, where they couldn’t land though it hadn’t moved', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '9'.repeat(32)
    const base = headOf(worktree)
    folders.set(runId, recordOf([{ worktree, directory: '', base }]))
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    // Its patch won't land on the checkout here, which still stands where it started (as git failing would).
    const change = changeOf(worktree, '# Meridian\nEdited on the worker.\n')
    assert.isFalse(
      yield* Effect.promise(() => bringing!.take({ kind: 'whole', checkouts: [{ ...broughtOf(change), tree: 'f'.repeat(40) }] })),
    )
    assert.include(service.behind!(worktree), 'couldn’t take them in')
    assert.notInclude(service.behind!(worktree), 'changed meanwhile')
    assert.throws(() => execFileSync('git', ['rev-parse', '--verify', `refs/althar/kept/${runId}`], { cwd: worktree, stdio: 'pipe' }))
    // Not settled: asked for again, from where it was.
    const again = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    assert.deepStrictEqual(again?.asked, [
      { folderId: '', directory: '', baseTree: base.tree, baseHead: base.head, holds: yield* heldCommits(worktree) },
    ])
    assert.isTrue(yield* Effect.promise(() => again!.take({ kind: 'whole', checkouts: [broughtOf(change)] })))
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nEdited on the worker.\n')
  }),
)

it.live('asks a worker back on another stream only once the last try’s changes have landed, from where it left them', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + 'a'.repeat(32)
    folders.set(runId, recordOf([{ worktree, directory: '', base: headOf(worktree) }]))
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const first = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    const change = changeOf(worktree, '# Meridian\nLanded on the first try.\n')
    // Still landing as the worker's stream drops and it comes back on another.
    const landing = first!.take({ kind: 'whole', checkouts: [broughtOf(change)] })
    const second = service.kept!.bringBack!(workerId, runId)
    assert.instanceOf(second, Promise)
    const again = yield* Effect.promise(() => Promise.resolve(second))
    // Asked once the first try was over, from where it left the folder's record: all of it back, nothing left to ask.
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nLanded on the first try.\n')
    assert.isUndefined(again)
    assert.isTrue(yield* Effect.promise(() => landing))
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\nLanded on the first try.\n')
  }),
)

it.live(
  'lands nothing of a run whose project no longer grants its worker the run, and says the workspace’s copy is its last checkpoint',
  () =>
    Effect.gen(function* () {
      const worker = newerWorker()
      const { ledger, folders, lost } = ledgerOf()
      const worktree = repository()
      const runId = 'war_' + 'b'.repeat(32)
      folders.set(runId, recordOf([{ worktree, directory: '', base: headOf(worktree) }]))
      const service = workerExecution(
        () => worker.pool,
        () => ledger,
      )
      const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
      const change = changeOf(worktree, '# Meridian\nEdited on the worker.\n')
      // Withdrawn as they came: nothing lands, and its end isn't recorded on this try.
      assert.isFalse(yield* Effect.promise(() => bringing!.take({ kind: 'whole', checkouts: [broughtOf(change)] }, () => false)))
      assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), '# Meridian\n')
      // Asked again, the pool knows it at once: its stop is recorded, nothing of it landing.
      const again = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
      service.kept!.lost(workerId, runId)
      assert.isTrue(yield* Effect.promise(() => again!.take({ kind: 'withdrawn' })))
      assert.isTrue(lost.has(runId))
      assert.include(service.behind!(worktree), 'stopped keeping the task’s folder')
    }),
)

it.live('brings back a repository set’s canvases kept through a while away without undoing what the workspace did meanwhile', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const root = mkdtempSync(join(tmpdir(), 'althar-set-'))
    const api = join(root, 'api')
    const web = join(root, 'web')
    cpSync(repository(), api, { recursive: true })
    cpSync(repository(), web, { recursive: true })
    const [apiId, webId] = ['ws_' + '1'.repeat(32), 'ws_' + '2'.repeat(32)]
    const runId = 'war_' + 'c'.repeat(32)
    const canvas = (path: string, text?: string) => {
      const file = join(root, '.althar/canvases', path)
      if (text === undefined) return readFileSync(file, 'utf8')
      mkdirSync(dirname(file), { recursive: true })
      writeFileSync(file, text)
      return text
    }
    const digest = (text: string) => createHash('sha256').update(text).digest('hex')
    // Where the workspace and the worker last agreed.
    const agreed = { login: 'Login', notes: 'Notes', flow: 'Flow' }
    for (const [name, text] of Object.entries(agreed)) canvas(`${name}/index.html`, text)
    folders.set(
      runId,
      JSON.stringify({
        projectId,
        workspaceId: 'ws_' + 'a'.repeat(32),
        entries: [
          { worktree: api, directory: 'api', workspaceId: apiId, base: headOf(api) },
          { worktree: web, directory: 'web', workspaceId: webId, base: headOf(web) },
        ],
        canvases: Object.fromEntries(Object.entries(agreed).map(([name, text]) => [`.althar/canvases/${name}/index.html`, digest(text)])),
      }),
    )
    // Meanwhile, here: the lead went on elsewhere, changing two and drawing a new one.
    canvas('login/index.html', 'Login, changed here')
    canvas('flow/index.html', 'Flow, changed here')
    canvas('fresh/index.html', 'Drawn here')
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    assert.isTrue(bringing?.canvases)
    // The worker's copy: login changed there too, notes changed only there, flow as they agreed, and no fresh one.
    assert.isTrue(
      yield* Effect.promise(() =>
        bringing!.take({
          kind: 'whole',
          checkouts: [],
          canvases: new Map([
            ['login/index.html', Buffer.from('Login, changed on the worker')],
            ['notes/index.html', Buffer.from('Notes, changed on the worker')],
            ['flow/index.html', Buffer.from('Flow')],
          ]),
        }),
      ),
    )
    // Changed on both: the workspace's stays, the worker's beside it.
    assert.strictEqual(canvas('login/index.html'), 'Login, changed here')
    assert.strictEqual(canvas('login/index.worker.html'), 'Login, changed on the worker')
    // Changed only there: taken.
    assert.strictEqual(canvas('notes/index.html'), 'Notes, changed on the worker')
    // Changed only here: stays.
    assert.strictEqual(canvas('flow/index.html'), 'Flow, changed here')
    // Not on the worker: not removed.
    assert.strictEqual(canvas('fresh/index.html'), 'Drawn here')
  }),
)

it.live('brings a repository set’s canvases back with its repositories’ changes', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const root = mkdtempSync(join(tmpdir(), 'althar-set-'))
    const api = join(root, 'api')
    const web = join(root, 'web')
    cpSync(repository(), api, { recursive: true })
    cpSync(repository(), web, { recursive: true })
    const [apiId, webId] = ['ws_' + '1'.repeat(32), 'ws_' + '2'.repeat(32)]
    const runId = 'war_' + '2'.repeat(32)
    folders.set(
      runId,
      recordOf([
        { worktree: api, directory: 'api', workspaceId: apiId, base: headOf(api) },
        { worktree: web, directory: 'web', workspaceId: webId, base: headOf(web) },
      ]),
    )
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    assert.isTrue(bringing?.canvases)
    assert.deepStrictEqual(
      bringing?.asked.map(({ folderId, directory }) => [folderId, directory]),
      [
        [apiId, 'api'],
        [webId, 'web'],
      ],
    )
    const apiChange = changeOf(api, '# Meridian\nThe API, edited.\n')
    const webChange = changeOf(web, '# Meridian\nThe web, edited.\n')
    const workspace = yield* Effect.promise(() =>
      bringing!.take({
        kind: 'whole',
        checkouts: [broughtOf(apiChange, apiId), broughtOf(webChange, webId)],
        canvases: new Map([['login-flow/index.html', Buffer.from('<h1>Login, drawn on the worker</h1>')]]),
      }),
    )
    assert.isTrue(workspace)
    assert.strictEqual(readFileSync(join(web, 'README.md'), 'utf8'), '# Meridian\nThe web, edited.\n')
    assert.strictEqual(readFileSync(join(root, '.althar/canvases/login-flow/index.html'), 'utf8'), '<h1>Login, drawn on the worker</h1>')
    // All of it back, its record goes. Another run of the set, whose worker has no canvases' folder: the workspace's stay.
    const next = 'war_' + '7'.repeat(32)
    folders.set(
      next,
      recordOf([
        { worktree: api, directory: 'api', workspaceId: apiId, base: { head: apiChange.base.head, tree: apiChange.tree } },
        { worktree: web, directory: 'web', workspaceId: webId, base: { head: webChange.base.head, tree: webChange.tree } },
      ]),
    )
    const again = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, next)))
    const more = changeOf(web, '# Meridian\nThe web, edited again.\n', webChange.tree)
    const still = changeOf(api, '# Meridian\nThe API, edited.\n', apiChange.tree)
    assert.isTrue(yield* Effect.promise(() => again!.take({ kind: 'whole', checkouts: [broughtOf(still, apiId), broughtOf(more, webId)] })))
    assert.strictEqual(readFileSync(join(web, 'README.md'), 'utf8'), '# Meridian\nThe web, edited again.\n')
    assert.isTrue(existsSync(join(root, '.althar/canvases/login-flow/index.html')))
  }),
)

it.live('says the workspace’s copy is from its last checkpoint where a worker of an older release sends nothing back', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders, lost } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '1'.repeat(32)
    folders.set(runId, recordOf([{ worktree, directory: '', base: headOf(worktree) }]))
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const bringing = yield* Effect.promise(() => Promise.resolve(service.kept!.bringBack!(workerId, runId)))
    service.kept!.lost(workerId, runId)
    // As before: its end is recorded as it says it.
    assert.isTrue(yield* Effect.promise(() => bringing!.take({ kind: 'older' })))
    assert.isTrue(lost.has(runId))
    assert.include(service.behind!(worktree), 'stopped keeping the task’s folder')
  }),
)

it.live('closes a folder of two repositories only once each is pushed, not its first: the second’s work stays there with it', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const api = repository()
    const web = repository()
    const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()
    const baseOf = (worktree: string) => ({ head: git(worktree, 'rev-parse', 'HEAD'), tree: git(worktree, 'rev-parse', 'HEAD^{tree}') })
    const apiId = 'ws_' + '5'.repeat(32)
    const webId = 'ws_' + '6'.repeat(32)
    // A folder of both, kept by its worker through a restart of the workspace, what ran there not pushed.
    const runId = 'war_' + '9'.repeat(32)
    folders.set(
      runId,
      JSON.stringify({
        projectId,
        workspaceId: apiId,
        entries: [
          { worktree: api, directory: 'api', workspaceId: apiId, base: baseOf(api) },
          { worktree: web, directory: 'web', workspaceId: webId, base: baseOf(web) },
        ],
      }),
    )
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.zero,
    )
    service.workspaceTools!(3200)
    const assignment: AgentRunAssignment = { runId, projectId, folderId: apiId, providerId: '' }
    assert.deepStrictEqual(service.kept!.wants(workerId, assignment), { toolPort: 3200, repositories: [apiId, webId] })
    service.kept!.taken(workerId, assignment, worker.agentOf(runId, '/worker/kept'))
    yield* waitFor(() => service.holds!({ workerId, projectId, worktree: web }))
    // As the workspace keeps it, through another restart: whether all of its work there is pushed, which lets it close.
    const pushed = () => (JSON.parse(folders.get(runId) ?? '{}') as { readonly pushed?: true }).pushed === true
    // The first pushed clean, nothing running: not pushed yet, as the second's work there isn't, so the folder stays.
    worker.failing.dirtyIn.add('web')
    yield* service.pushFrom!(push(api))
    assert.isFalse(pushed())
    assert.notInclude(worker.asked.stopped, runId)
    assert.isTrue(service.holds!({ workerId, projectId, worktree: web }))
    // The second with work not committed there: still not, and a push from it is the worker's, not "here".
    assert.deepInclude(yield* service.pushFrom!(push(web)), { dirty: true })
    assert.isFalse(pushed())
    assert.notInclude(worker.asked.stopped, runId)
    // All of the second committed and pushed too: now it is, and it closes.
    worker.failing.dirtyIn.delete('web')
    yield* service.pushFrom!(push(web))
    assert.isTrue(pushed())
    yield* waitFor(() => worker.asked.stopped.includes(runId))
    assert.isFalse(service.holds!({ workerId, projectId, worktree: web }))
  }),
)

it.live('brings refs the workspace brought a kept folder meanwhile before it is taken up, so a lead joining it finds them', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const main = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: worktree }).toString().trim()
    execFileSync('git', ['update-ref', 'refs/remotes/origin/main', main], { cwd: worktree })
    const folderId = 'ws_' + 'c'.repeat(32)
    const before = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const scope = yield* Scope.make()
    yield* before.startCommand!(run(worktree, folderId, 'proc_' + '5'.repeat(32))).pipe(Scope.provide(scope))
    const [runId] = [...folders.keys()]
    const assignment: AgentRunAssignment = { runId: runId!, projectId, folderId, providerId: '' }
    const after = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      // Held long enough after it is taken up for the bring asked meanwhile to reach it, on a slow computer too.
      Duration.minutes(1),
    )
    after.workspaceTools!(3200)
    // A conflict round asks for main while the worker keeps the folder and the workspace hasn't taken it up yet.
    const asking = { workerId, projectId, worktree }
    assert.strictEqual(yield* after.bringRefs!({ ...asking, refs: [{ name: 'refs/remotes/origin/main', commit: main }] }), 'later')
    const brought: Array<{ refs: Array<string>; open: boolean }> = []
    // Another asked for while the first is on its way: it waits for the folder, then goes into it before it says so.
    let second: Promise<'brought' | 'later'> | undefined
    after.kept!.taken(workerId, assignment, {
      ...worker.agentOf(runId!, '/worker/kept'),
      bringRefs: async (refs) => {
        second ??= Effect.runPromise(after.bringRefs!({ ...asking, refs: [{ name: 'refs/remotes/origin/feature', commit: main }] }))
        brought.push({ refs: refs.map((ref) => `${ref.name} ${ref.commit}`), open: after.holds!(asking) })
      },
    })
    yield* waitFor(() => second !== undefined)
    assert.strictEqual(yield* Effect.promise(() => second!), 'brought')
    // The first before the folder was anyone's to join, and the second into it once it was, before its ask went on.
    assert.deepStrictEqual(brought, [
      { refs: [`refs/remotes/origin/main ${main}`], open: false },
      { refs: [`refs/remotes/origin/feature ${main}`], open: true },
    ])
    yield* Scope.close(scope, Exit.void)
  }),
)

it.live('says the workspace’s copy is behind where its worker stopped keeping a folder before the workspace took it up', () =>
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

it.live('reopens a retired lead beside another task’s terminal and releases both idle streams together for the update', () =>
  Effect.gen(function* () {
    const worker = newerWorker({ keepsFolders: true })
    const { ledger } = ledgerOf()
    let update: 'waiting' | 'started' | 'current' | undefined
    const pool: AgentWorkerPool = {
      ...worker.pool,
      update: () => {
        update = 'waiting'
        return true
      },
      updateOf: () => (update === undefined ? undefined : { state: update }),
      list: (project) => worker.pool.list(project).map((one) => ({ ...one, busy: update === 'waiting' || update === 'started' })),
      ranHere: (id, folder) => id === workerId && worker.asked.runs.some((run) => run.folderId === folder),
    }
    const service = workerExecution(
      () => pool,
      () => ledger,
    )
    const one = 'ws_' + 'a'.repeat(32)
    const two = 'ws_' + 'b'.repeat(32)
    const lead = { workerId, projectId, folderId: one, providerId: 'codex', worktree: repository(), toolPort: 3200 }
    yield* Effect.scoped(service.open(lead))
    yield* service.pushFrom!(push(lead.worktree))
    yield* waitFor(() => worker.asked.stopped.length === 1)
    const other = repository()
    const terminal = yield* Scope.make()
    yield* service.openTerminal!({
      workerId,
      projectId,
      worktree: other,
      directory: '',
      cols: 80,
      rows: 24,
      output: () => undefined,
      front: () => undefined,
      opening: openingOf(other, two),
    }).pipe(Scope.provide(terminal))
    yield* service.update!(workerId)
    assert.deepStrictEqual(holdOn(service, projectId, workerId, 'new'), { kind: 'updating' })
    assert.isUndefined(holdOn(service, projectId, workerId, one))
    yield* Effect.scoped(service.open(lead))
    assert.deepStrictEqual(
      worker.asked.runs.map((run) => run.folderId),
      [one, two, one],
    )
    assert.strictEqual(worker.away.size, 0)
    assert.isUndefined(holdOn(service, projectId, workerId, one))
    assert.isTrue((yield* Effect.scoped(service.open(lead))).joined)
    yield* Scope.close(terminal, Exit.void)
    assert.strictEqual(worker.away.size, 2)
    assert.lengthOf(worker.asked.stopped, 1)
    update = 'started'
    assert.deepStrictEqual(holdOn(service, projectId, workerId, one), { kind: 'updating' })
    update = 'current'
    assert.deepStrictEqual(holdOn(service, projectId, workerId, one), { kind: 'away' })
    worker.away.clear()
    assert.isUndefined(holdOn(service, projectId, workerId, one))
  }),
)

it.live('opens a terminal in a task’s folder on its worker, opening the folder for it, and closes it with its scope', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + '9'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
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
          opening: openingOf(worktree, folderId),
        })
        assert.strictEqual(terminal.path, `/worker/${folderId}/web`)
        assert.deepStrictEqual(worker.asked.terminals, [{ directory: 'web', cols: 120, rows: 40 }])
        assert.deepStrictEqual(printed, ['$ '])
        assert.deepStrictEqual(fronts, ['bash'])
        assert.isTrue(service.holds!({ workerId, projectId, worktree }))
      }),
    )
    assert.strictEqual(worker.asked.terminalsStopped, 1)
    // What the person did in it is there only until it is pushed: the folder stays until then.
    assert.deepStrictEqual(worker.asked.stopped, [])
    yield* service.pushFrom!(push(worktree))
    yield* waitFor(() => worker.asked.stopped.length === 1)
  }),
)

it.live(
  'keeps the canvases above a task’s repositories in step: the workspace’s go there as it opens, the worker’s come back to a lead’s tool',
  () =>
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
      writeFileSync(join(root, '.althar/canvases/flow/index.html'), '<p>workspace</p>')
      const repositories = [
        { folderId: 'ws_' + '5'.repeat(32), worktree: api, directory: 'api' },
        { folderId: 'ws_' + '6'.repeat(32), worktree: web, directory: 'web' },
      ]
      const service = workerExecution(
        () => worker.pool,
        () => ledger,
      )
      yield* Effect.scoped(
        Effect.gen(function* () {
          const lead = yield* service.open({
            workerId,
            projectId,
            folderId: 'ws_' + '5'.repeat(32),
            providerId: 'codex',
            worktree: api,
            toolPort: 3200,
            repositories,
          })
          // The workspace's went to the folder above its repositories there.
          assert.deepStrictEqual(worker.asked.written, [
            { path: '.althar/canvases/flow/index.html', folderId: '', text: '<p>workspace</p>' },
          ])
          // The lead changes it there, and draws another: what a tool of its reads first brings both workspace, before it acts.
          worker.rootFiles.set('.althar/canvases/flow/index.html', '<p>worker</p>')
          worker.rootFiles.set('.althar/canvases/chart/index.html', '<p>chart</p>')
          yield* lead.checkpoint
          assert.strictEqual(readFileSync(join(root, '.althar/canvases/flow/index.html'), 'utf8'), '<p>worker</p>')
          assert.strictEqual(readFileSync(join(root, '.althar/canvases/chart/index.html'), 'utf8'), '<p>chart</p>')
          // One it removed there goes here too.
          worker.rootFiles.delete('.althar/canvases/chart/index.html')
          yield* lead.checkpoint
          assert.isFalse(existsSync(join(root, '.althar/canvases/chart/index.html')))
        }),
      )
    }),
)

/** A task of one repository with two canvases, its folder opened there, where `unkept` names one the worker can't keep. */
const oneWithCanvases = (unkept?: string) => {
  const worker = newerWorker()
  const { ledger } = ledgerOf()
  const worktree = mkdtempSync(join(tmpdir(), 'althar-one-'))
  cpSync(repository(), worktree, { recursive: true })
  const canvas = (name: string) => `.althar/canvases/${name}/index.html`
  for (const name of ['flow', 'chart']) {
    mkdirSync(join(worktree, '.althar/canvases', name), { recursive: true })
    writeFileSync(join(worktree, canvas(name)), '<p>workspace</p>')
  }
  if (unkept !== undefined) worker.failing.writes.add(canvas(unkept))
  const service = workerExecution(
    () => worker.pool,
    () => ledger,
  )
  const opens = service.open({
    workerId,
    projectId,
    folderId: 'ws_' + '7'.repeat(32),
    providerId: 'codex',
    worktree,
    toolPort: 3200,
  })
  const here = (name: string) => (existsSync(join(worktree, canvas(name))) ? readFileSync(join(worktree, canvas(name)), 'utf8') : undefined)
  return { there: worker.rootFiles, canvas, here, opens }
}

it.live('brings the canvases of a task of one repository back from its checkout, which git ignores', () =>
  Effect.gen(function* () {
    const { there, canvas, here, opens } = oneWithCanvases()
    const lead = yield* opens
    there.set(canvas('flow'), '<p>worker</p>')
    there.delete(canvas('chart'))
    yield* lead.checkpoint
    assert.deepStrictEqual([here('flow'), here('chart')], ['<p>worker</p>', undefined])
  }).pipe(Effect.scoped),
)

it.live('keeps a canvas its worker never got, though the worker has none of it', () =>
  Effect.gen(function* () {
    const { there, canvas, here, opens } = oneWithCanvases('chart')
    const lead = yield* opens
    there.set(canvas('flow'), '<p>worker</p>')
    yield* lead.checkpoint
    assert.deepStrictEqual([here('flow'), here('chart')], ['<p>worker</p>', '<p>workspace</p>'])
  }).pipe(Effect.scoped),
)

it.live('makes the workspace’s canvases the worker’s, and never through a link', () =>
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

it.live('stops what runs in a folder as its task moves off, and keeps it there where its work isn’t all pushed', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    // Connected, or away from the workspace.
    let gone = false
    const pool: AgentWorkerPool = { ...worker.pool, connected: () => (gone ? [] : worker.pool.connected()) }
    const { ledger } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + '1'.repeat(32)
    const service = workerExecution(
      () => pool,
      () => ledger,
    )
    const scope = yield* Scope.make()
    yield* service.startCommand!(run(worktree, folderId, 'proc_' + '1'.repeat(32))).pipe(Scope.provide(scope))
    // What ran there since its last push isn't pushed: what ran is stopped, and the move asks for its work once more.
    assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 1, again: true })
    assert.strictEqual(worker.asked.commandsStopped, 1)
    assert.deepStrictEqual(worker.asked.stopped, [])
    // Asked again with that work still not pushed, the move is refused, and the folder stays there with the work.
    const refused = yield* Effect.flip(service.closeFolder!({ workerId, worktree }))
    assert.include(refused.message, 'so its folder stays there with it')
    assert.deepStrictEqual(worker.asked.stopped, [])
    // While it moves, nothing more starts there.
    assert.include(
      (yield* Effect.flip(Effect.scoped(service.startCommand!(run(worktree, folderId, 'proc_' + '9'.repeat(32)))))).reason,
      'moving off',
    )
    service.unbar!({ workerId, worktree })
    assert.isTrue(service.holds!({ workerId, projectId, worktree }))
    // Asked to close from its last push while it is connected, as one back since the move judged it away: its work there is
    // the task's own, so the move asks for it once more, and then it stays there with it.
    assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree, fromLastCheckpoint: true }), { stopped: 0, again: true })
    assert.include(
      (yield* Effect.flip(service.closeFolder!({ workerId, worktree, fromLastCheckpoint: true }))).message,
      'its folder stays there',
    )
    assert.isTrue(service.holds!({ workerId, projectId, worktree }))
    service.unbar!({ workerId, worktree })
    // Away, and the person said to move from its branch as it was last pushed: it closes all the same.
    gone = true
    assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree, fromLastCheckpoint: true }), { stopped: 0 })
    assert.isFalse(service.holds!({ workerId, projectId, worktree }))
    yield* waitFor(() => worker.asked.stopped.length === 1)
    yield* Scope.close(scope, Exit.void)
  }),
)

it.live('doesn’t let an opening under way as its task moves take hold', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + '2'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    yield* Effect.scoped(
      Effect.gen(function* () {
        const opening = yield* Effect.forkScoped(Effect.exit(service.startCommand!(run(worktree, folderId, 'proc_' + '2'.repeat(32)))))
        // The move waits for the opening, then closes what it opened: nothing of the task stays open there.
        yield* service.closeFolder!({ workerId, worktree })
        yield* Fiber.join(opening)
        assert.isFalse(service.holds!({ workerId, projectId, worktree }))
        yield* waitFor(() => worker.asked.stopped.length === worker.asked.runs.length)
        // Until the move is done, nothing opens it there again.
        assert.include((yield* Effect.flip(service.startCommand!(run(worktree, folderId, 'proc_' + '3'.repeat(32))))).reason, 'moving off')
      }),
    )
  }),
)

it.live('keeps a workspace canvas a worker couldn’t send, rather than taking it for gone', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const root = mkdtempSync(join(tmpdir(), 'althar-set-'))
    const api = join(root, 'api')
    const web = join(root, 'web')
    cpSync(repository(), api, { recursive: true })
    cpSync(repository(), web, { recursive: true })
    mkdirSync(join(root, '.althar/canvases/flow'), { recursive: true })
    writeFileSync(join(root, '.althar/canvases/flow/index.html'), '<p>workspace</p>')
    writeFileSync(join(root, '.althar/canvases/flow/style.css'), 'p{}')
    const repositories = [
      { folderId: 'ws_' + '5'.repeat(32), worktree: api, directory: 'api' },
      { folderId: 'ws_' + '6'.repeat(32), worktree: web, directory: 'web' },
    ]
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    yield* Effect.scoped(
      Effect.gen(function* () {
        const lead = yield* service.open({
          workerId,
          projectId,
          folderId: 'ws_' + '5'.repeat(32),
          providerId: 'codex',
          worktree: api,
          toolPort: 3200,
          repositories,
        })
        worker.rootFiles.set('.althar/canvases/flow/index.html', '<p>worker</p>')
        worker.failing.reads.add('.althar/canvases/flow/style.css')
        yield* lead.checkpoint
        assert.strictEqual(readFileSync(join(root, '.althar/canvases/flow/index.html'), 'utf8'), '<p>worker</p>')
        assert.strictEqual(readFileSync(join(root, '.althar/canvases/flow/style.css'), 'utf8'), 'p{}')
      }),
    )
  }),
)

it.live('says a folder its worker keeps is ahead of the workspace’s copy before it is taken up, and one it lost, through a restart', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const worktree = repository()
    const runId = 'war_' + 'c'.repeat(32)
    const { ledger, folders } = ledgerOf([{ runId, folderId: 'ws_' + 'c'.repeat(32) }])
    folders.set(
      runId,
      JSON.stringify({
        projectId,
        workspaceId: 'ws_' + 'c'.repeat(32),
        entries: [{ worktree, directory: '', base: { head: 'a'.repeat(40), tree: 'b'.repeat(40) } }],
      }),
    )
    const assignment = { runId, projectId, folderId: 'ws_' + 'c'.repeat(32), providerId: '' }
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    // Its work there hasn't gone up: a push from there waits for the worker to come back with it, rather than taking the
    // workspace's copy for all of it.
    assert.include(service.behind!(worktree), 'keeps the task’s folder there')
    assert.deepStrictEqual(service.away!(worktree), { workerId, why: 'kept' })
    const pushing = yield* Effect.forkChild(service.pushFrom!(push(worktree)))
    yield* Effect.yieldNow
    assert.isUndefined(pushing.pollUnsafe())
    yield* Fiber.interrupt(pushing)
    // Not taken up before the workspace's tools are known, nor stopped meanwhile.
    assert.strictEqual(service.kept!.wants(workerId, assignment), 'wait')
    // The worker stopped keeping it: said, and still said by a workspace started afresh.
    service.kept!.lost(workerId, runId)
    const after = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    assert.include(after.behind!(worktree), 'stopped keeping the task’s folder')
    assert.deepStrictEqual(after.away!(worktree), { workerId, why: 'lost' })
  }),
)

it.live('stops a folder let go while its worker was away once it is back, rather than taking up what was done after', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const outstanding: Array<{ runId: string; folderId: string }> = []
    const { ledger, folders } = ledgerOf(outstanding)
    const worktree = repository()
    const folderId = 'ws_' + 'e'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    service.workspaceTools!(3200)
    let runId = ''
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.startCommand!(run(worktree, folderId, 'proc_' + '5'.repeat(32)))
        runId = [...folders.keys()][0] ?? ''
        outstanding.push({ runId, folderId })
        // The worker drops out: it keeps the run going, and what was done there since its branch was last pushed with it.
        worker.away.add(runId)
      }),
    )
    // Stopped here as asked, it stays the task's, the worker keeping it with its work.
    assert.isTrue(service.holds!({ workerId, projectId, worktree }))
    assert.isUndefined((JSON.parse(folders.get(runId) ?? '{}') as { letGo?: boolean }).letGo)
    // Its task settles, and its folder is let go: the stop can't reach the worker, so it is owed, and said.
    service.settleFolders!([worktree])
    yield* waitFor(() => (JSON.parse(folders.get(runId) ?? '{}') as { letGo?: boolean }).letGo === true)
    assert.include(service.behind!(worktree), 'stops once it’s back')
    const assignment: AgentRunAssignment = { runId, projectId, folderId, providerId: '' }
    // As the worker comes back, its run is reconciled, so stopped there, not taken up; by a workspace started afresh too, before
    // it knows its tools.
    assert.isUndefined(service.kept!.wants(workerId, assignment))
    const after = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    assert.isUndefined(after.kept!.wants(workerId, assignment))
    assert.include(after.behind!(worktree), 'stops once it’s back')
    // Stopped there: what wasn't pushed from there didn't come into the task, which is said.
    outstanding.length = 0
    folders.delete(runId)
    assert.include(service.behind!(worktree), 'what wasn’t pushed from there didn’t come into the task')
  }),
)

it.live('lets a settled task’s folder taken up after a restart go at once, its work there not pushed', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + '4'.repeat(32)
    const git = (...args: string[]) => execFileSync('git', args, { cwd: worktree }).toString().trim()
    const runId = 'war_' + 'd'.repeat(32)
    folders.set(
      runId,
      JSON.stringify({
        projectId,
        workspaceId: folderId,
        entries: [{ worktree, directory: '', base: { head: git('rev-parse', 'HEAD'), tree: git('rev-parse', 'HEAD^{tree}') } }],
      }),
    )
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
      undefined,
      Duration.hours(1),
    )
    service.workspaceTools!(3200)
    service.kept!.taken(workerId, { runId, projectId, folderId, providerId: '' }, worker.agentOf(runId, '/worker/kept'))
    yield* waitFor(() => service.holds!({ workerId, projectId, worktree }))
    // Its task settles: held for nothing now, and nothing of it to keep there, it closes at once, pushed or not.
    service.settleFolders!([worktree])
    yield* waitFor(() => worker.asked.stopped.includes(runId))
    assert.isFalse(service.holds!({ workerId, projectId, worktree }))
    assert.deepStrictEqual(worker.asked.pushes, [])
  }),
)

it.live('refuses a move while what runs in the folder isn’t confirmed stopped, and a start that read the task’s old place', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + '8'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const scope = yield* Scope.make()
    yield* service.startCommand!(run(worktree, folderId, 'proc_' + '8'.repeat(32))).pipe(Scope.provide(scope))
    worker.failing.stops = true
    assert.include((yield* Effect.flip(service.closeFolder!({ workerId, worktree }))).message, 'couldn’t confirm')
    assert.deepStrictEqual(worker.asked.stopped, [])
    worker.failing.stops = false
    service.unbar!({ workerId, worktree })
    yield* Scope.close(scope, Exit.void)
    yield* service.pushFrom!(push(worktree))
    yield* waitFor(() => worker.asked.stopped.length === 1)
    // Moved to the workspace: a start that read its old place doesn't open it on the worker.
    service.placed!({ worktrees: [worktree], workerId: null })
    assert.include(
      (yield* Effect.flip(Effect.scoped(service.startCommand!(run(worktree, folderId, 'proc_' + 'a'.repeat(32)))))).reason,
      'moved off',
    )
    assert.strictEqual(worker.asked.runs.length, 1)
    // Moved back: it opens there again.
    service.placed!({ worktrees: [worktree], workerId })
    yield* Effect.scoped(service.startCommand!(run(worktree, folderId, 'proc_' + 'b'.repeat(32))))
    assert.strictEqual(worker.asked.runs.length, 2)
  }),
)

it.live('takes up only a folder whose record reads back whole, of a task still here and not moving', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const second = repository()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    service.workspaceTools!(3200)
    const head = 'a'.repeat(40)
    const entry = { worktree, directory: 'api', base: { head, tree: 'b'.repeat(40) } }
    const wanted = (record: unknown) => {
      const runId = 'war_' + Math.random().toString(16).slice(2).padEnd(32, '0').slice(0, 32)
      folders.set(runId, typeof record === 'string' ? record : JSON.stringify(record))
      return service.kept!.wants(workerId, { runId, projectId, folderId: 'ws_' + 'a'.repeat(32), providerId: '' })
    }
    // Records as every release keeps them, this one's and those before it: a folder's id under `workspaceId`, the
    // workspace's own tree under `home`. Whatever doesn't read back as the workspace kept it is no folder to take up: it is
    // reconciled.
    for (const broken of [
      'not json',
      { workspaceId: 'ws', entries: [entry] },
      { projectId, workspaceId: 'ws', entries: [] },
      { projectId, workspaceId: 'ws', entries: [{ ...entry, worktree: 'relative/path' }] },
      { projectId, workspaceId: 'ws', entries: [{ ...entry, base: { head: 'short', tree: 'b'.repeat(40) } }] },
      { projectId, workspaceId: 'ws', entries: [{ ...entry, base: { ...entry.base, home: 'nope' } }] },
      { projectId, workspaceId: 'ws', entries: [{ ...entry, pending: { head, tree: 'nope' } }] },
      { projectId, workspaceId: 'ws', entries: [{ ...entry, workspaceId: 7 }] },
      { projectId, workspaceId: 'ws', entries: [{ ...entry, worktree: join(worktree, 'gone') }] },
    ])
      assert.isUndefined(wanted(broken), JSON.stringify(broken))
    // A repository set's: taken up with its repositories.
    assert.deepStrictEqual(
      wanted({
        projectId,
        workspaceId: 'ws_' + '5'.repeat(32),
        entries: [
          { ...entry, workspaceId: 'ws_' + '5'.repeat(32) },
          { ...entry, worktree: second, workspaceId: 'ws_' + '6'.repeat(32) },
        ],
      }),
      { toolPort: 3200, repositories: ['ws_' + '5'.repeat(32), 'ws_' + '6'.repeat(32)] },
    )
    // One moving off the worker: not taken up there.
    yield* Effect.flip(service.closeFolder!({ workerId, worktree })).pipe(Effect.ignore)
    assert.isUndefined(wanted({ projectId, workspaceId: 'ws', entries: [entry] }))
    // Lost where its worktree is gone: nothing to say of a workspace copy that isn't there.
    folders.set(
      'war_' + 'f'.repeat(32),
      JSON.stringify({ projectId, workspaceId: 'ws', entries: [{ ...entry, worktree: join(worktree, 'gone') }] }),
    )
    service.kept!.lost(workerId, 'war_' + 'f'.repeat(32))
    assert.isUndefined(service.behind!(join(worktree, 'gone')))
    // Without a ledger it waits: nothing is stopped before the workspace can say what it kept.
    const early = workerExecution(
      () => worker.pool,
      () => undefined,
    )
    assert.strictEqual(early.kept!.wants(workerId, { runId: 'war_' + '1'.repeat(32), projectId, folderId: 'ws', providerId: '' }), 'wait')
  }),
)

it.live('says a worker that runs tasks side by side is free while it works, and holds each task’s folder on its own', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const one = 'ws_' + 'a'.repeat(32)
    const release = service.reserve!(workerId, one)
    assert.isDefined(release)
    // The same folder once; another beside it.
    assert.isUndefined(service.reserve!(workerId, one))
    const other = service.reserve!(workerId, 'ws_' + 'b'.repeat(32))
    assert.isDefined(other)
    // Nothing it holds is a start's to wait for.
    assert.isFalse(service.settle!(workerId))
    release?.()
    release?.()
    other?.()
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.startCommand!(run(worktree, one, 'proc_' + '1'.repeat(32)))
        const [listed] = service.enrolled!() ?? []
        assert.isTrue(listed?.connected)
        assert.isTrue(listed?.sideBySide)
        assert.isTrue(listed?.busy)
        assert.isFalse(service.list(projectId)[0]?.busy)
        // A file of its folder, read there; none where nothing of the task is open.
        assert.strictEqual(
          Buffer.from(
            (yield* Effect.flip(service.readFile!({ workerId, projectId, worktree: repository(), path: 'x' }))).message,
          ).toString(),
          'This task has nothing open on its worker now.',
        )
        // Files put where nothing of the task is open go nowhere: the worker has nothing of it.
        yield* service.putFiles!({
          workerId,
          projectId,
          worktree: repository(),
          files: [{ path: '.althar/canvases/a/i.html', bytes: Buffer.from('x') }],
        })
        // Put at its own folder for a task of one repository: its checkout's, as for any.
        yield* service.putFiles!({
          workerId,
          projectId,
          worktree,
          root: true,
          files: [{ path: '.althar/canvases/a/i.html', bytes: Buffer.from('x') }],
        })
        assert.deepStrictEqual(worker.asked.written.at(-1), { path: '.althar/canvases/a/i.html', folderId: '', text: 'x' })
      }),
    )
  }),
)

it.live('opens a lead in a folder of its own beside a command’s, joins it again, and says where the work is as the worker drops out', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + 'e'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const lead = { workerId, projectId, folderId, providerId: 'codex', worktree, toolPort: 3200 }
    yield* Effect.scoped(
      Effect.gen(function* () {
        const first = yield* service.open(lead)
        // The folder opens with no agent of its own: its lead is one beside it, at its root.
        assert.deepStrictEqual(
          worker.asked.runs.map(({ providerId, keep }) => ({ providerId, keep })),
          [{ providerId: '', keep: true }],
        )
        assert.deepStrictEqual(worker.asked.helpers, [{ providerId: 'codex', directory: '' }])
        assert.isUndefined(first.joined)
        // A command and a terminal join it as it is.
        yield* service.startCommand!(run(worktree, folderId, 'proc_' + 'c'.repeat(32)))
        yield* service.openTerminal!({
          workerId,
          projectId,
          worktree,
          directory: '',
          cols: 80,
          rows: 24,
          output: () => undefined,
          front: () => undefined,
        })
        const again = yield* service.open(lead)
        assert.isTrue(again.joined)
        assert.strictEqual(worker.asked.runs.length, 1)
        // A file of it read there.
        worker.rootFiles.set('notes.txt', 'from the worker')
        assert.strictEqual(
          Buffer.from((yield* service.readFile!({ workerId, projectId, worktree, path: 'notes.txt' })).bytes).toString(),
          'from the worker',
        )
        // Settling what holds nothing lingering changes nothing.
        service.settleFolders!([worktree, repository()])
        assert.isTrue(service.holds!({ workerId, projectId, worktree }))
        // The worker drops out: the folder it keeps there is said, as is that its work comes once it's back.
        const [runId] = [...worker.ends.keys()]
        worker.ends.get(runId!)?.()
        yield* waitFor(() => service.behind!(worktree) !== undefined)
        assert.isFalse(service.holds!({ workerId, projectId, worktree }))
        assert.include(service.behind!(worktree), 'keeps the task’s folder there')
      }),
    )
  }),
)

it.live('keeps a task’s folder its own while its worker’s connection is down, and says why a lead its worker came back without went', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger } = ledgerOf()
    const worktree = repository()
    const folderId = 'ws_' + 'f'.repeat(32)
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    const lead = { workerId, projectId, folderId, providerId: 'codex', worktree, toolPort: 3200 }
    yield* Effect.scoped(
      Effect.gen(function* () {
        const first = yield* service.open(lead)
        // The connection drops: the worker keeps the folder, and its lead in it, and the workspace holds them.
        const [runId] = [...worker.ends.keys()]
        worker.away.add(runId!)
        assert.isTrue(service.holds!({ workerId, projectId, worktree }))
        assert.isUndefined(service.behind!(worktree))
        // Anything else of the task joins it as it is, rather than opening another there.
        const again = yield* service.open(lead)
        assert.isTrue(again.joined)
        assert.strictEqual(worker.asked.runs.length, 1)
        // The worker comes back without it, as after a restart: its lead went, and the thread is told why.
        worker.helpersLost[0]!(new Error(KEPT_RUN_GONE))
        if (first.transport._tag !== 'Remote') return assert.fail('Expected the lead to run on the worker.')
        const exited = yield* first.transport.exited
        assert.deepStrictEqual(exited, {
          code: null,
          signal: null,
          reason: 'hermes-box came back without it after the connection dropped, as after a restart.',
        })
      }),
    )
  }),
)

it.live('doesn’t take up a folder before the workspace’s tools are known, and stops its run', () =>
  Effect.gen(function* () {
    const worker = newerWorker()
    const { ledger, folders } = ledgerOf()
    const worktree = repository()
    const runId = 'war_' + '6'.repeat(32)
    folders.set(
      runId,
      JSON.stringify({
        projectId,
        workspaceId: 'ws',
        entries: [{ worktree, directory: '', base: { head: 'a'.repeat(40), tree: 'b'.repeat(40) } }],
      }),
    )
    const service = workerExecution(
      () => worker.pool,
      () => ledger,
    )
    service.kept!.taken(workerId, { runId, projectId, folderId: 'ws', providerId: '' }, worker.agentOf(runId, '/worker/kept'))
    yield* waitFor(() => worker.asked.stopped.includes(runId))
    assert.isFalse(service.holds!({ workerId, projectId, worktree }))
  }),
)

it.live(
  'won’t take out or update a worker at work, reads a task’s file on the workspace where the worker sends none, and says what it can’t put',
  () =>
    Effect.gen(function* () {
      const worker = newerWorker()
      const { ledger } = ledgerOf()
      const worktree = repository()
      const folderId = 'ws_' + 'd'.repeat(32)
      writeFileSync(join(worktree, 'here.txt'), 'on the workspace\n')
      // A worker of a release that sends no single files, and takes none.
      const older = {
        ...worker.pool,
        start: async (...args: Parameters<AgentWorkerPool['start']>) => {
          const { readFile: _read, writeFile: _write, ...agent } = await worker.pool.start(...args)
          return agent as WorkerAgentProcess
        },
      } satisfies AgentWorkerPool
      const service = workerExecution(
        () => older,
        () => ledger,
      )
      yield* Effect.scoped(
        Effect.gen(function* () {
          yield* service.startCommand!(run(worktree, folderId, 'proc_' + 'e'.repeat(32)))
          // At work on a task: it isn't taken out, or asked to update, from under it.
          assert.include(yield* Effect.flip(service.revoke!(workerId)), 'It runs a task')
          assert.include(yield* Effect.flip(service.update!(workerId)), 'can’t be asked to update')
          assert.include(yield* Effect.flip(service.update!('wrk_' + '9'.repeat(32))), 'no such worker')
          assert.include(yield* Effect.flip(service.cancelUpdate!(workerId)), 'wasn’t asked for')
          // Its files come back first, and are read there.
          assert.strictEqual(
            Buffer.from((yield* service.readFile!({ workerId, projectId, worktree, path: 'here.txt' })).bytes).toString(),
            'on the workspace\n',
          )
          assert.include(
            (yield* Effect.flip(service.readFile!({ workerId, projectId, worktree, path: 'missing.txt' }))).message,
            'no file at missing.txt',
          )
          // A canvas's files it can't take: said, with what to do.
          assert.include(
            (yield* Effect.flip(
              service.putFiles!({ workerId, projectId, worktree, files: [{ path: '.althar/canvases/a/i.html', bytes: Buffer.from('x') }] }),
            )).message,
            'Update',
          )
        }),
      )
      // None of its tasks at work there now, nor any outstanding: taken out, once its work there is pushed and its folder has
      // closed.
      yield* service.pushFrom!(push(worktree))
      yield* waitFor(() => worker.asked.stopped.length === 1)
      yield* service.revoke!(workerId)
    }),
)

it.live('gives a part of a file open on the worker, from one of an earlier release by its whole, and says where it can’t', () =>
  Effect.gen(function* () {
    const part = { offset: 3, length: 6 }
    const opened = (without: ReadonlyArray<'readFile' | 'readFilePart'>) =>
      Effect.gen(function* () {
        const worker = newerWorker()
        const { ledger } = ledgerOf()
        const pool = {
          ...worker.pool,
          start: async (...args: Parameters<AgentWorkerPool['start']>) => {
            const agent: Partial<WorkerAgentProcess> = { ...(await worker.pool.start(...args)) }
            for (const name of without) delete agent[name]
            return agent as WorkerAgentProcess
          },
        } satisfies AgentWorkerPool
        const service = workerExecution(
          () => pool,
          () => ledger,
        )
        const worktree = repository()
        yield* service.startCommand!(run(worktree, 'ws_' + 'd'.repeat(32), 'proc_' + 'e'.repeat(32)))
        worker.rootFiles.set('talk.mp4', 'on the worker')
        worker.failing.reads.add('lost.mp4')
        return { read: (path: string) => service.readFilePart!({ workerId, projectId, worktree, path, ...part }), service }
      })
    const words = (found: { readonly bytes: Uint8Array; readonly total: number; readonly version: string } | null) =>
      found === null ? null : [Buffer.from(found.bytes).toString(), found.total, found.version]
    const now = yield* opened([])
    assert.deepStrictEqual(words(yield* now.read('talk.mp4')), ['the wo', 13, 'part'])
    assert.isNull(yield* now.read('gone.mp4'))
    assert.instanceOf(yield* Effect.flip(now.read('lost.mp4')), AgentRequestFailed)
    const earlier = yield* opened(['readFilePart'])
    assert.deepStrictEqual(words(yield* earlier.read('talk.mp4')), ['the wo', 13, 'sha'])
    const oldest = yield* opened(['readFilePart', 'readFile'])
    assert.include((yield* Effect.flip(oldest.read('talk.mp4'))).message, 'Update this worker')
    assert.include(
      (yield* Effect.flip(now.service.readFilePart!({ workerId, projectId, worktree: repository(), path: 'x', ...part }))).message,
      'nothing open on its worker',
    )
  }).pipe(Effect.scoped),
)
