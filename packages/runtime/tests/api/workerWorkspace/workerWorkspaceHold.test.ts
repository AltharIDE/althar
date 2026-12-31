import { execFileSync, spawnSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import type { AgentWorkerPool, WorkerAgentProcess, WorkerManagedProcess } from '@althar/worker-protocol/agent-runs'
import { assert, it } from '@effect/vitest'
import { Effect, Exit, Scope } from 'effect'

import { workerExecution, type WorkerLedger } from '../../../src/api/workerWorkspace/execution'
import { holdOn } from '../../../src/store/plans/workerWait'
import type { WorkerOpening } from '../../../src/store/plans/workerExecution'
import { repository, until } from '../../support/support'

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)
const folderId = 'ws_' + '3'.repeat(32)

/** What a worker's send of a task's work says where the workspace has its head already: that commit, and whether anything isn't committed. */
const PUSHED = 'c'.repeat(40)
const pushedLine = (dirty = false) => `althar-sent ${PUSHED} none${dirty ? ' dirty' : ''}\n`

/** How the worker's git answers a push of the task's branch, as its script there prints it; or the worker drops out (`gone`). */
type PushAnswer = { readonly said: string; readonly code: number } | 'gone'

/**
 * A worker that starts agents beside its run's own (or not, `shares`): what the workspace asks of it, recorded. Each run's own
 * agent, each helper and each command ends when the workspace stops it; a push of the task's branch, run in the task's folder
 * as a command, ends as its git answers (`answers`, one each, then a push that goes).
 */
