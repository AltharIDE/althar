import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import type { AgentWorkerPool, WorkerAgentProcess, WorkerManagedProcess } from '@althar/worker-protocol/agent-runs'
import { assert, it } from '@effect/vitest'
import { Duration, Effect, Exit, Scope } from 'effect'

import { homeCopyFile } from '../../../src/kit/files/homeCopyFile'
import { workerExecution, type WorkerLedger } from '../../../src/api/workerWorkspace/execution'
import { prepareWorkerFolder } from '../../../src/api/workerWorkspace/workerFolder'
import type { WorkerOpening } from '../../../src/store/plans/workerExecution'
import { repository, until } from '../../support/support'

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)
const folderId = 'ws_' + '3'.repeat(32)

/**
 * A worker that starts agents beside its run's own (or not, `shares`): what the workspace asks of it, recorded. Each run's own
 * agent, each helper and each command ends when the workspace stops it.
 */
const fakeWorker = (options: { readonly shares: boolean; readonly writes?: boolean; readonly refs?: boolean }) => {
  const asked = {
    runs: [] as Array<{ providerId: string; skills: boolean; setup: boolean }>,
    stopped: 0,
    helpers: [] as Array<{ directory: string; providerId: string; skills: boolean }>,
    helpersStopped: 0,
    commands: [] as Array<{ directory: string; command: string }>,
    commandsStopped: 0,
    checkpoints: 0,
    written: [] as Array<{ path: string; text: string }>,
    /** Each bring's refs, by name at commit, and the heads its bundle carries, as git lists them. */
    brought: [] as Array<{ refs: Array<string>; heads: Array<string> }>,
  }
  let reachable = true
  let refusing = false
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
    wantAgents: () => {},
    relayNames: () => {},
    homeAddresses: () => {},
    connected: () => [],
    openTools: () => undefined,
    history: () => undefined,
    remove: () => false,
    update: () => false,
    cancelUpdate: () => false,
    updateOf: () => undefined,
    refusedFor: () => undefined,
    retryUpdate: () => undefined,
    stopRun: () => false,
    keepRuns: () => undefined,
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
        runId: 'war_' + '7'.repeat(32),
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
        ...(options.refs === true
          ? {
              bringRefs: async (refs, bundle) => {
                const file = join(mkdtempSync(join(tmpdir(), 'althar-brought-')), 'refs.bundle')
                const chunks: Array<Uint8Array> = []
                for await (const chunk of bundle.contents(new AbortController().signal)) chunks.push(chunk)
                writeFileSync(file, Buffer.concat(chunks))
                const heads = execFileSync('git', ['bundle', 'list-heads', file]).toString().trim().split('\n')
                asked.brought.push({ refs: refs.map(({ name, commit }) => `${name} ${commit}`), heads })
              },
            }
          : {}),
        readPatch: async (tree, head) => {
          asked.checkpoints += 1
          if (!reachable) throw new Error('Worker disconnected.')
          if (refusing) throw new Error('This task’s checkout changed on the workspace (README.md).')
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
    /** Its checkpoints fail, as where the workspace's copy changed, or come back again. */
    refuse: (on: boolean) => {
      refusing = on
    },
  }
}

