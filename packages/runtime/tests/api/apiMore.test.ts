import { createHash, randomBytes } from 'node:crypto'
import { execFileSync, spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'
import { Duplex, PassThrough, Readable, Writable } from 'node:stream'
import { once } from 'node:events'
import { MessageChannel } from 'node:worker_threads'

import { Api, clientProtocol, emitterPort, type ClientIdentity, type ThreadSnapshot } from '@althar/contracts'
import { AgentRequestFailed, AgentStartFailed, agents as registry } from '@althar/provider-adapters'
import { fakeAgentMain, scenarios } from '@althar/provider-adapters/testing'
import { createDeviceKey } from '@althar/transport-node'
import { AgentRunOutcome, type AgentManagedExit } from '@althar/worker-protocol'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Context, Deferred, Duration, Effect, Fiber, Layer, Logger, References, Stream } from 'effect'
import { TestClock } from 'effect/testing'
import { RpcClient } from 'effect/rpc'
import { until } from '@althar/testing/effect'

import { connection, services } from '../../src/api/api'
import { logLine } from '../../src/kit/files/logFile'
import { text } from '../../src/api/plans'
import { type AgentEntry, Agents, type RuntimeOptions } from '../../src/store/instance/config'
import { ClientIdentities } from '../../src/api/clients/identities'
import { Instance } from '../../src/store/instance/instance'
import { Folders } from '../../src/workspace/projects/folders'
import { Helpers } from '../../src/coordinator/helpers'
import { Secrets } from '../../src/connections/secrets'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { type WorkerExecution, type WorkerOpening, WorkerPushFailed } from '../../src/store/plans/workerExecution'
import { WorkerTaken } from '../../src/store/plans/workerWait'

import { callTool, fakeAgents, fakeConnectors, onTestClock, repository, ROOMY, sessionMetas } from '../support/support'
import { checkoutThere, commitThere, pushedFrom, withOrigin, type WorkerPush } from '../support/workerPushes'

/*
 * More of the API, as the app's window has it: an agent Althar can download
 * for the person, a task of several repositories opened in an editor, and a
 * question the coordinator asks, answered from the window.
 */

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`

const connected = (
  options: {
    readonly agents?: Layer.Layer<Agents>
    readonly editors?: RuntimeOptions['editors']
    readonly workers?: RuntimeOptions['workers']
    readonly countdown?: Duration.Duration
    readonly workerWait?: RuntimeOptions['workerWait']
    /** Where the runtime logs, in place of the console: its tools and its loops log there too. */
    readonly logged?: Layer.Layer<never>
  } = {},
) =>
  Effect.gen(function* () {
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: options.agents ?? fakeAgents(),
        secrets: Secrets.memory(),
        connectors: fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        agentsRoot: mkdtempSync(join(tmpdir(), 'althar-agents-')),
        busy: { machine: ROOMY },
        checksAppear: Duration.zero,
        ...(options.countdown === undefined ? {} : { countdown: options.countdown }),
        ...(options.workers === undefined ? {} : { workers: options.workers }),
        ...(options.workerWait === undefined ? {} : { workerWait: options.workerWait }),
        ...(options.editors === undefined ? {} : { editors: options.editors }),
      }),
    ).pipe(options.logged === undefined ? (effect) => effect : Effect.provide(options.logged))
    const connect = (kind: 'window' | 'socket', identity?: ClientIdentity) =>
      Effect.gen(function* () {
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        yield* Effect.forkScoped(
          Layer.launch(
            connection(
              emitterPort(channel.port1, (data) => data),
              { kind },
              identity,
            ),
          ).pipe(Effect.provideContext(context)),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
      })
    const client = yield* connect('window')
    const grant = (path: string) => Context.get(context, Folders).allow(path)
    const separateDevice = Effect.gen(function* () {
      const keys = yield* createDeviceKey
      const paired = yield* Context.get(context, ClientIdentities).register({
        role: 'socket',
        publicKey: keys.publicKey,
        name: 'Another desktop',
      })
      const instance = Context.get(context, Instance)
      return yield* connect('socket', {
        workspaceId: instance.workspaceId,
        actorId: instance.personId,
        deviceId: paired.deviceId,
        role: 'socket',
      })
    })
    return { client, grant, connect, separateDevice, helpers: Context.get(context, Helpers), context }
  })

const idle = (thread: { readonly session: ThreadSnapshot['session'] }) =>
  thread.session !== null && !thread.session.turnRunning && thread.session.turnEndedAt !== null

/** What a worker's own check found where it can take a task: its sandbox starts, it has git, and its agents started there. */
const READY = {
  sandbox: { starts: true as const },
  tools: [{ name: 'git', version: '2.43.0' }],
  models: [],
  agents: [
    { providerId: 'codex', starts: true },
    { providerId: 'claude-code', starts: true },
  ],
}

const openFakeWorker = (cwd: string) =>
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

/**
 * A worker that runs one agent at a time, as its slot does (agentRuns.ts): a start while a run holds it is turned away as
 * taken; `failing` starts fail first, as a worker that can't start the agent. `held` is the folder its run holds, which
 * a test lets go of as the run ends there. `away`, once a test sets it: it isn't connected now. `wait` how long a start waits.
 */
/** A worker of an older release, one task at a time; a start waits `wait` for it away, or as long as the workspace does unless a test says (`workspace`). */
const oneAtATime = (wait: Duration.Duration | 'home' = Duration.seconds(5)) =>
  Effect.gen(function* () {
    const workerId = 'wrk_' + '6'.repeat(32)
    const workerPath = repository()
    const state = {
      projectId: '',
      held: undefined as string | undefined,
      failing: 0,
      /** Not connected now, as between a lost connection and its reconnect. */
      away: false,
      /** How often the worker was asked to stop a run it holds that no lead here holds (`settle`). */
      settled: 0,
      opened: [] as Array<string>,
      folderOf: new Map<string, string>(),
    }
    const { client, grant } = yield* connected({
      workerWait: { every: Duration.millis(20), sayAfter: Duration.zero, ...(wait === 'home' ? {} : { away: wait }) },
      workers: {
        // Free when the tasks were planned on it, as when the person writes to a task placed there before.
        list: () => (state.away ? [] : [{ workerId, name: 'hermes-box', providers: ['codex'], busy: false, readiness: READY }]),
        enrolled: () => [
          {
            workerId,
            name: 'hermes-box',
            seen: state.away ? { connectedAt: 1, leftAt: 2 } : { connectedAt: 1 },
            connected: !state.away,
            busy: state.held !== undefined,
            providers: ['codex'],
            projectIds: [state.projectId],
            ...(state.held === undefined ? {} : { folderId: state.held }),
          },
        ],
        open: (request) =>
          Effect.gen(function* () {
            state.folderOf.set(request.worktree, request.folderId)
            if (state.held !== undefined) return yield* new WorkerTaken({ workerId, reason: 'The worker is already running an agent.' })
            if (state.failing > 0) {
              state.failing -= 1
              return yield* new AgentStartFailed({ command: 'codex', reason: 'The worker could not start the agent.' })
            }
            state.held = request.folderId
            state.opened.push(request.folderId)
            return { path: workerPath, toolPort: request.toolPort, transport: yield* openFakeWorker(workerPath), checkpoint: Effect.void }
          }),
        settle: () => {
          state.settled += 1
          return true
        },
      },
    })
    const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
    state.projectId = project.id
    yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, permissions: 'ask', allowEverything: false })
    const start = (title: string, description: string) =>
      client.StartTask({
        commandId: commandId(),
        projectId: project.id,
        workerId,
        title,
        description,
        end: 'ready',
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      })
    /** A task placed on it that has done its step, its lead stopped since: its run there ended, so the worker is free. */
    const placed = (title: string) =>
      Effect.gen(function* () {
        const task = yield* start(title, '[lead:finish]')
        yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
        )
        yield* client.StopSession({ commandId: commandId(), threadId: task.threadId })
        const stopped = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => thread.session === null)
        state.held = undefined
        // Its thread's worktree, by which the worker's starts are told apart.
        state.folderOf.set(task.threadId, state.folderOf.get(stopped.task.worktree ?? '') ?? '')
        return { ...task, title }
      })
    /** Another task's lead started there, holding it while it asks the person something. */
    const holding = (title: string) =>
      Effect.gen(function* () {
        const task = yield* start(title, '[lead:permission] [lead:finish]')
        yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.attention.some((one) => one.kind === 'permission'),
        )
        return task
      })
    /** The thread, once it says that. */
    const says = (threadId: string, words: string) =>
      until(client.GetThread({ threadId, fresh: true }), (thread) =>
        thread.items.some((item) => item.kind === 'notice' && JSON.stringify(item.content).includes(words)),
      )
    /** The thread, once its lead has read what the person said and answered. */
    const read = (threadId: string, said: string) =>
      until(
        client.GetThread({ threadId, fresh: true }),
        (thread) =>
          idle(thread) &&
          thread.items.some((item) => item.kind === 'user_message' && item.content.text === said && item.input?.state === 'delivered'),
      )
    return { client, state, placed, holding, says, read }
  })

/** A folder holding a repository for each name, as a project of several opens from. */
const folderWith = (names: ReadonlyArray<string>) => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
  for (const name of names) {
    const path = join(folder, name)
    mkdirSync(path)
    const git = (...args: Array<string>) => execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: path })
    git('init', '-q', '-b', 'main')
    writeFileSync(join(path, 'README.md'), `# ${name}\n`)
    git('add', '.')
    git('commit', '-q', '-m', 'Start')
  }
  return folder
}

describe('an agent Althar can download, through the API', () => {
  it.live('says how large its download is, and that none is under way', () => {
    // The fake agent, with OpenCode's command and its release to download.
    const downloadable = Layer.effect(
      Agents,
      Effect.gen(function* () {
        const fakes = yield* Agents
        const changed = (entry: AgentEntry): AgentEntry =>
          entry.definition.id === 'opencode'
            ? {
                ...entry,
                definition: { ...entry.definition, ...(registry.opencode.cli === undefined ? {} : { cli: registry.opencode.cli }) },
              }
            : entry
        return Agents.of({ list: fakes.list.map(changed), get: (id) => Effect.map(fakes.get(id), changed) })
      }),
    ).pipe(Layer.provide(fakeAgents()))
    return Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected({ agents: downloadable })
        const status = yield* client.Status({})
        const opencode = status.agents.find((agent) => agent.id === 'opencode')
        assert.deepStrictEqual(opencode?.download, {
          size: (registry.opencode.cli?.download as { size?: string } | undefined)?.size ?? '',
          installing: false,
          pinned: null,
        })
        assert.isFalse(opencode?.kept)
        // One without a command of its own to download offers none.
        assert.isNull(status.agents.find((agent) => agent.id === 'codex')?.download)
      }),
    )
  })
})

describe('a task of several repositories, through the API', () => {
  it.live('starts in the repositories named, and opens in an editor on the folder that holds its worktrees', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const opens: Array<[string, string, string | null, number | null]> = []
        const { client, grant } = yield* connected({
          editors: {
            list: () => [{ id: 'zed', name: 'Zed' }],
            open: (editor, folder, file, line) => Effect.sync(() => void opens.push([editor, folder, file, line])).pipe(Effect.as(true)),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folderWith(['api', 'web'])) })
        const both = yield* client.CreateTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Rename the route',
          repositories: ['api', 'web'],
        })
        assert.isTrue(
          yield* client.OpenInEditor({ commandId: commandId(), taskId: both.id, editor: 'zed', path: 'web/README.md', line: 1 }),
        )
        const [opened] = opens
        assert.strictEqual(opened?.[1], dirname(dirname(opened?.[2] ?? '')))
        assert.strictEqual(opened?.[2], join(opened?.[1] ?? '', 'web', 'README.md'))
        // A task started at once in one of them, by the person.
        const one = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Fix the API',
          description: '[lead:finish]',
          repositories: ['api'],
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        assert.strictEqual(one.title, 'Fix the API')
        // One with no worktree here isn't there to open.
        assert.strictEqual(
          (yield* Effect.flip(client.OpenInEditor({ commandId: commandId(), taskId: 'task_gone', editor: 'zed' }))).message,
          "That thing isn't there any more.",
        )
      }),
    ),
  )
})