const fakeWorker = (options: { readonly shares: boolean; readonly writes?: boolean; readonly refs?: boolean }) => {
  const asked = {
    runs: [] as Array<{ providerId: string; skills: boolean; setup: boolean }>,
    stopped: 0,
    released: 0,
    helpers: [] as Array<{ directory: string; providerId: string; skills: boolean }>,
    helpersStopped: 0,
    /** Each helper started in a copy of its own, as a reviewer is. */
    copies: [] as Array<{ directory: string; providerId: string; head: string }>,
    commands: [] as Array<{ directory: string; command: string }>,
    commandsStopped: 0,
    pushes: [] as Array<{ directory: string; command: string }>,
    written: [] as Array<{ path: string; text: string }>,
    /** Each bring's refs, by name at commit, and the heads its bundle carries, as git lists them. */
    brought: [] as Array<{ refs: Array<string>; heads: Array<string> }>,
  }
  const answers: Array<PushAnswer> = []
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
  /** A push, as its git answers it: what it printed, and how it ended. */
  const push = (output: (bytes: Uint8Array) => void): WorkerManagedProcess => {
    const answer = answers.shift() ?? { said: pushedLine(), code: 0 }
    if (answer !== 'gone') output(Buffer.from(answer.said))
    return {
      exit: Promise.resolve({
        $typeName: 'althar.worker.v1.AgentManagedExit',
        ...(answer === 'gone' ? { outcome: AgentRunOutcome.UNCONFIRMED } : { outcome: AgentRunOutcome.EXITED, exitCode: answer.code }),
      }),
      stop: async () => undefined,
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
    // The workspace's own release, which an update brings its workers to: every workspace that asks one names it.
    release: '0.3.0',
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
      let away = false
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
        away: () => away,
        // Its stream let go, the worker keeps the folder, and its checkout with it, as through a connection that drops.
        release: () => {
          asked.released += 1
          owns = false
          away = true
        },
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
        readPatch: async () => assert.fail('Nothing of a task’s work comes back as a patch.'),
        startCommand: async ({ directory, command, output }) => {
          if (command.includes('althar-sent')) {
            asked.pushes.push({ directory, command })
            return push(output)
          }
          asked.commands.push({ directory, command })
          return managed(() => {
            asked.commandsStopped += 1
          })
        },
        startHelper: async ({ directory, providerId, skills, checkout }) => {
          if (checkout !== undefined) {
            asked.copies.push({ directory, providerId, head: checkout.head })
            return {
              ...managed(
                () => {
                  asked.helpersStopped += 1
                },
                async () => undefined,
              ),
              checkoutPath: '/worker/review',
              ownsProcess: () => true,
            }
          }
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
    /** The next pushes of the task's branch answer so, in order. */
    answer: (...next: Array<PushAnswer>) => void answers.push(...next),
    /** The worker drops out: its run is gone, and nothing it held can be read. */
    drop: () => {
      current?.ended(exitOf(AgentRunOutcome.UNCONFIRMED))
      current = undefined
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
/** The task's work sent from its folder on the worker, the workspace having `known` of it. */
const pushing = (worktree: string, known: ReadonlyArray<string> = []) => ({
  workerId,
  projectId,
  worktree,
  known,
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
    // The person stops the run, the last of the task there: the worker's checkout is the task's only copy of what ran in it,
    // so the folder stays open, idle, until a push takes it all.
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.commandsStopped, 1)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    assert.deepStrictEqual(service.held?.(workerId), { folderId, agents: 0, commands: 0 })
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'open' })
    // Its branch pushed from there, in the task's folder, all of it committed: the folder closes.
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: false, bundle: null })
    assert.strictEqual(worker.asked.pushes.length, 1)
    assert.strictEqual(worker.asked.pushes[0]?.directory, '')
    // Sent over the worker's own connection, as a bundle of what the workspace hasn't: nothing goes to the code host.
    assert.include(worker.asked.pushes[0]?.command, 'git bundle create')
    assert.notInclude(worker.asked.pushes[0]?.command, 'push')
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    assert.isUndefined(service.held?.(workerId))
    // Closed with all of it pushed, nothing is said to be behind, and there is nothing more there to push.
    assert.isUndefined(service.behind?.(worktree))
    assert.isUndefined(service.away?.(worktree))
    assert.strictEqual(yield* service.pushFrom!(pushing(worktree)), 'here')
    assert.strictEqual(worker.asked.pushes.length, 1)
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
    // A helper of a lead started again keeps it open too, and the folder closes only after both, and once its work is pushed.
    const again = yield* Scope.make()
    yield* service.open(lead(worktree)).pipe(Scope.provide(again))
    const helper = yield* Scope.make()
    yield* service.openHelper!({ ...lead(worktree), directory: 'web' }).pipe(Scope.provide(helper))
    yield* Scope.close(again, Exit.void)
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.stopped, 0)
    // Pushed while the helper is still at work, its work there may change after: the folder stays.
    yield* service.pushFrom!(pushing(worktree))
    yield* Scope.close(helper, Exit.void)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    yield* service.pushFrom!(pushing(worktree))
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
    assert.include(behind, 'went offline, and what was done in the task’s folder there since its branch was last pushed went with it')
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'offline' })
    // Nothing of it there to push now: the task's branch is as it was last pushed.
    assert.strictEqual(yield* service.pushFrom!(pushing(worktree)), 'here')
    // Back, the workspace's copy goes to it again, and the worker's is that once more.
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
      // Closed, its lead gone and its work pushed, and opened again: it has all the workspace brought it.
      yield* service.pushFrom!(pushing(worktree))
      yield* until(
        Effect.sync(() => worker.asked.stopped),
        (stopped) => stopped >= 1,
      )
      yield* Effect.scoped(service.open(lead(worktree)))
      assert.deepStrictEqual(worker.asked.brought[2]?.refs, [`refs/remotes/origin/main ${main}`, `refs/tags/v1 ${main}`])
      // Fetched again on the workspace since, and one whose commit the workspace no longer has: neither keeps a new one from going.
      yield* service.pushFrom!(pushing(worktree))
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
 * in it with sh, as the worker runs one, what it prints going to the workspace, and it ends as it exits.
 */
