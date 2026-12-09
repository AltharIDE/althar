import { execFileSync, spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { PassThrough } from 'node:stream'

import { AgentRunOutcome, type AgentManagedExit, type AgentRunExit } from '@althar/worker-protocol'
import type { AgentWorkerPool, WorkerAgentProcess, WorkerManagedProcess } from '@althar/worker-protocol/agent-runs'
import { assert, it } from '@effect/vitest'
import { Effect, Exit, Scope } from 'effect'

import { workerExecution, type WorkerLedger } from '../../../src/api/workerHome/execution'
import type { WorkerOpening } from '../../../src/store/plans/workerExecution'
import { repository, until } from '../../support/support'

const workerId = 'wrk_' + '1'.repeat(32)
const projectId = 'proj_' + '2'.repeat(32)
const workspaceId = 'ws_' + '3'.repeat(32)

/** What a worker's git says once its push of a task's branch went: the commit it pushed, and whether anything isn't committed. */
const PUSHED = 'c'.repeat(40)
const pushedLine = (dirty = false) =>
  `To https://github.test/meridian/api.git\n=\tHEAD:refs/heads/althar/retry\t[up to date]\nDone\nalthar-pushed ${PUSHED}${dirty ? ' dirty' : ''}\n`

/** How the worker's git answers a push of the task's branch, as its script there prints it; or the worker drops out (`gone`). */
type PushAnswer = { readonly said: string; readonly code: number } | 'gone'

/**
 * A worker that starts agents beside its run's own (or not, `shares`): what the home asks of it, recorded. Each run's own
 * agent, each helper and each command ends when the home stops it; a push of the task's branch, run in the task's folder
 * as a command, ends as its git answers (`answers`, one each, then a push that goes).
 */
const fakeWorker = (options: { readonly shares: boolean; readonly writes?: boolean; readonly refs?: boolean }) => {
  const asked = {
    runs: [] as Array<{ providerId: string; skills: boolean; setup: boolean }>,
    stopped: 0,
    released: 0,
    helpers: [] as Array<{ directory: string; providerId: string; skills: boolean }>,
    helpersStopped: 0,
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
        readPatch: async () => assert.fail('Nothing of a task’s work comes home as a patch.'),
        startCommand: async ({ directory, command, output }) => {
          if (command.includes('althar-pushed')) {
            asked.pushes.push({ directory, command })
            return push(output)
          }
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
    /** The next pushes of the task's branch answer so, in order. */
    answer: (...next: Array<PushAnswer>) => void answers.push(...next),
    /** The worker drops out: its run is gone, and nothing it held can be read. */
    drop: () => {
      current?.ended(exitOf(AgentRunOutcome.UNCONFIRMED))
      current = undefined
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
/** The task's branch pushed from its folder on the worker, to where its code host takes it. */
const pushing = (worktree: string, url = 'https://github.test/meridian/api.git', branch = 'althar/retry') => ({
  workerId,
  projectId,
  worktree,
  url,
  branch,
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
    // The person stops the run, the last of the task there: the worker's checkout is the task's only copy of what ran in it,
    // so the folder stays open, idle, until a push takes it all.
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.commandsStopped, 1)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    assert.deepStrictEqual(service.held?.(workerId), { workspaceId, agents: 0, commands: 0 })
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'open' })
    // Its branch pushed from there, in the task's folder, all of it committed: the folder closes.
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: false })
    assert.strictEqual(worker.asked.pushes.length, 1)
    assert.strictEqual(worker.asked.pushes[0]?.directory, '')
    assert.include(worker.asked.pushes[0]?.command, "'https://github.test/meridian/api.git'")
    assert.include(worker.asked.pushes[0]?.command, "'refs/althar/work/althar/retry'")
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
    assert.include(behind, 'went offline, and what was done in the task’s folder there since its branch was last pushed went with it')
    assert.deepStrictEqual(service.away?.(worktree), { workerId, why: 'offline' })
    // Nothing of it there to push now: the task's branch is as it was last pushed.
    assert.strictEqual(yield* service.pushFrom!(pushing(worktree)), 'here')
    // Back, the home's copy goes to it again, and the worker's is that once more.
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
  'brings refs the home fetched to a task’s folder on its worker, at once where it is open and as it opens, and says where its release can’t take them',
  () =>
    Effect.gen(function* () {
      const worktree = repository()
      const git = (...args: Array<string>) =>
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: worktree })
          .toString()
          .trim()
      // Main moved on at the remote, as the home fetched it.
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
      // Closed, its lead gone and its work pushed, and opened again: it has all the home brought it.
      yield* service.pushFrom!(pushing(worktree))
      yield* until(
        Effect.sync(() => worker.asked.stopped),
        (stopped) => stopped >= 1,
      )
      yield* Effect.scoped(service.open(lead(worktree)))
      assert.deepStrictEqual(worker.asked.brought[2]?.refs, [`refs/remotes/origin/main ${main}`, `refs/tags/v1 ${main}`])
      // Fetched again on the home since, and one whose commit the home no longer has: neither keeps a new one from going.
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
      assert.include(refused.message, 'older release that can’t take a branch from its home')
    }),
)