const lead = (worktree: string) => ({ workerId, projectId, folderId, providerId: 'codex', worktree, toolPort: 3200 })
const opening = (worktree: string, recorded?: Array<unknown>): Effect.Effect<WorkerOpening> =>
  Effect.succeed({
    folderId,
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
    assert.deepStrictEqual(service.held?.(workerId), { folderId, agents: 0, commands: 1 })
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
    assert.deepStrictEqual(service.held?.(workerId), { folderId, agents: 1, commands: 1 })
    // The lead stops: the command goes on, and the folder with it.
    yield* Scope.close(turn, Exit.void)
    assert.strictEqual(worker.asked.helpersStopped, 1)
    assert.strictEqual(worker.asked.commandsStopped, 0)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // Its work is read from the worker while the folder is open.
    yield* service.checkpointWorktree!({ workerId, projectId, worktree })
    // The person stops the run: the last of the task there, so its work comes back and the folder closes.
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
    // Closed with all of it back, a checkpoint has nothing to bring, and nothing is said to be behind.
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

it.live('says the workspace’s copy is behind where the worker dropped out with the task’s folder open', () =>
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
    assert.include(behind, 'went offline before the task’s last changes there came back')
    assert.strictEqual((yield* Effect.flip(service.checkpointWorktree!({ workerId, projectId, worktree }))).message, behind)
    // Back, the workspace's copy goes to it again, and the worker's is that once more.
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

it.live('brings an open folder’s work back as it goes, so the task’s changes read as they are on the worker', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool, undefined, undefined, Duration.millis(20))
    yield* Effect.scoped(
      Effect.gen(function* () {
        yield* service.startCommand!(command(worktree, opening(worktree)))
        // Nothing asked for it: the folder's work comes back by itself while it is open.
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

it.live(
  'brings refs the workspace fetched to a task’s folder on its worker, at once where it is open and as it opens, and says where its release can’t take them',
  () =>
    Effect.gen(function* () {
      const worktree = repository()
      const git = (...args: Array<string>) =>
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: worktree })
          .toString()
          .trim()
      // Main moved on at the remote, as the workspace fetched it.
      git('checkout', '-q', '-b', 'later')
      git('commit', '-q', '--allow-empty', '-m', 'On main')
      const main = git('rev-parse', 'HEAD')
      git('update-ref', 'refs/remotes/origin/main', main)
      git('checkout', '-q', '-')
      git('tag', 'v1', main)
      const worker = fakeWorker({ shares: true, refs: true })
      const service = workerExecution(() => worker.pool)
      const asking = { workerId, projectId, worktree }
      // Nothing of the task open there: it goes as its folder opens.
      assert.strictEqual(yield* service.bringRefs!({ ...asking, refs: [{ name: 'refs/remotes/origin/main', commit: main }] }), 'later')
      assert.deepStrictEqual(worker.asked.brought, [])
      yield* Effect.scoped(
        Effect.gen(function* () {
          yield* service.open(lead(worktree))
          // Only what the checkout lacks: main's commit, on the task's own.
          assert.deepStrictEqual(worker.asked.brought, [
            { refs: [`refs/remotes/origin/main ${main}`], heads: [`${main} refs/remotes/origin/main`] },
          ])
          assert.strictEqual(yield* service.bringRefs!({ ...asking, refs: [{ name: 'refs/tags/v1', commit: main }] }), 'brought')
          assert.deepStrictEqual(worker.asked.brought[1]?.refs, [`refs/tags/v1 ${main}`])
        }),
      )
      // Closed, its lead gone, and opened again: it has all the workspace brought it.
      yield* until(
        Effect.sync(() => worker.asked.stopped),
        (stopped) => stopped >= 1,
      )
      yield* Effect.scoped(service.open(lead(worktree)))
      assert.deepStrictEqual(worker.asked.brought[2]?.refs, [`refs/remotes/origin/main ${main}`, `refs/tags/v1 ${main}`])
      // Fetched again on the workspace since, and one whose commit the workspace no longer has: neither keeps a new one from going.
      yield* until(
        Effect.sync(() => worker.asked.stopped),
        (stopped) => stopped >= 2,
      )
      git('commit', '-q', '--allow-empty', '-m', 'Main again')
      git('update-ref', 'refs/remotes/origin/main', git('rev-parse', 'HEAD'))
      yield* service.bringRefs!({ ...asking, refs: [{ name: 'refs/remotes/origin/gone', commit: 'f'.repeat(40) }] })
      yield* service.bringRefs!({ ...asking, refs: [{ name: 'refs/remotes/origin/feature', commit: main }] })
      yield* Effect.scoped(service.open(lead(worktree)))
      assert.deepStrictEqual(worker.asked.brought[3]?.refs, [
        `refs/remotes/origin/main ${main}`,
        `refs/tags/v1 ${main}`,
        `refs/remotes/origin/feature ${main}`,
      ])
      const older = workerExecution(() => fakeWorker({ shares: true }).pool)
      const refused = yield* Effect.scoped(
        Effect.gen(function* () {
          yield* older.open(lead(worktree))
          return yield* Effect.flip(older.bringRefs!({ ...asking, refs: [{ name: 'refs/remotes/origin/main', commit: main }] }))
        }),
      )
      assert.include(refused.message, 'older release that can’t take a branch from its workspace')
    }),
)

/**
 * A worker whose run's folder is a real Git checkout made from what the workspace sends, as the worker makes one: a command runs
 * in it, and a checkpoint is what it changed since, staging included, as the worker computes it.
 */
const checkoutWorker = () => {
  let folder: string | undefined
  let stopped = 0
  const sh = (command: string, env: Record<string, string> = {}) =>
    // Git's own sh on Windows, found on its PATH, as the commands it runs are Git's.
    execFileSync('sh', ['-c', command], {
      cwd: folder,
      env: {
        ...process.env,
        GIT_AUTHOR_NAME: 'Worker',
        GIT_AUTHOR_EMAIL: 'w@althar.test',
        GIT_COMMITTER_NAME: 'Worker',
        GIT_COMMITTER_EMAIL: 'w@althar.test',
        ...env,
      },
    })
      .toString()
      .trim()
  const base = fakeWorker({ shares: true })
  const pool: AgentWorkerPool = {
    ...base.pool,
    start: async (id, placement, start) => {
      const agent = await base.pool.start(id, placement, start)
      folder = mkdtempSync(join(tmpdir(), 'althar-fake-worker-'))
      const chunks: Buffer[] = []
      for await (const chunk of start!.checkout!.contents(new AbortController().signal)) chunks.push(Buffer.from(chunk))
      writeFileSync(join(folder, '..', `${placement.folderId}.bundle`), Buffer.concat(chunks))
      sh(
        `git init -q && git fetch -q ../${placement.folderId}.bundle refs/althar/worker-snapshot && git checkout -q --detach FETCH_HEAD && git reset -q --mixed ${start!.checkout!.head}`,
      )
      return {
        ...agent,
        // It sends what is staged in its checkout with its changes.
        copiesStaging: true,
        stop: async () => {
          stopped += 1
          return agent.stop()
        },
        startCommand: async ({ command }) => {
          sh(command)
          return { exit: new Promise(() => undefined), stop: async () => undefined }
        },
        readPatch: async (baseTree, baseHead, _folder, captureIndex) => {
          const index = join(folder!, '.git', 'checkpoint-index')
          sh(`rm -f "${index}" && git read-tree HEAD && git add -A`, { GIT_INDEX_FILE: index })
          const tree = sh('git write-tree', { GIT_INDEX_FILE: index })
          const head = sh('git rev-parse HEAD')
          const patch = execFileSync('git', ['diff', '--binary', baseTree, tree], { cwd: folder })
          let commits = Buffer.alloc(0)
          if (head !== baseHead) {
            sh(
              `git update-ref refs/althar/worker-head ${head} && git bundle create -q ../commits.bundle refs/althar/worker-head ^${baseHead}`,
            )
            commits = readFileSync(join(folder!, '..', 'commits.bundle'))
          }
          const staged = sh('git write-tree')
          return {
            tree,
            head,
            patch,
            commits,
            ...(captureIndex
              ? { index: { tree: staged, patch: execFileSync('git', ['diff', '--binary', baseTree, staged], { cwd: folder }) } }
              : {}),
          }
        },
      }
    },
  }
  return { pool, stoppedRuns: () => stopped }
}

it.live('brings a run’s changes, a commit and what it staged workspace as its folder closes, and the task reads them there after', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = checkoutWorker()
    const service = workerExecution(() => worker.pool)
    // Nothing of the task open: Run opens it, and its command builds, commits, stages one version of a file and edits it again.
    yield* Effect.scoped(
      service.startCommand!({
        ...command(worktree, opening(worktree)),
        command: [
          'printf built > out.txt',
          'printf committed > notes.md && git add notes.md && git commit -qm "On the worker"',
          'printf staged > README.md && git add README.md && printf working > README.md',
        ].join(' && '),
      }),
    )
    yield* until(
      Effect.sync(() => worker.stoppedRuns()),
      (stopped) => stopped === 1,
    )
    // The folder closed with all of it back: its files, its commit, and what it staged, apart from what it didn't.
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    const git = (...args: string[]) => execFileSync('git', args, { cwd: worktree }).toString()
    assert.strictEqual(git('log', '-1', '--format=%s').trim(), 'On the worker')
    assert.strictEqual(readFileSync(join(worktree, 'README.md'), 'utf8'), 'working')
    assert.strictEqual(git('show', ':README.md'), 'staged')
    // Read on the workspace after: a file, a checkpoint, and a copy of the task with its staging.
    assert.strictEqual(Buffer.from((yield* Effect.promise(() => homeCopyFile(worktree, 'out.txt')))?.bytes ?? []).toString(), 'built')
    yield* service.checkpointWorktree!({ workerId, projectId, worktree })
    assert.isUndefined(service.behind?.(worktree))
    const copy = yield* Effect.scoped(prepareWorkerFolder(worktree, { maxBytes: 64 * 1024 * 1024 }, true))
    assert.strictEqual(copy.index, git('write-tree').trim())
    assert.notStrictEqual(copy.index, copy.tree)
  }),
)

it.live('keeps a folder open, the worker’s copy with it, while its last checkpoint can’t land, and closes it once one does', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool, undefined, undefined, Duration.millis(20))
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    worker.refuse(true)
    yield* Scope.close(run, Exit.void)
    // Not stopped: the worker would remove its copy of the work. Still open and read there, and said to be behind.
    yield* until(
      Effect.sync(() => service.behind?.(worktree)),
      (said) => said?.includes('stays open, with the work, until they do') === true,
    )
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'unsent' })
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // Its work comes back at last: it closes.
    worker.refuse(false)
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    assert.isUndefined(service.behind?.(worktree))
    assert.isUndefined(service.away?.(worktree))
  }),
)