const checkoutWorker = () => {
  let folder: string | undefined
  let stopped = 0
  const env = {
    ...process.env,
    GIT_AUTHOR_NAME: 'Worker',
    GIT_AUTHOR_EMAIL: 'w@althar.test',
    GIT_COMMITTER_NAME: 'Worker',
    GIT_COMMITTER_EMAIL: 'w@althar.test',
  }
  // Git's own sh on Windows, found on its PATH, as the commands it runs are Git's.
  const sh = (command: string) => execFileSync('sh', ['-c', command], { cwd: folder, env }).toString().trim()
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
        stop: async () => {
          stopped += 1
          return agent.stop()
        },
        // As the worker runs it: its output, what it said on stderr after what it said on stdout (`exec 2>&1`), and its end.
        startCommand: async ({ command, output }) => {
          const ran = spawnSync('sh', ['-c', `exec 2>&1\n${command}`], { cwd: folder, env })
          output(ran.stdout)
          return {
            exit: Promise.resolve({
              $typeName: 'althar.worker.v1.AgentManagedExit',
              outcome: AgentRunOutcome.EXITED,
              exitCode: ran.status ?? 1,
            }),
            stop: async () => undefined,
          }
        },
      }
    },
  }
  return { pool, stoppedRuns: () => stopped, folder: () => folder ?? '', sh }
}

it.live('sends the task’s work from its folder as a git bundle of what the workspace hasn’t, over the worker’s own connection', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const git = (cwd: string, ...args: Array<string>) =>
      execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
        .toString()
        .trim()
    const worker = checkoutWorker()
    const service = workerExecution(() => worker.pool)
    const run = (line: string) => Effect.scoped(service.startCommand!({ ...command(worktree, opening(worktree)), command: line }))
    // Run opens its folder: its command commits there, and leaves a file it built that isn't.
    yield* run('printf committed > notes.md && git add notes.md && git commit -qm "On the worker" && printf built > out.txt')
    const there = git(worker.folder(), 'rev-parse', 'HEAD')
    const workspace = git(worktree, 'rev-parse', 'HEAD')
    // Its run over, the folder stays: the worker's checkout is the task's only copy of what it did.
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // Sent from there, the workspace having its start: the commit, in a bundle of only what the workspace hasn't, and the file it
    // didn't commit said to be there still. The workspace fetches from it as from any repository.
    const sent = yield* service.pushFrom!(pushing(worktree, [workspace]))
    assert.deepInclude(sent, { commit: there, dirty: true })
    const bundle = sent === 'here' ? null : sent.bundle
    assert.isNotNull(bundle)
    git(worktree, 'fetch', '-q', bundle ?? '', 'HEAD:refs/remotes/althar-worker/proof')
    assert.strictEqual(git(worktree, 'rev-parse', 'refs/remotes/althar-worker/proof'), there)
    assert.strictEqual(git(worktree, 'log', '-1', '--format=%s', 'refs/remotes/althar-worker/proof'), 'On the worker')
    assert.strictEqual(git(worktree, 'rev-list', '--count', `${workspace}..refs/remotes/althar-worker/proof`), '1')
    // Not all of it committed there: the folder stays, with the file.
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    assert.strictEqual(worker.stoppedRuns(), 0)
    // All of it committed, the workspace having it already: nothing comes but its head, and the folder closes.
    yield* run('rm out.txt')
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree, [there])), { commit: there, dirty: false, bundle: null })
    yield* until(
      Effect.sync(() => worker.stoppedRuns()),
      (stopped) => stopped === 1,
    )
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
  }),
)