/**
 * A worker whose run's folder is a real Git checkout made from what the home sends, as the worker makes one: a command runs
 * in it with sh, as the worker runs one, what it prints going to the home, and it ends as it exits.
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
      writeFileSync(join(folder, '..', `${placement.workspaceId}.bundle`), Buffer.concat(chunks))
      sh(
        `git init -q && git fetch -q ../${placement.workspaceId}.bundle refs/althar/worker-snapshot && git checkout -q --detach FETCH_HEAD && git reset -q --mixed ${start!.checkout!.head}`,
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

it.live(
  'pushes the task’s branch from its folder with the worker’s own git, to Althar’s own ref only, and says what git said where it can’t',
  () =>
    Effect.gen(function* () {
      const worktree = repository()
      const git = (cwd: string, ...args: Array<string>) =>
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
          .toString()
          .trim()
      // The task's code host: a bare repository the worker's git reaches by its address.
      const host = mkdtempSync(join(tmpdir(), 'althar-host-'))
      git(host, 'clone', '-q', '--bare', worktree, '.')
      const worker = checkoutWorker()
      const service = workerExecution(() => worker.pool)
      const run = (line: string) => Effect.scoped(service.startCommand!({ ...command(worktree, opening(worktree)), command: line }))
      // Run opens its folder: its command commits there, and leaves a file it built that isn't.
      yield* run('printf committed > notes.md && git add notes.md && git commit -qm "On the worker" && printf built > out.txt')
      const there = git(worker.folder(), 'rev-parse', 'HEAD')
      // Its run over, the folder stays: the worker's checkout is the task's only copy of what it did.
      assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
      // Pushed from there with the worker's own git: the commit, and the file it didn't commit said to be there still.
      assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree, host)), { commit: there, dirty: true })
      assert.strictEqual(git(host, 'rev-parse', 'refs/althar/work/althar/retry'), there)
      assert.strictEqual(git(host, 'log', '-1', '--format=%s', 'refs/althar/work/althar/retry'), 'On the worker')
      // Nothing of the checkout's own config or refs went, nor any branch: only Althar's own ref for it, which no pull request
      // follows. The branch goes up from the home's copy, after what holds it.
      assert.deepStrictEqual(
        git(host, 'for-each-ref', '--format=%(refname)')
          .split('\n')
          .toSorted((a, b) => a.localeCompare(b)),
        ['refs/althar/work/althar/retry', 'refs/heads/main'],
      )
      // Not all of it committed there: the folder stays, with the file.
      assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
      assert.strictEqual(worker.stoppedRuns(), 0)
      // Someone else pushes the branch meanwhile: the worker's push doesn't touch it, its own ref only.
      const elsewhere = mkdtempSync(join(tmpdir(), 'althar-elsewhere-'))
      git(elsewhere, 'clone', '-q', host, '.')
      git(elsewhere, 'checkout', '-q', '-b', 'althar/retry')
      git(elsewhere, 'commit', '-q', '--allow-empty', '-m', 'Someone else')
      git(elsewhere, 'push', '-q', 'origin', 'althar/retry')
      const someoneElse = git(elsewhere, 'rev-parse', 'HEAD')
      yield* run('rm out.txt && printf more > more.md && git add more.md && git commit -qm "More on the worker"')
      const more = git(worker.folder(), 'rev-parse', 'HEAD')
      assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree, host)), { commit: more, dirty: false })
      assert.strictEqual(git(host, 'rev-parse', 'refs/althar/work/althar/retry'), more)
      assert.strictEqual(git(host, 'rev-parse', 'refs/heads/althar/retry'), someoneElse)
      // All of it pushed, nothing running there: the folder closes.
      yield* until(
        Effect.sync(() => worker.stoppedRuns()),
        (stopped) => stopped === 1,
      )
      assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
      // A rule of the host's that refuses it: said in git's own words, and the folder stays.
      yield* run('printf again > again.md && git add again.md && git commit -qm "Again on the worker"')
      const hook = join(host, 'hooks', 'pre-receive')
      writeFileSync(hook, '#!/bin/sh\necho "a rule here refuses it" >&2\nexit 1\n', { mode: 0o755 })
      const refused = yield* Effect.flip(service.pushFrom!(pushing(worktree, host)))
      assert.strictEqual(refused.why, 'refused')
      assert.include(refused.said, 'a rule here refuses it')
      assert.notInclude(refused.said, 'althar-pushed')
      assert.strictEqual(git(host, 'rev-parse', 'refs/althar/work/althar/retry'), more)
      assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
      rmSync(hook)
      // The rule lifted: it goes, all of it committed, and the folder closes.
      const merged = git(worker.folder(), 'rev-parse', 'HEAD')
      assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree, host)), { commit: merged, dirty: false })
      assert.strictEqual(git(host, 'rev-parse', 'refs/althar/work/althar/retry'), merged)
      yield* until(
        Effect.sync(() => worker.stoppedRuns()),
        (stopped) => stopped === 2,
      )
      assert.isFalse(service.holds?.({ workerId, projectId, worktree }))
    }),
)

it.live('keeps a folder open, the worker’s copy with it, until a push takes all of its work, and says why one didn’t', () =>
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
      // Refused by the host: its own lines, without git's hints.
      {
        said: `To https://github.test/meridian/api.git\n!\tHEAD:refs/heads/althar/retry\t[rejected] (fetch first)\nDone\nerror: failed to push some refs to 'https://github.test/meridian/api.git'\nhint: Updates were rejected because the remote contains work that you do not\nhint: have locally.\n`,
        code: 1,
      },
      // Not signed in to the host for git there.
      { said: "fatal: could not read Username for 'https://github.test': terminal prompts disabled\n", code: 128 },
      // The worker dropped out before it said.
      'gone',
      // It went, with a file there not committed.
      { said: pushedLine(true), code: 0 },
    )
    const refused = yield* Effect.flip(service.pushFrom!(pushing(worktree)))
    assert.deepStrictEqual(
      [refused.why, refused.said],
      [
        'refused',
        "!\tHEAD:refs/heads/althar/retry\t[rejected] (fetch first) error: failed to push some refs to 'https://github.test/meridian/api.git' hint: Updates were rejected because the remote contains work that you do not",
      ],
    )
    const signedOut = yield* Effect.flip(service.pushFrom!(pushing(worktree)))
    assert.deepStrictEqual(
      [signedOut.why, signedOut.said],
      ['sign_in', "fatal: could not read Username for 'https://github.test': terminal prompts disabled"],
    )
    const gone = yield* Effect.flip(service.pushFrom!(pushing(worktree)))
    assert.strictEqual(gone.why, 'away')
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: true })
    // None took it all: it stays open, the work there.
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // One does at last: it closes.
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: false })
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
 * and is told once none is, as a run's end tells it, or its stream let go. The home's ledger enrolls the worker, as asking
 * needs.
 */