it.live('says the workspace’s copy is behind while an open folder’s steady sync can’t land, and not once one does', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool, undefined, undefined, Duration.millis(20))
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    // Open, its work coming back as it goes: nothing said, but that it is there.
    assert.isUndefined(service.behind?.(worktree))
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'open' })
    worker.refuse(true)
    yield* until(
      Effect.sync(() => service.behind?.(worktree)),
      (said) => said !== undefined,
    )
    assert.include(service.behind?.(worktree), 'couldn’t send the task’s latest changes workspace just now')
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'unsent' })
    // Still in use: it stays open, whatever its sync says.
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    worker.refuse(false)
    yield* until(
      Effect.sync(() => [service.behind?.(worktree)]),
      ([said]) => said === undefined,
    )
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'open' })
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    yield* Scope.close(run, Exit.void)
  }),
)

/**
 * The fake worker's update, as the pool decides it (agentRuns.ts): asked, it waits while any run of the worker's is open,
 * and is told once none is, as a run's end tells it. The workspace's ledger enrolls the worker, as asking needs.
 */
const askable = (worker: ReturnType<typeof fakeWorker>) => {
  let state: 'asked' | 'started' | undefined
  const tell = () => {
    if (state === 'asked' && worker.asked.runs.length === worker.asked.stopped) state = 'started'
  }
  const pool: AgentWorkerPool = {
    ...worker.pool,
    update: () => {
      state ??= 'asked'
      tell()
      return true
    },
    updateOf: () => (state === undefined ? undefined : { state: state === 'asked' ? 'waiting' : 'started' }),
    retryUpdate: tell,
    start: async (id, placement, start) => {
      const agent = await worker.pool.start(id, placement, start)
      return {
        ...agent,
        stop: async () => {
          const exit = await agent.stop()
          tell()
          return exit
        },
      }
    },
  }
  const ledger: WorkerLedger = { workers: () => [{ workerId, projectIds: [projectId], name: 'hermes-box' }], revoke: () => undefined }
  return { pool, ledger, told: () => state === 'started' }
}