it.live('keeps a folder open, the worker’s copy with it, until a send takes all of its work, and says why one didn’t', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    yield* Effect.scoped(service.startCommand!(command(worktree, opening(worktree))))
    // Not stopped: the worker would remove its copy of the work. Still open there, and said to be.
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'open' })
    worker.answer(
      // Git there couldn't make its bundle: its own lines, without git's hints.
      { said: 'fatal: bad object HEAD\nhint: is the checkout whole?\n', code: 1 },
      // It said nothing it was asked for: no head, nothing sent.
      { said: 'something else\n', code: 0 },
      // The worker dropped out before it said.
      'gone',
      // It went, with a file there not committed.
      { said: pushedLine(true), code: 0 },
    )
    const refused = yield* Effect.flip(service.pushFrom!(pushing(worktree)))
    assert.deepStrictEqual([refused.why, refused.said], ['refused', 'fatal: bad object HEAD'])
    const unsaid = yield* Effect.flip(service.pushFrom!(pushing(worktree)))
    assert.strictEqual(unsaid.why, 'refused')
    const gone = yield* Effect.flip(service.pushFrom!(pushing(worktree)))
    assert.strictEqual(gone.why, 'away')
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: true, bundle: null })
    // None took it all: it stays open, the work there.
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // One does at last: it closes.
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: false, bundle: null })
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    assert.isUndefined(service.behind?.(worktree))
    assert.isUndefined(service.away?.(worktree))
  }),
)

/**
 * The fake worker's update, as the pool decides it (agentRuns.ts): asked, it waits while any run of the worker's is open,
 * and is told once none is, as a run's end tells it, or its stream let go. The workspace's ledger enrolls the worker, as asking
 * needs.
 */
const askable = (worker: ReturnType<typeof fakeWorker>) => {
  let state: 'asked' | 'started' | undefined
  const tell = () => {
    if (state === 'asked' && worker.asked.runs.length === worker.asked.stopped + worker.asked.released) state = 'started'
  }
  const list = () => worker.pool.list(projectId).map((one) => ({ ...one, sideBySide: true, busy: state !== undefined }))
  const pool: AgentWorkerPool = {
    ...worker.pool,
    connected: list,
    list,
    update: () => {
      state ??= 'asked'
      tell()
      return true
    },
    updateOf: () => (state === undefined ? undefined : { state: state === 'asked' ? 'waiting' : 'started' }),
    retryUpdate: tell,
    holdUpdatesWhile: () => undefined,
    // The workspace's own release, which an update brings its workers to: every workspace that asks one names it.
    release: '0.3.0',
    start: async (id, placement, start) => {
      const agent = await worker.pool.start(id, placement, start)
      return {
        ...agent,
        stop: async () => {
          const exit = await agent.stop()
          tell()
          return exit
        },
        release: () => {
          agent.release?.()
          tell()
        },
      }
    },
  }
  const ledger: WorkerLedger = { workers: () => [{ workerId, projectIds: [projectId], name: 'hermes-box' }], revoke: () => undefined }
  return { pool, ledger, told: () => state === 'started' }
}

// The worker deletes a run's checkout once it confirms the run stopped: a folder whose work isn't pushed is never stopped for
// an update, which would lose that work. Idle, its stream is let go, and the worker keeps it, its checkout with it, through it.
it.live('never stops a folder whose work isn’t pushed for an update: it lets its stream go, and the worker keeps it through it', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const update = askable(worker)
    const service = workerExecution(
      () => update.pool,
      () => update.ledger,
    )
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    // Asked while a command runs there: it waits for it, and says what of the workspace's it waits for.
    yield* service.update!(workerId)
    assert.isFalse(update.told())
    assert.strictEqual(worker.asked.released, 0)
    assert.deepInclude(service.enrolled?.()?.[0], { update: { state: 'waiting' }, updateWaitsFor: [{ worktree, why: 'commands' }] })
    // Nothing else needs to ask for the update when the last use ends.
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.released, 1)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(update.told())
    // The task's still, the worker keeping it: nothing reaches it until its stream comes back.
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
  }),
)