const askable = (worker: ReturnType<typeof fakeWorker>) => {
  let state: 'asked' | 'started' | undefined
  const tell = () => {
    if (state === 'asked' && worker.asked.runs.length === worker.asked.stopped + worker.asked.released) state = 'started'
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
    // Asked while a command runs there: it waits for it, and says what of the home's it waits for.
    yield* service.update!(workerId)
    assert.isFalse(update.told())
    assert.strictEqual(worker.asked.released, 0)
    assert.deepInclude(service.enrolled?.()?.[0], { update: { state: 'waiting' }, updateWaitsFor: [{ worktree, why: 'commands' }] })
    // What ran there ends, its work not pushed: the folder stays open, the worker's copy with it.
    yield* Scope.close(run, Exit.void)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // Asked again, idle: its stream let go, never stopped, and the worker told to update, keeping the folder through it.
    yield* service.update!(workerId)
    assert.strictEqual(worker.asked.released, 1)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(update.told())
    // The task's still, the worker keeping it: nothing reaches it until its stream comes back.
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
  }),
)

it.live('closes a task’s folder as the task moves off its worker, its work pushed first, and opens nothing there until it is done', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    yield* Effect.scoped(service.startCommand!(command(worktree, opening(worktree))))
    // The move bars it there first, so nothing more opens there, and then its work goes up from there: a push runs there
    // all the same, as what the move takes the work by.
    service.bar!({ workerId, worktree })
    assert.deepStrictEqual(yield* service.pushFrom!(pushing(worktree)), { commit: PUSHED, dirty: false })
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

it.live('stops what runs in a task’s folder as the task moves off its worker, and keeps it there where its work isn’t all pushed', () =>
  Effect.gen(function* () {
    const worktree = repository()
    const worker = fakeWorker({ shares: true })
    const service = workerExecution(() => worker.pool)
    const run = yield* Scope.make()
    yield* service.startCommand!(command(worktree, opening(worktree))).pipe(Scope.provide(run))
    // What runs there stops with the move, and the folder stays there with what it did since its last push.
    const refused = yield* Effect.flip(service.closeFolder!({ workerId, worktree }))
    assert.include(refused.message, 'hasn’t pushed everything done in the task’s folder there, so its folder stays there with it')
    assert.strictEqual(worker.asked.commandsStopped, 1)
    assert.strictEqual(worker.asked.stopped, 0)
    assert.isTrue(service.holds?.({ workerId, projectId, worktree }))
    // Its run over, its work pushed with nothing running there, the move goes.
    yield* Scope.close(run, Exit.void)
    yield* service.pushFrom!(pushing(worktree))
    assert.deepStrictEqual(yield* service.closeFolder!({ workerId, worktree }), { stopped: 0 })
    yield* until(
      Effect.sync(() => worker.asked.stopped),
      (stopped) => stopped === 1,
    )
  }),
)