// The worker deletes a run's checkout once it confirms the run stopped: a folder whose last work can't come back is never
// closed for an update, which would lose that work. The update waits for it, and says so.
it.live('never closes a folder whose last work can’t come back for an update: it waits, says why, and goes once that lands', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const update = askable(worker)
    const service = workerExecution(
      () => update.pool,
      () => update.ledger,
      undefined,
      Duration.millis(20),
    )
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    // What ran there ends, and its last work can't land: the folder stays open, the worker's copy with it.
    worker.refuse(true)
    yield* Scope.close(run, Exit.void)
    yield* until(
      Effect.sync(() => service.behind?.(worktree)),
      (said) => said !== undefined,
    )
    yield* service.update!(workerId)
    assert.isFalse(update.told())
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    assert.deepInclude(service.enrolled?.()?.[0], { update: { state: 'waiting' }, updateWaitsFor: [{ worktree, why: 'unsent' }] })
    // Its work lands at the next sync: the folder closes, its work back, and the worker is told.
    worker.refuse(false)
    yield* until(Effect.sync(update.told), (told) => told)
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
  }),
)

it.live('closes a task’s folder as the task moves off its worker, stopping what runs there, and opens nothing there until it is done', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 1 })
    assert.strictEqual(worker.asked.stopped, 1)
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    // A run asked for meanwhile doesn't open it there again.
    const refused = yield* Effect.scoped(Effect.flip(service.startCommand!(command(worktree, opening(worktree)))))
    assert.include(refused.reason, 'moving off')
    yield* Scope.close(run, Exit.void)
    service.unbar!({ workerId, worktree })
    yield* Effect.scoped(service.startCommand!(command(worktree, opening(worktree))))
    assert.lengthOf(worker.asked.runs, 2)
  }),
)