it.live('lets the lead rejoin the folder holding an update even if its command ends during the start', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const update = askable(worker)
    const service = workerExecution(
      () => update.pool,
      () => update.ledger,
    )
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    yield* service.update!(workerId)
    assert.isUndefined(holdOn(service, projectId, workerId, folderId))
    assert.deepStrictEqual(holdOn(service, projectId, workerId, 'another'), { kind: 'updating' })
    const reserved = service.reserve!(workerId, folderId)
    assert.isDefined(reserved)
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.released, 0)
    const turn = yield* Scope.make()
    const running = yield* service.open(lead(worktree)).pipe(Scope.provide(turn))
    reserved!()
    assert.isTrue(running.joined)
    assert.lengthOf(worker.asked.runs, 1)
    assert.isFalse(update.told())
    yield* Scope.close(turn, Exit.void)
    assert.isTrue(update.told())
    assert.strictEqual(worker.asked.stopped, 0)
    assert.deepStrictEqual(holdOn(service, projectId, workerId, folderId), { kind: 'updating' })
  }),
)

for (const reserved of [false, true]) {
  it.live(`releases an idle folder for an update ${reserved ? 'once a pending start is cancelled' : 'at once'}`, () =>
    Effect.gen(function* () {
      const worktree = repository()
      const worker = fakeWorker({ shares: true })
      const update = askable(worker)
      const service = workerExecution(
        () => update.pool,
        () => update.ledger,
      )
      yield* Effect.scoped(service.open(lead(worktree)))
      assert.strictEqual(worker.asked.released, 0)
      const cancel = reserved ? service.reserve!(workerId, folderId) : undefined
      yield* service.update!(workerId)
      if (reserved) {
        assert.isFalse(update.told())
        assert.strictEqual(worker.asked.released, 0)
        cancel!()
      }
      assert.isTrue(update.told())
      assert.strictEqual(worker.asked.released, 1)
      assert.strictEqual(worker.asked.stopped, 0)
    }),
  )
}

it.live('closes a task’s folder as the task moves off its worker, its work pushed first, and opens nothing there until it is done', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    yield* Effect.scoped(service.startCommand!(command(worktree, opening(worktree))))
    // The move bars it there first, so nothing more opens there, and then its work goes up from there: a push runs there
    // all the same, as what the move takes the work by.
    service.bar!({ workerId, worktree })
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: false, bundle: null })
    assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 0 })
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
    assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    // A run asked for meanwhile doesn't open it there again.
    const refused = yield* Effect.scoped(Effect.flip(service.startCommand!(command(worktree, opening(worktree)))))
    assert.include(refused.reason, 'moving off')
    service.unbar!({ workerId, worktree })
    yield* Effect.scoped(service.startCommand!(command(worktree, opening(worktree))))
    assert.lengthOf(worker.asked.runs, 2)
  }),
)

it.live(
  'stops what runs in a task’s folder as the task moves off its worker, its work pushed again with nothing running there, and keeps it there where that push can’t take it all',
  () =>
    Effect.gen(function* () {
      const worktree = repository()
      const worker = fakeWorker({ shares: true })
      const service = workerExecution(() => worker.pool)
      const run = yield* Scope.make()
      yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
      service.bar!({ workerId, worktree })
      // Pushed while it runs, as a move pushes first: what it does after may change the work, so that push doesn't close it.
      yield* service.pushFrom!(pushing(worktree))
      // The move stops it, and asks for the work once more: nothing runs there now, so a push takes all of it.
      assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 1, again: true })
      assert.strictEqual(worker.asked.commandsStopped, 1)
      assert.strictEqual(worker.asked.stopped, 0)
      assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
      // That push takes it all, though the command's own scope hasn't ended yet, and the move goes.
      yield* service.pushFrom!(pushing(worktree))
      assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 0 })
      yield* until(
        Effect.sync(() => worker.asked.stopped),
        (stopped) => stopped === 1,
      )
      yield* Scope.close(run, Exit.void)
      service.unbar!({ workerId, worktree })

      // Again, where that push leaves something there not committed: the folder stays there with it.
      const again = yield* Scope.make()
      yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(again))
      service.bar!({ workerId, worktree })
      assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 1, again: true })
      worker.answer({ said: pushedLine(true), code: 0 })
      assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: true, bundle: null })
      const refused = yield* Effect.flip(service.closeFolder!({ workerId, worktree }))
      assert.include(refused.message, 'hasn’t pushed everything done in the task’s folder there, so its folder stays there with it')
      assert.strictEqual(worker.asked.stopped, 1)
      assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
      // Back from the move, what starts there again is pushed again before a move closes it.
      service.unbar!({ workerId, worktree })
      yield* Scope.close(again, Exit.void)
      const after = yield* Scope.make()
      yield* service.startCommand!(command(worktree)).pipe(Scope.provide(after))
      service.bar!({ workerId, worktree })
      assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 1, again: true })
      yield* Scope.close(after, Exit.void)
    }),
)