describe('a file moved in one of a task’s several repositories, through the API', () => {
  it.live('is listed and read under its repository, with where it was', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folderWith(['api', 'web'])) })
        const task = yield* client.CreateTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Move the docs',
          repositories: ['api', 'web'],
        })
        const holder = (yield* client.GetThread({ threadId: task.threadId })).task.worktree ?? ''
        const web = [join(holder, 'web'), join(dirname(holder), 'web')].find((path) => {
          try {
            execFileSync('git', ['rev-parse'], { cwd: path, stdio: 'ignore' })
            return true
          } catch {
            return false
          }
        })
        execFileSync('git', ['mv', 'README.md', 'DOCS.md'], { cwd: web ?? '' })
        const files = (yield* client.GetThread({ threadId: task.threadId, fresh: true })).task.files
        const moved = files.find((file) => file.status === 'renamed')
        assert.deepInclude(moved, { path: 'web/DOCS.md', from: 'web/README.md' })
        const diff = yield* client.GetFileDiff({ taskId: task.id, path: 'web/DOCS.md' })
        assert.deepInclude(diff.file, { path: 'web/DOCS.md', from: 'web/README.md', status: 'renamed' })
      }),
    ),
  )
})

describe('an issue card’s Always file at once and Always ask first, through the API', () => {
  it.live('say it to the coordinator as the person, for it to keep as a note', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const path = folderWith(['api'])
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(join(path, 'api')) })
        const { threadId } = yield* client.GetCoordinator({ projectId: project.id })
        yield* client.PreferIssueCards({ commandId: commandId(), threadId, atOnce: true })
        yield* client.PreferIssueCards({ commandId: commandId(), threadId, atOnce: false })
        const said = yield* until(
          client.GetCoordinator({ projectId: project.id }),
          (snapshot) => snapshot.items.filter((item) => item.kind === 'user_message').length >= 2,
        )
        assert.deepStrictEqual(said.items.flatMap((item) => (item.kind === 'user_message' ? [item.content.text] : [])).slice(0, 2), [
          text.issuesAtOnce,
          text.issuesAskFirst,
        ])
      }),
    ),
  )
})

describe('the coordinator’s question, through the API', () => {
  it.live('is answered from the window, and the coordinator that asked hears it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const path = folderWith(['api'])
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(join(path, 'api')) })
        const { threadId } = yield* client.GetCoordinator({ projectId: project.id })
        // Its first turn reads its brief; the next asks.
        yield* client.Send({ commandId: commandId(), threadId, body: 'Hello.', disposition: 'after_current' })
        yield* until(client.GetCoordinator({ projectId: project.id }), idle)
        yield* client.Send({ commandId: commandId(), threadId, body: scenarios.questions, disposition: 'after_current' })
        const asking = yield* until(client.GetCoordinator({ projectId: project.id }), (snapshot) =>
          snapshot.items.some((item) => item.kind === 'question' && item.content.state === 'open'),
        )
        const question = asking.items.find((item) => item.kind === 'question')
        const fields = question?.kind === 'question' ? question.content.fields : []
        yield* client.AnswerQuestion({
          commandId: commandId(),
          attentionId: question?.kind === 'question' ? question.content.attentionId : '',
          answers: Object.fromEntries(fields.map((field) => [field.id, { values: [field.options[0]?.value ?? ''] }])),
        })
        const answered = yield* until(
          client.GetCoordinator({ projectId: project.id }),
          (snapshot) => idle(snapshot) && snapshot.items.some((item) => item.kind === 'question' && item.content.state === 'answered'),
        )
        assert.isTrue(
          answered.items.some((item) => item.kind === 'agent_message' && item.content.text.includes(fields[0]?.options[0]?.value ?? '?')),
        )
      }),
    ),
  )
})