it.live('reviews a task on its worker beside its folder there, in a copy of what the review reads, and leaves the folder to its lead', () =>
  Effect.gen(function* () {
    const worktree = repository()
    // The workspace's review copy: what this round reads, at its own commit.
    const copy = repository()
    const reads = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: copy }).toString().trim()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    // Nothing of the task open there: the review opens its folder as the lead's start would, setup and all.
    const review = yield* Scope.make()
    const reviewer = yield* service.openReviewer!({
      ...lead(worktree),
      copy,
      directory: '',
      setup: { directory: '', commands: ['bun install'] },
    }).pipe(Scope.provide(review))
    assert.deepStrictEqual(worker.asked.runs, [{ providerId: 'codex', skills: false, setup: true }])
    assert.deepStrictEqual(reviewer.setup, { code: 0, timedOut: false, output: 'installed' })
    assert.isUndefined(reviewer.joined)
    // It reads in a copy of its own there, of what the round reads, never in the task's folder.
    assert.deepStrictEqual(worker.asked.copies, [{ directory: '', providerId: 'codex', head: reads }])
    assert.deepStrictEqual(worker.asked.helpers, [])
    assert.strictEqual(reviewer.path, '/worker/review')
    assert.deepStrictEqual(service.held?.(workerId), { folderId, agents: 1, commands: 0 })
    // The person writes to the lead meanwhile: it joins the task's folder the review opened, and runs in it, not the copy.
    const turn = yield* Scope.make()
    const running = yield* service.open(lead(worktree)).pipe(Scope.provide(turn))
    assert.isTrue(running.joined)
    assert.strictEqual(running.path, '/worker/task')
    assert.strictEqual(worker.asked.runs.length, 1)
    // The review ends: the lead's folder stays, its lead at work in it.
    yield* Scope.close(review, Exit.void)
    assert.strictEqual(worker.asked.helpersStopped, 1)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // A second round, the lead's turn still going: it joins the folder, and reads a copy of its own again.
    const again = yield* Scope.make()
    const second = yield* service.openReviewer!({ ...lead(worktree), copy, directory: '' }).pipe(Scope.provide(again))
    assert.isTrue(second.joined)
    assert.strictEqual(worker.asked.copies.length, 2)
    yield* Scope.close(again, Exit.void)
    yield* Scope.close(turn, Exit.void)
  }),
)

it.live('takes no review on a worker that starts no agent beside its run’s own', () =>
  Effect.gen(function* () {
    const worker = fakeWorker({ shares: false })
    const service = workerExecution(() => worker.pool)
    const refused = yield* Effect.scoped(Effect.flip(service.openReviewer!({ ...lead(repository()), copy: repository(), directory: '' })))
    assert.include(refused.message, 'can’t start a reviewer')
    assert.deepStrictEqual(worker.asked.runs, [])
  }),
)