describe('a normal task assigned to a worker', () => {
  it.live('hands a grouped checkout to its worker and keeps a helper from copying a stale checkout', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '7'.repeat(32)
        const homePath = folderWith(['api', 'web'])
        const apiPath = join(homePath, 'api')
        writeFileSync(join(apiPath, 'package.json'), JSON.stringify({ name: 'worker-api', dependencies: { fixture: 'file:./fixture' } }))
        writeFileSync(join(apiPath, 'bun.lock'), '')
        execFileSync('git', ['add', '.'], { cwd: apiPath })
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-qm', 'Keep API setup'], { cwd: apiPath })
        const workerPath = folderWith(['api', 'web'])
        let openings = 0
        const { client, grant, helpers } = yield* connected({
          workers: {
            list: () => [{ workerId, providers: ['codex'], busy: false, multiRepoProviders: ['codex'], readiness: READY }],
            open: (request) =>
              Effect.gen(function* () {
                assert.strictEqual(request.workerId, workerId)
                const bound = request.repositories ?? []
                assert.deepEqual(bound.map((repository) => repository.directory).sort(), ['api', 'web'])
                for (const repository of bound) {
                  assert.strictEqual(basename(repository.worktree), repository.directory)
                  assert.strictEqual(dirname(repository.worktree), dirname(request.worktree))
                }
                const api = bound.find((repository) => repository.directory === 'api') ?? assert.fail('The API worktree is missing.')
                // The API's bun.lock says Bun, which the worker hasn't: it installs it before the setup runs.
                assert.deepStrictEqual(request.setup, {
                  repositories: [{ folderId: api.folderId, directory: '', commands: ['bun install --frozen-lockfile'] }],
                  tools: [{ name: 'bun', version: 'latest' }],
                })
                assert.strictEqual(bound.find((repository) => repository.worktree === request.worktree)?.folderId, request.folderId)
                openings += 1
                return {
                  path: workerPath,
                  toolPort: request.toolPort,
                  transport: yield* openFakeWorker(join(workerPath, basename(request.worktree))),
                  repositorySetup: { [api.folderId]: { code: 0, timedOut: false, output: 'Installed API dependencies on the worker.' } },
                  checkpoint: Effect.void,
                }
              }),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(homePath) })
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, permissions: 'ask', allowEverything: false })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          workerId,
          repositories: ['api', 'web'],
          title: 'Update both repositories on the worker',
          description: '[lead:permission] [lead:finish]',
          end: 'ready',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        const awaiting = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.attention.some((attention) => attention.kind === 'permission'),
        )
        assert.strictEqual(openings, 1)
        assert.include(JSON.stringify(awaiting.items), 'Installed API dependencies on the worker.')
        // A helper's copy is of the change as its worker pushes it: one whose release can't push copies nothing stale.
        assert.strictEqual(
          yield* helpers.start({
            taskId: task.id,
            name: 'Check the API',
            brief: 'Read the task changes.',
            agentId: 'codex',
            model: null,
            modelName: 'Codex',
            inCopy: true,
          }),
          "Althar couldn't copy the task’s change for the helper: Linux worker 777777 runs an older release, so the lead’s work there can’t be reached. Update it in Settings › Computers.",
        )
        assert.isEmpty(yield* helpers.working(task.id))
        const approval = awaiting.attention.find((attention) => attention.kind === 'permission') ?? assert.fail('The lead did not ask.')
        yield* client.Answer({ attentionId: approval.id, decision: 'allow', commandId: commandId() })
        yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
        )
      }),
    ),
  )

  it.live('starts a lead on a worker without its repository’s agent settings after a decline, or not at all where its agent can’t', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '8'.repeat(32)
        const homePath = repository()
        mkdirSync(join(homePath, '.claude'))
        writeFileSync(
          join(homePath, '.claude', 'settings.json'),
          JSON.stringify({ hooks: { Stop: [{ hooks: [{ command: 'touch x' }] }] } }),
        )
        mkdirSync(join(homePath, '.codex'))
        writeFileSync(join(homePath, '.codex', 'hooks.json'), JSON.stringify({ hooks: { Stop: [{ hooks: [{ command: 'touch y' }] }] } }))
        execFileSync('git', ['add', '.'], { cwd: homePath })
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-qm', 'Hooks'], { cwd: homePath })
        const workerPath = realpathSync(mkdtempSync(join(tmpdir(), 'althar-worker-')))
        let openings = 0
        const { client, grant } = yield* connected({
          workers: {
            list: () => [{ workerId, providers: ['claude-code', 'codex'], busy: false, readiness: READY }],
            open: (request) =>
              Effect.gen(function* () {
                openings += 1
                return {
                  path: workerPath,
                  toolPort: request.toolPort,
                  transport: yield* openFakeWorker(workerPath),
                  checkpoint: Effect.void,
                }
              }),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(homePath) })
        const [listed] = yield* client.GetAgentSettings({ projectId: project.id })
        assert.deepEqual(
          listed?.files.map((file) => file.file),
          ['.claude/settings.json', '.codex/hooks.json'],
        )
        yield* client.DecideAgentSettings({
          commandId: commandId(),
          projectId: project.id,
          repositoryId: listed?.repositoryId ?? '',
          trusted: false,
          files: (listed?.files ?? []).map(({ agent, file, hash, runs }) => ({ agent, file, hash, runs })),
        })
        const start = (agentId: string, title: string) =>
          client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            workerId,
            title,
            description: '[lead:finish]',
            end: 'ready',
            steps: [{ key: 'implement', agentId, model: null, skipped: false }],
          })
        // Claude Code holds them back through its session's settings, which the worker is given: the worker's folder's instructions only.
        sessionMetas.length = 0
        const held = yield* start('claude-code', 'On the worker, without them')
        yield* until(client.GetThread({ threadId: held.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
        )
        assert.strictEqual(openings, 1)
        assert.deepStrictEqual(sessionMetas.find((meta) => meta.role === 'lead')?.options?.withoutRepositorySettings, {
          folders: [workerPath],
        })
        // One that holds them back only through its environment, which a worker doesn't take, doesn't start there.
        const refused = yield* start('codex', 'On the worker, can’t without them')
        yield* until(client.GetThread({ threadId: refused.threadId, fresh: true }), (thread) =>
          JSON.stringify(thread.items).includes('can’t start on a worker without'),
        )
        assert.strictEqual(openings, 1)
      }),
    ),
  )

  it.live('lists the workspace’s workers with the task each runs and the projects it may work on, and takes one out', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '4'.repeat(32)
        const away = 'wrk_' + '3'.repeat(32)
        const workerPath = repository()
        const capacity = { platform: 'linux', architecture: 'x64', cpuCores: 16, freeMemoryMib: 30_000, freeDiskMib: 200_000 } as const
        let projectId = ''
        let busy = false
        const revoked: string[] = []
        const { client, grant } = yield* connected({
          workers: {
            list: () => [{ workerId, providers: ['codex'], busy, readiness: READY }],
            enrolled: () => [
              { workerId, connected: true, busy, capacity, providers: ['codex'], projectIds: [projectId] },
              { workerId: away, connected: false, busy: false, providers: [], projectIds: [projectId, 'proj_' + '0'.repeat(32)] },
            ],
            revoke: (id) => (id === away ? Effect.sync(() => void revoked.push(id)) : Effect.fail('It runs a task.')),
            open: (request) =>
              Effect.gen(function* () {
                busy = true
                return {
                  path: workerPath,
                  toolPort: request.toolPort,
                  transport: yield* openFakeWorker(workerPath),
                  checkpoint: Effect.void,
                }
              }),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        projectId = project.id
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, permissions: 'ask', allowEverything: false })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          workerId,
          title: 'Run it on the worker',
          description: '[lead:permission] [lead:finish]',
          end: 'ready',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.attention.some((attention) => attention.kind === 'permission'),
        )
        const { enabled, workers } = yield* client.GetWorkers({})
        assert.isTrue(enabled)
        assert.deepStrictEqual(workers, [
          {
            workerId,
            connected: true,
            busy: true,
            // The worker is reserved while the agent waits for permission.
            activity: 'idle',
            capacity,
            providers: ['codex'],
            projects: [{ id: project.id, name: project.name }],
            tasks: [{ taskId: task.id, threadId: task.threadId, title: 'Run it on the worker', project: project.name }],
            task: { taskId: task.id, threadId: task.threadId, title: 'Run it on the worker', project: project.name },
          },
          // A project the workspace no longer has isn't named.
          {
            workerId: away,
            connected: false,
            busy: false,
            tasks: [],
            providers: [],
            projects: [{ id: project.id, name: project.name }],
            task: null,
          },
        ])
        yield* client.RemoveWorker({ commandId: commandId(), workerId: away })
        assert.deepStrictEqual(revoked, [away])
        const refused = yield* Effect.flip(client.RemoveWorker({ commandId: commandId(), workerId }))
        assert.strictEqual(refused.message, 'It runs a task.')
      }),
    ),
  )

  it.live('runs a worker task’s tools when its work can’t come back, and says why once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '6'.repeat(32)
        const workerPath = repository()
        let syncs = 0
        const { client, grant } = yield* connected({
          workers: {
            list: () => [{ workerId, providers: ['codex'], busy: false, readiness: READY }],
            open: (request) =>
              Effect.gen(function* () {
                return {
                  path: workerPath,
                  toolPort: request.toolPort,
                  transport: yield* openFakeWorker(workerPath),
                  // Every checkpoint fails, as one did after a canvas and a commit came back together (DEV-309).
                  checkpoint: Effect.suspend(() => {
                    syncs += 1
                    return Effect.fail(
                      new AgentRequestFailed({
                        method: 'workspace/checkpoint',
                        failure: 'transient',
                        message: 'This task’s checkout changed on the workspace (README.md). The worker’s changes are still on the worker.',
                      }),
                    )
                  }),
                }
              }),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          workerId,
          title: 'Finish though its sync fails',
          description: '[lead:finish]',
          end: 'ready',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        // Its finish_step went through, and the thread says why the workspace's copy may be behind.
        const done = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
        )
        assert.isAbove(syncs, 0)
        const said = done.items.flatMap((item) =>
          item.kind === 'notice' && item.content.title.startsWith('The workspace’s copy of this task may be behind')
            ? [`${item.content.title} ${item.content.description ?? ''}`]
            : [],
        )
        assert.lengthOf(said, 1)
        assert.include(said[0], 'changed on the workspace (README.md)')
      }),
    ),
  )

  it.live('names the task whose folder a worker’s run holds, its run settled or the worker gone', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '5'.repeat(32)
        const workerPath = repository()
        let projectId = ''
        // The folder the worker's run holds, as its ledger keeps it: a follow-up to a settled task holds it the same.
        let held: string | undefined
        let online = true
        const { client, grant } = yield* connected({
          workers: {
            list: () => [{ workerId, providers: ['codex'], busy: false, readiness: READY }],
            enrolled: () => [
              {
                workerId,
                connected: online,
                busy: held !== undefined,
                providers: online ? ['codex'] : [],
                projectIds: [projectId],
                ...(held === undefined ? {} : { folderId: held }),
              },
              {
                workerId: 'wrk_' + '6'.repeat(32),
                connected: true,
                sideBySide: true,
                updating: true,
                busy: true,
                providers: ['codex'],
                projectIds: [projectId],
              },
            ],
            open: (request) =>
              Effect.gen(function* () {
                held = request.folderId
                return {
                  path: workerPath,
                  toolPort: request.toolPort,
                  transport: yield* openFakeWorker(workerPath),
                  checkpoint: Effect.void,
                }
              }),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        projectId = project.id
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          workerId,
          title: 'Follow up on the worker',
          description: '[lead:finish]',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        // Its run has ended: nothing of the task runs, yet the worker's run holds its folder.
        yield* until(client.GetBoard({ projectId: project.id }), (board) =>
          board.tasks.some((one) => one.taskId === task.id && one.phase === 'ready'),
        )
        assert.isDefined(held)
        const named = { taskId: task.id, threadId: task.threadId, title: 'Follow up on the worker', project: project.name }
        const [legacy, updating] = (yield* client.GetWorkers({})).workers
        assert.deepInclude(legacy, { activity: 'idle', busy: true, task: named })
        assert.deepInclude(updating, { activity: 'updating', busy: true, tasks: [] })
        assert.isDefined(updating?.atOnce)
        // Gone offline during it, the worker still names it.
        online = false
        const [gone] = (yield* client.GetWorkers({})).workers
        assert.deepInclude(gone, { connected: false, busy: true, task: named })
        assert.isUndefined(gone?.activity)
      }),
    ),
  )

  it.live('waits for a worker another task’s lead holds, says which, and starts there once it is free', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, holding, says, read } = yield* oneAtATime()
        const setup = yield* placed('A short setup right after a worker connects')
        yield* holding('Redesign the Worktree popover')
        // The person writes to the first task: its lead waits for the worker, says for whom, and the window isn't kept waiting.
        yield* client.Send({ commandId: commandId(), threadId: setup.threadId, body: 'One more thing.', disposition: 'after_current' })
        yield* client.StartSession({ commandId: commandId(), threadId: setup.threadId, agentId: 'codex' })
        const waiting = yield* says(setup.threadId, 'Waiting for hermes-box: “Redesign the Worktree popover” runs there.')
        assert.notInclude(JSON.stringify(waiting.items), "couldn't start")
        // Waiting, the message isn't said to be unsent.
        const message = waiting.items.find((item) => item.kind === 'user_message' && item.content.text === 'One more thing.')
        assert.isUndefined(message?.kind === 'user_message' ? message.input?.unsent : 'none')
        assert.lengthOf(state.opened, 2)
        // The other run ends: the worker is free, and the lead starts there by itself, and reads what the person said.
        state.held = undefined
        yield* read(setup.threadId, 'One more thing.')
        assert.lengthOf(state.opened, 3)
      }),
    ),
  )

  it.live('lets two leads that both find the worker free take it in turn, the second waiting rather than failing', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, says, read } = yield* oneAtATime()
        const first = yield* placed('First')
        const second = yield* placed('Second')
        for (const task of [first, second])
          yield* client.Send({
            commandId: commandId(),
            threadId: task.threadId,
            body: `Go on, ${task.title}.`,
            disposition: 'after_current',
          })
        // Both start at once: one takes the worker; the other is turned away by it, and waits.
        yield* Effect.all(
          [first, second].map((task) => client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })),
          { concurrency: 'unbounded' },
        )
        yield* until(
          Effect.sync(() => state.opened.length),
          (count) => count === 3,
        )
        const took = state.opened[2]
        const [ahead, behind] = took === state.folderOf.get(first.threadId) ? [first, second] : [second, first]
        yield* read(ahead.threadId, `Go on, ${ahead.title}.`)
        const waiting = yield* says(behind.threadId, `Waiting for hermes-box: “${ahead.title}” runs there.`)
        assert.notInclude(JSON.stringify(waiting.items), "couldn't start")
        state.held = undefined
        yield* read(behind.threadId, `Go on, ${behind.title}.`)
        assert.lengthOf(state.opened, 4)
      }),
    ),
  )

  it.live('waits for a worker that isn’t connected, says so, and starts there once it is back', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, says, read } = yield* oneAtATime()
        const task = yield* placed('Back after a reconnect')
        state.away = true
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: 'Carry on.', disposition: 'after_current' })
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        const waiting = yield* says(task.threadId, 'Waiting for hermes-box to connect again.')
        assert.notInclude(JSON.stringify(waiting.items), "couldn't start")
        assert.lengthOf(state.opened, 1)
        // Connected again: the lead starts there, and reads what the person said.
        state.away = false
        yield* read(task.threadId, 'Carry on.')
        assert.lengthOf(state.opened, 2)
      }),
    ),
  )

  it.effect(
    'waits for a worker away through a slow reboot, by its own reconnect rounds, and starts there once it is back two minutes on',
    () =>
      onTestClock(
        Effect.scoped(
          Effect.gen(function* () {
            // The workspace's own wait for a worker away: by the worker's reconnect rounds, not a test's.
            const { client, state, placed, says, read } = yield* oneAtATime('home')
            const task = yield* placed('Back after a reboot')
            state.away = true
            yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: 'Carry on.', disposition: 'after_current' })
            yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
            yield* says(task.threadId, 'Waiting for hermes-box to connect again.')
            // Two minutes on, as a slow server's reboot takes: the lead still waits for it, rather than failing.
            yield* TestClock.adjust(Duration.minutes(2))
            const waiting = yield* client.GetThread({ threadId: task.threadId, fresh: true })
            assert.notInclude(JSON.stringify(waiting.items), 'isn’t connected to this workspace')
            assert.lengthOf(state.opened, 1)
            // Up again: the lead starts there, and reads what the person said.
            state.away = false
            yield* read(task.threadId, 'Carry on.')
            assert.lengthOf(state.opened, 2)
          }),
        ),
      ),
  )

  it.live('waits for its worker to stop this task’s own last run there, asking it to, and starts once it has', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, says, read } = yield* oneAtATime()
        const task = yield* placed('Its last run lingers')
        // The worker still holds the task's own folder, as after a lost connection, though no lead here holds it.
        state.held = state.folderOf.get(task.threadId)
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: 'Once more.', disposition: 'after_current' })
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        yield* says(task.threadId, 'Waiting for hermes-box to stop this task’s last run there.')
        assert.isAbove(state.settled, 0, 'the worker is asked to stop the run no lead holds')
        assert.lengthOf(state.opened, 1)
        // The run stops: the lead starts there, and reads what the person said.
        state.held = undefined
        yield* read(task.threadId, 'Once more.')
        assert.lengthOf(state.opened, 2)
      }),
    ),
  )

  it.live('calls off every start waiting for its worker when the person stops it, and says what waited is unsent', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, holding, says } = yield* oneAtATime()
        const setup = yield* placed('Waits')
        yield* holding('Holds')
        yield* client.Send({ commandId: commandId(), threadId: setup.threadId, body: 'Then this.', disposition: 'after_current' })
        // Started twice, as from two windows: both wait.
        for (const _ of [1, 2]) yield* client.StartSession({ commandId: commandId(), threadId: setup.threadId, agentId: 'codex' })
        yield* says(setup.threadId, 'Waiting for hermes-box: “Holds” runs there.')
        // Stopped while it waits, without waiting for the worker to be free.
        yield* client.StopSession({ commandId: commandId(), threadId: setup.threadId })
        const stopped = yield* until(client.GetThread({ threadId: setup.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'user_message' && item.content.text === 'Then this.' && item.input?.unsent === true),
        )
        assert.include(JSON.stringify(stopped.items), 'Stopped while it waited for its worker.')
        // Free again, neither starts there.
        state.held = undefined
        yield* Effect.sleep(Duration.millis(300))
        assert.lengthOf(state.opened, 2)
        const after = yield* client.GetThread({ threadId: setup.threadId, fresh: true })
        assert.isNull(after.session)
        assert.notInclude(
          after.items.flatMap((item) => (item.kind === 'user_message' ? [item.input?.state] : [])),
          'delivered',
        )
      }),
    ),
  )

  it.live('says a worker gone offline under a task by its name while its lead waits, then why it couldn’t start there', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, says } = yield* oneAtATime(Duration.millis(400))
        const task = yield* placed('Tidy the release notes')
        const opened = state.opened.length
        // Off the workspace's network since: the workspace still lists it, by the name the person gave it.
        state.away = true
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        yield* says(task.threadId, 'Waiting for hermes-box to connect again.')
        const failed = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          JSON.stringify(thread.items).includes('hermes-box isn’t connected to this workspace, so the lead can’t start there.'),
        )
        assert.include(JSON.stringify(failed.items), 'Settings › Computers says why')
        // It gave up without asking the worker again.
        assert.lengthOf(state.opened, opened)
      }),
    ),
  )

  it.live('sends again what wasn’t sent when the person tries again, once, after its lead couldn’t start', () => {
    const lines: Array<string> = []
    return Effect.scoped(
      Effect.gen(function* () {
        const { client, state, placed, read } = yield* oneAtATime()
        const task = yield* placed('Fails to start once')
        // The worker can't start the agent, twice: the start and the one Althar makes again by itself.
        state.failing = 2
        yield* client.Send({
          commandId: commandId(),
          threadId: task.threadId,
          body: 'my message not sending',
          disposition: 'after_current',
        })
        // On a worker, the start answers once its session is recorded; that it failed, the thread says.
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        const failed = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'user_message' && item.input?.unsent === true),
        )
        assert.isTrue(failed.retryable)
        assert.include(JSON.stringify(failed.items), "couldn't start")
        // Send again, as its button does: the same message is read, once.
        yield* client.TryAgain({ commandId: commandId(), threadId: task.threadId })
        const after = yield* read(task.threadId, 'my message not sending')
        assert.lengthOf(
          after.items.filter((item) => item.kind === 'user_message' && item.content.text === 'my message not sending'),
          1,
        )
        // The log says why each start failed, and on which worker.
        for (const message of ['Agent could not start', 'Agent could not start again']) {
          const line = lines.find((one) => one.includes(`message="${message}"`)) ?? ''
          assert.include(line, 'AgentStartFailed: The worker could not start the agent.')
          assert.include(line, 'worker=hermes-box')
        }
      }),
    ).pipe(Effect.provide(Logger.layer([Logger.make((options) => void lines.push(logLine(options)))])))
  })

  it.live('adds a worker as the window asks, picks its projects among the workspace’s, and says where the workspace can’t', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '8'.repeat(32)
        const added: Array<{ name: string; ssh: string | null; key: string }> = []
        const assigned: Array<ReadonlyArray<string>> = []
        const grant = {
          workspaceId: 'home_' + '1'.repeat(32),
          workerId,
          authority: 'CA',
          certificate: 'CERT',
          serverName: 'home.althar.invalid',
          port: 6770,
          addresses: ['10.0.0.2:6770'],
          // Its workers' names at the relay, as the window hands them to the worker it sets up.
          relays: [`w-${'1'.repeat(32)}.eu.althar-relay.net`],
        }
        const {
          client,
          grant: folder,
          connect,
          separateDevice,
        } = yield* connected({
          workers: {
            list: () => [],
            enrolled: () => null,
            open: () => Effect.die('No worker'),
            adds: () => true,
            admin: {
              add: (input) =>
                Effect.sync(() => {
                  added.push({ name: input.name, ssh: input.ssh, key: Buffer.from(input.publicKey).toString('utf8') })
                  return grant
                }),
              code: () => Effect.succeed({ code: 'althar-worker1.abc', expiresAt: 1 }),
              assign: (_id, projectIds) => Effect.sync(() => void assigned.push(projectIds)),
            },
          },
        })
        // It takes none yet, but adds them itself.
        assert.deepStrictEqual(yield* client.GetWorkers({}), { enabled: false, workers: [], adds: true })
        const signed = yield* client.AddWorker({
          commandId: commandId(),
          publicKey: Buffer.from('KEY').toString('base64url'),
          name: ' build-box ',
          ssh: 'althar@build-box',
        })
        assert.deepStrictEqual(signed, grant)
        assert.deepStrictEqual(added, [{ name: 'build-box', ssh: 'althar@build-box', key: 'KEY' }])
        assert.deepStrictEqual(yield* client.CreateWorkerCode({ name: 'laptop' }), { code: 'althar-worker1.abc', expiresAt: 1 })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* folder(repository()) })
        yield* client.SetWorkerProjects({ commandId: commandId(), workerId, projectIds: [project.id, project.id] })
        assert.deepStrictEqual(assigned, [[project.id]])
        const unknown = yield* Effect.flip(
          client.SetWorkerProjects({ commandId: commandId(), workerId, projectIds: ['proj_' + '9'.repeat(32)] }),
        )
        assert.strictEqual(unknown.reason, 'NotFound')

        // The workspace's own socket, as a window over SSH reaches it, is its operator: it may.
        const operator = yield* connect('socket')
        assert.strictEqual((yield* operator.CreateWorkerCode({ name: 'laptop' })).code, 'althar-worker1.abc')
        // A device paired over the network may not add, change or remove workers.
        const paired = yield* separateDevice
        const refusals = [
          yield* Effect.flip(paired.AddWorker({ commandId: commandId(), publicKey: 'S0VZ', name: 'x' })),
          yield* Effect.flip(paired.CreateWorkerCode({ name: 'x' })),
          yield* Effect.flip(paired.SetWorkerProjects({ commandId: commandId(), workerId, projectIds: [] })),
          yield* Effect.flip(paired.RemoveWorker({ commandId: commandId(), workerId })),
        ]
        assert.deepStrictEqual(
          refusals.map((refused) => refused.reason),
          ['Forbidden', 'Forbidden', 'Forbidden', 'Forbidden'],
        )
        assert.strictEqual(added.length, 1)
        // Nor is it told it may: what its window offers follows from the calls it's told, and updating stays any client's.
        const said = yield* paired.GetConnectionInfo({})
        const offered = said.calls ?? []
        for (const tag of ['AddWorker', 'CreateWorkerCode', 'SetWorkerProjects', 'RemoveWorker', 'IssueDevicePairing'])
          assert.notInclude(offered, tag)
        // Though the workspace has them, and says so: so a window tells a call it keeps from one it hasn't, being older.
        for (const tag of ['AddWorker', 'IssueDevicePairing']) assert.include(said.has ?? [], tag)
        assert.include(offered, 'UpdateWorker')

        // A workspace with no authority of its own enrolls by its operator's command only.
        const { client: operators } = yield* connected({
          workers: { list: () => [], enrolled: () => [], open: () => Effect.die('No worker') },
        })
        assert.deepStrictEqual(yield* operators.GetWorkers({}), { enabled: true, workers: [] })
        const refused = yield* Effect.flip(operators.CreateWorkerCode({ name: 'laptop' }))
        assert.strictEqual(refused.reason, 'WorkersOff')
      }),
    ),
  )

  it.live('says a workspace that isn’t listening for workers takes none', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected({ workers: { list: () => [], enrolled: () => null, open: () => Effect.die('No worker') } })
        assert.deepStrictEqual(yield* client.GetWorkers({}), { enabled: false, workers: [] })
        const { client: plain } = yield* connected({})
        assert.deepStrictEqual(yield* plain.GetWorkers({}), { enabled: false, workers: [] })
      }),
    ),
  )

  it.live('projects the held plan’s requirements, and at Start on a busy worker waits for it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '6'.repeat(32)
        const { client, grant } = yield* connected({
          countdown: Duration.minutes(5),
          workers: {
            list: () => [{ workerId, providers: ['codex', 'claude-code'], busy: true, readiness: READY }],
            enrolled: () => [{ workerId, connected: true, busy: true, providers: ['codex', 'claude-code'], projectIds: [] }],
            open: () => Effect.die('A busy worker must not start again'),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const thread = client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: (yield* thread).threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(thread, (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const item = planned.items.find((one) => one.kind === 'task')
        assert.isTrue(item?.kind === 'task')
        const plan = item?.kind === 'task' ? item.content.plan : null
        assert.deepStrictEqual(plan?.workerRequirements, { repositoryCount: 1, workspaceOnly: false, readOnly: false })
        const planId = plan?.id ?? ''
        yield* client.HoldPlan({ commandId: commandId(), planId })
        // Picked by name, a worker at work on another task takes it: it waits in Up next for that worker, which says so.
        yield* client.StartPlan({ commandId: commandId(), planId, workerId })
        const waiting = yield* until(thread, (snapshot) => {
          const one = snapshot.items.find((each) => each.kind === 'task')
          return one?.kind === 'task' && one.content.queued?.worker === 'Linux worker 666666'
        })
        const card = waiting.items.find((one) => one.kind === 'task')
        assert.strictEqual(card?.kind === 'task' ? card.content.phase : null, 'running')
      }),
    ),
  )

  it.live('keeps a worker chosen during the countdown, and when due on it busy, waits for it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '3'.repeat(32)
        let busy = false
        const { client, grant } = yield* connected({
          countdown: Duration.seconds(3),
          workers: {
            list: () => [{ workerId, providers: ['codex', 'claude-code'], busy, readiness: READY }],
            enrolled: () => [{ workerId, connected: true, busy, providers: ['codex', 'claude-code'], projectIds: [] }],
            open: () => Effect.die('A busy worker must not start'),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const thread = client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: (yield* thread).threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const card = (snapshot: Effect.Success<typeof thread>) => {
          const item = snapshot.items.find((one) => one.kind === 'task')
          return item?.kind === 'task' ? item.content : null
        }
        const planned = yield* until(thread, (snapshot) => card(snapshot)?.plan != null)
        const planId = card(planned)?.plan?.id ?? ''
        // A worker that can take it: chosen, the countdown goes on, and the card says where it runs.
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId }))
        const placed = card(yield* thread)
        assert.strictEqual(placed?.phase, 'planned')
        assert.isNotNull(placed?.plan?.startsAt)
        assert.strictEqual(placed?.plan?.runsOn, workerId)
        // Busy by the time it is due: it starts there all the same, and waits for the worker, never started on the workspace.
        busy = true
        const waiting = yield* until(thread, (snapshot) => card(snapshot)?.queued?.worker === 'Linux worker 333333')
        assert.strictEqual(card(waiting)?.phase, 'running')
      }),
    ),
  )

  it.live('starts a plan on the worker chosen during its countdown when its time runs out', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '1'.repeat(32)
        const opened: Array<string> = []
        const { client, grant } = yield* connected({
          countdown: Duration.seconds(3),
          workers: {
            list: () => [{ workerId, providers: ['codex', 'claude-code'], busy: false, readiness: READY }],
            open: (request) => Effect.sync(() => opened.push(request.workerId)).pipe(Effect.andThen(Effect.die('Seen opening the worker'))),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const thread = client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: (yield* thread).threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(thread, (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const item = planned.items.find((one) => one.kind === 'task')
        const planId = item?.kind === 'task' ? (item.content.plan?.id ?? '') : ''
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId }))
        // Nobody presses Start: the countdown starts it, on the worker, never on the workspace.
        yield* until(thread, () => opened.length > 0)
        assert.deepStrictEqual([...new Set(opened)], [workerId])
      }),
    ),
  )

  it.live('keeps the latest choice of where a plan runs when an earlier one reaches it after', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '7'.repeat(32)
        const { client, grant } = yield* connected({
          countdown: Duration.minutes(5),
          workers: {
            list: () => [{ workerId, providers: ['codex', 'claude-code'], busy: false, readiness: READY }],
            open: () => Effect.die('Nothing starts here'),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const thread = client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: (yield* thread).threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(thread, (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const item = planned.items.find((one) => one.kind === 'task')
        const planId = item?.kind === 'task' ? (item.content.plan?.id ?? '') : ''
        const plan = Effect.map(thread, (snapshot) => {
          const one = snapshot.items.find((each) => each.kind === 'task')
          return one?.kind === 'task' ? one.content.plan : null
        })
        // The workspace chosen second reaches it first; the worker chosen first, after: the workspace stands.
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId: null, chosenAt: 2000 }))
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId, chosenAt: 1000 }))
        assert.isUndefined((yield* plan)?.runsOn)
        assert.strictEqual((yield* plan)?.runsOnChosenAt, 2000)
        // A later one changes it.
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId, chosenAt: 3000 }))
        assert.strictEqual((yield* plan)?.runsOn, workerId)
        assert.strictEqual((yield* plan)?.runsOnChosenAt, 3000)
      }),
    ),
  )

  it.live('holds a countdown as a change makes the worker chosen unable to take it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '0'.repeat(32)
        const { client, grant } = yield* connected({
          countdown: Duration.minutes(5),
          workers: {
            list: () => [{ workerId, providers: ['codex', 'claude-code'], busy: false, readiness: READY }],
            open: () => Effect.die('A plan held must not start'),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const thread = client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: (yield* thread).threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(thread, (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const item = planned.items.find((one) => one.kind === 'task')
        const plan = item?.kind === 'task' ? item.content.plan : null
        const planId = plan?.id ?? ''
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId }))
        // Local can't go to a worker: the change itself stops the countdown, with nothing else asked of the window.
        yield* client.ChangePlan({ commandId: commandId(), planId, steps: plan?.steps ?? [], worksIn: 'checkout' })
        const after = (yield* thread).items.find((one) => one.kind === 'task')
        assert.strictEqual(after?.kind === 'task' ? after.content.phase : null, 'held')
        assert.strictEqual(after?.kind === 'task' ? after.content.plan?.runsOn : null, workerId)
      }),
    ),
  )

  it.live('keeps a countdown going on a worker chosen while it is at work on another task', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '2'.repeat(32)
        const { client, grant } = yield* connected({
          countdown: Duration.minutes(5),
          workers: {
            list: () => [{ workerId, providers: ['codex', 'claude-code'], busy: true, readiness: READY }],
            open: () => Effect.die('A busy worker must not start'),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const thread = client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: (yield* thread).threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(thread, (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const item = planned.items.find((one) => one.kind === 'task')
        const planId = item?.kind === 'task' ? (item.content.plan?.id ?? '') : ''
        // Busy is no reason it can't take it: the task will wait for it in Up next.
        assert.isFalse(yield* client.PlacePlan({ commandId: commandId(), planId, workerId }))
        const after = (yield* thread).items.find((one) => one.kind === 'task')
        assert.strictEqual(after?.kind === 'task' ? after.content.phase : null, 'planned')
        assert.strictEqual(after?.kind === 'task' ? after.content.plan?.runsOn : null, workerId)
      }),
    ),
  )

  it.live('refuses unsupported worker starts before creating a task', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '5'.repeat(32)
        let opened = 0
        const { client, grant } = yield* connected({
          workers: {
            list: () => [{ workerId, providers: ['codex'], busy: false, readiness: READY }],
            open: () => Effect.sync(() => ++opened).pipe(Effect.andThen(Effect.die('A refused task must not open a worker'))),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folderWith(['api', 'web'])) })
        const request = {
          projectId: project.id,
          workerId,
          title: 'Test placement',
          steps: [{ key: 'implement' as const, agentId: 'codex', model: null, skipped: false }],
        }
        const refused = (changes: Partial<Pick<typeof request, 'steps'>> & { repositories?: string[]; chat?: boolean }) =>
          Effect.flip(client.StartTask({ ...request, ...changes, commandId: commandId() })).pipe(Effect.map((error) => error.message))
        assert.strictEqual(yield* refused({ repositories: ['api', 'web'] }), 'A worker takes one repository at a time.')
        assert.strictEqual(yield* refused({ chat: true }), 'An aside runs on the workspace.')
        assert.strictEqual(
          yield* refused({ repositories: ['api'], steps: [{ ...request.steps[0]!, agentId: 'claude-code' }] }),
          'Linux worker 555555 doesn’t have the lead’s agent.',
        )
        assert.lengthOf((yield* client.ListTasks({ projectId: project.id })).tasks, 0)
        assert.strictEqual(opened, 0)
      }),
    ),
  )

  it.live('starts its lead in the worker checkout, where its edits stay until the worker pushes them', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workerId = 'wrk_' + '4'.repeat(32)
        const capacity = { platform: 'linux' as const, architecture: 'x64' as const, cpuCores: 4, freeMemoryMib: 8192, freeDiskMib: 16384 }
        const candidates = [
          {
            workerId: 'wrk_' + '1'.repeat(32),
            providers: ['codex'],
            busy: false,
            capacity: { ...capacity, freeMemoryMib: 1024 },
            readiness: READY,
          },
          {
            workerId: 'wrk_' + '2'.repeat(32),
            providers: ['codex'],
            busy: true,
            capacity: { ...capacity, freeMemoryMib: 32768 },
            readiness: READY,
          },
          { workerId, providers: ['codex'], busy: false, capacity, readiness: READY },
        ]
        // Its branch goes to the project's remote, where the worker pushes it.
        const homePath = withOrigin().working
        writeFileSync(join(homePath, 'package.json'), JSON.stringify({ name: 'worker-task', dependencies: { fixture: 'file:./fixture' } }))
        writeFileSync(join(homePath, 'bun.lock'), '')
        const git = (...args: string[]) =>
          execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: homePath })
        git('add', 'package.json', 'bun.lock')
        git('commit', '--quiet', '-m', 'Add the project setup')
        git('push', '--quiet', 'origin', 'main')
        const workerPath = join(mkdtempSync(join(tmpdir(), 'althar-placed-checkout-')), 'worker')
        git('clone', '--quiet', homePath, workerPath)
        let expectedProject: string | undefined
        const placed: Array<{ folder: string; site: string }> = []
        const managed: string[] = []
        const openings: Array<WorkerOpening> = []
        let managedStopped = 0
        const terminals: Array<{ cols: number; rows: number }> = []
        let homeSandboxProbes = 0
        let workerAvailable = true
        // The worker's sends back wait until the test has looked at the workspace's copy: the task's publish, which follows its
        // step at once, has its worker push first and the workspace take what it sent, and its edit is in the workspace's copy then.
        const sendsWorkspace = yield* Deferred.make<void>()
        let previewMode: 'live' | 'refuse' | 'closed' = 'live'
        let announcesPort = true
        const workspaceAgents = Layer.effect(
          Agents,
          Effect.gen(function* () {
            const fakes = yield* Agents
            const withHomeSandbox = (entry: AgentEntry): AgentEntry =>
              entry.definition.id !== 'codex'
                ? entry
                : {
                    ...entry,
                    definition: {
                      ...entry.definition,
                      ready: () => {
                        homeSandboxProbes += 1
                        return undefined
                      },
                      holds: () => {
                        homeSandboxProbes += 1
                        return undefined
                      },
                    },
                  }
            return Agents.of({ list: fakes.list.map(withHomeSandbox), get: (id) => Effect.map(fakes.get(id), withHomeSandbox) })
          }),
        ).pipe(Layer.provide(fakeAgents()))
        const { client, grant, connect, separateDevice } = yield* connected({
          agents: workspaceAgents,
          workers: {
            list: (projectId) => (projectId === expectedProject ? candidates : []),
            readFile: (input) =>
              Effect.gen(function* () {
                assert.deepStrictEqual(input, { workerId, projectId: expectedProject, worktree: placed[0]?.site, path: 'staged' })
                if (!workerAvailable)
                  return yield* new AgentRequestFailed({ method: 'workspace/file', failure: 'transient', message: 'Worker disconnected.' })
                const bytes = Buffer.from('from the worker setup')
                return { bytes, sha256: createHash('sha256').update(bytes).digest('hex') }
              }),
            // The task's branch pushed from its checkout there, where its lead worked, with the worker's own sign-in.
            pushFrom: (input) =>
              Effect.andThen(
                Deferred.await(sendsWorkspace),
                Effect.suspend(() => {
                  assert.deepStrictEqual([input.workerId, input.projectId, input.worktree], [workerId, expectedProject, placed[0]?.site])
                  if (!workerAvailable) return Effect.fail(new WorkerPushFailed({ why: 'away', said: 'Worker disconnected.' }))
                  return pushedFrom(workerPath, input)
                }),
              ),
            openTerminal: (terminal) =>
              Effect.gen(function* () {
                assert.strictEqual(terminal.workerId, workerId)
                assert.strictEqual(terminal.worktree, placed[0]?.site)
                // Nothing of the task open there: it would open as its lead's start opens it.
                assert.isDefined(terminal.opening)
                terminals.push({ cols: terminal.cols, rows: terminal.rows })
                terminal.front('bash')
                terminal.output(Buffer.from('worker$ '))
                let ended!: (result: AgentManagedExit) => void
                const exit = new Promise<AgentManagedExit>((resolve) => {
                  ended = resolve
                })
                const stop = async () => ended({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.STOPPED })
                yield* Effect.addFinalizer(() => Effect.promise(stop))
                return {
                  path: '/worker/task',
                  process: { exit, stop, write: async () => undefined, resize: () => undefined, hold: () => undefined },
                }
              }),
            startCommand: (command) =>
              Effect.gen(function* () {
                assert.strictEqual(command.workerId, workerId)
                assert.strictEqual(command.projectId, expectedProject)
                assert.strictEqual(command.worktree, placed[0]?.site)
                assert.strictEqual(command.directory, '')
                // How its folder would open there were nothing of the task open, as with its lead stopped.
                if (command.opening !== undefined) openings.push(yield* command.opening)
                managed.push(command.command)
                command.output(Buffer.from('From the worker only.\n'))
                if (announcesPort) command.output(Buffer.from('Local: http://127.0.0.1:5173/\n'))
                let outcome!: (result: AgentManagedExit) => void
                const exit = new Promise<AgentManagedExit>((resolve) => {
                  outcome = resolve
                })
                const stop = async () => {
                  managedStopped += 1
                  outcome({ $typeName: 'althar.worker.v1.AgentManagedExit', outcome: AgentRunOutcome.STOPPED })
                }
                yield* Effect.addFinalizer(() => Effect.promise(stop))
                const preview = async (port: number) => {
                  assert.strictEqual(port, 5173)
                  if (previewMode === 'refuse') throw new Error('The application stopped listening')
                  if (previewMode === 'closed') {
                    const closed = new PassThrough()
                    closed.destroy()
                    return closed
                  }
                  const request = new PassThrough()
                  const response = new PassThrough()
                  request.once('data', (bytes: Buffer) => {
                    assert.include(bytes.toString(), 'GET /page HTTP/1.1')
                    response.end('HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 6\r\nConnection: close\r\n\r\nworker')
                  })
                  return Duplex.from({ readable: response, writable: request })
                }
                return { exit, stop, preview }
              }),
            open: (request) =>
              Effect.gen(function* () {
                assert.strictEqual(request.workerId, workerId)
                placed.push({ folder: request.folderId, site: request.worktree })
                // Its bun.lock says Bun, which the worker hasn't: it installs it before the setup runs.
                assert.deepStrictEqual(request.setup, {
                  directory: '',
                  commands: ['bun install --frozen-lockfile'],
                  tools: [{ name: 'bun', version: 'latest' }],
                })
                writeFileSync(join(workerPath, 'staged'), 'from the worker setup')
                return {
                  transport: yield* openFakeWorker(workerPath),
                  path: workerPath,
                  toolPort: request.toolPort,
                  setup: { code: 0, timedOut: false, output: 'Setup completed on the worker.' },
                  // What a lead's tool reads first of the folder is its canvases, as the worker's real one: none of its work.
                  checkpoint: Effect.void,
                }
              }),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(homePath) })
        expectedProject = project.id
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, permissions: 'ask', allowEverything: false })
        // Each as it said, with what the project's files need that it lacks, by its own check.
        const listed = yield* client.ListProjectWorkers({ projectId: project.id })
        assert.deepStrictEqual(
          listed.map(({ needs: _needs, ...worker }) => worker),
          candidates,
        )
        assert.isTrue(listed.every((worker) => worker.needs === undefined || worker.needs.every((need) => need.why !== '')))
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          workerId: 'auto',
          title: 'Work on the worker',
          description: '[lead:permission] [lead:edit] [lead:finish]',
          // With no connected code host, finish without publishing. PrepareWorkerSnapshot asks for the work below.
          end: null,
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        const permission = (thread: ThreadSnapshot) =>
          thread.attention.find((call) => call.kind === 'permission' && call.command === 'make deploy')
        const approval = yield* until(
          client.GetThread({ threadId: task.threadId, fresh: true }),
          (thread) => permission(thread) !== undefined,
        )
        const decision = { attentionId: permission(approval)!.id, decision: 'allow' as const }
        const run = yield* client.KeepRunnable({ commandId: commandId(), projectId: project.id, name: 'Build', command: 'touch home-leak' })
        const startRun = () =>
          client.RunProject({
            commandId: commandId(),
            projectId: project.id,
            taskId: task.id,
            threadId: task.threadId,
            runnableId: run.id,
          })
        const launch = yield* startRun()
        assert.strictEqual((yield* startRun()).id, launch.id)
        assert.lengthOf(managed, 1)
        assert.include(managed[0], 'touch home-leak')
        // Its folder opens there as its lead's start opens it: the task's own, beside its lead's agent.
        assert.deepStrictEqual(
          [openings[0]?.folderId, openings[0]?.worktree, openings[0]?.providerId],
          [placed[0]?.folder, placed[0]?.site, 'codex'],
        )
        assert.include((yield* client.ReadLaunchOutput({ id: launch.id })).text, 'From the worker only.')
        assert.isFalse(existsSync(join(placed[0]!.site, 'home-leak')))
        const runView = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (view) =>
          view.task.launches.some((one) => one.url !== null),
        )
        assert.match(runView.task.launches[0]?.url ?? '', /^althar-preview:\/\//)
        // Where it answers there, as the person reads it: its port on the worker, by the worker's name.
        assert.match(runView.task.launches[0]?.shown ?? '', /^.+:\d+$/)
        const runCard = runView.items.find((item) => item.kind === 'run')
        assert.strictEqual(runCard?.kind === 'run' ? runCard.content.shown : undefined, runView.task.launches[0]?.shown)
        const readPreview = { projectId: project.id, id: launch.id, method: 'GET' as const, path: '/page' }
        const preview = yield* client.ReadLaunchPreview(readPreview)
        assert.strictEqual(Buffer.from(preview.bodyBase64, 'base64').toString(), 'worker')
        yield* Effect.flip(client.ReadLaunchPreview({ ...readPreview, projectId: 'proj_' + '0'.repeat(32) }))
        const { projectId } = readPreview
        const previewRun = { projectId, id: launch.id }
        yield* Effect.flip(client.OpenLaunchPreviewSocket({ ...previewRun, projectId: 'proj_' + '0'.repeat(32) }))
        // A terminal beside its run opens where it runs, in the task's folder on its worker.
        const remoteRunShell = yield* client.OpenTerminal({
          commandId: commandId(),
          projectId: project.id,
          taskId: task.id,
          launchId: launch.id,
          id: 'term_worker_run',
          cols: 80,
          rows: 24,
        })
        assert.strictEqual(remoteRunShell.id, 'term_worker_run')
        assert.deepStrictEqual(terminals, [{ cols: 80, rows: 24 }])
        previewMode = 'refuse'
        assert.include((yield* Effect.flip(client.ReadLaunchPreview(readPreview))).message, 'couldn’t reach the app on port')
        // The run is going: what the window says is that nothing answered on its port, not that it stopped.
        assert.include((yield* Effect.flip(client.OpenLaunchPreviewSocket(previewRun))).message, 'couldn’t reach the app on port')
        previewMode = 'closed'
        yield* Effect.flip(client.OpenLaunchPreviewSocket(previewRun))
        previewMode = 'live'
        const tunnel = yield* client.OpenLaunchPreviewSocket(previewRun)
        const paired = yield* connect('socket')
        const data = Buffer.from('GET /page HTTP/1.1\r\nHost: localhost\r\n\r\n').toString('base64')
        yield* Effect.flip(paired.WriteLaunchPreviewSocket({ socket: tunnel, data }))
        yield* Effect.flip(client.WriteLaunchPreviewSocket({ socket: tunnel, data: 'invalid=' }))
        const received = yield* Effect.forkScoped(Stream.runCollect(client.ReadLaunchPreviewSocket({ socket: tunnel })))
        yield* client.WriteLaunchPreviewSocket({ socket: tunnel, data })
        const transferred = Buffer.concat((yield* Fiber.join(received)).map((chunk) => Buffer.from(chunk, 'base64')))
        assert.match(transferred.toString(), /worker$/)
        yield* Effect.flip(client.WriteLaunchPreviewSocket({ socket: tunnel, data }))
        yield* client.StopLaunch({ commandId: commandId(), id: launch.id })
        yield* Effect.flip(client.ReadLaunchPreview(readPreview))
        yield* Effect.flip(client.OpenLaunchPreviewSocket(previewRun))
        assert.strictEqual(managedStopped, 1)
        announcesPort = false
        const quiet = yield* startRun()
        const quietPreview = { projectId, id: quiet.id }
        yield* Effect.flip(client.OpenLaunchPreviewSocket(quietPreview))
        yield* Effect.flip(client.ReadLaunchPreview({ ...readPreview, id: quiet.id }))
        yield* client.StopLaunch({ commandId: commandId(), id: quiet.id })
        const socket = yield* connect('socket')
        const refused = yield* Effect.flip(socket.Answer({ ...decision, commandId: commandId() }))
        assert.strictEqual(refused.reason, 'PersonRequired')
        yield* client.Answer({ ...decision, commandId: commandId() })
        yield* until(client.GetBoard({ projectId: project.id }), (board) =>
          board.tasks.some((one) => one.taskId === task.id && one.phase === 'ready'),
        )
        const snapshot = yield* client.GetThread({ threadId: task.threadId, fresh: true })
        assert.isTrue(snapshot.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'))
        assert.lengthOf(placed, 1)
        assert.strictEqual(homeSandboxProbes, 0)
        assert.strictEqual(snapshot.task.worktree, placed[0]?.site)
        assert.strictEqual(snapshot.task.workerId, workerId)
        // Its edit is on the worker, the task's own copy of its work, and not in the workspace's until the worker pushes it.
        assert.isTrue(existsSync(join(workerPath, 'change.txt')))
        assert.isFalse(existsSync(join(placed[0]!.site, 'change.txt')))
        assert.isFalse(snapshot.task.files.some((file) => file.path === 'change.txt'))
        assert.isFalse(existsSync(join(placed[0]!.site, 'node_modules')))
        yield* Deferred.succeed(sendsWorkspace, undefined)
        const setup = snapshot.items.filter((item) => item.kind === 'setup')
        assert.lengthOf(setup, 1)
        assert.include(JSON.stringify(setup[0]?.content), 'Setup completed on the worker.')
        assert.isUndefined(permission(snapshot))
        // The task's own terminal opens on its worker too, with what its shell prints there.
        const shell = yield* client.OpenTerminal({
          commandId: commandId(),
          projectId: project.id,
          taskId: task.id,
          id: 'term_worker_copy',
          cols: 100,
          rows: 30,
        })
        assert.strictEqual(shell.id, 'term_worker_copy')
        assert.deepStrictEqual(terminals.at(-1), { cols: 100, rows: 30 })
        const requested = { projectId: project.id, taskId: task.id, source: 'worker' as const }
        yield* Effect.flip(client.PrepareWorkerSnapshot({ ...requested, projectId: 'proj_' + '0'.repeat(32) }))
        // A copy of its work on the worker: the worker pushes its branch first, the workspace's copy takes it, and that goes.
        const copy = yield* client.PrepareWorkerSnapshot(requested)
        const [repo] = copy.repositories
        assert.isDefined(repo)
        if (repo === undefined) return
        const pushedHead = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: workerPath }).toString().trim()
        assert.strictEqual(repo.head, pushedHead)
        assert.strictEqual(execFileSync('git', ['rev-parse', 'HEAD'], { cwd: placed[0]!.site }).toString().trim(), pushedHead)
        assert.isTrue(
          (yield* client.GetThread({ threadId: task.threadId, fresh: true })).task.files.some((file) => file.path === 'change.txt'),
        )
        const request = { id: copy.id, folderId: repo.folderId, offset: 0 }
        const workerFile = { projectId: project.id, taskId: task.id, folderId: repo.folderId, relativePath: 'staged' }
        const output = yield* client.ReadWorkerFile(workerFile)
        assert.strictEqual(Buffer.from(output.bodyBase64, 'base64').toString('utf8'), 'from the worker setup')
        const defaultOutput = yield* client.ReadWorkerFile({ projectId: project.id, taskId: task.id, relativePath: 'staged' })
        assert.deepStrictEqual(defaultOutput, output)
        yield* Effect.flip(client.ReadWorkerFile({ ...workerFile, folderId: 'ws_' + '0'.repeat(32) }))
        workerAvailable = false
        assert.strictEqual((yield* Effect.flip(client.ReadWorkerFile(workerFile))).message, 'Worker disconnected.')
        // Not connected, it can't push: no copy of its work there is made of the workspace's behind it.
        const unavailable = yield* Effect.flip(client.PrepareWorkerSnapshot(requested))
        assert.strictEqual(unavailable.reason, 'WorkerUnavailable')
        assert.include(unavailable.message, 'isn’t connected, so the lead’s work there can’t be reached.')
        const homeCopy = yield* client.PrepareWorkerSnapshot({ ...requested, source: 'home_copy' })
        assert.strictEqual(homeCopy.source, 'home_copy')
        assert.strictEqual((yield* Effect.flip(client.PrepareWorkerSnapshot(requested))).reason, 'WorkerUnavailable')
        const other = yield* separateDevice
        const anotherCopy = yield* other.PrepareWorkerSnapshot({ ...requested, source: 'home_copy' })
        const extraCopy = yield* other.PrepareWorkerSnapshot({ ...requested, source: 'home_copy' })
        const third = yield* separateDevice
        assert.include(
          (yield* Effect.flip(third.PrepareWorkerSnapshot({ ...requested, source: 'home_copy' }))).message,
          'Finish downloading',
        )
        yield* other.ReleaseWorkerSnapshot({ id: anotherCopy.id })
        const thirdCopy = yield* third.PrepareWorkerSnapshot({ ...requested, source: 'home_copy' })
        yield* third.ReleaseWorkerSnapshot({ id: thirdCopy.id })
        yield* other.ReleaseWorkerSnapshot({ id: extraCopy.id })
        yield* client.ReleaseWorkerSnapshot({ id: homeCopy.id })
        assert.strictEqual((yield* Effect.flip(other.ReadWorkerSnapshotChunk(request))).reason, 'NotFound')
        const reconnect = yield* connect('window')
        const read = yield* reconnect.ReadWorkerSnapshotChunk(request)
        assert.isTrue(read.done)
        assert.strictEqual(read.nextOffset, repo.bytes)
        assert.strictEqual((yield* Effect.flip(reconnect.ReadWorkerSnapshotChunk({ ...request, offset: repo.bytes }))).reason, 'NotFound')
        assert.strictEqual(
          (yield* Effect.flip(reconnect.ReadWorkerSnapshotChunk({ ...request, folderId: 'ws_' + '0'.repeat(32) }))).reason,
          'NotFound',
        )
        const bytes = Buffer.from(read.bodyBase64, 'base64')
        assert.strictEqual(createHash('sha256').update(bytes).digest('hex'), repo.sha256)
        const stored = join(workerPath, 'offered.bundle')
        writeFileSync(stored, bytes)
        assert.include(execFileSync('git', ['bundle', 'list-heads', stored]).toString(), 'refs/althar/worker-snapshot')
        const fragment = yield* reconnect.ReadWorkerSnapshotChunk({ ...request, offset: 7 })
        assert.deepStrictEqual(Buffer.from(fragment.bodyBase64, 'base64'), bytes.subarray(7))
        yield* other.ReleaseWorkerSnapshot({ id: copy.id })
        yield* client.ReadWorkerSnapshotChunk(request)
        yield* reconnect.ReleaseWorkerSnapshot({ id: copy.id })
        yield* Effect.flip(client.ReadWorkerSnapshotChunk(request))
      }),
    ),
  )
})

describe('a task moving between the workspace and its workers (ADR-103)', () => {
  it.live(
    'moves between the workspace and workers with its work, by the lead it has now, and stays where a worker can’t bring its work back',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const runner1 = 'wrk_' + '5'.repeat(32)
          const runner2 = 'wrk_' + '6'.repeat(32)
          const unready = 'wrk_' + '8'.repeat(32)
          // Its branch goes to the project's remote, where a worker pushes it.
          const homePath = withOrigin().working
          const capacity = { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 80_000 } as const
          const checked = (models: ReadonlyArray<string>) => ({
            sandbox: { starts: true as const },
            tools: [{ name: 'git', version: '2.43.0' }],
            models: [{ providerId: 'codex', models: models.map((id) => ({ id, name: id })) }],
            agents: [{ providerId: 'codex', starts: true }],
          })
          const listed = (
            workerId: string,
            name: string,
            readiness:
              | ReturnType<typeof checked>
              | (Omit<ReturnType<typeof checked>, 'sandbox'> & { sandbox: { starts: false; problem: string } }),
          ) => ({
            workerId,
            name,
            providers: ['codex'],
            signedIn: ['codex'],
            busy: false,
            capacity,
            readiness,
          })
          // What each worker has of the task's work, as its checkout came: the files in the workspace's worktree as it opened there.
          const opened: Array<{ workerId: string; files: ReadonlyArray<string> }> = []
          // What a worker's lead committed there, by worker, in its checkout, made from the workspace's copy as the task got there:
          // pushed from there as a move asks, and taken into the workspace's copy (workspace/workers/workerPush.ts). A push may fail.
          let pushFails = false
          const changedOn = new Map<string, string>()
          const checkouts = new Map<string, string>()
          const { client, grant, context } = yield* connected({
            workers: {
              list: () => [
                listed(runner1, 'runner-1', checked(['small', 'large'])),
                listed(runner2, 'runner-2', checked(['small'])),
                listed(unready, 'runner-3', { ...checked([]), sandbox: { starts: false, problem: 'NoUserNamespaces' } }),
              ],
              pushFrom: (input) =>
                Effect.suspend((): WorkerPush => {
                  if (pushFails) return Effect.fail(new WorkerPushFailed({ why: 'refused', said: '! [rejected] HEAD (fetch first)' }))
                  const file = changedOn.get(input.workerId)
                  if (file === undefined) return Effect.succeed('here' as const)
                  const there = checkouts.get(input.workerId) ?? checkoutThere(input.worktree)
                  checkouts.set(input.workerId, there)
                  commitThere(there, file, `written on ${input.workerId}\n`, `Made on ${input.workerId}`)
                  changedOn.delete(input.workerId)
                  return pushedFrom(there, input)
                }),
              open: (request) =>
                Effect.gen(function* () {
                  opened.push({ workerId: request.workerId, files: readdirSync(request.worktree).filter((file) => !file.startsWith('.')) })
                  const workerPath = repository()
                  return {
                    path: workerPath,
                    toolPort: request.toolPort,
                    transport: yield* openFakeWorker(workerPath),
                    checkpoint: Effect.void,
                  }
                }),
            },
          })
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(homePath) })
          const task = yield* client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: 'Carry on wherever it runs',
            description: '[lead:finish]',
            end: 'ready',
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          })
          yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
            thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
          )
          // Its lead moved to the large model since it started: where it goes is judged by that, not its plan's.
          yield* client.SetModel({ commandId: commandId(), threadId: task.threadId, model: 'large' })
          const home = yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (view) => view.session?.model === 'large')
          const worktree = home.task.worktree ?? assert.fail('The task has no worktree.')
          writeFileSync(join(worktree, 'made-at-home.txt'), 'home\n')
          const move = (to: string, more: { readonly lead?: { readonly model: string }; readonly fromLastTurn?: boolean } = {}) =>
            client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to, ...more })
          // Its lead moves it too, by where it runs as the person says it (change_part runs_on).
          const lead: ToolAccess = { role: 'lead', projectId: project.id, threadId: task.threadId, sessionId: 'none', taskId: task.id }
          const runsOn = (args: Record<string, unknown>) =>
            callTool(lead, 'change_part', { part: 'folder', why: 'Elsewhere.', ...args }).pipe(Effect.provideContext(context))
          const placedOn = (workerId: string | null) =>
            until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => (thread.task.workerId ?? null) === workerId)
          const said = (place: string) => `Moved to ${place}: its lead carries on there.`
          // A message taken up and its turn over: what the lead was told reached it, and it answered.
          const answered = (text: string) =>
            until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => {
              const at = thread.items.findIndex((item) => item.kind === 'user_message' && item.content.text.startsWith(text))
              return (
                at !== -1 &&
                thread.items.slice(at + 1).some((item) => item.kind === 'agent_message') &&
                thread.session?.turnRunning !== true
              )
            })
          // runner-3's sandbox can't start, and runner-2 doesn't offer the large model its lead is on.
          assert.include((yield* Effect.flip(move(unready))).message, 'runner-3 can’t start its agents’ sandbox')
          assert.strictEqual((yield* Effect.flip(move(runner2))).message, 'runner-2 doesn’t offer large. Pick a model it has.')
          assert.strictEqual(
            yield* runsOn({ runs_on: 'nowhere' }),
            'No worker is called nowhere. This workspace’s workers: runner-1, runner-2, runner-3; or the workspace.',
          )
          // To runner-1, which does: once its turn has ended, with what the workspace's worktree has.
          const first = yield* move(runner1)
          if (first.kind === 'waits') assert.strictEqual(first.why, 'Moves to runner-1 once its lead’s turn ends.')
          else assert.deepStrictEqual(first, { kind: 'placed', said: said('runner-1') })
          assert.isUndefined((yield* placedOn(runner1)).task.placing)
          yield* client.Send({
            commandId: commandId(),
            threadId: task.threadId,
            body: 'On runner-1 now. [lead:finish]',
            disposition: 'after_current',
          })
          yield* until(
            Effect.sync(() => opened.length),
            (count) => count === 1,
          )
          assert.deepStrictEqual(opened[0]?.workerId, runner1)
          assert.include(opened[0]?.files ?? [], 'made-at-home.txt')
          yield* answered('On runner-1 now.')
          // Worker to worker, on the small model runner-2 offers: what runner-1 changed goes up from there and into the workspace's
          // copy first, then goes on to runner-2.
          changedOn.set(runner1, 'made-on-runner-1.txt')
          assert.match(yield* runsOn({ runs_on: 'Runner-2', model: 'small' }), /: Moved to runner-2: its lead carries on there\.$/u)
          assert.strictEqual(readFileSync(join(worktree, 'made-on-runner-1.txt'), 'utf8'), `written on ${runner1}\n`)
          yield* placedOn(runner2)
          yield* client.Send({
            commandId: commandId(),
            threadId: task.threadId,
            body: 'On runner-2 now. [lead:finish]',
            disposition: 'after_current',
          })
          yield* until(
            Effect.sync(() => opened.length),
            (count) => count === 2,
          )
          assert.strictEqual(opened[1]?.workerId, runner2)
          assert.includeMembers([...(opened[1]?.files ?? [])], ['made-at-home.txt', 'made-on-runner-1.txt'])
          // On the small model picked for runner-2, as its handover started it.
          assert.strictEqual((yield* answered('On runner-2 now.')).session?.model, 'small')
          // runner-2 can't push its work just now: the task stays on it.
          changedOn.set(runner2, 'made-on-runner-2.txt')
          pushFails = true
          // Connected, its work there is the task's newest: it stays with it.
          assert.include(
            (yield* Effect.flip(move('workspace'))).message,
            'runner-2 has work that hasn’t come back yet, so the task stays there with it',
          )
          assert.strictEqual((yield* client.GetThread({ threadId: task.threadId, fresh: true })).task.workerId, runner2)
          // Its board card says where it runs too, as its plan places it.
          const cardWorker = Effect.map(
            client.GetBoard({ projectId: project.id }),
            (board) => board.tasks.find((one) => one.taskId === task.id)?.workerId,
          )
          assert.strictEqual(yield* cardWorker, runner2)
          assert.isFalse(existsSync(join(worktree, 'made-on-runner-2.txt')))
          // Once it can, back it comes, with what runner-2 changed.
          pushFails = false
          assert.match(yield* runsOn({ runs_on: 'This Mac' }), /: Moved to this workspace: its lead carries on there\.$/u)
          yield* placedOn(null)
          // On the workspace, its card names no worker.
          assert.isUndefined(yield* cardWorker)
          assert.strictEqual(readFileSync(join(worktree, 'made-on-runner-2.txt'), 'utf8'), `written on ${runner2}\n`)
          assert.includeMembers(readdirSync(worktree), ['made-at-home.txt', 'made-on-runner-1.txt', 'made-on-runner-2.txt'])
          assert.deepStrictEqual(yield* move('workspace'), { kind: 'same' })
          assert.match(yield* runsOn({ runs_on: 'home' }), / runs there already\.$/u)
        }),
      ),
  )

  it.live(
    'waits out a fresh session taking it over, then judges the move by the incoming lead, and moves from its last turn’s copy when asked',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const runner1 = 'wrk_' + 'a'.repeat(32)
          const runner2 = 'wrk_' + 'b'.repeat(32)
          const capacity = { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 80_000 } as const
          const offering = (models: ReadonlyArray<string>) => ({
            ...READY,
            models: [{ providerId: 'codex', models: models.map((id) => ({ id, name: id })) }],
          })
          const release = yield* Deferred.make<void>()
          let opening = 0
          let pushFails = false
          // Its folder there can't close, as where what ran in it isn't confirmed stopped: the move is refused.
          let closeFails = false
          // Gone from the workspace, as where its connection dropped: known still, by its name.
          let runner2Away = false
          const placed: Array<string | null> = []
          const unbarred: Array<string> = []
          const { client, grant, context } = yield* connected({
            workers: {
              list: () => [
                {
                  workerId: runner1,
                  name: 'runner-1',
                  providers: ['codex'],
                  signedIn: ['codex'],
                  busy: false,
                  capacity,
                  readiness: offering(['small', 'large']),
                },
                ...(runner2Away
                  ? []
                  : [
                      {
                        workerId: runner2,
                        name: 'runner-2',
                        providers: ['codex'],
                        signedIn: ['codex'],
                        busy: false,
                        capacity,
                        readiness: offering(['small']),
                      },
                    ]),
              ],
              enrolled: () =>
                runner2Away
                  ? [{ workerId: runner2, name: 'runner-2', connected: false, busy: false, providers: ['codex'], projectIds: [] }]
                  : null,
              pushFrom: () =>
                pushFails
                  ? Effect.fail(
                      new WorkerPushFailed({ why: 'away', said: 'runner-2 isn’t connected, so the lead’s work there can’t be reached.' }),
                    )
                  : Effect.succeed('here' as const),
              closeFolder: (input) =>
                closeFails && input.fromLastCheckpoint !== true
                  ? Effect.fail(
                      new AgentRequestFailed({
                        method: 'workspace/checkpoint',
                        failure: 'transient',
                        message: 'runner-2 couldn’t confirm that what ran in the task’s folder stopped, so the folder stays there with it.',
                      }),
                    )
                  : Effect.succeed({ stopped: 0 }),
              unbar: (input) => void unbarred.push(input.workerId),
              placed: (input) => void placed.push(input.workerId),
              open: (request) =>
                Effect.gen(function* () {
                  opening += 1
                  // The session taking it over on runner-1 is held starting, so its handover stays under way.
                  yield* Deferred.await(release)
                  const workerPath = repository()
                  return {
                    path: workerPath,
                    toolPort: request.toolPort,
                    transport: yield* openFakeWorker(workerPath),
                    checkpoint: Effect.void,
                  }
                }),
            },
          })
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(withOrigin().working) })
          const task = yield* client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: 'Moves while it is taken over',
            description: '[lead:finish]',
            end: 'ready',
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          })
          yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
            thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
          )
          // The lead goes out on large, and comes into runner-1 on small.
          yield* client.SetModel({ commandId: commandId(), threadId: task.threadId, model: 'large' })
          yield* until(
            client.GetThread({ threadId: task.threadId, fresh: true }),
            (view) => view.session?.model === 'large' && view.session.turnRunning !== true,
          )
          yield* client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to: runner1, lead: { model: 'small' } })
          yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => thread.task.workerId === runner1)
          yield* client.Send({
            commandId: commandId(),
            threadId: task.threadId,
            body: 'Carry on. [lead:finish]',
            disposition: 'after_current',
          })
          yield* until(
            Effect.sync(() => opening),
            (count) => count === 1,
          )
          // runner-2 offers small alone: the incoming lead's, not the outgoing large one. It waits for the handover, and goes.
          const waiting = yield* client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to: runner2 })
          assert.deepStrictEqual(waiting, { kind: 'waits', why: 'Moves to runner-2 once its lead’s turn ends.' })
          assert.strictEqual((yield* client.GetThread({ threadId: task.threadId, fresh: true })).task.placing?.to, runner2)
          // Back where it runs, the move that waited is called off; asked again, with the lead's model for there, it waits again.
          assert.deepStrictEqual(yield* client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to: runner1 }), { kind: 'same' })
          assert.isUndefined((yield* client.GetThread({ threadId: task.threadId, fresh: true })).task.placing)
          assert.strictEqual(
            (yield* client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to: runner2, lead: { model: 'small' } })).kind,
            'waits',
          )
          yield* Deferred.succeed(release, undefined)
          yield* until(
            client.GetThread({ threadId: task.threadId, fresh: true }),
            (thread) => thread.task.workerId === runner2 && thread.task.placing === undefined,
          )
          // runner-2 can't push its work: the person said to move from its branch as it was last pushed.
          yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => thread.session?.turnRunning !== true)
          // Where each move put it, said before its old folder could open again.
          assert.include(placed, runner2)
          // Its folder there won't close: the move is refused, the task stays, and its folder there may open again.
          closeFails = true
          const stays = yield* Effect.flip(client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to: 'workspace' }))
          assert.include(stays.message, 'couldn’t confirm that what ran in the task’s folder stopped')
          assert.include(unbarred, runner2)
          assert.strictEqual((yield* client.GetThread({ threadId: task.threadId, fresh: true })).task.workerId, runner2)
          pushFails = true
          runner2Away = true
          const lead: ToolAccess = { role: 'lead', projectId: project.id, threadId: task.threadId, sessionId: 'none', taskId: task.id }
          assert.match(
            yield* callTool(lead, 'change_part', { part: 'folder', runs_on: 'home', from_last_turn: true, why: 'Home.' }).pipe(
              Effect.provideContext(context),
            ),
            /: Moved to this workspace: its lead carries on there\. Its work came along as its last turn on runner-2 brought it back, as asked\. What it did there after that stays on runner-2\.$/u,
          )
        }),
      ),
  )

  it.live('says why a worker can’t bring its work back, and to reconnect it only where it isn’t connected', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const runner2 = 'wrk_' + 'd'.repeat(32)
        const capacity = { platform: 'linux', architecture: 'x64', cpuCores: 8, freeMemoryMib: 16_000, freeDiskMib: 80_000 } as const
        // Connected or not, and the project's or not: a worker removed from the project stays connected.
        let online = true
        let assigned = true
        // Why its push workspace fails, in git's words there (api/workerWorkspace/execution.ts); none where it doesn't.
        let failing: string | undefined
        let pushes = 0
        // Whether it drops as it is asked, as a worker whose connection fails under the push does.
        let drops = false
        // How its folder there closes as the task moves off it: as asked, failing with what it says, and dropping as it does.
        const closes: Array<{ readonly fromLastCheckpoint: boolean }> = []
        let closing: string | undefined
        let closeDrops = false
        // What the runtime logs, with its cause and what each line was annotated with.
        const lines: Array<{
          readonly message: unknown
          readonly cause: string
          readonly annotations: Readonly<Record<string, unknown>>
        }> = []
        const logger = Logger.make((options) =>
          lines.push({
            message: options.message,
            cause: Cause.pretty(options.cause),
            annotations: { ...options.fiber.getRef(References.CurrentLogAnnotations) },
          }),
        )
        const { client, grant, context } = yield* connected({
          logged: Logger.layer([logger]),
          workers: {
            list: () =>
              online && assigned
                ? [
                    {
                      workerId: runner2,
                      name: 'runner-2',
                      providers: ['codex'],
                      signedIn: ['codex'],
                      busy: false,
                      capacity,
                      readiness: READY,
                    },
                  ]
                : [],
            enrolled: () => [{ workerId: runner2, name: 'runner-2', connected: online, busy: false, providers: ['codex'], projectIds: [] }],
            // Nothing of the task on it where its push doesn't fail: the workspace's copy is all of it.
            pushFrom: () =>
              Effect.suspend(() => {
                pushes += 1
                if (drops) online = false
                return failing === undefined
                  ? Effect.succeed('here' as const)
                  : Effect.fail(new WorkerPushFailed({ why: 'refused', said: failing }))
              }),
            closeFolder: (input) =>
              Effect.suspend(() => {
                closes.push({ fromLastCheckpoint: input.fromLastCheckpoint === true })
                if (closeDrops) online = false
                return closing === undefined
                  ? Effect.succeed({ stopped: 0 })
                  : Effect.fail(new AgentRequestFailed({ method: 'workspace/checkpoint', failure: 'transient', message: closing }))
              }),
            open: () => Effect.die('Its lead doesn’t start in this test.'),
          },
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Goes out and comes back',
          description: '[lead:finish]',
          end: 'ready',
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        })
        yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) =>
          thread.items.some((item) => item.kind === 'step_result' && item.content.step === 'implement'),
        )
        yield* until(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => thread.session?.turnRunning !== true)
        const move = (to: string, more: { readonly fromLastTurn?: boolean } = {}) =>
          client.MoveTaskTo({ commandId: commandId(), taskId: task.id, to, ...more })
        const workerOf = Effect.map(client.GetThread({ threadId: task.threadId, fresh: true }), (thread) => thread.task.workerId ?? null)
        const coordinator: ToolAccess = { role: 'coordinator', projectId: project.id, threadId: 'none', sessionId: 'none', taskId: null }
        const runsOn = (where: string) =>
          callTool(coordinator, 'change_part', { task: task.slug, part: 'folder', runs_on: where, why: 'The person asked.' }).pipe(
            Effect.provideContext(context),
          )
        assert.strictEqual((yield* move(runner2)).kind, 'placed')
        // Its push fails with a reason: the person and the coordinator's tool hear it, the log has it with the task and the
        // worker, and the task stays. What git said there quotes a credential, which nothing keeps.
        const token = ['ghp', 'Z'.repeat(24)].join('_')
        failing = `fatal: unable to access 'https://x-access-token:${token}@github.com/acme/app.git/': The requested URL returned error: 403`
        const why = () => Effect.map(Effect.flip(move('workspace')), (error) => error.message)
        const kept = yield* why()
        assert.match(kept, /^runner-2 has work that hasn’t come back yet, so the task stays there with it: /u)
        assert.include(kept, 'returned error: 403')
        assert.notInclude(kept, token)
        const before = lines.length
        assert.strictEqual(yield* runsOn('home'), `Nothing changed for ${task.slug}: ${kept}`)
        const logged = lines.slice(before).filter((line) => String(line.message).includes('A worker couldn’t bring a task’s work back'))
        assert.deepStrictEqual(
          logged.map(({ annotations }) => [annotations.task, annotations.worker, annotations.why]),
          [[task.id, runner2, 'push']],
        )
        assert.include(String(logged[0]?.annotations.reason), 'returned error: 403')
        assert.isFalse(lines.some((line) => JSON.stringify(line).includes(token)))
        assert.strictEqual(yield* workerOf, runner2)
        // Dropped while it was asked: told to reconnect it, as it is no longer connected when it is refused.
        const offline =
          'runner-2 couldn’t bring its work back just now, so it stays there. Reconnect it and move it again, or move it from what its last turn brought back.'
        failing = 'Connection reset by peer.'
        drops = true
        assert.strictEqual(yield* why(), offline)
        // Dropped while it was asked, and moved from its branch as it was last pushed as the person said: it goes, its folder
        // there closed from its last push, as off a worker that isn't connected.
        closes.length = 0
        assert.strictEqual((yield* move('workspace', { fromLastTurn: true })).kind, 'placed')
        assert.deepStrictEqual(closes, [{ fromLastCheckpoint: true }])
        assert.strictEqual(yield* workerOf, null)
        drops = false
        online = true
        failing = undefined
        assert.strictEqual((yield* move(runner2)).kind, 'placed')
        // Its work came back, but it dropped as its folder there closed: told to reconnect it, not to try again. The
        // coordinator's tool hears the refusal as it is, never that nothing changed, as what ran there may have stopped.
        closeDrops = true
        closing = 'runner-2 hasn’t pushed everything done in the task’s folder there, so its folder stays there with it.'
        const closeRefused = `${closing} Reconnect it and move it again, or move it from its branch as it was last pushed.`
        assert.strictEqual(yield* why(), closeRefused)
        online = true
        assert.strictEqual(yield* runsOn('home'), closeRefused)
        assert.strictEqual(yield* workerOf, runner2)
        closeDrops = false
        closing = undefined
        // Not connected: reconnecting it puts it right.
        online = false
        failing = 'runner-2 isn’t connected.'
        assert.strictEqual(yield* why(), offline)
        // Connected, though no longer one of the project's: asked all the same, and not told to reconnect.
        online = true
        assigned = false
        failing = 'Connection reset by peer.'
        const asked = pushes
        assert.match(yield* why(), /^runner-2 has work that hasn’t come back yet/u)
        assert.strictEqual(pushes, asked + 1)
        // Once it can, back it comes.
        failing = undefined
        assert.strictEqual((yield* move('workspace')).kind, 'placed')
        assert.strictEqual(yield* workerOf, null)
      }),
    ),
  )
})
