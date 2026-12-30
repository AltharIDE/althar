import { generateKeyPairSync, randomBytes } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, sep, win32 } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import {
  type MessageSender,
  Api,
  API_CALLS,
  API_VERSION,
  ApiError,
  GOAL_LENGTH,
  GOAL_ROUNDS,
  clientProtocol,
  emitterPort,
  type ThreadSnapshot,
  type WatchEvent,
} from '@althar/contracts'
import {
  type AgentDefinition,
  AgentExited,
  AgentRequestFailed,
  AgentStartFailed,
  OptionUnavailable,
  TurnInProgress,
} from '@althar/provider-adapters'
import { holds, scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { afterEach } from 'vitest'
import { Cause, Context, Duration, Effect, Exit, Fiber, Layer, Option, Queue, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'

import { fakeGitHub, install } from '../../../skills/tests/support'
import { defineTool } from '../../src/store/tools/toolDefinition'
import { ToolServer } from '../../src/agents/tools/toolServer'
import { thisDevice } from '../../src/store/words/device'
import { connection, services } from '../../src/api/api'
import { isInside } from '../../src/api/launches'
import {
  ChangedSinceSeen,
  CantMerge,
  PushRefused,
  EffortUnchanged,
  GitFailed,
  NoChangeToOpen,
  ModelUnchanged,
  NotARepository,
  NotAnIssue,
  RepositoriesNeeded,
  NotFound,
  NothingToWaitFor,
  OutwardUncertain,
  SessionFailed,
  TaskRefused,
} from '../../src/kit/errors/errors'
import { NotConnected } from '../../src/connections/connections'
import { forgetTold } from '../../src/kit/git/forks'
import { Projects } from '../../src/workspace/projects/projects'
import * as Runtime from '../../src/runtime'
import { ALWAYS } from '../../src/policy/rules/sandboxReach'
import { Folders } from '../../src/workspace/projects/folders'
import { ClientIdentities } from '../../src/api/clients/identities'
import { listProcesses, marksOf, WORK } from '../../src/kit/machine/machine'
import { stuckOf } from '../../src/read/queries/calls'
import { itemOf } from '../../src/read/queries/items'
import { agentSaid, summarize, words } from '../../src/store/words/words'
import { type AgentEntry, Agents, Connectors, type RuntimeOptions } from '../../src/store/instance/config'
import { type Failure, Failures } from '../../src/store/instance/failures'
import { Secrets } from '../../src/connections/secrets'
import { ConnectorFailed, products } from '@althar/connectors'
import { makeFakeService } from '@althar/connectors/testing'
import { until } from '@althar/testing/effect'

import { callTool, fakeAgents, fakeConnectors, HOST, hosted, repository, ROOMY, ROOMY_DISK } from '../support/support'

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`
const externalConnection = {
  id: 'acp-rpc',
  name: 'RPC agent',
  command: 'althar-no-such-acp-agent',
  args: [],
  mode: 'ask',
  readerMode: 'read',
  modeOption: 'mode',
  modelOption: 'model',
  effortOption: null,
  held: {},
  registryId: null,
  registryVersion: null,
}

/** Lines the runtime would have opened in Terminal. */
const opened: Array<string> = []

/** The runtime serving the API on one end of a channel, and a client on the other, as the app's window has it. */
const connected = (
  options: {
    readonly sender?: MessageSender
    readonly countdown?: Duration.Duration
    readonly signedOut?: ReadonlyArray<string>
    readonly connectors?: Layer.Layer<Connectors>
    /** Where the app can't open Terminal, as the command-line client. */
    readonly noTerminal?: boolean
    /** The editors a task's files open in, and what opening one does. */
    readonly editors?: RuntimeOptions['editors']
    /** The machine how many agents are at work at once comes from: a large one unless a test says. */
    readonly machine?: { readonly cores: number; readonly memory: number }
    /** A skills store, and how GitHub is reached. */
    readonly skills?: RuntimeOptions['skills']
    readonly fetch?: RuntimeOptions['fetch']
    /** The agents, where a test changes one: the fake ones otherwise. */
    readonly agents?: Layer.Layer<Agents>
  } = {},
) =>
  Effect.gen(function* () {
    const channel = new MessageChannel()
    yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
    const context = yield* Layer.build(
      services({
        database: ':memory:',
        worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-worktrees-')),
        appVersion: '0.0.0-test',
        deviceName: 'Test Mac',
        agents: options.agents ?? fakeAgents({}, options.signedOut),
        secrets: Secrets.memory(),
        connectors: options.connectors ?? fakeConnectors({}),
        accountsRoot: mkdtempSync(join(tmpdir(), 'althar-accounts-')),
        artifactsRoot: mkdtempSync(join(tmpdir(), 'althar-artifacts-')),
        ...(options.noTerminal === true
          ? {}
          : { openTerminal: (line: string) => Effect.sync(() => void opened.push(line)).pipe(Effect.as(true)) }),
        ...(options.countdown === undefined ? {} : { countdown: options.countdown }),
        ...(options.editors === undefined ? {} : { editors: options.editors }),
        ...(options.skills === undefined ? {} : { skills: options.skills }),
        ...(options.fetch === undefined ? {} : { fetch: options.fetch }),
        busy: { machine: options.machine ?? ROOMY },
        // A roomy disk, so no finished task's folder goes for the Mac running the tests being full.
        disk: () => Effect.succeed(ROOMY_DISK),
        // A pull request with no checks has none: no test waits for a host to show them.
        checksAppear: Duration.zero,
        // What waits for a checkout is looked at again every tenth of a second, not every five, as in the runtime the other tests
        // use (support.ts): a task that works Local goes back to its branch as soon as what held the checkout has stopped.
        local: { every: Duration.millis(100) },
      }),
    )
    let boundSender: MessageSender = options.sender ?? { kind: 'window' }
    if (boundSender.kind === 'paired_device') {
      const publicKey = generateKeyPairSync('ed25519').publicKey.export({ format: 'jwk' }).x
      if (publicKey === undefined) throw new Error('Missing Ed25519 public key')
      const registered = yield* Context.get(context, ClientIdentities).register({ name: 'Test phone', publicKey, role: 'paired_device' })
      boundSender = { kind: 'paired_device', deviceId: registered.deviceId }
    }
    // Each window's connection runs on a fiber of its own, as in the app: it ends when its client goes.
    yield* Effect.forkScoped(
      Layer.launch(
        connection(
          emitterPort(channel.port1, (data) => data),
          boundSender,
        ),
      ).pipe(Effect.provideContext(context)),
    )
    const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
    const client = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
    /** A folder the person chose, as the app's main process allows it. */
    const grant = (path: string) => Context.get(context, Folders).allow(path)
    /** Reads or writes the runtime's store directly, for what no client does. */
    const store = <A, E>(effect: Effect.Effect<A, E, SqlClient.SqlClient>) => effect.pipe(Effect.provideContext(context))
    return { client, grant, store, context, boundSender }
  })

/** The fake agents, with one of them changed: to make what Althar asks of it fail. */
const agentsWith = (agentId: string, change: (definition: AgentDefinition) => AgentDefinition) =>
  Layer.effect(
    Agents,
    Effect.gen(function* () {
      const agents = yield* Agents
      const changed = (entry: AgentEntry): AgentEntry =>
        entry.definition.id === agentId ? { ...entry, definition: change(entry.definition) } : entry
      return Agents.of({ list: agents.list.map(changed), get: (id) => Effect.map(agents.get(id), changed) })
    }),
  ).pipe(Layer.provide(fakeAgents()))

/** What the runtime reports it kept or couldn't do, from now on, as the desktop app hears it. */
const reported = <R>(context: Context.Context<R>) =>
  Effect.gen(function* () {
    const heard: Array<Failure> = []
    yield* Effect.forkScoped(
      Stream.runForEach(Context.get(context, Failures).events, (failure) => Effect.sync(() => void heard.push(failure))),
    )
    // Listening before anything is said.
    yield* Effect.sleep('20 millis')
    return heard
  })

const idle = (thread: ThreadSnapshot) => thread.session !== null && !thread.session.turnRunning
const texts = (thread: ThreadSnapshot) => thread.items.map((item) => ('text' in item.content ? item.content.text : item.kind))

describe('the API', () => {
  it.live('keeps external ACP command retries idempotent through the window RPC, including after removal', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const mutable = Layer.effect(
          Agents,
          Effect.map(Agents, (all) => Agents.from(all.list)),
        ).pipe(Layer.provide(fakeAgents()))
        const { client } = yield* connected({ agents: mutable })
        const saveId = commandId()
        const revision = yield* client.SaveAcpConnection({ commandId: saveId, connection: externalConnection })
        assert.strictEqual(yield* client.SaveAcpConnection({ commandId: saveId, connection: externalConnection }), revision)
        assert.strictEqual((yield* client.GetAgentCatalog({})).connections.length, 1)
        const checkId = commandId()
        const checking = yield* client.CheckAcpConnection({ commandId: checkId, agentId: externalConnection.id })
        assert.strictEqual(yield* client.CheckAcpConnection({ commandId: checkId, agentId: externalConnection.id }), checking)
        const failed = yield* until(client.GetAgentCatalog({}), (read) => read.connections[0]?.state === 'failed')
        assert.isNotNull(failed.connections[0]?.reason)
        const removeId = commandId()
        const removed = yield* client.RemoveAcpConnection({ commandId: removeId, agentId: externalConnection.id })
        assert.strictEqual(yield* client.RemoveAcpConnection({ commandId: removeId, agentId: externalConnection.id }), removed)
        assert.strictEqual(yield* client.SaveAcpConnection({ commandId: saveId, connection: externalConnection }), revision)
        assert.isEmpty((yield* client.GetAgentCatalog({})).connections)
        const missingId = commandId()
        for (let attempt = 0; attempt < 2; attempt += 1) {
          const error = yield* Effect.flip(client.CheckAcpConnection({ commandId: missingId, agentId: externalConnection.id }))
          assert.instanceOf(error, ApiError)
          if (error instanceof ApiError) assert.include(error.message, 'Save the connection')
        }
      }),
    ),
  )

  it.live('takes external ACP configuration and checks from a window on another computer, as from the person’s own', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected({ sender: { kind: 'socket' } })
        const calls: ReadonlyArray<Effect.Effect<unknown, unknown>> = [
          client.GetAgentCatalog({}),
          client.SaveAcpConnection({ commandId: commandId(), connection: externalConnection }),
          client.CheckAcpConnection({ commandId: commandId(), agentId: externalConnection.id }),
          client.RemoveAcpConnection({ commandId: commandId(), agentId: externalConnection.id }),
        ]
        // Whatever each answers here, none is refused for who asked.
        for (const call of calls) {
          const exit = yield* Effect.exit(call)
          if (Exit.isFailure(exit)) {
            const error = Cause.squash(exit.cause)
            if (error instanceof ApiError) assert.notStrictEqual(error.reason, 'PersonRequired')
          }
        }
      }),
    ),
  )
  it.live('continues a persisted goal on a different provider and accepts evidence from its current turn', () =>
    Effect.gen(function* () {
      const first = holds()
      const second = holds()
      const { client, grant, store, context } = yield* connected({
        agents: fakeAgents({}, [], { codex: { holds: first }, 'claude-code': { holds: second } }),
      })
      const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
      const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Verify the API' })
      const active = store(
        Effect.flatMap(
          SqlClient.SqlClient,
          (sql) => sql<{ id: string; sessionId: string; agent: string; prompt: string; revision: number }>`
        SELECT d.id, d.provider_session_id AS session_id, s.agent_id AS agent, d.prompt, d.goal_revision AS revision
        FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
        WHERE d.thread_id = ${task.threadId} AND d.goal_round = 1 AND d.state = 'delivered'`,
        ),
      )
      const head = client.GetThread({ threadId: task.threadId, limit: 0 })
      const started = yield* client.SetThreadGoal({
        commandId: commandId(),
        threadId: task.threadId,
        control: { action: 'set', objective: 'Verify the API [lead:slowly]' },
        lead: { agentId: 'codex' },
      })
      assert.strictEqual(started?.status, 'active')
      const [before] = yield* until(active, (rows) => rows[0]?.agent === 'codex')
      const handing = yield* Effect.forkChild(
        client.SwitchAgent({ commandId: commandId(), threadId: task.threadId, agentId: 'claude-code' }),
      )
      first.open('[lead:slowly]')
      yield* Fiber.join(handing)
      const [after] = yield* until(active, (rows) => rows[0]?.agent === 'claude-code')
      assert.strictEqual(after?.revision, before?.revision)
      assert.include(after?.prompt ?? '', 'Verify the API')
      const report = { status: 'complete', detail: 'API test suite passed.' }
      const access = { role: 'lead' as const, projectId: project.id, taskId: task.id, threadId: task.threadId }
      assert.include(
        yield* callTool({ ...access, sessionId: before?.sessionId ?? '' }, 'report_goal', { ...report, turn: before?.id }).pipe(
          Effect.provideContext(context),
        ),
        'no longer holds',
      )
      assert.include(
        yield* callTool({ ...access, sessionId: after?.sessionId ?? '' }, 'report_goal', { ...report, turn: after?.id }).pipe(
          Effect.provideContext(context),
        ),
        'evidence recorded',
      )
      second.open('[lead:slowly]')
      assert.strictEqual((yield* head).task.goal?.detail, report.detail)
      assert.strictEqual((yield* head).task.goal?.status, 'complete')
    }).pipe(Effect.scoped),
  )

  it.live('bounds automatic rounds, routes typed controls through Althar and preserves revision across clear', () =>
    Effect.gen(function* () {
      const { client, grant, store } = yield* connected()
      const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
      const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Bounded goal' })
      const send = (body: string) => client.Send({ commandId: commandId(), threadId: task.threadId, body, disposition: 'after_current' })
      const goal = store(
        Effect.flatMap(
          SqlClient.SqlClient,
          (sql) => sql<{ status: string; rounds: number; revision: number }>`
        SELECT status, rounds, generation AS revision FROM thread_goals WHERE thread_id = ${task.threadId}`,
        ),
      )
      yield* client.SetThreadGoal({
        commandId: commandId(),
        threadId: task.threadId,
        control: { action: 'set', objective: 'Keep checking the result' },
        lead: { agentId: 'codex' },
      })
      const [limited] = yield* until(goal, ([row]) => row?.status === 'limited')
      assert.strictEqual(limited?.rounds, GOAL_ROUNDS)
      yield* send('/goal clear')
      assert.isNull((yield* client.GetThread({ threadId: task.threadId, limit: 0 })).task.goal)
      yield* send('/goal Verify the next result')
      const [newer] = yield* goal
      assert.isAbove(newer?.revision ?? 0, limited?.revision ?? 0)
      yield* send('/goal pause')
      assert.strictEqual((yield* goal)[0]?.status, 'paused')
      // Each change the person made is said in the thread as Althar's line, in order.
      const lines = (yield* client.GetThread({ threadId: task.threadId, limit: 200 })).items.flatMap((item) =>
        item.kind === 'notice' && item.content.source === 'runtime' && item.content.title.includes('goal') ? [item.content.title] : [],
      )
      assert.deepStrictEqual(lines, [
        'You set a goal: Keep checking the result',
        'You cleared the goal.',
        'You set a goal: Verify the next result',
        'You paused the goal.',
      ])
    }).pipe(Effect.scoped),
  )

  it.live('validates typed goal commands before keeping attachments or starting a lead', () =>
    Effect.gen(function* () {
      const { client, grant } = yield* connected()
      const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
      const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Goal controls' })
      const command = { threadId: task.threadId, disposition: 'after_current' as const }
      const attached = yield* Effect.flip(
        client.Send({
          ...command,
          commandId: commandId(),
          body: '/goal Verify the build',
          images: [{ data: 'not an image', name: 'notes.png' }],
        }),
      )
      assert.strictEqual(attached.message, 'Send attachments in a message alongside the goal.')
      const oversized = yield* Effect.flip(
        client.Send({ ...command, commandId: commandId(), body: `/goal ${'a'.repeat(GOAL_LENGTH + 1)}` }),
      )
      assert.strictEqual(oversized.reason, 'Invalid')
      const empty = yield* Effect.flip(
        client.SetThreadGoal({
          commandId: commandId(),
          threadId: task.threadId,
          control: { action: 'set', objective: '  ' },
        }),
      )
      assert.strictEqual(empty.reason, 'Invalid')
      const coordinator = yield* client.GetCoordinator({ projectId: project.id })
      const wrongThread = yield* Effect.flip(
        client.SetThreadGoal({
          commandId: commandId(),
          threadId: coordinator.threadId,
          control: { action: 'set', objective: 'Verify the build' },
        }),
      )
      assert.strictEqual(wrongThread.message, 'Goals belong to task conversations.')
      yield* client.Send({ ...command, commandId: commandId(), body: '/goal' })
      const thread = yield* client.GetThread({ threadId: task.threadId })
      assert.isNull(thread.task.goal)
      assert.isNull(thread.session)
      assert.isTrue(thread.items.some((item) => item.kind === 'notice' && item.content.title === 'Set an objective with /goal.'))
      yield* client.AbandonTask({ commandId: commandId(), taskId: task.id })
      const abandoned = yield* Effect.flip(client.Send({ ...command, commandId: commandId(), body: '/goal Verify the build' }))
      assert.strictEqual(abandoned.message, 'Start a goal on an open task.')
    }).pipe(Effect.scoped),
  )

  for (const stop of ['pause', 'clear', 'interrupt', 'stop lead', 'stop task'] as const) {
    it.live(`ends a live automatic goal turn on ${stop}`, () => {
      const gate = holds()
      const marker = '[answers-after:5s]'
      let promptAsked: () => void = () => undefined
      const asked = new Promise<void>((resolve) => (promptAsked = resolve))
      return Effect.gen(function* () {
        const { client, grant, store } = yield* connected({ agents: fakeAgents({ holds: gate, promptAsked }) })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Stop verification' })
        const { threadId } = task
        const turns = store(
          Effect.flatMap(
            SqlClient.SqlClient,
            (sql) => sql<{ state: string }>`
            SELECT state FROM turn_deliveries WHERE thread_id = ${threadId} AND goal_round = 1 ORDER BY rowid`,
          ),
        )
        yield* client.SetThreadGoal({
          commandId: commandId(),
          threadId,
          control: { action: 'set', objective: `Verify production ${marker}` },
          lead: { agentId: 'codex' },
        })
        yield* until(turns, ([turn]) => turn?.state === 'delivered')
        yield* Effect.promise(() => asked)

        if (stop === 'pause' || stop === 'clear')
          yield* client.SetThreadGoal({ commandId: commandId(), threadId, control: { action: stop } })
        else if (stop === 'interrupt') yield* client.Interrupt({ commandId: commandId(), threadId })
        else if (stop === 'stop lead') yield* client.StopSession({ commandId: commandId(), threadId })
        else yield* client.StopTask({ commandId: commandId(), taskId: task.id })

        const finished = yield* until(turns, ([turn]) => turn?.state === 'interrupted')
        assert.deepStrictEqual(finished, [{ state: 'interrupted' }])
        const snapshot = yield* client.GetThread({ threadId, limit: 0 })
        if (stop === 'clear') assert.isNull(snapshot.task.goal)
        else assert.include(snapshot.task.goal, { status: 'paused', rounds: 1 })
      }).pipe(Effect.ensuring(Effect.sync(() => gate.open(marker))), Effect.scoped)
    })
  }

  // A goal is set from any client of the person's, a socket's too; kept as its sender's, it is told to its lead as the
  // person's only where it is, and its own turns are Althar's whoever set it, as they always were.
  for (const sender of [{ kind: 'window' }, { kind: 'paired_device', deviceId: 'phone' }, { kind: 'socket' }] as const) {
    const persons = sender.kind !== 'socket'
    it.live(`sets a goal from a ${sender.kind.replace('_', ' ')}, as ${persons ? 'the person’s' : 'none of the person’s word'}`, () => {
      const gate = holds()
      return Effect.gen(function* () {
        const { client, context, store } = yield* connected({ sender, agents: fakeAgents({ holds: gate }) })
        const { threadId } = yield* Effect.gen(function* () {
          const projects = yield* Projects
          const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
          return yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', {}),
            projectId: project.projectId,
            title: 'Check the release',
            draft: true,
            plain: true,
          })
        }).pipe(Effect.provideContext(context))
        const objective = 'Verify production [lead:slowly]'
        const set = client.SetThreadGoal({
          commandId: commandId(),
          threadId,
          control: { action: 'set', objective },
          lead: { agentId: 'codex', model: 'small', effort: 'low' },
        })
        const send = (body: string) => client.Send({ commandId: commandId(), threadId, body, disposition: 'after_current' })
        const accepted = yield* set
        assert.include(accepted, { status: 'active', objective })
        // Whose it is, as a client reads it: a socket's another connection's, the window's and a paired device's the person's.
        assert.strictEqual(accepted?.setBy, persons ? 'person' : 'anotherConnection')
        assert.deepStrictEqual(yield* set, accepted)
        const active = yield* client.SetThreadGoal({ commandId: commandId(), threadId, control: { action: 'resume' } })
        assert.strictEqual(active?.revision, accepted?.revision)
        yield* send('/goal')
        const thread = yield* until(client.GetThread({ threadId }), (snapshot) => snapshot.session?.turnRunning === true)
        assert.include(thread.session, { agentId: 'codex', model: 'small', effort: 'low' })
        assert.strictEqual(thread.task.goal?.setBy, accepted?.setBy)
        assert.isTrue(thread.items.some((item) => item.kind === 'notice' && item.content.title === 'Goal · active'))
        const [round] = yield* until(
          store(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) => sql<{ origin: string; prompt: string; setBy: string }>`
                SELECT d.origin, d.prompt, g.set_by FROM turn_deliveries d JOIN thread_goals g ON g.thread_id = d.thread_id
                WHERE d.thread_id = ${threadId} AND d.goal_round = 1 AND d.state = 'delivered'`,
            ),
          ),
          (rows) => rows.length > 0,
        )
        assert.strictEqual(round?.setBy, sender.kind)
        if (persons) assert.include(round?.prompt ?? '', `The person set an Althar goal. Objective: ${JSON.stringify(objective)}`)
        else {
          assert.include(round?.prompt ?? '', 'An Althar goal was set through the local socket')
          assert.notInclude(round?.prompt ?? '', 'The person set')
        }
        // Its turn is Althar's, as every goal's own is: the person's word comes with their message, never with a goal.
        assert.strictEqual(round?.origin, 'system')
        yield* send('/goal pause')
        assert.strictEqual((yield* client.GetThread({ threadId, limit: 0 })).task.goal?.status, 'paused')
      }).pipe(Effect.ensuring(Effect.sync(() => gate.open('[lead:slowly]'))), Effect.scoped)
    })
  }

  it.live('Try again refuses visibly when there is no failed turn or ended session', () =>
    Effect.gen(function* () {
      const { client, grant } = yield* connected()
      const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
      const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'A fresh task' })
      const failure = yield* Effect.flip(client.TryAgain({ commandId: commandId(), threadId: task.threadId }))
      assert.instanceOf(failure, ApiError)
      assert.strictEqual(failure.message, 'There is no failed turn or lost connection to try again.')
    }).pipe(Effect.scoped),
  )

  it.live('reads what a running command has printed so far, and what it printed once its turn was stopped', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Run the server' })
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.streams, disposition: 'after_current' })
        const running = yield* until(client.GetThread({ threadId: task.threadId }), (thread) =>
          thread.items.some((item) => item.kind === 'tool_call' && item.content.command === 'npm run dev'),
        )
        const run = running.items.find((item) => item.kind === 'tool_call' && item.content.command === 'npm run dev')
        // A window that opens now reads what it printed before it looked.
        const soFar = yield* until(client.ReadOutput({ threadId: task.threadId, itemId: run?.id ?? '' }), (read) =>
          read.text.includes('ready in 3 ms'),
        )
        assert.isTrue(soFar.text.startsWith('ready in 1 ms'))
        yield* client.Interrupt({ commandId: commandId(), threadId: task.threadId })
        const stopped = yield* until(client.GetThread({ threadId: task.threadId }), (thread) =>
          thread.items.some((item) => item.id === run?.id && item.kind === 'tool_call' && item.content.output !== null),
        )
        const ended = stopped.items.find((item) => item.id === run?.id)
        const lines = ended?.kind === 'tool_call' ? (ended.content.output?.lines ?? 0) : 0
        assert.isAtLeast(lines, 3)
        const kept = yield* client.ReadOutput({ threadId: task.threadId, itemId: run?.id ?? '' })
        assert.strictEqual(kept.text.split('\n').filter((line) => line !== '').length, lines)
      }),
    ),
  )

  it.live('streams a command’s output, then reads what it printed, the document the agent wrote and a table beside it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Hand it back' })
        const outputs = yield* Effect.forkChild(
          Stream.runCollect(
            Stream.take(
              Stream.filter(client.Watch({}), (event) => event._tag === 'Output' && event.threadId === task.threadId),
              // At most one every 50 ms: a command that ends sooner may stream once, and the rest is read from what was kept.
              1,
            ),
          ),
        )
        yield* Effect.sleep('50 millis')
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.handsBack, disposition: 'after_current' })
        const thread = yield* until(
          client.GetThread({ threadId: task.threadId }),
          (value) => idle(value) && value.items.some((item) => item.kind === 'agent_message' && item.content.text.includes('charges')),
        )
        const streamed = (yield* Fiber.join(outputs)) as ReadonlyArray<WatchEvent>
        assert.isTrue(streamed.every((event) => event._tag === 'Output' && event.text.startsWith(' ✓ charges/limit')))
        const tools = thread.items.flatMap((item) => (item.kind === 'tool_call' ? [item] : []))
        const ran = tools.find((item) => item.content.command === 'npm test')
        const printed = ' ✓ charges/limit (14)\n ✓ refunds/router (38)\n 52 passed\n'
        assert.deepStrictEqual(
          [ran?.content.exit, ran?.content.output],
          [0, { kept: true, lines: 3, bytes: Buffer.byteLength(printed), dropped: 0, error: null }],
        )
        assert.deepStrictEqual(yield* client.ReadOutput({ threadId: task.threadId, itemId: ran?.id ?? '' }), { text: printed, dropped: 0 })
        const lint = tools.find((item) => item.content.command === 'npm run lint')
        assert.deepStrictEqual([lint?.content.status, lint?.content.exit, lint?.content.output?.lines], ['failed', 1, 3])
        // The screenshot, by its digest and size; the document by its path.
        const shot = tools.find((item) => item.content.pictures.length > 0)
        assert.deepInclude(shot?.content.pictures[0], { mediaType: 'image/png', width: 480, height: 300, unkept: null })
        const wrote = tools.find((item) => item.content.files.some((file) => file.how === 'wrote'))
        const path = wrote?.content.files[0]?.path ?? ''
        assert.match(path, /[/\\]docs[/\\]notes\.md$/)
        const document = yield* client.ReadDocument({ threadId: task.threadId, path })
        assert.deepStrictEqual([document.lines, document.body.startsWith('# Notes')], [8, true])
        assert.deepStrictEqual((yield* client.ReadDocument({ threadId: task.threadId, path: 'docs/notes.md' })).body, document.body)
        // A table beside it reads a page at a time, and is counted; one that breaks says where, in the window's words.
        const folder = join(path, '..', '..')
        writeFileSync(join(folder, 'report.csv'), 'day,refunds\n2026-11-02,14\n2026-11-03,"9"\n')
        writeFileSync(join(folder, 'broken.csv'), 'day,refunds\n2026-11-02,"14\n')
        assert.deepStrictEqual(yield* client.ReadTable({ threadId: task.threadId, path: 'report.csv' }), {
          path: 'report.csv',
          bytes: 41,
          head: ['day', 'refunds'],
          rows: [
            ['2026-11-02', '14'],
            ['2026-11-03', '9'],
          ],
          next: null,
        })
        assert.deepStrictEqual(yield* client.CountTableRows({ threadId: task.threadId, path: join(folder, 'report.csv') }), { rows: 2 })
        const broken = yield* Effect.flip(client.CountTableRows({ threadId: task.threadId, path: 'broken.csv' }))
        assert.instanceOf(broken, ApiError)
        if (broken instanceof ApiError)
          assert.deepStrictEqual(
            [broken.message, broken.code],
            ['This file stops reading as a table at line 2.', { _tag: 'TableRefused', why: 'broken', line: 2 }],
          )
        assert.strictEqual(
          (yield* Effect.flip(client.ReadTable({ threadId: task.threadId, path: 'docs/notes.md' }))).message,
          'Only CSV and TSV files show as a table. Open the file in your editor.',
        )
        // What the message handed back: a file it points at, and a picture.
        const said = thread.items.findLast((item) => item.kind === 'agent_message')
        assert.deepStrictEqual(
          said?.kind === 'agent_message' ? [said.content.files.map((file) => file.how), said.content.pictures.length] : [],
          [['linked'], 1],
        )
        // Only markdown, only inside the worktree, and only what is there.
        const refused = (asked: string) =>
          Effect.map(Effect.flip(client.ReadDocument({ threadId: task.threadId, path: asked })), (error) => error.message)
        assert.strictEqual(yield* refused('report.csv'), 'Only markdown documents open here. Open the file in your editor.')
        assert.strictEqual(yield* refused('/etc/../etc/hosts.md'), "That document isn't there any more.")
        assert.strictEqual(yield* refused('docs/gone.md'), "That document isn't there any more.")
        assert.strictEqual(
          (yield* Effect.flip(client.ReadOutput({ threadId: task.threadId, itemId: shot?.id ?? '' }))).message,
          "That output isn't there any more.",
        )
        // The coordinator writes no documents.
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        assert.strictEqual(
          (yield* Effect.flip(client.ReadDocument({ threadId: coordinator.threadId, path: 'docs/notes.md' }))).reason,
          'NotFound',
        )
      }),
    ),
  )

  it.live('refuses a client of another major version before any call, saying which of the two to update', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { context } = yield* connected()
        for (const [version, words] of [
          [API_VERSION + 1, 'This workspace runs an older Althar than this one. Update Althar on the workspace, then connect again.'],
          [API_VERSION - 1, 'This workspace runs a newer Althar than this one. Update this one, then connect again.'],
        ] as const) {
          // Through the runtime's own middleware, as a window or a phone of that version meets it.
          const channel = new MessageChannel()
          yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
          yield* Effect.forkScoped(
            Layer.launch(
              connection(
                emitterPort(channel.port1, (data) => data),
                { kind: 'window' },
              ),
            ).pipe(Effect.provideContext(context)),
          )
          const protocol = yield* Layer.build(
            clientProtocol(
              emitterPort(channel.port2, (data) => data),
              version,
            ),
          )
          const other = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
          const refused = yield* Effect.flip(other.GetConnectionInfo({}))
          assert.instanceOf(refused, ApiError)
          assert.deepInclude(refused, { reason: 'ApiVersionMismatch', message: words, clientVersion: version, runtimeVersion: API_VERSION })
        }
      }),
    ),
  )

  it.live('opens a project by its grant, runs a task, and says what changes after a cursor', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const status = yield* client.Status({})
        assert.strictEqual(status.apiVersion, API_VERSION)
        // What the workspace has it says to every client, a window too, so one of a newer release makes none it lacks.
        assert.deepStrictEqual((yield* client.GetConnectionInfo({})).has, [...API_CALLS])
        assert.deepStrictEqual(
          status.agents.map((agent) => [agent.id, agent.signIn]),
          [
            ['claude-code', 'signed_in'],
            ['codex', 'signed_in'],
            ['opencode', 'signed_in'],
          ],
        )
        assert.deepStrictEqual(yield* client.Status({ recheck: true }), yield* client.Status({}))

        const opening = { commandId: commandId(), grant: yield* grant(repository()) }
        const project = yield* client.OpenProject(opening)
        assert.strictEqual(project.tasks, 0)
        // The same command again is a retry: the first one's result, and no second project.
        assert.deepStrictEqual(yield* client.OpenProject(opening), project)
        // What it does when an agent is out of usage: moves on, until the person says it asks them, or waits.
        assert.strictEqual(project.usageLimit, 'move')
        yield* client.SetUsageLimit({ commandId: commandId(), projectId: project.id, policy: 'ask' })
        assert.strictEqual((yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)?.usageLimit, 'ask')
        yield* client.SetUsageLimit({ commandId: commandId(), projectId: project.id, policy: 'wait' })
        assert.strictEqual((yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)?.usageLimit, 'wait')
        const creating = { commandId: commandId(), projectId: project.id, title: 'Say hello', description: 'Briefly.' }
        const task = yield* client.CreateTask(creating)
        assert.strictEqual((yield* client.CreateTask(creating)).id, task.id)
        assert.strictEqual(task.branch, 'althar/say-hello')
        const listed = yield* client.ListProjects()
        assert.deepStrictEqual(
          listed.projects.map((summary) => [summary.id, summary.tasks]),
          [[project.id, 1]],
        )
        // The workspace has the project; left, it reads what the loop did from then.
        const firstLook = yield* client.GetHome({})
        assert.deepStrictEqual([firstLook.looked, firstLook.projects.map((summary) => summary.id)], [null, [project.id]])
        yield* client.LeftHome({ commandId: commandId() })
        assert.isNotNull((yield* client.GetHome({})).looked)
        assert.strictEqual((yield* client.GetHome({ since: '2026-01-01T00:00:00.000Z' })).since, '2026-01-01T00:00:00.000Z')
        assert.deepStrictEqual(
          (yield* client.ListTasks({ projectId: project.id })).tasks.map((summary) => summary.title),
          ['Say hello'],
        )
        // A task made by hand shows in the coordinator's thread as its card, once however often it was asked for.
        assert.deepStrictEqual(
          (yield* client.GetCoordinator({ projectId: project.id })).items.map((item) =>
            item.kind === 'task' ? [item.content.slug, item.content.plan, item.content.lead, item.content.startedAt] : [],
          ),
          [['say-hello', null, null, null]],
        )

        // Watching from where the list left each log: what changed since, each change with its thread when it has one.
        const listedAt = listed.positions
        assert.isDefined(listedAt)
        const changed = yield* Effect.forkChild(
          Stream.runCollect(
            Stream.take(
              Stream.filter(
                client.WatchFrom({ positions: listedAt }),
                (event) => event._tag === 'Changed' && event.threadId === task.threadId,
              ),
              1,
            ),
          ),
        )
        const streamed = yield* Effect.forkChild(
          Stream.runCollect(
            Stream.take(
              Stream.filter(client.Watch({}), (event) => event._tag === 'Streaming'),
              1,
            ),
          ),
        )
        yield* Effect.sleep('50 millis')
        const starting = { commandId: commandId(), threadId: task.threadId, agentId: 'codex' }
        const sessionId = yield* client.StartSession(starting)
        // A retried start is the same start.
        assert.strictEqual(yield* client.StartSession(starting), sessionId)
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.hello, disposition: 'after_current' })
        const thread = yield* until(client.GetThread({ threadId: task.threadId }), (value) => texts(value).at(-1) === 'Hello')
        assert.isAbove(thread.cursor, listed.cursor)
        assert.strictEqual(thread.task.title, 'Say hello')
        assert.strictEqual(thread.session?.agentId, 'codex')
        assert.deepStrictEqual(thread.session?.models, ['small', 'large'])
        assert.deepStrictEqual(texts(thread).slice(-2), ['hello', 'Hello'])
        const [change] = (yield* Fiber.join(changed)) as ReadonlyArray<WatchEvent>
        assert.strictEqual(change?._tag === 'Changed' ? change.projectId : undefined, project.id)
        assert.isAbove(change?._tag === 'Changed' ? change.cursor : 0, listed.cursor)
        const [live] = (yield* Fiber.join(streamed)) as ReadonlyArray<WatchEvent>
        assert.strictEqual(live?._tag === 'Streaming' ? live.threadId : undefined, task.threadId)
        // It says where the thread places the item, which a window with a cleared view reads against the mark.
        assert.isAbove(live?._tag === 'Streaming' ? live.sequence : 0, 0)

        // A page of the newest, reaching back to the start of its round, what the person said; then the one before it, and one item by id.
        const newest = yield* client.GetThread({ threadId: task.threadId, limit: 1 })
        assert.deepStrictEqual(texts(newest), ['hello', 'Hello'])
        assert.isTrue(newest.earlier)
        const before = yield* client.GetThread({ threadId: task.threadId, before: newest.items[0]?.sequence ?? 0, limit: 1 })
        assert.isTrue(texts(before).every((text) => text?.startsWith('echo: You are working on a task') === true))
        assert.isFalse(before.earlier)
        // What the agent already has can't be taken back.
        assert.strictEqual(
          (yield* Effect.flip(client.TakeBack({ commandId: commandId(), itemId: newest.items[0]?.id ?? '' }))).message,
          'The agent already has that message.',
        )
        assert.isEmpty((yield* client.GetThread({ threadId: task.threadId, limit: 0 })).items)
        const reply = yield* client.GetThreadItem({ threadId: task.threadId, itemId: newest.items[1]?.id ?? '' })
        assert.deepStrictEqual(reply?.content, { text: 'Hello', pictures: [], files: [] })

        // A tool call keeps what the thread shows: the files it touched, not its raw input and output.
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.tool, disposition: 'after_current' })
        const tooled = yield* until(client.GetThread({ threadId: task.threadId }), (value) =>
          value.items.some((item) => item.kind === 'tool_call' && item.content.status === 'completed'),
        )
        const tool = tooled.items.find((item) => item.kind === 'tool_call')
        assert.deepStrictEqual(tool?.kind === 'tool_call' ? tool.content : undefined, {
          title: 'Write hello.txt',
          toolKind: 'edit',
          status: 'completed',
          command: null,
          locations: [{ path: 'hello.txt' }],
          declined: false,
          pictures: [],
          files: [],
          output: null,
          exit: null,
        })

        const choosing = { commandId: commandId(), threadId: task.threadId, model: 'large' }
        yield* client.SetModel(choosing)
        yield* client.SetModel(choosing)
        yield* until(client.GetThread({ threadId: task.threadId }), (view) => view.session?.model === 'large')
        yield* client.SetEffort({ commandId: commandId(), threadId: task.threadId, effort: 'high' })
        yield* until(client.GetThread({ threadId: task.threadId }), (view) => view.session?.effort === 'high')
        const offered = yield* client.GetModels({})
        assert.deepStrictEqual(
          offered.map((agent) => agent.agentId),
          ['claude-code', 'codex', 'opencode'],
        )
        yield* client.SetDefaultEffort({ commandId: commandId(), agentId: 'codex', model: 'large', effort: 'high' })
        const codex = (yield* client.GetModels({})).find((agent) => agent.agentId === 'codex')
        assert.deepStrictEqual(codex?.defaults, [{ model: 'large', effort: 'high' }])
        yield* client.SetModelBlocked({ commandId: commandId(), agentId: 'codex', model: 'large', blocked: true })
        assert.deepStrictEqual((yield* client.GetModels({})).find((agent) => agent.agentId === 'codex')?.blocked, ['large'])
        yield* client.SetModelBlocked({ commandId: commandId(), agentId: 'codex', model: 'large', blocked: false })
        assert.deepStrictEqual((yield* client.GetModels({})).find((agent) => agent.agentId === 'codex')?.blocked, [])

        // How full the agent's context is reaches a client as the agent says it, and its session says it after.
        const contexts = yield* Effect.forkChild(
          Stream.runCollect(
            Stream.take(
              Stream.filter(client.Watch({}), (event) => event._tag === 'Context'),
              1,
            ),
          ),
        )
        yield* Effect.sleep('50 millis')
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.updates, disposition: 'after_current' })
        const [usage] = (yield* Fiber.join(contexts)) as ReadonlyArray<WatchEvent>
        assert.deepStrictEqual(usage, { _tag: 'Context', threadId: task.threadId, used: 1200, size: 200_000 })
        const full = yield* until(client.GetThread({ threadId: task.threadId, limit: 0 }), (value) => value.session?.context != null)
        assert.deepStrictEqual(full.session?.context, { used: 1200, size: 200_000 })
        // The plan windows the agent reports with its usage reach the account's usage as the window watches, and each model's room.
        const watched = yield* Effect.forkChild(
          Stream.runCollect(
            Stream.take(
              Stream.filter(
                client.Watch({}),
                (event) => event._tag === 'PlanUsage' && event.usage.accounts.some((account) => account.windows.length > 0),
              ),
              1,
            ),
          ),
        )
        yield* Effect.sleep('50 millis')
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: scenarios.planUsage, disposition: 'after_current' })
        const [told] = (yield* Fiber.join(watched)) as ReadonlyArray<WatchEvent>
        assert.strictEqual(told?._tag, 'PlanUsage')
        const plan = yield* client.GetPlanUsage({})
        const windows = plan.accounts.find((account) => account.agentId === 'codex' && account.windows.length > 0)?.windows
        assert.deepStrictEqual(
          windows?.map((window) => [window.kind, window.usedPercent]),
          [
            ['five_hour', 82],
            ['weekly', 40],
          ],
        )
        // The account work on a Codex model would start on has 18% of its five hours left, as the pickers show it.
        const rooms = (yield* client.GetModelRooms({})).filter((room) => room.agentId === 'codex')
        assert.isAbove(rooms.length, 0)
        for (const room of rooms) assert.deepStrictEqual([room.kind, room.leftPercent, room.several], ['five_hour', 18, false])
        yield* client.Interrupt({ commandId: commandId(), threadId: task.threadId })
        yield* client.StopSession({ commandId: commandId(), threadId: task.threadId })
        assert.isNull((yield* client.GetThread({ threadId: task.threadId })).session)
      }),
    ),
  )

  it.live('says which agents more accounts can be added to: none whose sign-in every folder shares', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected({
          agents: agentsWith('codex', (definition) => ({ ...definition, home: { ...definition.home, accounts: 'one' } })),
        })
        const status = yield* client.Status({})
        assert.deepStrictEqual(
          status.agents.map((agent) => [agent.id, agent.addsAccounts]),
          [
            ['claude-code', true],
            ['codex', false],
            ['opencode', true],
          ],
        )
      }),
    ),
  )

  it.live('shares a cold agent status and version check across simultaneous windows', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let checks = 0
        let versions = 0
        const { client, context } = yield* connected({
          agents: agentsWith('codex', (definition) => {
            const check = definition.signIn.status
            if (check === undefined) throw new Error('The test agent needs a status command')
            return {
              ...definition,
              signIn: {
                ...definition.signIn,
                status: (node) => {
                  checks++
                  return check(node)
                },
              },
              version: (node) => {
                versions++
                return { command: node, args: ['--version'] }
              },
            }
          }),
        })
        const channel = new MessageChannel()
        yield* Effect.addFinalizer(() => Effect.sync(() => channel.port1.close()))
        yield* Effect.forkScoped(
          Layer.launch(
            connection(
              emitterPort(channel.port1, (data) => data),
              { kind: 'window' },
            ),
          ).pipe(Effect.provideContext(context)),
        )
        const protocol = yield* Layer.build(clientProtocol(emitterPort(channel.port2, (data) => data)))
        const otherWindow = yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
        const [first, second] = yield* Effect.all([client.Status({}), otherWindow.Status({})], { concurrency: 2 })
        assert.deepStrictEqual(first, second)
        assert.strictEqual(checks, 1)
        assert.strictEqual(versions, 1)
        yield* client.Status({ recheck: true })
        assert.strictEqual(checks, 2)
        assert.strictEqual(versions, 1)
      }),
    ),
  )

  it.live('retries a failed agent version probe and reuses the version once found', () =>
    Effect.scoped(
      Effect.gen(function* () {
        let probes = 0
        const { client } = yield* connected({
          agents: agentsWith('codex', (definition) => ({
            ...definition,
            version: (node) => ({
              command: node,
              args: ['-e', ++probes === 1 ? 'process.exit(1)' : 'console.log("1.2.3")'],
            }),
          })),
        })
        const version = client.Status({}).pipe(Effect.map(({ agents }) => agents.find(({ id }) => id === 'codex')?.version))
        assert.strictEqual(yield* version, null)
        assert.strictEqual(yield* version, '1.2.3')
        assert.strictEqual(yield* version, '1.2.3')
        assert.strictEqual(probes, 2)
      }),
    ),
  )

  it.live('keeps a failed account check to that account, shows the rest as they are, and reports it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, context } = yield* connected({
          agents: agentsWith('codex', (definition) => ({
            ...definition,
            signIn: {
              ...definition.signIn,
              status: () => {
                throw new Error('Codex’s status command is not there')
              },
            },
          })),
        })
        const heard = yield* reported(context)
        const status = yield* client.Status({ recheck: true })
        assert.deepStrictEqual(
          status.agents.map((agent) => [agent.id, agent.signIn, agent.accounts.map((account) => account.signIn), agent.problem]),
          [
            ['claude-code', 'signed_in', ['signed_in'], null],
            ['codex', 'unknown', ['unknown'], null],
            ['opencode', 'signed_in', ['signed_in'], null],
          ],
        )
        const [failure] = yield* until(
          Effect.sync(() => heard),
          (list) => list.length > 0,
        )
        assert.deepInclude(failure, {
          where: 'Status.account',
          agent: 'codex',
          name: 'Error',
          message: 'Codex’s status command is not there',
        })
        assert.include(failure?.stack ?? '', 'Codex’s status command is not there')
      }),
    ),
  )

  it.live('says an agent it couldn’t check on that agent alone, and the others as they are', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, context } = yield* connected({
          agents: agentsWith('opencode', (definition) =>
            Object.defineProperty({ ...definition }, 'cli', {
              get: () => {
                throw new TypeError('No command for OpenCode')
              },
            }),
          ),
        })
        const heard = yield* reported(context)
        const status = yield* client.Status({})
        const [claude, codex, opencode] = status.agents
        assert.deepStrictEqual([claude?.signIn, claude?.problem, codex?.signIn, codex?.problem], ['signed_in', null, 'signed_in', null])
        assert.deepInclude(opencode, { id: 'opencode', signIn: 'unknown', accounts: [], version: null, installed: true, download: null })
        assert.strictEqual(opencode?.problem, "Althar couldn't check Fake opencode. Its log has the details.")
        const [failure] = yield* until(
          Effect.sync(() => heard),
          (list) => list.some((each) => each.where === 'Status.agent'),
        )
        assert.deepInclude(failure, { where: 'Status.agent', agent: 'opencode', name: 'TypeError', message: 'No command for OpenCode' })
      }),
    ),
  )

  it.live('reports a call that failed for no reason of the person’s by the call’s name, and not one they can put right', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // Even what stands in for an agent it couldn't check fails: the call does, at its edge.
        const { client, context } = yield* connected({
          agents: agentsWith('codex', (definition) =>
            Object.defineProperty({ ...definition }, 'signIn', {
              get: () => {
                throw new RangeError('Codex has no sign-in')
              },
            }),
          ),
        })
        const heard = yield* reported(context)
        const error = yield* Effect.flip(client.Status({}))
        assert.deepStrictEqual([error.reason, error.message], ['Unknown', "Althar's runtime couldn't do that. Its log has the details."])
        const failures = yield* until(
          Effect.sync(() => heard),
          (list) => list.some((each) => each.where === 'Status'),
        )
        assert.deepInclude(
          failures.find((each) => each.where === 'Status'),
          { where: 'Status', agent: null, name: 'RangeError', message: 'Codex has no sign-in' },
        )
        // Something the person can put right is theirs to see, never reported.
        const before = heard.length
        assert.strictEqual((yield* Effect.flip(client.ReadOutput({ threadId: 'thr_none', itemId: 'itm_none' }))).reason, 'NotFound')
        yield* Effect.sleep('50 millis')
        assert.strictEqual(heard.length, before)
      }),
    ),
  )

  it.effect('hears a change as soon as it is written, not at the next poll', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        // What the watch hears changed, as it hears it.
        const heard = yield* Queue.unbounded<string>()
        yield* Effect.forkChild(
          Stream.runForEach(client.WatchFrom({ positions }), (event) =>
            event._tag === 'Changed' ? Queue.offer(heard, event.aggregateId) : Effect.void,
          ),
        )
        const hears = (id: string): Effect.Effect<void> =>
          Effect.flatMap(Queue.take(heard), (got) => (got === id ? Effect.void : hears(id)))
        // Once it hears the first, it is listening, and reads again only when woken.
        yield* hears((yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'First' })).id)
        // The test's clock stands still, so the feed's fallback read never comes: only the store's signal brings this.
        yield* hears((yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Quick' })).id)
      }),
    ),
  )

  it.live('hands a thread to another agent with what the person said, through the API', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Retry' })
        yield* client.SwitchAgent({ commandId: commandId(), threadId: task.threadId, agentId: 'codex', model: 'large' })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
        const switching = { commandId: commandId(), threadId: task.threadId, agentId: 'opencode', body: 'Take it from here' }
        yield* client.SwitchAgent(switching)
        // Sent again, it is the same switch: the message isn't said twice.
        yield* client.SwitchAgent(switching)
        const after = yield* until(
          client.GetThread({ threadId: task.threadId }),
          (thread) => idle(thread) && thread.session?.agentId === 'opencode',
        )
        assert.deepStrictEqual(
          after.items.filter((item) => item.kind === 'user_message').map((item) => item.content.text),
          ['Take it from here'],
        )
      }),
    ),
  )

  it.live(
    'takes a model and effort picked after the lead going out let the thread go, for the first turn of the one taking it over',
    () => {
      // The old session's close is held once the switch begins: it has let the thread go, and the new one has not taken it.
      let open: () => void = () => {}
      let closing: Promise<void> | undefined
      const beforeClose = () => closing ?? Promise.resolve()
      return Effect.scoped(
        Effect.gen(function* () {
          const { client, grant, store } = yield* connected({ agents: fakeAgents({}, [], { codex: { beforeClose } }) })
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
          const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Retry' })
          const first = yield* client.StartSession({
            commandId: commandId(),
            threadId: task.threadId,
            agentId: 'codex',
            model: 'large',
            effort: 'high',
          })
          yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
          closing = new Promise<void>((resolve) => {
            open = resolve
          })
          const switching = yield* Effect.forkChild(
            client.SwitchAgent({ commandId: commandId(), threadId: task.threadId, agentId: 'codex', model: 'large', effort: 'high' }),
          )
          // As the window reads the thread in the gap: not held, but taken over, leading as the incoming session will.
          const gap = yield* until(
            client.GetThread({ threadId: task.threadId }),
            (thread) => thread.session?.held === false && thread.session.handover === true,
          )
          assert.strictEqual(gap.session?.nextLead?.agentId, 'codex')
          // What the window sends then, as the picker names the agent; never a start, which would wait and then refuse.
          yield* client.SetModel({ commandId: commandId(), threadId: task.threadId, agentId: 'codex', model: 'small' })
          yield* client.SetEffort({ commandId: commandId(), threadId: task.threadId, agentId: 'codex', effort: 'low' })
          const picked = yield* client.GetThread({ threadId: task.threadId })
          assert.deepStrictEqual(picked.session?.nextLead, { agentId: 'codex', model: 'small', effort: 'low' })
          open()
          yield* Fiber.join(switching)
          const after = yield* until(
            client.GetThread({ threadId: task.threadId }),
            (thread) => idle(thread) && thread.session?.held === true && thread.session.id !== first && thread.session.model === 'small',
          )
          assert.strictEqual(after.session?.effort, 'low')
          assert.isUndefined(after.session?.handover)
          // Set on the new session before its first turn was asked of it: the last setting comes before its first delivery.
          const sessionId = after.session?.id ?? ''
          const [order] = yield* store(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) => sql<{ settled: number | null; firstTurn: number | null }>`
              SELECT
                (SELECT max(sequence) FROM record_events WHERE aggregate_type = 'provider_session' AND aggregate_id = ${sessionId}
                  AND type = 'provider_session.lead_choice_changed') AS settled,
                (SELECT min(e.sequence) FROM record_events e JOIN turn_deliveries t ON t.id = e.aggregate_id
                  WHERE e.aggregate_type = 'turn_delivery' AND t.provider_session_id = ${sessionId}) AS first_turn`,
            ),
          )
          assert.isNotNull(order?.settled)
          assert.isNotNull(order?.firstTurn)
          assert.isBelow(order?.settled ?? Infinity, order?.firstTurn ?? -Infinity)
        }).pipe(Effect.ensuring(Effect.sync(() => open()))),
      )
    },
  )

  it.live('says when the turn running started, which the wait for its first word is counted from, and when it ended', () => {
    // Its answer is held until the test has read the turn running.
    const coordinator = holds()
    return Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected({ agents: fakeAgents({ holds: coordinator }) })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { threadId } = yield* client.GetCoordinator({ projectId: project.id })
        const sent = Date.now()
        yield* client.Send({
          commandId: commandId(),
          threadId,
          body: 'Why is checkout slow? [answers-after:1s]',
          disposition: 'after_current',
        })
        const thinking = yield* until(
          client.GetCoordinator({ projectId: project.id }),
          (snapshot) => snapshot.session?.turnRunning === true,
        )
        const started = Date.parse(thinking.session?.turnStartedAt ?? '')
        assert.isAtLeast(started, sent)
        assert.isAtMost(started, Date.now())
        // Before its first turn ends, none has.
        assert.isNull(thinking.session?.turnEndedAt)
        coordinator.open('[answers-after:1s]')
        const answered = yield* until(
          client.GetCoordinator({ projectId: project.id }),
          (snapshot) => snapshot.session !== null && !snapshot.session.turnRunning,
        )
        assert.isNull(answered.session?.turnStartedAt)
        // Between turns, when the last ended: what was said before it has been answered.
        assert.isAtLeast(Date.parse(answered.session?.turnEndedAt ?? ''), started)
      }),
    )
  })

  it.live('asks the person, and takes their answer', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        // Asking about more than what can't be undone, as the person may: a deploy asks (ADR-097).
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, allowEverything: false })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Deploy' })
        yield* client.SwitchAgent({ commandId: commandId(), threadId: task.threadId, agentId: 'codex', model: 'large' })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
        yield* client.Send({
          commandId: commandId(),
          threadId: task.threadId,
          body: scenarios.commandChoices,
          disposition: 'after_current',
        })
        const waiting = yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.attention.length === 1)
        assert.deepStrictEqual(
          { title: waiting.attention[0]?.title, reason: waiting.attention[0]?.reason, command: waiting.attention[0]?.command },
          { title: 'Run make deploy', reason: 'Deploying or publishing always asks.', command: 'make deploy' },
        )
        yield* until(client.ListProjects(), (list) => list.projects[0]?.yours === 1)
        const answering = {
          commandId: commandId(),
          attentionId: waiting.attention[0]?.id ?? '',
          decision: 'reject' as const,
          reason: 'Not today',
        }
        yield* client.Answer(answering)
        // Answered twice by a retry, it is answered once.
        yield* client.Answer(answering)
        const after = yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.attention.length === 0)
        assert.strictEqual(after.attention.length, 0)
        // What the person turned down says so.
        const deploy = after.items.find((item) => item.kind === 'tool_call')
        assert.isTrue(deploy?.kind === 'tool_call' && deploy.content.declined)
        // ...and who did, and what they said.
        assert.deepInclude(deploy?.kind === 'tool_call' ? deploy.content : {}, { declinedBy: 'person', declinedWhy: 'Not today' })
      }),
    ),
  )

  it.live("reads a project's notes, and drops one as the person, for good", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, context } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const access = { role: 'coordinator' as const, projectId: project.id, threadId: 'none', sessionId: 'none', taskId: null }
        yield* callTool(access, 'keep_note', { note: 'Issue drafts need an approval card.' }).pipe(Effect.provideContext(context))
        const [note] = yield* client.GetProjectNotes({ projectId: project.id })
        assert.deepInclude(note, { body: 'Issue drafts need an approval card.', keptBy: 'coordinator' })
        yield* client.DropProjectNote({ commandId: commandId(), projectId: project.id, noteId: note?.id ?? '' })
        assert.deepStrictEqual(yield* client.GetProjectNotes({ projectId: project.id }), [])
        // The coordinator doesn't see it again.
        assert.strictEqual(yield* callTool(access, 'list_notes').pipe(Effect.provideContext(context)), 'The project has no notes yet.')
        // One that isn't there, or a project that isn't, says so.
        const missing = yield* Effect.flip(client.DropProjectNote({ commandId: commandId(), projectId: project.id, noteId: 'note_gone' }))
        assert.strictEqual(missing.reason, 'NotFound')
        const gone = yield* Effect.flip(client.GetProjectNotes({ projectId: 'proj_gone' }))
        assert.strictEqual(gone.reason, 'NotFound')
      }),
    ),
  )

  it.live("says a project's note in the person's words, as the coordinator then reads it, within a note's bounds", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, context } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const access = { role: 'coordinator' as const, projectId: project.id, threadId: 'none', sessionId: 'none', taskId: null }
        yield* callTool(access, 'keep_note', { note: 'Issue drafts need an approval card.' }).pipe(Effect.provideContext(context))
        const [note] = yield* client.GetProjectNotes({ projectId: project.id })
        const noteId = note?.id ?? ''
        yield* client.EditProjectNote({
          commandId: commandId(),
          projectId: project.id,
          noteId,
          body: '  Issue drafts need an approval card,\n on every tracker. ',
        })
        // Kept as one line, by whoever kept it first, and the coordinator reads the new words.
        assert.deepInclude((yield* client.GetProjectNotes({ projectId: project.id }))[0], {
          id: noteId,
          body: 'Issue drafts need an approval card, on every tracker.',
          keptBy: 'coordinator',
        })
        assert.include(yield* callTool(access, 'list_notes').pipe(Effect.provideContext(context)), 'on every tracker.')
        // Empty or too long, it says so and stays as it was.
        const empty = yield* Effect.flip(client.EditProjectNote({ commandId: commandId(), projectId: project.id, noteId, body: ' ' }))
        assert.strictEqual(empty.reason, 'NoteRefused')
        const long = yield* Effect.flip(
          client.EditProjectNote({ commandId: commandId(), projectId: project.id, noteId, body: 'x'.repeat(301) }),
        )
        assert.match(long.message, /at most 300 characters/)
        assert.strictEqual(
          (yield* client.GetProjectNotes({ projectId: project.id }))[0]?.body,
          'Issue drafts need an approval card, on every tracker.',
        )
        // A dropped one can't be changed.
        yield* client.DropProjectNote({ commandId: commandId(), projectId: project.id, noteId })
        const dropped = yield* Effect.flip(
          client.EditProjectNote({ commandId: commandId(), projectId: project.id, noteId, body: 'Again.' }),
        )
        assert.strictEqual(dropped.message, "That note isn't there any more.")
      }),
    ),
  )

  it.live('keeps an always answer as a rule, and a call the rules screen now covers is answered by it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, permissions: 'ask', allowEverything: false })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Look' })
        yield* client.SwitchAgent({ commandId: commandId(), threadId: task.threadId, agentId: 'codex', model: 'large' })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.items.length > 0)
        const run = (command: string) =>
          client.Send({ commandId: commandId(), threadId: task.threadId, body: `${scenarios.run}${command}`, disposition: 'after_current' })

        yield* run('git status')
        const waiting = yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.attention.length === 1)
        assert.deepStrictEqual(waiting.attention[0]?.always?.allow, ['exact', 'prefix'])
        yield* client.Answer({ commandId: commandId(), attentionId: waiting.attention[0]?.id ?? '', decision: 'allow', always: 'prefix' })
        const rules = yield* client.GetProjectRules({ projectId: project.id })
        assert.deepStrictEqual(rules.commands, [{ pattern: 'git status', decision: 'allow' }])
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => idle(thread) && thread.attention.length === 0)

        // Taken off on the rules screen, the next asks; put back there, the call waiting is answered by it.
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, commands: [] })
        yield* run('git status -s')
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.attention.length === 1)
        yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          commands: [{ pattern: 'git status -s', decision: 'allow', match: 'exact' }],
        })
        const after = yield* until(
          client.GetThread({ threadId: task.threadId }),
          (thread) =>
            idle(thread) && thread.attention.length === 0 && thread.items.filter((item) => item.kind === 'tool_call').length === 2,
        )
        const last = after.items.filter((item) => item.kind === 'tool_call').at(-1)
        assert.deepStrictEqual(last?.kind === 'tool_call' ? last.content.allowedBy : undefined, {
          pattern: 'git status -s',
          match: 'exact',
        })
        assert.deepStrictEqual((yield* client.GetProjectRules({ projectId: project.id })).alwaysAllow, [])
        // An always that wasn't offered says so in words.
        const refused = yield* Effect.flip(
          client.Answer({ commandId: commandId(), attentionId: 'att_missing', decision: 'allow', always: 'kind' }),
        )
        assert.strictEqual(refused.reason, 'NotFound')
      }),
    ),
  )

  it.live('reads a folder the person chose, and opens the repositories they kept in it, never a path outside what they chose', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
        for (const name of ['api', 'web']) {
          const made = repository()
          execFileSync('git', ['clone', '-q', '--', made, join(folder, name)])
        }
        const chosen = yield* grant(folder)
        const reading = yield* client.ReadFolder({ grant: chosen })
        assert.deepStrictEqual([reading.kind, reading.repositories.map((found) => found.name)], ['folder', ['api', 'web']])
        // A path the window names outside the folder the person chose isn't opened.
        const elsewhere = yield* Effect.flip(
          client.OpenProject({ commandId: commandId(), grant: chosen, repositories: [{ grant: chosen, path: repository() }] }),
        )
        assert.strictEqual(elsewhere.reason, 'NotFound')
        const project = yield* client.OpenProject({
          commandId: commandId(),
          grant: chosen,
          name: 'Meridian',
          repositories: [{ grant: chosen, path: join(folder, 'web') }],
        })
        assert.deepStrictEqual([project.name, project.repository, project.repositories], ['Meridian', folder, ['web']])
        assert.deepStrictEqual((yield* client.ReadFolder({ grant: chosen })).project, { id: project.id, name: 'Meridian' })
        // Made on purpose, under the window's id and in the ink it showed, from the same folder: a project of its own.
        const projectId = `proj_${'2'.repeat(32)}`
        const made = yield* client.OpenProject({
          commandId: commandId(),
          grant: chosen,
          name: 'Northwind',
          repositories: [{ grant: chosen, path: join(folder, 'api') }],
          projectId,
          ink: 'umber',
        })
        assert.deepStrictEqual([made.id, made.name, made.ink, made.repositories], [projectId, 'Northwind', 'umber', ['api']])
        const taken = yield* Effect.flip(client.OpenProject({ commandId: commandId(), grant: chosen, projectId }))
        assert.strictEqual(taken.reason, 'ProjectRefused')
      }),
    ),
  )

  it.live('says what went wrong, in words', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const plain = mkdtempSync(join(tmpdir(), 'althar-plain-'))
        const error = yield* Effect.flip(client.OpenProject({ commandId: commandId(), grant: yield* grant(plain) }))
        assert.instanceOf(error, ApiError)
        assert.deepStrictEqual([error.reason, error.message], ['NotARepository', `${plain} isn't a git repository. Choose another folder.`])
        // The window can't name a folder the person didn't choose.
        assert.strictEqual(
          (yield* Effect.flip(client.OpenProject({ commandId: commandId(), grant: 'grant_made_up' }))).message,
          "That folder isn't there any more.",
        )
        assert.strictEqual((yield* Effect.flip(client.GetThread({ threadId: 'thr_missing' }))).message, "That task isn't there any more.")
        assert.strictEqual(
          (yield* Effect.flip(client.StopSession({ commandId: commandId(), threadId: 'thr_missing' }))).message,
          'The task isn’t running.',
        )
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Nothing' })
        const refused = yield* Effect.flip(client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'missing' }))
        assert.deepStrictEqual(
          [refused.reason, refused.message],
          ['SessionFailed', `missing couldn't start. althar-no-such-agent isn't installed, or isn't on ${thisDevice()}'s PATH.`],
        )
        const thread = yield* client.GetThread({ threadId: task.threadId })
        assert.deepStrictEqual(thread.items.at(-1)?.content, {
          source: 'runtime',
          severity: 'error',
          title: "Fake missing couldn't start.",
          description: `althar-no-such-agent isn't installed, or isn't on ${thisDevice()}'s PATH.`,
        })
        assert.strictEqual(
          (yield* Effect.flip(client.GetThreadItem({ threadId: task.threadId, itemId: 'itm_missing' }))).reason,
          'NotFound',
        )
      }),
    ),
  )

  it.live('says a message is not sent while no agent is on its way to read it, and sends it again', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, context } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Unsent' })
        yield* client.Send({
          commandId: commandId(),
          threadId: task.threadId,
          body: 'my message not sending',
          disposition: 'after_current',
        })
        const message = (thread: ThreadSnapshot) =>
          thread.items.flatMap((item) => (item.kind === 'user_message' && item.content.text === 'my message not sending' ? [item] : []))[0]
        // Queued for a lead that hasn't started yet, it is on its way.
        assert.isUndefined(message(yield* client.GetThread({ threadId: task.threadId }))?.input?.unsent)
        // Refused before any session is recorded, as for a task abandoned meanwhile: unsent too, and its start can be tried
        // again, though no session ever was.
        const gone = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Abandoned meanwhile' })
        yield* client.Send({
          commandId: commandId(),
          threadId: gone.threadId,
          body: 'my message not sending',
          disposition: 'after_current',
        })
        yield* client.AbandonTask({ commandId: commandId(), taskId: gone.id })
        yield* Effect.flip(client.StartSession({ commandId: commandId(), threadId: gone.threadId, agentId: 'codex' }))
        const early = yield* client.GetThread({ threadId: gone.threadId, fresh: true })
        assert.isNull(early.session)
        assert.deepInclude(message(early)?.input, { state: 'queued', unsent: true })
        assert.isTrue(early.retryable)
        // Its lead couldn't start: nothing is on its way to read it.
        yield* Effect.flip(client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'missing' }))
        assert.deepInclude(message(yield* client.GetThread({ threadId: task.threadId, fresh: true }))?.input, {
          state: 'queued',
          unsent: true,
        })
        // Stuck so before starts that failed said what they were started on: its failed session says it all the same.
        const sql = Context.get(context, SqlClient.SqlClient)
        yield* sql`UPDATE thread_items SET content = json_remove(content, '$.startFailed') WHERE thread_id = ${task.threadId}`
        assert.deepInclude(message(yield* client.GetThread({ threadId: task.threadId, fresh: true }))?.input, {
          state: 'queued',
          unsent: true,
        })
        // Sent again, by a lead that starts: it reads it, and it isn't said to be unsent any more.
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        const read = yield* until(
          client.GetThread({ threadId: task.threadId, fresh: true }),
          (thread) => message(thread)?.input?.state === 'delivered',
        )
        assert.isUndefined(message(read)?.input?.unsent)
      }),
    ),
  )
})

describe('accounts, through the API', () => {
  it.live(
    'lists each agent’s accounts, adds one in a folder of its own or one a person chose, signs it in, and orders, renames and removes them',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, grant } = yield* connected()
          const codex = (yield* client.Status({})).agents.find((agent) => agent.id === 'codex')
          assert.deepStrictEqual(
            codex?.accounts.map((account) => [account.name, account.home, account.signIn, account.paidBy, account.outUntil]),
            [['main', null, 'signed_in', 'plan', null]],
          )
          const work = yield* client.AddAccount({ commandId: commandId(), agentId: 'codex', name: 'work' })
          assert.isNotNull(work.home)
          assert.strictEqual(work.adoptedFrom, null)
          const chosen = mkdtempSync(join(tmpdir(), 'althar-chosen-'))
          const client2 = yield* client.AddAccount({
            commandId: commandId(),
            agentId: 'codex',
            name: 'Client',
            grant: yield* grant(chosen),
          })
          assert.deepStrictEqual([client2.home, client2.adoptedFrom], [chosen, 'a folder you chose'])
          const signIn = yield* client.SignInAccount({ commandId: commandId(), accountId: work.id })
          assert.deepStrictEqual(signIn, { line: `FAKE_HOME='${work.home}' fake-login codex`, opened: true })
          assert.include(opened, signIn.line)
          yield* client.OrderAccounts({ commandId: commandId(), agentId: 'codex', accountIds: [client2.id] })
          yield* client.RenameAccount({ commandId: commandId(), accountId: work.id, name: 'Work plan' })
          yield* client.RemoveAccount({ commandId: commandId(), accountId: client2.id })
          assert.deepStrictEqual(
            (yield* client.Status({})).agents.find((agent) => agent.id === 'codex')?.accounts.map((account) => account.name),
            ['main', 'Work plan'],
          )
          assert.deepStrictEqual(yield* client.FindAccounts({ agentId: 'opencode' }), { found: [] })
          // A project's rule for accounts: rotation, off until turned on, and which accounts each agent may use there.
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
          assert.deepStrictEqual([project.rotateAccounts, project.onlyAccounts], [true, null])
          yield* client.SetProjectAccounts({ commandId: commandId(), projectId: project.id, rotate: true, only: { codex: [work.id] } })
          const listed = (yield* client.ListProjects()).projects.find((each) => each.id === project.id)
          assert.deepStrictEqual([listed?.rotateAccounts, listed?.onlyAccounts], [true, { codex: [work.id] }])
          yield* client.SetProjectAccounts({ commandId: commandId(), projectId: project.id, rotate: true, only: null })
          assert.isNull((yield* client.ListProjects()).projects.find((each) => each.id === project.id)?.onlyAccounts)
          // The usual folder's account is removed too; an agent left with none is signed out, as routing and the pickers read it.
          const opencode = (yield* client.Status({})).agents.find((agent) => agent.id === 'opencode')
          for (const account of opencode?.accounts ?? []) yield* client.RemoveAccount({ commandId: commandId(), accountId: account.id })
          const left = (yield* client.Status({ recheck: true })).agents.find((agent) => agent.id === 'opencode')
          assert.deepStrictEqual([left?.accounts.length, left?.signIn], [0, 'signed_out'])
          // Where nothing can open Terminal, the person is given the line to run.
          const { client: plain } = yield* connected({ noTerminal: true })
          const [main] = (yield* plain.Status({})).agents.find((agent) => agent.id === 'codex')?.accounts ?? []
          assert.deepStrictEqual(yield* plain.SignInAccount({ commandId: commandId(), accountId: main?.id ?? '' }), {
            line: 'fake-login codex',
            opened: false,
          })
        }),
      ),
  )

  it.live('signs the usual folder’s account out, which stays, and says the line to run where the agent didn’t', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        const codex = (yield* client.Status({})).agents.find((agent) => agent.id === 'codex')
        assert.isTrue(codex?.signsOut)
        const main = codex?.accounts[0]?.id ?? ''
        yield* client.SignOutAccount({ commandId: commandId(), accountId: main })
        assert.deepStrictEqual(
          (yield* client.Status({})).agents.find((agent) => agent.id === 'codex')?.accounts.map((account) => account.id),
          [main],
        )
        process.env.FAKE_SIGN_OUT_FAILS = '1'
        try {
          const failed = yield* Effect.flip(client.SignOutAccount({ commandId: commandId(), accountId: main }))
          assert.deepStrictEqual(
            [failed.reason, failed.message],
            ['SignOutFailed', "Couldn't sign this account out. Try again, or run fake-logout in Terminal."],
          )
        } finally {
          delete process.env.FAKE_SIGN_OUT_FAILS
        }
      }),
    ),
  )
})

it.live('opens Copilot CLI on the selected enterprise host and reports that host through the API', () =>
  Effect.scoped(
    Effect.gen(function* () {
      const cliAgents = Layer.effect(
        Agents,
        Effect.gen(function* () {
          const agents = yield* Agents
          const cli = yield* agents.get('copilot').pipe(Effect.orDie)
          return Agents.from([
            ...agents.list,
            { ...cli, definition: { ...cli.definition, signIn: { ...cli.definition.signIn, login: 'copilot login' } } },
          ])
        }),
      ).pipe(Layer.provide(fakeAgents()))
      const { client } = yield* connected({ agents: cliAgents })
      const [account] = (yield* client.Status({})).agents.find((agent) => agent.id === 'copilot')?.accounts ?? []
      assert.isDefined(account)
      const result = yield* client.SignInAccount({ commandId: commandId(), accountId: account!.id, host: 'https://Company.GHE.com/' })
      assert.deepStrictEqual(result, { line: "copilot login --host 'https://company.ghe.com'", opened: true })
      assert.include(opened, result.line)
      const [saved] = (yield* client.Status({})).agents.find((agent) => agent.id === 'copilot')?.accounts ?? []
      assert.strictEqual(saved?.signInHost, 'company.ghe.com')
      const count = opened.length
      const rejected = yield* Effect.flip(
        client.SignInAccount({
          commandId: commandId(),
          accountId: account!.id,
          host: 'https://user:password@company.ghe.com',
        }),
      )
      assert.strictEqual(rejected.reason, 'AccountRefused')
      assert.lengthOf(opened, count)
      // An account that isn't there is refused as it was without a host, opening nothing.
      const gone = yield* Effect.flip(client.SignInAccount({ commandId: commandId(), accountId: 'acc_gone', host: 'company.ghe.com' }))
      const plain = yield* Effect.flip(client.SignInAccount({ commandId: commandId(), accountId: 'acc_gone' }))
      assert.strictEqual(gone.reason, plain.reason)
      assert.strictEqual(gone.message, plain.message)
      assert.lengthOf(opened, count)
    }),
  ),
)

describe('a project’s vocabulary, through the API', () => {
  it.live('says the names its code uses that have parts, its files’ among them, and not plain words', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const repo = repository()
        mkdirSync(join(repo, 'src'))
        writeFileSync(
          join(repo, 'src', 'RefundLedger.ts'),
          'export class RefundLedger {\n  idempotency_key = MAX_RETRIES\n  useEffect() { return this.idempotency_key }\n}\nconst a-b = plain\n',
        )
        writeFileSync(join(repo, 'src', 'charges-api.ts'), 'export const settleCharge = () => handleCharge()\n')
        writeFileSync(join(repo, 'image.png'), Buffer.from([0, 1, 2, 3]))
        const run = (...args: Array<string>) =>
          execFileSync('git', args, {
            cwd: repo,
            env: {
              ...process.env,
              GIT_AUTHOR_NAME: 'T',
              GIT_AUTHOR_EMAIL: 't@a.test',
              GIT_COMMITTER_NAME: 'T',
              GIT_COMMITTER_EMAIL: 't@a.test',
            },
          })
        run('add', '.')
        run('commit', '-q', '-m', 'Ledger')
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repo) })
        const words = yield* client.GetVocabulary({ projectId: project.id })
        for (const word of [
          'RefundLedger',
          'RefundLedger.ts',
          'idempotency_key',
          'useEffect',
          'MAX_RETRIES',
          'settleCharge',
          'handleCharge',
          'charges-api',
          'charges-api.ts',
        ])
          assert.include(words, word)
        for (const word of ['README', 'plain', 'export', 'image.png', 'a-b']) assert.notInclude(words, word)
        // Used most, said first.
        assert.isBelow(words.indexOf('RefundLedger'), words.indexOf('settleCharge'))

        const missing = yield* Effect.flip(client.GetVocabulary({ projectId: 'proj_missing' }))
        assert.strictEqual(missing.reason, 'NotFound')
      }),
    ),
  )
})

describe('settings, through the API', () => {
  it.live('has Althar as co-author until the person turns it off, and keeps that', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        const line = 'Co-authored-by: Althar <337922799+AltharAi@users.noreply.github.com>'
        assert.deepStrictEqual((yield* client.GetSettings({})).coAuthor, { on: true, line })
        yield* client.SetCoAuthor({ commandId: commandId(), on: false })
        assert.deepStrictEqual((yield* client.GetSettings({})).coAuthor, { on: false, line })
        yield* client.SetCoAuthor({ commandId: commandId(), on: true })
        assert.isTrue((yield* client.GetSettings({})).coAuthor.on)
      }),
    ),
  )

  it.live('ships each task by its own route until the person makes one their default, and back', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        assert.isUndefined((yield* client.GetSettings({})).shipRoute)
        yield* client.SetShipRoute({ commandId: commandId(), route: { review: false, far: 'merge' } })
        assert.deepStrictEqual((yield* client.GetSettings({})).shipRoute, { review: false, far: 'merge' })
        yield* client.SetShipRoute({ commandId: commandId(), route: { review: true, far: 'ready' } })
        assert.deepStrictEqual((yield* client.GetSettings({})).shipRoute, { review: true, far: 'ready' })
        yield* client.SetShipRoute({ commandId: commandId(), route: null })
        assert.isUndefined((yield* client.GetSettings({})).shipRoute)
      }),
    ),
  )

  it.live('queues what is sent mid-turn unless the person sets it to steer', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        assert.strictEqual((yield* client.GetSettings({})).sendMidTurn, 'queue')
        yield* client.SetSendMidTurn({ commandId: commandId(), to: 'steer' })
        assert.strictEqual((yield* client.GetSettings({})).sendMidTurn, 'steer')
        yield* client.SetSendMidTurn({ commandId: commandId(), to: 'queue' })
        assert.strictEqual((yield* client.GetSettings({})).sendMidTurn, 'queue')
      }),
    ),
  )

  it.live('lets agents send telemetry only once the person turns it on, naming those here with no known way to turn it off', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const agents = Layer.effect(
          Agents,
          Effect.map(Agents, ({ list }) =>
            Agents.from(
              list.map((entry, at) => {
                const { strategy } = entry.definition
                const telemetry = { kind: 'no_known_way', how: 'nothing says' } as const
                return at > 0
                  ? entry
                  : { ...entry, definition: { ...entry.definition, name: 'Unstopped', strategy: { ...strategy, telemetry } } }
              }),
            ),
          ),
        ).pipe(Layer.provide(fakeAgents()))
        const { client } = yield* connected({ agents })
        const read = Effect.map(client.GetSettings({}), (settings) => settings.agentTelemetry)
        assert.deepStrictEqual(yield* read, { on: false, held: false, noKnownWay: ['Unstopped'] })
        // One the person connected is named as soon as it is saved: checking its compatibility starts it, passed or not.
        const connection = {
          id: 'acp-example',
          name: 'Example',
          command: 'althar-no-such-agent',
          args: [],
          mode: null,
          readerMode: null,
          modeOption: 'mode',
          modelOption: 'model',
          effortOption: null,
          held: {},
          registryId: null,
          registryVersion: null,
        }
        yield* client.SaveAcpConnection({ commandId: commandId(), connection })
        assert.deepStrictEqual((yield* read)?.noKnownWay, ['Unstopped', 'Example'])
        yield* client.SaveAcpConnection({ commandId: commandId(), connection: { ...connection, registryId: 'goose' } })
        assert.deepStrictEqual((yield* read)?.noKnownWay, ['Unstopped'])
        yield* client.SetAgentTelemetry({ commandId: commandId(), on: true })
        assert.isTrue((yield* read)?.on)
        yield* client.SetAgentTelemetry({ commandId: commandId(), on: false })
        assert.isFalse((yield* read)?.on)
      }),
    ),
  )

  it.live('posts the team’s reviews without asking only once the person turns it on, and takes review drafts’ commands', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        assert.isFalse((yield* client.GetSettings({})).postTeamReviews)
        yield* client.SetPostTeamReviews({ commandId: commandId(), on: true })
        assert.isTrue((yield* client.GetSettings({})).postTeamReviews)
        yield* client.SetPostTeamReviews({ commandId: commandId(), on: false })
        assert.isFalse((yield* client.GetSettings({})).postTeamReviews)
        // A draft that isn't there is said so, whichever the command.
        const draftId = `rdr_${'0'.repeat(32)}`
        for (const refused of [
          client.ChangeReviewDraft({
            commandId: commandId(),
            draftId,
            verdict: 'comment',
            summary: 'x',
            comments: [{ id: 'c1', kept: false }],
          }),
          client.ChangeReviewDraft({ commandId: commandId(), draftId }),
          client.PostReviewDraft({ commandId: commandId(), draftId }),
          client.DiscardReviewDraft({ commandId: commandId(), draftId }),
        ])
          assert.strictEqual((yield* Effect.flip(refused)).reason, 'NotFound')
      }),
    ),
  )

  it.live('says how many agents this Mac runs at once and why, takes the person’s number at once, and goes back to the default', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store } = yield* connected({ machine: { cores: 10, memory: 16 * 1024 ** 3 } })
        const machine = { count: 4, cores: 10, memory: 16 }
        assert.deepStrictEqual((yield* client.GetSettings({})).agentsAtOnce, { count: 4, own: null, machine })
        // The default isn't kept: only what the person sets.
        const kept = store(
          Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ value: string }>`SELECT value FROM settings WHERE key = 'agents_at_once'`),
        )
        assert.deepStrictEqual(yield* kept, [])
        yield* client.SetAgentsAtOnce({ commandId: commandId(), count: 2 })
        assert.deepStrictEqual((yield* client.GetSettings({})).agentsAtOnce, { count: 2, own: 2, machine })
        assert.deepStrictEqual(yield* kept, [{ value: '2' }])
        yield* client.SetAgentsAtOnce({ commandId: commandId(), count: 9 })
        assert.deepStrictEqual((yield* client.GetSettings({})).agentsAtOnce, { count: 9, own: 9, machine })
        yield* client.SetAgentsAtOnce({ commandId: commandId(), count: null })
        assert.deepStrictEqual((yield* client.GetSettings({})).agentsAtOnce, { count: 4, own: null, machine })
        assert.deepStrictEqual(yield* kept, [])
      }),
    ),
  )
})

describe('finished tasks’ folders, through the API', () => {
  it.live('keeps when they go, lists one with its size, removes it by hand, and brings it back as it opens in an editor', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const opens: Array<string> = []
        const { client, grant, store } = yield* connected({
          editors: {
            list: () => [{ id: 'zed', name: 'Zed' }],
            open: (_editor, folder) => Effect.sync(() => void opens.push(folder)).pipe(Effect.as(true)),
          },
        })
        assert.strictEqual((yield* client.GetSettings({})).folderWait, 'smart')
        yield* client.SetFolderWait({ commandId: commandId(), wait: 'never' })
        assert.strictEqual((yield* client.GetSettings({})).folderWait, 'never')
        // How long work goes on alone, and what new projects start with: today's until changed, and a change leaves the rest.
        const before = yield* client.GetSettings({})
        assert.deepStrictEqual(before.plansAndReviews, { countdown: 25, rounds: 3, roundsOut: 'settled' })
        assert.deepStrictEqual(before.newProjects, {
          usageLimit: 'move',
          rotateAccounts: true,
          accountStrategy: 'most_room',
          end: 'draft',
          pushCommits: true,
          postScreenshots: false,
          resolveConflicts: true,
          moveIssues: true,
          afterMergeReview: 'major',
        })
        yield* client.SetPlansAndReviews({ commandId: commandId(), countdown: 10, rounds: 2, roundsOut: 'ask' })
        yield* client.SetNewProjectDefaults({ commandId: commandId(), usageLimit: 'wait', rotateAccounts: true })
        const after = yield* client.GetSettings({})
        assert.deepStrictEqual(after.plansAndReviews, { countdown: 10, rounds: 2, roundsOut: 'ask' })
        assert.deepStrictEqual(after.newProjects, {
          usageLimit: 'wait',
          rotateAccounts: true,
          accountStrategy: 'most_room',
          end: 'draft',
          pushCommits: true,
          postScreenshots: false,
          resolveConflicts: true,
          moveIssues: true,
          afterMergeReview: 'major',
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Add a retry' })
        const worktree = (yield* client.GetThread({ threadId: task.threadId })).task.worktree ?? ''
        execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '--allow-empty', '-m', 'Retry'], {
          cwd: worktree,
        })
        yield* store(
          Effect.flatMap(
            SqlClient.SqlClient,
            (sql) =>
              sql`UPDATE tasks SET state = 'done', settled_at = ${new Date(Date.now() - 86_400_000).toISOString()} WHERE id = ${task.id}`,
          ),
        )
        const listed = yield* until(client.GetTaskFolders({}), (folders) => !folders.measuring && folders.folders.length === 1)
        assert.deepStrictEqual(
          listed.folders.map((folder) => [folder.taskId, folder.threadId, folder.title, folder.kind, folder.held]),
          [[task.id, task.threadId, 'Add a retry', 'merged', null]],
        )
        assert.isTrue((listed.folders[0]?.bytes ?? 0) > 0)
        assert.isNotNull(listed.disk)
        const removed = yield* client.RemoveTaskFolder({ commandId: commandId(), taskId: task.id, seen: null })
        assert.strictEqual(removed.failed, 0)
        assert.isFalse(existsSync(worktree))
        assert.strictEqual((yield* client.GetThread({ threadId: task.threadId })).task.folder, 'removed')
        assert.deepStrictEqual((yield* client.CleanUpFolders({ commandId: commandId() })).failed, 0)
        // Opened in an editor, it comes back first, and counts as opened.
        assert.isTrue(yield* client.OpenInEditor({ commandId: commandId(), taskId: task.id, editor: 'zed' }))
        assert.isTrue(existsSync(worktree))
        assert.strictEqual(opens.length, 1)
        const opened = yield* store(
          Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ openedAt: string | null }>`SELECT opened_at FROM tasks WHERE id = ${task.id}`),
        )
        assert.isNotNull(opened[0]?.openedAt)
        const items = (yield* client.GetThread({ threadId: task.threadId })).items
        assert.deepStrictEqual(
          items.flatMap((item) => (item.kind === 'notice' && item.content.role === 'folder' ? [item.content.title.split(' · ')[0]] : [])),
          ['You removed its folder', 'Folder back from its branch'],
        )
        // Opened today, it is held back.
        const again = yield* until(client.GetTaskFolders({}), (folders) => folders.folders.length === 1)
        assert.strictEqual(again.folders[0]?.held?.why, 'opened')
      }),
    ),
  )
})

describe('this computer’s load, through the API', () => {
  it.live('says how hard this computer works, read as it is, checked on the way', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        const load = yield* client.GetLoad({})
        assert.isAbove(load.memoryTotal, 0)
        assert.isAtMost(load.memoryUsed, load.memoryTotal)
        assert.lengthOf(load.history, 1)
        // Nothing of Althar's runs, so its part is none; or unknown, where processes can't be listed.
        if (load.shares !== null) assert.lengthOf(load.shares, 0)
      }),
    ),
  )
})

describe('project rules, through the API', () => {
  it.live('turns each repository-files setting on alone, and keeps the others off', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const one = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          repositoryFiles: { writeSkills: true, writeOpenSpec: false, pushProtected: false },
        })
        assert.deepStrictEqual(one.repositoryFiles, { writeSkills: true, writeOpenSpec: false, pushProtected: false })
        // An unrelated change leaves them as they are.
        const other = yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, moveIssues: false })
        assert.deepStrictEqual(other.repositoryFiles, { writeSkills: true, writeOpenSpec: false, pushProtected: false })
        assert.deepStrictEqual((yield* client.GetProjectRules({ projectId: project.id })).repositoryFiles, other.repositoryFiles)
      }),
    ),
  )

  it.live('suggests the review bots that spoke on its tasks’ pull requests, and trusts one from a task, the person’s', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, store } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Add a retry' })
        // As listening records each review or triage bot the first time it speaks on a pull request (code-hosts § Review and triage bots): the latest first.
        const spoke = (n: number, login: string, name: string) =>
          store(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) =>
                sql`INSERT INTO observations ${sql.insert({
                  id: `obs_${String(n).padStart(32, '0')}`,
                  projectId: project.id,
                  subjectType: 'external_link',
                  subjectId: `link_${n}`,
                  kind: 'bot_spoke',
                  payload: JSON.stringify({ id: `bot:${login}`, login, name }),
                  source: 'github',
                  observedAt: `2026-11-0${n}T10:00:00.000Z`,
                })}`,
            ),
          )
        yield* spoke(1, 'claude[bot]', 'Claude')
        yield* spoke(2, 'coderabbitai[bot]', 'CodeRabbit')
        yield* spoke(3, 'claude[bot]', 'Claude')
        const before = yield* client.GetProjectRules({ projectId: project.id })
        assert.deepStrictEqual(before.trustedBots, [])
        assert.deepStrictEqual(before.suggestedBots, [
          { login: 'claude[bot]', name: 'Claude' },
          { login: 'coderabbitai[bot]', name: 'CodeRabbit' },
        ])
        // Trusted from the thread where it spoke, by any case, once: it is no longer suggested.
        yield* client.TrustBot({ commandId: commandId(), taskId: task.id, login: 'CodeRabbitAI[bot]' })
        yield* client.TrustBot({ commandId: commandId(), taskId: task.id, login: 'coderabbitai[bot]' })
        const after = yield* client.GetProjectRules({ projectId: project.id })
        assert.deepStrictEqual(after.trustedBots, [{ login: 'coderabbitai[bot]', name: 'CodeRabbit' }])
        assert.deepStrictEqual(after.suggestedBots, [{ login: 'claude[bot]', name: 'Claude' }])
        assert.strictEqual(after.revision, before.revision + 1)
        // Untrusted from the settings, it is suggested again.
        const untrusted = yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, trustedBots: [] })
        assert.deepStrictEqual(
          untrusted.suggestedBots.map((bot) => bot.login),
          ['claude[bot]', 'coderabbitai[bot]'],
        )
      }),
    ),
  )

  it.live('reads a project’s rules, and changes them in part as the person', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const { conventions, ...rules } = yield* client.GetProjectRules({ projectId: project.id })
        assert.deepStrictEqual(rules, {
          projectId: project.id,
          revision: 1,
          permissions: 'rules',
          allowEverything: true,
          alwaysAsk: ['default-branch', 'force-push', 'many-branches', 'delete-branch', 'deploy', 'outside', 'speak'],
          never: [],
          alwaysAllow: [],
          commands: [],
          end: null,
          worksIn: 'worktree',
          resolveConflicts: true,
          pushCommits: true,
          postScreenshots: false,
          trustedBots: [],
          suggestedBots: [],
          leadsReachWeb: true,
          usageLimit: 'move',
          rotateAccounts: true,
          accountStrategy: 'most_room',
          onlyAccounts: null,
          branchPattern: null,
          titlePattern: null,
          moveIssues: true,
          // Its pull request is linked on the issue it came from, until the person says.
          linkIssues: true,
          // A small change's review after it merges brings back only blocking and major findings, until the person says.
          afterMergeReview: 'major',
          // Skill and OpenSpec files stay out of the repositories, and off the remote, until the person says.
          repositoryFiles: { writeSkills: false, writeOpenSpec: false, pushProtected: false },
          // A repository with no packages, on no host: only what every lead runs outside its sandbox, plus the dev servers and
          // test runners ADR-097 lets leave it by hand as the project’s run command does.
          sandbox: {
            commands: [...ALWAYS],
            hosts: [],
            edits: { commands: { added: [], removed: [] }, hosts: { added: [], removed: [] } },
          },
          // Nothing asked or was refused yet.
          tally: [],
        })
        // A repository that says nothing of its pull requests: Althar's own names, and no template.
        assert.deepStrictEqual(
          conventions.map(({ branch, title, template }) => ({ branch, title, template })),
          [{ branch: null, title: null, template: null }],
        )
        const changed = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          alwaysAsk: ['default-branch', 'deploy'],
          never: ['force-push'],
          commands: [{ pattern: 'terraform *', decision: 'ask' }],
          end: 'ready',
          resolveConflicts: false,
          leadsReachWeb: false,
          usageLimit: 'wait',
          rotateAccounts: true,
          onlyAccounts: { codex: ['acc_x'] },
        })
        assert.deepStrictEqual(
          [
            changed.alwaysAsk,
            changed.never,
            changed.commands,
            changed.end,
            changed.resolveConflicts,
            changed.leadsReachWeb,
            changed.usageLimit,
            changed.rotateAccounts,
            changed.onlyAccounts,
          ],
          [
            ['default-branch', 'deploy'],
            ['force-push'],
            [{ pattern: 'terraform *', decision: 'ask' }],
            'ready',
            false,
            false,
            'wait',
            true,
            { codex: ['acc_x'] },
          ],
        )
        // What leads' sandboxes let through, changed in part: a list given is kept whole, tidied, and the other stays.
        const reached = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          // Never a wildcard: the rules couldn't check each host under it.
          sandbox: { hosts: { added: ['https://Registry.Acme.dev/npm', 'not a host', '*.acme.dev'], removed: [] } },
        })
        assert.deepStrictEqual(reached.sandbox.hosts, ['registry.acme.dev'])
        const trimmed = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          sandbox: { commands: { added: ['bunx  playwright *'], removed: ['env -i'] } },
        })
        assert.deepStrictEqual(
          [trimmed.sandbox.commands, trimmed.sandbox.hosts],
          [ALWAYS.filter((command) => command !== 'env -i'), ['registry.acme.dev']],
        )
        // Back to deciding the ending by the host, and every account; the rest stays.
        const back = yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, end: null, onlyAccounts: null })
        assert.deepStrictEqual(
          [back.end, back.onlyAccounts, back.rotateAccounts, back.never, back.resolveConflicts],
          [null, null, true, ['force-push'], false],
        )
        assert.deepStrictEqual(yield* client.GetProjectRules({ projectId: project.id }), back)
        // Allow everything is a switch over the mode (ADR-043): the mode is kept under it, and holds again once it is off.
        const allowing = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          permissions: 'coordinator',
          allowEverything: true,
        })
        assert.deepStrictEqual([allowing.permissions, allowing.allowEverything], ['coordinator', true])
        const off = yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, allowEverything: false })
        assert.deepStrictEqual([off.permissions, off.allowEverything], ['coordinator', false])
        const missing = yield* Effect.flip(client.GetProjectRules({ projectId: 'proj_missing' }))
        assert.strictEqual(missing.reason, 'NotFound')
        const noTask = yield* Effect.flip(
          client.SetTaskAllowEverything({ commandId: commandId(), taskId: 'task_missing', allowEverything: true }),
        )
        assert.strictEqual(noTask.reason, 'NotFound')
      }),
    ),
  )

  it.live('refuses a list changed against rules that moved on since, and an allow over what comes first', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const seen = yield* client.GetProjectRules({ projectId: project.id })
        const changed = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          commands: [{ pattern: 'bun test', decision: 'never' }],
          expectedRevision: seen.revision,
        })
        assert.strictEqual(changed.revision, seen.revision + 1)
        // The same list again, as read before that change: refused, and what changed is kept.
        const stale = yield* Effect.flip(
          client.SetProjectRules({ commandId: commandId(), projectId: project.id, commands: [], expectedRevision: seen.revision }),
        )
        assert.strictEqual(stale.reason, 'RulesChanged')
        const allowed = yield* Effect.flip(
          client.SetProjectRules({
            commandId: commandId(),
            projectId: project.id,
            commands: [{ pattern: 'bun test', decision: 'allow' }],
            expectedRevision: changed.revision,
          }),
        )
        assert.deepStrictEqual(
          [allowed.reason, allowed.message],
          ['RuleOnAnotherList', 'Commands starting “bun test” are on “Never”. Take them off “Never” first.'],
        )
        assert.deepStrictEqual((yield* client.GetProjectRules({ projectId: project.id })).commands, [
          { pattern: 'bun test', decision: 'never' },
        ])
      }),
    ),
  )

  it.live('names branches and titles by the person’s patterns, over the repository’s, and goes back to the repository’s', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const set = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          branchPattern: 'feature/{key}-{slug}',
          titlePattern: '{key}: {title}',
        })
        assert.deepStrictEqual([set.branchPattern, set.titlePattern], ['feature/{key}-{slug}', '{key}: {title}'])
        // A task with no issue leaves the key out, with what held it.
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Say hello' })
        assert.strictEqual(task.branch, 'feature/say-hello')
        // Taken back, or emptied: the repository's again, here Althar's own.
        const back = yield* client.SetProjectRules({
          commandId: commandId(),
          projectId: project.id,
          branchPattern: null,
          titlePattern: ' ',
        })
        assert.deepStrictEqual([back.branchPattern, back.titlePattern], [null, null])
        const next = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Say goodbye' })
        assert.strictEqual(next.branch, 'althar/say-goodbye')
      }),
    ),
  )
})

/** A folder holding a repository for each name, each with one commit, and each remote given as `name=url`. */
const folderWith = (repositories: Readonly<Record<string, ReadonlyArray<string>>>) => {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
  for (const [name, remotes] of Object.entries(repositories)) {
    const path = join(folder, name)
    mkdirSync(path)
    const git = (...args: Array<string>) => execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: path })
    git('init', '-q', '-b', 'main')
    writeFileSync(join(path, 'README.md'), `# ${name}\n`)
    git('add', '.')
    git('commit', '-q', '-m', 'Start')
    for (const remote of remotes) git('remote', 'add', ...remote.split('='))
  }
  return folder
}

/** Every file under a folder, with what it holds, and what git says of each repository in it: how the person left it. */
const asLeft = (folder: string) =>
  readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name))
    .toSorted((a, b) => a.localeCompare(b))
    .map((path) => `${path}:${readFileSync(path).toString('hex')}`)
    .join('\n')

describe('editors, through the API', () => {
  it('tells a file in a task’s folder from one out of it, as Windows writes paths too', () => {
    assert.isTrue(isInside('/w/api', '/w/api/src/a.ts'))
    assert.isTrue(isInside('C:\\w\\api', 'C:\\w\\api\\src\\a.ts', win32))
    assert.isTrue(isInside('C:\\w\\api', 'C:\\w\\api\\..notes', win32))
    for (const out of ['C:\\w\\api', 'C:\\w\\api-2\\a.ts', 'C:\\w\\a.ts', 'D:\\w\\api\\a.ts'])
      assert.isFalse(isInside('C:\\w\\api', out, win32))
  })

  it.live('lists the editors here, and opens one on a task’s folder at its file, never a path outside it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const opens: Array<[string, string, string | null, number | null]> = []
        const { client, grant } = yield* connected({
          editors: {
            list: () => [{ id: 'zed', name: 'Zed' }],
            open: (editor, folder, file, line) => Effect.sync(() => void opens.push([editor, folder, file, line])).pipe(Effect.as(true)),
          },
        })
        assert.deepStrictEqual(yield* client.ListEditors({}), [{ id: 'zed', name: 'Zed' }])
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Edit' })
        const worktree = realpathSync((yield* client.GetThread({ threadId: task.threadId })).task.worktree ?? '')
        assert.isTrue(yield* client.OpenInEditor({ commandId: commandId(), taskId: task.id, editor: 'zed', path: 'src/a.ts', line: 12 }))
        assert.isTrue(yield* client.OpenInEditor({ commandId: commandId(), taskId: task.id, editor: 'zed' }))
        assert.isFalse(yield* client.OpenInEditor({ commandId: commandId(), taskId: task.id, editor: 'zed', path: '../../etc/passwd' }))
        // Where it opens, for a window on another computer to open in its own editor: the same folder and file, never outside.
        assert.deepStrictEqual(yield* client.PlaceInTask({ taskId: task.id, path: 'src/a.ts' }), {
          folder: worktree,
          file: join(worktree, 'src/a.ts'),
        })
        assert.deepStrictEqual(yield* client.PlaceInTask({ taskId: task.id }), { folder: worktree, file: null })
        assert.isNull(yield* client.PlaceInTask({ taskId: task.id, path: '../../etc/passwd' }))
        // Nor out by a link inside it.
        symlinkSync(tmpdir(), join(worktree, 'out'))
        assert.isFalse(yield* client.OpenInEditor({ commandId: commandId(), taskId: task.id, editor: 'zed', path: 'out/anything.txt' }))
        // Nor by a link to a folder that isn't there yet.
        symlinkSync(join(tmpdir(), `althar-nowhere-${Date.now()}`), join(worktree, 'gone'))
        assert.isFalse(yield* client.OpenInEditor({ commandId: commandId(), taskId: task.id, editor: 'zed', path: 'gone/new.ts' }))
        assert.deepStrictEqual(opens, [
          ['zed', worktree, join(worktree, 'src/a.ts'), 12],
          ['zed', worktree, null, null],
        ])
      }),
    ),
  )

  it.live('finds, reads and opens the code an agent names: a task’s in its worktree, the coordinator’s on the default branch', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const opens: Array<[string, string, string | null, number | null]> = []
        const { client, grant } = yield* connected({
          editors: {
            list: () => [{ id: 'zed', name: 'Zed' }],
            open: (editor, folder, file, line) => Effect.sync(() => void opens.push([editor, folder, file, line])).pipe(Effect.as(true)),
          },
        })
        const folder = realpathSync(repository())
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Retry later' })
        const worktree = realpathSync((yield* client.GetThread({ threadId: task.threadId })).task.worktree ?? '')
        mkdirSync(join(worktree, 'src'))
        writeFileSync(join(worktree, 'src', 'retry.ts'), 'export function retryLater() {\n  return 1\n}\n')

        // The lead's names, in its worktree as it is: what it hasn't committed, and a name in code it declared there.
        const named = yield* client.FindCode({
          threadId: task.threadId,
          messages: [{ names: ['src/retry.ts:2', 'retry.ts', 'README.md', 'retryLater', 'npm test'] }],
        })
        assert.deepStrictEqual(
          [named.place.kind, named.place.repositories.length, named.place.repositories[0]?.branch.startsWith('althar/')],
          ['task', 1, true],
        )
        assert.deepStrictEqual(
          named.messages[0]?.found.map((found) => (found.kind === 'file' ? [found.path, found.line, found.changed] : [found.kind])),
          [
            ['src/retry.ts', 2, { add: 3, del: 0 }],
            ['src/retry.ts', undefined, { add: 3, del: 0 }],
            ['README.md', undefined, null],
            ['src/retry.ts', 1, { add: 3, del: 0 }],
          ],
        )
        assert.deepInclude(yield* client.ReadCode({ threadId: task.threadId, path: 'src/retry.ts' }), { from: 1, total: 3, cut: false })
        // A picture a markdown file names beside it: the task's own, by its name, and never one out of its folder.
        mkdirSync(join(worktree, 'docs'))
        writeFileSync(join(worktree, 'docs', 'flow.png'), Buffer.from([0x89, 0x50, 0x4e, 0x47]))
        writeFileSync(join(worktree, 'docs', 'notes.txt'), 'not a picture')
        symlinkSync(join(tmpdir(), 'elsewhere.png'), join(worktree, 'docs', 'link.png'))
        assert.deepStrictEqual((yield* client.ReadCode({ threadId: task.threadId, path: 'docs/flow.png', image: true })).image, {
          type: 'image/png',
          data: Buffer.from([0x89, 0x50, 0x4e, 0x47]).toString('base64'),
        })
        for (const path of ['docs/notes.txt', 'docs/link.png', 'docs/none.png', '../flow.png'])
          assert.strictEqual(
            (yield* Effect.flip(client.ReadCode({ threadId: task.threadId, path, image: true }))).message,
            "That file isn't there any more.",
          )
        assert.strictEqual(
          (yield* Effect.flip(client.ReadCode({ threadId: task.threadId, path: '../outside.ts' }))).message,
          "That file isn't there any more.",
        )
        assert.isTrue(
          yield* client.OpenCode({ commandId: commandId(), threadId: task.threadId, editor: 'zed', path: 'src/retry.ts', line: 2 }),
        )
        // A file that isn't there opens its folder alone; one out of it, nothing.
        assert.isTrue(
          yield* client.OpenCode({ commandId: commandId(), threadId: task.threadId, editor: 'zed', path: 'src/gone.ts', line: 4 }),
        )
        assert.isFalse(yield* client.OpenCode({ commandId: commandId(), threadId: task.threadId, editor: 'zed', path: '../x.ts' }))
        // Where each opens, for a window on another computer: the file in its folder, the folder alone, or nothing.
        assert.deepStrictEqual(yield* client.PlaceOfCode({ threadId: task.threadId, path: 'src/retry.ts' }), {
          folder: worktree,
          file: join(worktree, 'src', 'retry.ts'),
        })
        assert.deepStrictEqual(yield* client.PlaceOfCode({ threadId: task.threadId, path: 'src/gone.ts' }), {
          folder: worktree,
          file: null,
        })
        assert.isNull(yield* client.PlaceOfCode({ threadId: task.threadId, path: '../x.ts' }))
        // A file a turn hands back is named by its whole path: the same place, and never one out of the folder.
        assert.deepStrictEqual(yield* client.PlaceOfCode({ threadId: task.threadId, path: join(worktree, 'src', 'retry.ts') }), {
          folder: worktree,
          file: join(worktree, 'src', 'retry.ts'),
        })
        for (const path of [join(folder, 'README.md'), `${worktree}/../x.ts`, `${worktree}-other/x.ts`])
          assert.isNull(yield* client.PlaceOfCode({ threadId: task.threadId, path }))

        // The coordinator's, on the default branch: what the task wrote isn't there, and opens in the person's own checkout.
        const { threadId } = yield* client.GetCoordinator({ projectId: project.id })
        const said = yield* client.FindCode({ threadId, messages: [{ names: ['README.md:1', 'src/retry.ts'] }] })
        assert.deepStrictEqual([said.place.kind, said.place.repositories[0]?.branch], ['default', 'main'])
        assert.deepStrictEqual(
          said.messages[0]?.found.map((found) => [found.kind, found.name]),
          [
            ['file', 'README.md:1'],
            ['missing', 'src/retry.ts'],
          ],
        )
        assert.deepInclude(yield* client.ReadCode({ threadId, path: 'README.md' }), { text: '# Meridian\n', total: 1 })
        assert.isTrue(yield* client.OpenCode({ commandId: commandId(), threadId, editor: 'zed', path: 'README.md', line: 1 }))
        assert.deepStrictEqual(opens, [
          ['zed', worktree, join(worktree, 'src/retry.ts'), 2],
          ['zed', worktree, null, null],
          ['zed', folder, join(folder, 'README.md'), 1],
        ])
      }),
    ),
  )
})

describe('a project’s menu, through the API', () => {
  it.live('renames a project, draws it in another ink, and adds, leaves out and changes its repositories', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const folder = folderWith({ 'meridian-api': [], 'meridian-web': [] })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })
        const named = (yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)

        // Renamed, it keeps its slug, and so its worktrees' folders, and its ink.
        yield* client.RenameProject({ commandId: commandId(), projectId: project.id, name: '  Refunds v2 ' })
        const renamed = (yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)
        assert.deepStrictEqual([renamed?.name, renamed?.slug, renamed?.ink], ['Refunds v2', named?.slug, named?.ink])
        assert.strictEqual(
          (yield* Effect.flip(client.RenameProject({ commandId: commandId(), projectId: project.id, name: ' ' }))).message,
          'Give the project a name.',
        )

        // Its mark is drawn in the ink the person picks, which stays; the drawing, from its id, is the same.
        const other = named?.ink === 'rose' ? 'umber' : 'rose'
        const { positions } = yield* client.ListProjects()
        assert.isDefined(positions)
        yield* client.SetProjectInk({ commandId: commandId(), projectId: project.id, ink: other })
        const inked = (yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)
        assert.deepStrictEqual([inked?.ink, inked?.name], [other, 'Refunds v2'])
        // Every window that lists the project hears it changed, on its own log, which the list holds a place in, and reads it again.
        const heard = yield* Stream.runCollect(
          Stream.take(
            Stream.filter(client.WatchFrom({ positions }), (event) => event._tag === 'Changed' && event.aggregateType === 'project'),
            1,
          ),
        )
        assert.deepStrictEqual(
          heard.map((event) => (event._tag === 'Changed' ? [event.log, event.aggregateId, event.projectId] : [])),
          [[project.id, project.id, project.id]],
        )
        assert.strictEqual(
          (yield* Effect.flip(client.SetProjectInk({ commandId: commandId(), projectId: 'project_gone', ink: 'teal' }))).message,
          "That project isn't there any more.",
        )

        // Each repository has a role, suggested by its name, which the person can change.
        const read = yield* client.GetRepositories({ projectId: project.id })
        assert.deepStrictEqual(
          read.map((repository) => [repository.name, repository.role, repository.branch, repository.fork, repository.tasks]),
          [
            ['meridian-api', 'service', 'main', null, 0],
            ['meridian-web', 'frontend', 'main', null, 0],
          ],
        )
        const [api, web] = read
        yield* client.SetRepository({ commandId: commandId(), projectId: project.id, repositoryId: api?.id ?? '', role: 'library' })
        assert.strictEqual((yield* client.GetRepositories({ projectId: project.id }))[0]?.role, 'library')
        // Only a fork has somewhere else for its pull requests to go.
        assert.strictEqual(
          (yield* Effect.flip(
            client.SetRepository({ commandId: commandId(), projectId: project.id, repositoryId: api?.id ?? '', changeTarget: 'upstream' }),
          )).reason,
          'ProjectRefused',
        )

        // A task made with a repository keeps it when it is left out; new tasks can't name it.
        const task = yield* client.CreateTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Restyle',
          repositories: ['meridian-web'],
        })
        yield* client.LeaveOutRepository({ commandId: commandId(), projectId: project.id, repositoryId: web?.id ?? '' })
        assert.deepStrictEqual(
          (yield* client.GetRepositories({ projectId: project.id })).map((repository) => repository.name),
          ['meridian-api'],
        )
        assert.deepStrictEqual((yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)?.repositories, [
          'meridian-api',
        ])
        assert.strictEqual(
          (yield* Effect.flip(
            client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Again', repositories: ['meridian-web'] }),
          )).reason,
          'RepositoriesNeeded',
        )
        assert.strictEqual((yield* client.GetThread({ threadId: task.threadId })).task.branch, 'althar/restyle')
        // The last one stays: a task needs somewhere to work.
        assert.strictEqual(
          (yield* Effect.flip(client.LeaveOutRepository({ commandId: commandId(), projectId: project.id, repositoryId: api?.id ?? '' })))
            .message,
          'A project needs a repository. Add another first.',
        )

        // Added again, it comes back as it was; a fork comes with where its pull requests open.
        yield* client.AddRepositories({ commandId: commandId(), projectId: project.id, grant: yield* grant(join(folder, 'meridian-web')) })
        const forked = folderWith({
          'refund-docs': ['origin=git@github.com:you/refund-docs.git', 'upstream=https://github.com/meridian/refund-docs.git'],
        })
        yield* client.AddRepositories({ commandId: commandId(), projectId: project.id, grant: yield* grant(forked) })
        const again = yield* client.GetRepositories({ projectId: project.id })
        assert.deepStrictEqual(
          again.map((repository) => [repository.id === web?.id, repository.name, repository.role, repository.tasks]),
          [
            [false, 'meridian-api', 'library', 0],
            [true, 'meridian-web', 'frontend', 1],
            [false, 'refund-docs', 'docs', 0],
          ],
        )
        const docs = again[2]
        // GitHub isn't connected, so whether the person can push to the repository it was forked from isn't known, and nothing is offered.
        assert.deepStrictEqual(docs?.fork, {
          fork: 'you/refund-docs',
          upstream: 'meridian/refund-docs',
          remote: 'upstream',
          by: 'names',
          target: 'fork',
          canPush: null,
          offer: false,
        })
        // Its work goes to GitHub, which Althar knows but isn't connected to; one with no remote stays here.
        assert.deepStrictEqual(docs?.host, {
          product: 'github',
          name: 'GitHub',
          instance: null,
          path: 'you/refund-docs',
          url: 'https://github.com/you/refund-docs',
          account: null,
        })
        assert.isNull(again[0]?.host)
        yield* client.SetRepository({
          commandId: commandId(),
          projectId: project.id,
          repositoryId: docs?.id ?? '',
          changeTarget: 'upstream',
        })
        assert.strictEqual((yield* client.GetRepositories({ projectId: project.id }))[2]?.fork?.target, 'upstream')
        // A folder inside one it has already adds nothing more.
        mkdirSync(join(folder, 'meridian-api', 'src'))
        yield* client.AddRepositories({
          commandId: commandId(),
          projectId: project.id,
          grant: yield* grant(join(folder, 'meridian-api', 'src')),
        })
        assert.lengthOf(yield* client.GetRepositories({ projectId: project.id }), 3)
        // Its tasks' worktrees are in a folder named for it, as it was made.
        assert.strictEqual(
          (yield* client.ListProjects()).projects.find((summary) => summary.id === project.id)?.worktrees?.endsWith(`${sep}${named?.slug}`),
          true,
        )
        assert.isNull(named?.worktrees)
        // A folder with no repository adds nothing.
        assert.strictEqual(
          (yield* Effect.flip(
            client.AddRepositories({
              commandId: commandId(),
              projectId: project.id,
              grant: yield* grant(realpathSync(mkdtempSync(join(tmpdir(), 'althar-empty-')))),
            }),
          )).reason,
          'NotARepository',
        )
      }),
    ),
  )

  it.live('removes a project: its agents stop and its plans don’t start, and its folders stay exactly as they were', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected({ countdown: Duration.minutes(5) })
        const folder = folderWith({ api: ['origin=git@github.com:meridian/api.git'] })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })
        const other = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })

        // A task whose lead works until it is stopped, and a plan counting down.
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Retry',
          description: '[lead:hang]',
          steps: [
            { key: 'implement', agentId: 'codex', model: null, skipped: false },
            { key: 'review', agentId: 'claude-code', model: null, skipped: true },
          ],
        })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.session?.turnRunning === true)
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: coordinator.threadId,
          body: 'Add docs. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(client.GetCoordinator({ projectId: project.id, limit: 50 }), (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null && item.content.phase === 'planned'),
        )
        const card = planned.items.find((item) => item.kind === 'task' && item.content.phase === 'planned')
        const before = asLeft(folder)

        const removing = { commandId: commandId(), projectId: project.id }
        yield* client.RemoveProject(removing)
        // Retried, it is the same removal.
        yield* client.RemoveProject(removing)
        assert.deepStrictEqual(
          (yield* client.ListProjects()).projects.map((summary) => summary.id),
          [other.id],
        )
        assert.deepStrictEqual(
          (yield* client.GetHome({})).projects.map((summary) => summary.id),
          [other.id],
        )
        // The lead and the coordinator stop.
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.session === null)
        yield* until(client.GetCoordinator({ projectId: project.id }), (snapshot) => snapshot.session === null)
        // A window that hadn't heard can't start its plan, a task, an agent, or the coordinator again.
        assert.strictEqual(
          (yield* Effect.flip(client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'One more' }))).message,
          "That project isn't there any more.",
        )
        const planId = card?.kind === 'task' ? (card.content.plan?.id ?? '') : ''
        assert.strictEqual(
          (yield* Effect.flip(client.StartPlan({ commandId: commandId(), planId }))).message,
          "That plan isn't there any more.",
        )
        assert.strictEqual(
          (yield* Effect.flip(client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' }))).message,
          "That project isn't there any more.",
        )
        assert.strictEqual(
          (yield* Effect.flip(
            client.Send({ commandId: commandId(), threadId: coordinator.threadId, body: 'Hello?', disposition: 'after_current' }),
          )).message,
          "That project isn't there any more.",
        )
        // The task's run ended, and nothing asks the person about it.
        const thread = yield* client.GetThread({ threadId: task.threadId })
        assert.strictEqual(thread.attention.length, 0)
        // The folders are exactly as they were; the task's worktree stays where it was made.
        assert.strictEqual(asLeft(folder), before)
        assert.isTrue(existsSync(thread.task.worktree ?? ''))
        // Gone from Althar, it can't be changed; opening its folder again brings it back.
        assert.strictEqual(
          (yield* Effect.flip(client.RenameProject({ commandId: commandId(), projectId: project.id, name: 'Back' }))).message,
          "That project isn't there any more.",
        )
        assert.strictEqual((yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })).id, project.id)
        // Its task, stopped by the removal, carries on once the person tells its lead to, as Carry on does.
        yield* client.Send({ commandId: commandId(), threadId: task.threadId, body: 'Carry on.', disposition: 'after_current' })
        yield* client.StartSession({ commandId: commandId(), threadId: task.threadId, agentId: 'codex' })
        yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.session?.turnRunning === true)
      }),
    ),
  )

  it.live('brings a removed project back as its folder is added again, made on purpose or not: as it was, and says so once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const folder = repository()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })
        yield* client.RenameProject({ commandId: commandId(), projectId: project.id, name: 'Refunds' })
        yield* client.SetProjectInk({ commandId: commandId(), projectId: project.id, ink: 'rose' })
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, resolveConflicts: false })
        const task = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Retry' })
        const worktree = (yield* client.GetThread({ threadId: task.threadId })).task.worktree
        const worktrees = Effect.map(client.ListProjects(), ({ projects }) => projects.find((one) => one.id === project.id)?.worktrees)
        const before = yield* worktrees
        yield* client.RemoveProject({ commandId: commandId(), projectId: project.id })

        // Made on purpose, as a new project's tab makes one, under another name and ink: the project removed there comes back
        // instead, under its own id, as it was.
        const back = yield* client.OpenProject({
          commandId: commandId(),
          grant: yield* grant(folder),
          name: 'Refunds again',
          projectId: `proj_${'3'.repeat(32)}`,
          bringBack: true,
          ink: 'umber',
        })
        assert.deepStrictEqual([back.id, back.name, back.ink], [project.id, 'Refunds', 'rose'])
        assert.deepStrictEqual(
          (yield* client.ListProjects()).projects.map((summary) => summary.id),
          [project.id],
        )
        assert.isFalse((yield* client.GetProjectRules({ projectId: project.id })).resolveConflicts)
        // Its task, with its thread and its worktree where they were; a new one's goes beside it, in the same folder.
        assert.deepStrictEqual(
          (yield* client.ListTasks({ projectId: project.id })).tasks.map((one) => one.id),
          [task.id],
        )
        assert.strictEqual((yield* client.GetThread({ threadId: task.threadId })).task.worktree, worktree)
        assert.strictEqual(yield* worktrees, before)
        // Its conversation says it is back, once: opened again, it is found as it is, and nothing more is said.
        const said = Effect.map(
          client.GetCoordinator({ projectId: project.id, limit: 50 }),
          (snapshot) =>
            snapshot.items.filter((item) => item.kind === 'notice' && item.content.title === 'Back in Althar: you added its folder again.')
              .length,
        )
        assert.strictEqual(yield* said, 1)
        assert.strictEqual((yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })).id, project.id)
        assert.strictEqual(yield* said, 1)
        // Work starts in it again.
        const more = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'One more' })
        assert.strictEqual(more.projectId, project.id)
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        yield* client.Send({ commandId: commandId(), threadId: coordinator.threadId, body: 'Hello again', disposition: 'after_current' })

        // Removed again and its folder opened, it comes back again, with nothing made beside it.
        yield* client.RemoveProject({ commandId: commandId(), projectId: project.id })
        assert.strictEqual((yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })).id, project.id)
        assert.strictEqual(yield* said, 2)
        assert.lengthOf((yield* client.ListProjects()).projects, 1)

        // An older window, which doesn't follow a project that comes back, gets the project it made on purpose, under its id.
        yield* client.RemoveProject({ commandId: commandId(), projectId: project.id })
        const made = `proj_${'4'.repeat(32)}`
        const older = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder), name: 'Payments', projectId: made })
        assert.deepStrictEqual([older.id, older.name], [made, 'Payments'])
        assert.deepStrictEqual(
          (yield* client.ListProjects()).projects.map((summary) => summary.id),
          [made],
        )
      }),
    ),
  )

  it.live.skipIf(process.platform === 'win32')(
    'removes a project whose task works Local: its checkout goes back once its lead and its server have stopped, and brought back, the task carries on in a worktree',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          // Its lead stays in its turn until the removal stops it.
          const { client, grant } = yield* connected({ countdown: Duration.minutes(5), agents: fakeAgents({ holds: holds() }) })
          const root = repository()
          const branchOf = Effect.sync(() => execFileSync('git', ['-C', root, 'branch', '--show-current'], { encoding: 'utf8' }).trim())
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(root) })
          yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, worksIn: 'checkout' })
          const coordinator = yield* client.GetCoordinator({ projectId: project.id })
          yield* client.Send({
            commandId: commandId(),
            threadId: coordinator.threadId,
            body: 'Add docs. [coordinator:plan] [coordinator:plan-no-review] [lead:slowly]',
            disposition: 'after_current',
          })
          const planned = yield* until(client.GetCoordinator({ projectId: project.id, limit: 50 }), (snapshot) =>
            snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null && item.content.phase === 'planned'),
          )
          const card = planned.items.find((item) => item.kind === 'task' && item.content.phase === 'planned')
          const [planId, threadId, taskId] =
            card?.kind === 'task' ? [card.content.plan?.id ?? '', card.content.threadId, card.content.taskId] : ['', '', '']
          yield* client.StartPlan({ commandId: commandId(), planId })
          // Its lead at work in the person's checkout, on the task's branch.
          yield* until(client.GetThread({ threadId }), (thread) => thread.session?.turnRunning === true)
          const taken = yield* branchOf
          assert.notStrictEqual(taken, 'main')
          // And a server its lead started, gone from its group to run on its own from the checkout, as `npm run dev &` does.
          const marked = Effect.gen(function* () {
            const listing = yield* listProcesses()
            const marks = listing === null ? new Map<number, string>() : yield* marksOf()([...listing.keys()])
            return [...marks].flatMap(([pid, work]) => (work === `task:${taskId}` ? [pid] : []))
          })
          const server = yield* Effect.acquireRelease(
            Effect.sync(() => {
              // Started by a shell that exits at once, so it is in no tree of Althar's.
              const serve = `"${process.execPath}" -e "setInterval(() => {}, 1000)" >/dev/null 2>&1 & echo $!`
              const pid = execFileSync('/bin/sh', ['-c', serve], { cwd: root, env: { ...process.env, [WORK]: `task:${taskId}` } })
              return Number(pid.toString().trim())
            }),
            // Stopped by then, unless the test failed.
            (pid) =>
              Effect.sync(() => {
                try {
                  process.kill(pid, 'SIGKILL')
                } catch {}
              }),
          )
          yield* until(marked, (pids) => pids.includes(server))

          yield* client.RemoveProject({ commandId: commandId(), projectId: project.id })
          yield* until(branchOf, (on) => on === 'main', 'the checkout goes back to main')
          // Not before the server has stopped.
          assert.deepStrictEqual(yield* marked, [])
          // The task's branch stays, with what was on it; the same folder, added again, brings the project back, free to work in.
          assert.strictEqual(execFileSync('git', ['-C', root, 'branch', '--list', taken], { encoding: 'utf8' }).trim(), taken)
          const again = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(root) })
          assert.strictEqual(again.id, project.id)
          assert.strictEqual(yield* branchOf, 'main')
          // Told to carry on, its lead starts in a worktree of its own, on its branch: never in the checkout, which stays on main.
          yield* client.Send({ commandId: commandId(), threadId, body: 'Carry on.', disposition: 'after_current' })
          yield* client.StartSession({ commandId: commandId(), threadId, agentId: 'codex' })
          const carried = yield* until(client.GetThread({ threadId }), (thread) => thread.session?.turnRunning === true)
          const worktree = carried.task.worktree ?? ''
          assert.notStrictEqual(worktree, root)
          assert.isNotTrue(carried.task.local)
          assert.strictEqual(execFileSync('git', ['-C', worktree, 'branch', '--show-current'], { encoding: 'utf8' }).trim(), taken)
          assert.strictEqual(yield* branchOf, 'main')
        }),
      ),
  )
})

describe('a fork’s branches upstream, through the API', () => {
  /** A fork of meridian/api, with GitHub connected, whose pull requests open on meridian/api from the fork's branches. */
  const forkOpened = (can: boolean, target: 'upstream' | 'fork' = 'upstream') =>
    Effect.gen(function* () {
      const github = makeFakeService()
      github.addRepository(['you', 'api'])
      github.addRepository(['meridian', 'api'])
      github.letPush(['meridian', 'api'], can)
      const { client, grant } = yield* connected({ connectors: fakeConnectors({ github }) })
      yield* client.ConnectToken({ commandId: commandId(), product: 'github', webUrl: HOST, token: 'ghp_x' })
      const folder = folderWith({ api: [`origin=${HOST}/you/api.git`, `upstream=${HOST}/meridian/api.git`] })
      const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(join(folder, 'api')) })
      const [repository] = yield* client.GetRepositories({ projectId: project.id })
      const repositoryId = repository?.id ?? ''
      yield* client.SetRepository({ commandId: commandId(), projectId: project.id, repositoryId, changeTarget: target })
      const fork = Effect.map(client.GetRepositories({ projectId: project.id }), ([one]) => one?.fork)
      return { client, github, projectId: project.id, repositoryId, fork }
    })

  it.live('says plainly the person can’t push there yet, offers nothing, and keeps its branches on the fork', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, projectId, repositoryId, fork } = yield* forkOpened(false)
        assert.deepInclude(yield* fork, { target: 'upstream', canPush: false, offer: false })
        const refused = yield* Effect.flip(
          client.SetRepository({ commandId: commandId(), projectId, repositoryId, changeTarget: 'upstream_branch' }),
        )
        assert.strictEqual(refused.message, "You can't push to the repository it was forked from yet. Its owners can give you access.")
        assert.deepInclude(yield* fork, { target: 'upstream' })
      }),
    ),
  )

  it.live('offers the same to one whose pull requests open on the fork', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { fork } = yield* forkOpened(true, 'fork')
        assert.deepInclude(yield* fork, { target: 'fork', canPush: true, offer: true })
      }),
    ),
  )

  it.live('offers once to push upstream when the host says the person can, and not again after not now or a choice', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, github, projectId, repositoryId, fork } = yield* forkOpened(true)
        assert.deepInclude(yield* fork, { target: 'upstream', canPush: true, offer: true })
        // Not now: the offer goes, and where the work goes stays.
        yield* client.SetRepository({ commandId: commandId(), projectId, repositoryId, notNow: true })
        assert.deepInclude(yield* fork, { target: 'upstream', canPush: true, offer: false })
        // Still a choice in its settings: its branches go upstream, and back to the fork, with no offer after.
        yield* client.SetRepository({ commandId: commandId(), projectId, repositoryId, changeTarget: 'upstream_branch' })
        assert.deepInclude(yield* fork, { target: 'upstream_branch', offer: false })
        yield* client.SetRepository({ commandId: commandId(), projectId, repositoryId, changeTarget: 'upstream' })
        assert.deepInclude(yield* fork, { target: 'upstream', offer: false })
        // The host is asked again as it is chosen: access taken away since, it isn't.
        github.letPush(['meridian', 'api'], false)
        const refused = yield* Effect.flip(
          client.SetRepository({ commandId: commandId(), projectId, repositoryId, changeTarget: 'upstream_branch' }),
        )
        assert.strictEqual(refused.reason, 'ProjectRefused')
      }),
    ),
  )
})

describe('a fork as its host says, through the API', () => {
  afterEach(() => forgetTold())

  /** A clone of you/site with these remotes besides origin, opened with GitHub connected, its host saying what it was forked from. */
  const siteOpened = (
    remotes: ReadonlyArray<string>,
    parent: ReadonlyArray<string> | null | undefined,
    more?: { readonly source?: ReadonlyArray<string> },
  ) =>
    Effect.gen(function* () {
      const github = makeFakeService()
      github.addRepository(['you', 'site'])
      github.addRepository(['meridian', 'site'])
      if (parent !== undefined) github.forkFrom(['you', 'site'], parent, more)
      const { client, grant } = yield* connected({ connectors: fakeConnectors({ github }) })
      yield* client.ConnectToken({ commandId: commandId(), product: 'github', webUrl: HOST, token: 'ghp_x' })
      const folder = folderWith({ site: [`origin=${HOST}/you/site.git`, ...remotes] })
      const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(join(folder, 'site')) })
      const read = Effect.map(client.GetRepositories({ projectId: project.id }), ([one]) => one)
      return { client, github, projectId: project.id, path: join(folder, 'site'), read }
    })

  const remotesOf = (path: string) => execFileSync('git', ['remote', '-v'], { cwd: path }).toString()

  it.live('finds the repository it was forked from among its remotes by its address, whatever it is called', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { read } = yield* siteOpened([`base=${HOST}/Meridian/site`, `dana=${HOST}/dana/site.git`], ['meridian', 'site'])
        assert.deepInclude((yield* read)?.fork, { fork: 'you/site', upstream: 'meridian/site', remote: 'base', by: 'host', target: 'fork' })
      }),
    ),
  )

  it.live('offers to add it where none of its remotes has it, and adds it beside them, leaving theirs as they were', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, projectId, path, read } = yield* siteOpened([`dana=${HOST}/dana/site.git`], ['meridian', 'site'])
        const before = yield* read
        assert.deepInclude(before?.fork, { upstream: 'meridian/site', remote: null, by: 'host' })
        const had = remotesOf(path)
        yield* client.AddParentRemote({ commandId: commandId(), projectId, repositoryId: before?.id ?? '' })
        assert.strictEqual(
          remotesOf(path),
          `${had}upstream\t${HOST}/meridian/site.git (fetch)\nupstream\t${HOST}/meridian/site.git (push)\n`,
        )
        assert.deepInclude((yield* read)?.fork, { remote: 'upstream', by: 'host' })
        // Asked again, there is nothing more to add.
        yield* client.AddParentRemote({ commandId: commandId(), projectId, repositoryId: before?.id ?? '' })
        assert.strictEqual(
          remotesOf(path)
            .split('\n')
            .filter((line) => line.startsWith('upstream')).length,
          2,
        )
      }),
    ),
  )

  it.live('adds it once when asked several times at once', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, projectId, path, read } = yield* siteOpened([], ['meridian', 'site'])
        const repositoryId = (yield* read)?.id ?? ''
        yield* Effect.all(
          Array.from({ length: 5 }, () => client.AddParentRemote({ commandId: commandId(), projectId, repositoryId })),
          {
            concurrency: 'unbounded',
          },
        )
        assert.strictEqual(execFileSync('git', ['remote'], { cwd: path }).toString(), 'origin\nupstream\n')
      }),
    ),
  )

  it.live('sets the default branch of the remote it adds, where it could fetch it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, projectId, path, read } = yield* siteOpened([], ['meridian', 'site'])
        // The parent's address reaches a repository on disk here, as a host's would.
        const bare = mkdtempSync(join(tmpdir(), 'althar-parent-'))
        execFileSync('git', ['clone', '-q', '--bare', path, bare])
        execFileSync('git', ['config', `url.${bare}.insteadOf`, `${HOST}/meridian/site.git`], { cwd: path })
        // As a git before 2.48 fetches, which leaves a new remote without its HEAD.
        yield* Effect.acquireRelease(
          Effect.sync(() => {
            Object.assign(process.env, {
              GIT_CONFIG_COUNT: '1',
              GIT_CONFIG_KEY_0: 'remote.upstream.followRemoteHEAD',
              GIT_CONFIG_VALUE_0: 'never',
            })
          }),
          () =>
            Effect.sync(() => {
              delete process.env.GIT_CONFIG_COUNT
              delete process.env.GIT_CONFIG_KEY_0
              delete process.env.GIT_CONFIG_VALUE_0
            }),
        )
        yield* client.AddParentRemote({ commandId: commandId(), projectId, repositoryId: (yield* read)?.id ?? '' })
        // Its HEAD, so a task started from it needn't ask the remote for its default branch.
        const current = execFileSync('git', ['branch', '--show-current'], { cwd: path }).toString().trim()
        assert.strictEqual(
          execFileSync('git', ['symbolic-ref', 'refs/remotes/upstream/HEAD'], { cwd: path }).toString().trim(),
          `refs/remotes/upstream/${current}`,
        )
      }),
    ),
  )

  it.live('takes `parent` for it where `upstream` names another repository', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // GitHub says the root of its forks: meridian/site, so someone/site is neither its parent nor its root.
        const { client, projectId, path, read } = yield* siteOpened([`upstream=${HOST}/someone/site.git`], ['meridian', 'site'], {
          source: ['meridian', 'site'],
        })
        const before = yield* read
        assert.deepInclude(before?.fork, { upstream: 'meridian/site', remote: null })
        yield* client.AddParentRemote({ commandId: commandId(), projectId, repositoryId: before?.id ?? '' })
        assert.include(remotesOf(path), `upstream\t${HOST}/someone/site.git (fetch)`)
        assert.include(remotesOf(path), `parent\t${HOST}/meridian/site.git (fetch)`)
        assert.deepInclude((yield* read)?.fork, { remote: 'parent' })
      }),
    ),
  )

  it.live('is no fork where its host says it isn’t and its remotes don’t, and nothing is added', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, projectId, read } = yield* siteOpened([`base=${HOST}/meridian/site.git`], null)
        const one = yield* read
        assert.isNull(one?.fork)
        const refused = yield* Effect.flip(client.AddParentRemote({ commandId: commandId(), projectId, repositoryId: one?.id ?? '' }))
        assert.strictEqual(refused.reason, 'ProjectRefused')
      }),
    ),
  )

  it.live('goes by its remotes’ names where its host can’t be reached, and doesn’t ask it again on every read', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { github, read } = yield* siteOpened([`upstream=${HOST}/meridian/site.git`], undefined)
        const asks = () => github.calls.filter((call) => call === 'repository').length
        github.failNext('repository', 'unreachable')
        assert.deepInclude((yield* read)?.fork, { upstream: 'meridian/site', remote: 'upstream', by: 'names' })
        // One that failed, or hung until it was given up on, holds up the next reads no more: it is asked again only later.
        const asked = asks()
        github.forkFrom(['you', 'site'], ['meridian', 'site'])
        assert.deepInclude((yield* read)?.fork, { remote: 'upstream', by: 'names' })
        assert.strictEqual(asks(), asked)
      }),
    ),
  )

  it.live('asks its host once, and goes by what it said until its answer is old', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { github, read } = yield* siteOpened([`upstream=${HOST}/meridian/site.git`], ['meridian', 'site'])
        assert.deepInclude((yield* read)?.fork, { remote: 'upstream', by: 'host' })
        const asked = github.calls.filter((call) => call === 'repository').length
        yield* read
        assert.strictEqual(github.calls.filter((call) => call === 'repository').length, asked)
      }),
    ),
  )

  it.live('as a fork of a fork, takes its `upstream` at the root of its forks for the repository it goes to', () =>
    Effect.scoped(
      Effect.gen(function* () {
        // GitHub says you/site is a fork of ninemate/site, itself forked from meridian/site, which the clone has as upstream.
        const { read } = yield* siteOpened([`upstream=${HOST}/meridian/site.git`], ['ninemate', 'site'], { source: ['meridian', 'site'] })
        assert.deepInclude((yield* read)?.fork, { upstream: 'meridian/site', remote: 'upstream', by: 'host' })
      }),
    ),
  )

  it.live('as a fork of a fork whose root its host doesn’t say, takes its `upstream` as its remotes’ names do', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { read } = yield* siteOpened([`upstream=${HOST}/meridian/site.git`], ['ninemate', 'site'])
        assert.deepInclude((yield* read)?.fork, { upstream: 'meridian/site', remote: 'upstream', by: 'names' })
      }),
    ),
  )
})

describe('the coordinator, through the API', () => {
  it.live('plans what the person asks for, and takes their changes to the plan', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected({ countdown: Duration.minutes(5) })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const empty = yield* client.GetCoordinator({ projectId: project.id })
        assert.deepStrictEqual([empty.items.length, empty.session, empty.suggested?.agentId], [0, null, 'claude-code'])
        yield* client.Send({
          commandId: commandId(),
          threadId: empty.threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(client.GetCoordinator({ projectId: project.id, limit: 50 }), (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const card = planned.items.find((item) => item.kind === 'task')
        const planId = card?.kind === 'task' ? (card.content.plan?.id ?? '') : ''
        assert.strictEqual(planned.session?.agentId, 'claude-code')
        yield* client.HoldPlan({ commandId: commandId(), planId })
        yield* client.ChangePlan({
          commandId: commandId(),
          planId,
          steps: [
            { key: 'implement', agentId: 'codex', model: 'large', skipped: false },
            { key: 'review', agentId: 'claude-code', model: null, skipped: true },
          ],
          // What happens when the work is done can change too: here, the branch pushed only.
          end: 'none',
        })
        const held = yield* client.GetThreadItem({ threadId: planned.threadId, itemId: card?.id ?? '' })
        assert.strictEqual(held?.kind === 'task' ? held.content.plan?.end : undefined, 'none')
        assert.deepStrictEqual(
          held?.kind === 'task' ? [held.content.phase, held.content.plan?.steps.map((step) => [step.agentId, step.skipped])] : [],
          [
            'held',
            [
              ['codex', false],
              ['claude-code', true],
            ],
          ],
        )
        yield* client.StartPlan({ commandId: commandId(), planId })
        const started = yield* until(
          client.GetThreadItem({ threadId: planned.threadId, itemId: card?.id ?? '' }),
          (item) => item?.kind === 'task' && item.content.phase === 'running',
        )
        assert.isTrue(started?.kind === 'task' && started.content.startedAt !== null)
        // The person's mistakes, in words.
        assert.strictEqual(
          (yield* Effect.flip(client.StartPlan({ commandId: commandId(), planId: 'pln_missing' }))).message,
          "That plan isn't there any more.",
        )
        assert.strictEqual(
          (yield* Effect.flip(client.GetCoordinator({ projectId: 'prj_missing' }))).message,
          "That project isn't there any more.",
        )
      }),
    ),
  )

  it.live('keeps a task’s work on this Mac when the person or the project’s rule says so, and lets it go up again', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, store } = yield* connected({ countdown: Duration.minutes(5) })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        // The project's rule keeps its tasks' work here: a plan made now says so on its card.
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, end: 'here' })
        const empty = yield* client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: empty.threadId,
          body: 'Add a retry. [coordinator:plan]',
          disposition: 'after_current',
        })
        const planned = yield* until(client.GetCoordinator({ projectId: project.id, limit: 50 }), (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.plan !== null),
        )
        const card = planned.items.find((item) => item.kind === 'task')
        const planId = card?.kind === 'task' ? (card.content.plan?.id ?? '') : ''
        assert.strictEqual(card?.kind === 'task' ? card.content.plan?.end : undefined, 'here')
        yield* client.HoldPlan({ commandId: commandId(), planId })
        const endOnCard = Effect.map(client.GetThreadItem({ threadId: planned.threadId, itemId: card?.id ?? '' }), (item) =>
          item?.kind === 'task' ? item.content.plan?.end : undefined,
        )
        const stored = store(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const [row] = yield* sql<{ parameters: string }>`SELECT parameters FROM task_plans WHERE id = ${planId}`
            const { end, here, endChosen } = JSON.parse(row?.parameters ?? '{}') as { end?: unknown; here?: unknown; endChosen?: unknown }
            return { end, here, endChosen }
          }),
        )
        const steps = [{ key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false }]
        // Another ending takes it off: the work goes up as a draft pull request.
        yield* client.ChangePlan({ commandId: commandId(), planId, steps, end: 'draft' })
        assert.strictEqual(yield* endOnCard, 'draft')
        assert.deepStrictEqual(yield* stored, { end: 'draft', here: undefined, endChosen: true })
        // And back: kept on this Mac, nothing goes up until the person ships it, as for a quick task.
        yield* client.ChangePlan({ commandId: commandId(), planId, steps, end: 'here' })
        assert.strictEqual(yield* endOnCard, 'here')
        assert.deepStrictEqual(yield* stored, { end: null, here: true, endChosen: true })
      }),
    ),
  )

  it.live('changes the team of a task at work, and says in its thread who changed what', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const steps = (lead: string, review: string, model: string | null = null) => [
          { key: 'implement' as const, agentId: lead, model: null, skipped: false },
          { key: 'review' as const, agentId: review, model, skipped: false },
        ]
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Tidy the README',
          description: 'Short. [lead:wait]',
          steps: steps('claude-code', 'codex'),
        })
        const threadId = (yield* until(client.GetCoordinator({ projectId: project.id }), (snapshot) =>
          snapshot.items.some((item) => item.kind === 'task' && item.content.phase === 'running'),
        )).items.flatMap((item) => (item.kind === 'task' ? [item.content.threadId] : []))[0]!
        const titles = () =>
          Effect.map(client.GetThread({ threadId, limit: 100 }), (thread) =>
            thread.items.flatMap((item) => (item.kind === 'notice' && item.content.title.startsWith('You ') ? [item.content.title] : [])),
          )
        // A change of nothing is no line; the lead and the reviewer each get one, and the card has the reviewer's standing.
        yield* client.ChangeTeam({ commandId: commandId(), taskId: task.id, steps: steps('claude-code', 'codex') })
        assert.deepStrictEqual(yield* titles(), [])
        yield* client.ChangeTeam({ commandId: commandId(), taskId: task.id, steps: steps('codex', 'claude-code', 'large') })
        assert.deepStrictEqual(yield* titles(), [
          "You changed the lead to Fake codex's default model. It takes over from its next turn.",
          'You changed the review to Claude Large',
        ])
        // The review taken off is said too, and the card reads as the team now stands.
        yield* client.ChangeTeam({
          commandId: commandId(),
          taskId: task.id,
          steps: [steps('codex', 'claude-code')[0]!, { ...steps('codex', 'claude-code')[1]!, skipped: true }],
        })
        assert.strictEqual((yield* titles()).at(-1), 'You removed the review')
        const card = (yield* client.GetBoard({ projectId: project.id })).tasks.find((one) => one.taskId === task.id)
        assert.deepStrictEqual(
          [card?.plan?.steps.map((step) => [step.agentId, step.skipped]), card?.reviewerChange],
          [
            [
              ['codex', false],
              ['claude-code', true],
            ],
            'now',
          ],
        )
        // A task that isn't there, and a settled one, are refused in words.
        assert.strictEqual(
          (yield* Effect.flip(client.ChangeTeam({ commandId: commandId(), taskId: 'tsk_missing', steps: steps('codex', 'codex') })))
            .message,
          "That task isn't there any more.",
        )
        // Turning down an offered review is kept once, for a task that is there, and refused for one that isn't.
        yield* client.DeclineReview({ commandId: commandId(), taskId: task.id })
        yield* client.DeclineReview({ commandId: commandId(), taskId: task.id })
        assert.strictEqual(
          (yield* Effect.flip(client.DeclineReview({ commandId: commandId(), taskId: 'tsk_missing' }))).message,
          "That task isn't there any more.",
        )
      }),
    ),
  )

  it.live('starts a task the person plans themselves, and shows it as a card', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const starting = {
          commandId: commandId(),
          projectId: project.id,
          title: 'Tidy the README',
          description: 'Short. [lead:finish] [lead:edit] [review:pass]',
          steps: [
            { key: 'implement' as const, agentId: 'codex', model: null, skipped: false },
            { key: 'review' as const, agentId: 'claude-code', model: 'large', skipped: false },
          ],
        }
        const task = yield* client.StartTask(starting)
        assert.strictEqual(task.title, 'Tidy the README')
        // Sent again by a retry, it starts once.
        assert.strictEqual((yield* client.StartTask(starting)).id, task.id)
        yield* client.StartTask({ ...starting, commandId: commandId(), title: 'No description', description: undefined })
        const snapshot = yield* until(client.GetCoordinator({ projectId: project.id }), (coordinator) =>
          coordinator.items.some((item) => item.kind === 'task' && item.content.phase === 'ready'),
        )
        const card = snapshot.items.find((item) => item.kind === 'task' && item.content.phase === 'ready')
        assert.deepStrictEqual(card?.kind === 'task' ? [card.content.slug, card.content.summary] : [], ['tidy-the-readme', 'Did the task.'])
        const review = (yield* client.GetThread({ threadId: card?.kind === 'task' ? card.content.threadId : '' })).items.find(
          (item) => item.kind === 'step_result' && item.content.step === 'review',
        )
        assert.deepStrictEqual(review?.kind === 'step_result' ? [review.content.verdict, review.content.agentId] : [], [
          'pass',
          'claude-code',
        ])
      }),
    ),
  )

  it.live('leaves a plain task that finished in Needs you once the person opens it, until they mark it done or keep it for later', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        // A plain task is one the coordinator starts with no plan, and stays one though its lead commits, on a branch of its own; one
        // the person starts is a change, and made one in place as they ask, it is renamed and reviewed.
        const coordinator = yield* client.GetCoordinator({ projectId: project.id })
        yield* client.Send({
          commandId: commandId(),
          threadId: coordinator.threadId,
          body: 'Which partners still call v1? [coordinator:start] [lead:commit] [lead:finish]',
          disposition: 'after_current',
        })
        const change = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Retry',
          description: '[lead:commit] [lead:make-change] [lead:finish] [review:pass]',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        })
        const both = yield* until(
          client.GetBoard({ projectId: project.id }),
          (board) => board.tasks.length === 2 && board.tasks.every((one) => one.phase === 'ready'),
        )
        assert.sameDeepMembers(
          both.tasks.map((one) => [one.title, one.kind]),
          [
            ['Which partners still call v1', 'plain'],
            ['Make the sketch real', 'change'],
          ],
        )
        assert.deepStrictEqual(
          both.tasks.find((one) => one.kind === 'change')?.plan?.steps.map((step) => [step.key, step.agentId, step.skipped]),
          [
            ['implement', 'claude-code', false],
            ['review', 'codex', false],
          ],
        )
        const question = both.tasks.find((one) => one.kind === 'plain')
        assert.isNotNull(question?.branch)
        yield* client.SeeTask({ commandId: commandId(), taskId: question?.taskId ?? '' })
        yield* client.SeeTask({ commandId: commandId(), taskId: change.id })
        const phases = Effect.map(client.GetBoard({ projectId: project.id }), (board) => board.tasks.map((one) => [one.title, one.phase]))
        // Opened, both still wait on the person.
        assert.sameDeepMembers(yield* phases, [
          ['Which partners still call v1', 'ready'],
          ['Make the sketch real', 'ready'],
        ])
        // A change with work on it can't be marked done.
        yield* client.MarkTaskDone({ commandId: commandId(), taskId: change.id })
        assert.sameDeepMembers(yield* phases, [
          ['Which partners still call v1', 'ready'],
          ['Make the sketch real', 'ready'],
        ])
        // Kept for later, both are out of Needs you: the plain task, and the change on its branch, with no pull request open.
        yield* client.KeepTaskForLater({ commandId: commandId(), taskId: question?.taskId ?? '' })
        yield* client.KeepTaskForLater({ commandId: commandId(), taskId: change.id })
        assert.sameDeepMembers(yield* phases, [
          ['Which partners still call v1', 'kept'],
          ['Make the sketch real', 'kept'],
        ])
        // Marked done, the plain task settles.
        yield* client.MarkTaskDone({ commandId: commandId(), taskId: question?.taskId ?? '' })
        assert.sameDeepMembers(yield* phases, [
          ['Which partners still call v1', 'settled'],
          ['Make the sketch real', 'kept'],
        ])
        const unknown = yield* Effect.flip(client.SeeTask({ commandId: commandId(), taskId: 'task_nothing' }))
        assert.strictEqual(unknown.reason, 'NotFound')
      }),
    ),
  )

  it.live('has the project’s leads resolve what already conflicts as soon as its rules say they do, and a task say otherwise', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const root = repository()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(root) })
        // The person turned it off, as it is on unless they do.
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, resolveConflicts: false })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Retry',
          description: '[lead:finish] [lead:edit] [lead:resolve]',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        })
        yield* until(client.GetBoard({ projectId: project.id }), (board) =>
          board.tasks.some((one) => one.taskId === task.id && one.phase === 'ready'),
        )
        // The default branch moves on, conflicting with what it changed; nobody merges, so nothing finds it.
        const git = (...args: Array<string>) =>
          execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: root, stdio: 'pipe' })
        writeFileSync(join(root, 'change.txt'), 'rate limits\n')
        git('add', '.')
        git('commit', '-q', '-m', 'Limit rates')
        const resolvedIn = (thread: ThreadSnapshot) =>
          thread.items.some(
            (item) => item.kind === 'notice' && item.content.title?.startsWith('The lead resolved the conflict with main') === true,
          )
        const before = yield* client.GetThread({ threadId: task.threadId })
        assert.deepStrictEqual(before.task.resolveConflicts, { task: null, project: false })
        // The task says otherwise, then goes back to the project's say: neither asks the lead anything.
        yield* client.SetTaskResolveConflicts({ commandId: commandId(), taskId: task.id, resolveConflicts: false })
        assert.deepStrictEqual((yield* client.GetThread({ threadId: task.threadId, limit: 0 })).task.resolveConflicts, {
          task: false,
          project: false,
        })
        yield* client.SetTaskResolveConflicts({ commandId: commandId(), taskId: task.id, resolveConflicts: null })
        // The project turns its leads resolving conflicts on: the lead resolves it now, with no Merge pressed.
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, resolveConflicts: true })
        const after = yield* until(Effect.andThen(Effect.sleep('80 millis'), client.GetThread({ threadId: task.threadId })), resolvedIn)
        assert.deepStrictEqual(after.task.resolveConflicts, { task: null, project: true })
        assert.isFalse(resolvedIn(before))
      }),
    ),
  )

  it.live('gives a conflict to the person when they interrupt the lead resolving it, or while Althar waits for its checks', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, store } = yield* connected()
        const root = repository()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(root) })
        // The project leaves conflicts to the person, so the task turning it on is what asks its lead.
        yield* client.SetProjectRules({ commandId: commandId(), projectId: project.id, resolveConflicts: false })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Retry',
          description: '[lead:finish] [lead:edit] [lead:resolve-wait]',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        })
        yield* until(client.GetBoard({ projectId: project.id }), (board) =>
          board.tasks.some((one) => one.taskId === task.id && one.phase === 'ready'),
        )
        const git = (...args: Array<string>) =>
          execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: root, stdio: 'pipe' })
        writeFileSync(join(root, 'change.txt'), 'rate limits\n')
        git('add', '.')
        git('commit', '-q', '-m', 'Limit rates')
        const rounds = () =>
          store(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) => sql<{ id: string; state: string; failure: string | null }>`
                SELECT id, state, failure FROM conflict_resolutions WHERE task_id = ${task.id} ORDER BY created_at, rowid`,
            ),
          )
        const asked = () =>
          store(
            Effect.flatMap(
              SqlClient.SqlClient,
              (sql) => sql<{ n: number }>`
                SELECT count(*) AS n FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE '%Bring the branch up to date%'`,
            ),
          )
        // The task has its lead resolve what conflicts, which it works at.
        yield* client.SetTaskResolveConflicts({ commandId: commandId(), taskId: task.id, resolveConflicts: true })
        yield* until(
          Effect.andThen(Effect.sleep('40 millis'), client.GetThread({ threadId: task.threadId, limit: 0 })),
          (thread) => thread.session?.turnRunning === true,
        )
        assert.deepStrictEqual(
          (yield* rounds()).map((round) => round.state),
          ['resolving'],
        )
        // The window's interrupt: the conflict is the person's, as the lead left it, and the lead isn't asked again.
        yield* client.Interrupt({ commandId: commandId(), threadId: task.threadId })
        // Recorded behind the press, which answers once the lead is told: the round is the person's as that is done.
        const [interrupted] = yield* until(rounds(), ([one]) => one?.state !== 'resolving')
        assert.strictEqual(interrupted?.state, 'failed')
        assert.match(interrupted?.failure ?? '', /^You interrupted the lead\. /)
        const thread = yield* until(client.GetThread({ threadId: task.threadId }), (one) => one.session?.turnRunning !== true)
        assert.isTrue(
          thread.items.some(
            (item) => item.kind === 'notice' && item.content.title?.startsWith('The lead couldn’t resolve the conflict with main') === true,
          ),
        )
        yield* Effect.sleep('300 millis')
        assert.deepStrictEqual(yield* asked(), [{ n: 1 }])
        // Waiting for the checks on what Althar pushed, an interrupt hands those over too.
        const checking = yield* store(
          Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const id = `cres_${randomBytes(16).toString('hex')}`
            const at = new Date().toISOString()
            yield* sql`INSERT INTO conflict_resolutions ${sql.insert({
              id,
              projectId: project.id,
              taskId: task.id,
              pullRequestUrl: 'https://github.test/meridian/api/pull/1',
              conflicts: '[]',
              state: 'checking',
              pushedHead: 'a'.repeat(40),
              createdAt: at,
              updatedAt: at,
            })}`
            return id
          }),
        )
        // Whether or not a lead is there to interrupt.
        yield* Effect.exit(client.Interrupt({ commandId: commandId(), threadId: task.threadId }))
        const handed = yield* until(rounds(), (all) => all.find((round) => round.id === checking)?.state !== 'checking')
        assert.deepStrictEqual(handed.find((round) => round.id === checking)?.state, 'resolved')
      }),
    ),
  )

  it.live('stops, resumes, abandons and reopens a task', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, store } = yield* connected({ countdown: Duration.minutes(5) })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Retry',
          description: '[lead:wait]',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
        })
        const working = yield* until(
          client.GetThread({ threadId: task.threadId, limit: 0 }),
          (thread) => thread.session?.turnRunning === true,
        )
        assert.deepStrictEqual([working.task.actions, working.task.planId], [['stop', 'abandon'], null])
        // A conflict whose checks Althar waits for, as one its lead resolved leaves it: stopping hands it to the person (ADR-030).
        const waiting = () =>
          store(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              const id = `cres_${randomBytes(16).toString('hex')}`
              const at = new Date().toISOString()
              yield* sql`INSERT INTO conflict_resolutions ${sql.insert({
                id,
                projectId: project.id,
                taskId: task.id,
                pullRequestUrl: 'https://github.test/meridian/api/pull/1',
                conflicts: '[]',
                state: 'checking',
                pushedHead: 'a'.repeat(40),
                createdAt: at,
                updatedAt: at,
              })}`
              return id
            }),
          )
        const stateOf = (id: string) =>
          store(
            Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ state: string }>`SELECT state FROM conflict_resolutions WHERE id = ${id}`),
          )
        const checking = yield* waiting()
        const stopping = { commandId: commandId(), taskId: task.id }
        yield* client.StopTask(stopping)
        // Sent again by a retry, it is one stop.
        yield* client.StopTask(stopping)
        const stopped = yield* client.GetThread({ threadId: task.threadId, limit: 0 })
        assert.deepStrictEqual([stopped.task.phase, stopped.task.actions, stopped.session], ['stopped', ['resume', 'abandon'], null])
        assert.deepStrictEqual(yield* stateOf(checking), [{ state: 'resolved' }])
        yield* client.ResumeTask({ commandId: commandId(), taskId: task.id, agentId: 'codex', model: 'large', effort: 'high' })
        const resumed = yield* until(client.GetThread({ threadId: task.threadId, limit: 0 }), (thread) => thread.session !== null)
        assert.strictEqual(resumed.session?.agentId, 'codex')
        // Renamed by the person, even now; a retry is one rename, and an empty title is refused.
        const rename = { commandId: commandId(), taskId: task.id, title: ' Retry the checkout ' }
        yield* client.RenameTask(rename)
        yield* client.RenameTask(rename)
        assert.strictEqual((yield* client.GetThread({ threadId: task.threadId, limit: 0 })).task.title, 'Retry the checkout')
        assert.strictEqual(
          (yield* Effect.flip(client.RenameTask({ commandId: commandId(), taskId: task.id, title: ' ' }))).message,
          'Give the task a title.',
        )
        yield* client.AbandonTask({ commandId: commandId(), taskId: task.id })
        const abandoned = yield* client.GetThread({ threadId: task.threadId, limit: 0 })
        assert.deepStrictEqual([abandoned.task.state, abandoned.task.phase, abandoned.task.actions], ['abandoned', 'settled', ['reopen']])
        yield* client.ReopenTask({ commandId: commandId(), taskId: task.id })
        const reopened = yield* client.GetThread({ threadId: task.threadId, limit: 0 })
        assert.deepStrictEqual([reopened.task.state, reopened.task.actions], ['open', ['resume', 'abandon']])
        // Resumed with its last lead.
        yield* client.ResumeTask({ commandId: commandId(), taskId: task.id })
        const again = yield* until(client.GetThread({ threadId: task.threadId, limit: 0 }), (thread) => thread.session !== null)
        assert.strictEqual(again.session?.agentId, 'codex')
        // So does stopping its lead alone.
        const checkingAgain = yield* waiting()
        yield* client.StopSession({ commandId: commandId(), threadId: task.threadId })
        assert.deepStrictEqual(yield* until(stateOf(checkingAgain), ([one]) => one?.state !== 'checking'), [{ state: 'resolved' }])
        // On an agent picked with no model or effort of its own, as the window sends one: its own.
        yield* client.StopTask({ commandId: commandId(), taskId: task.id })
        yield* client.ResumeTask({ commandId: commandId(), taskId: task.id, agentId: 'claude-code', model: null, effort: null })
        const picked = yield* until(client.GetThread({ threadId: task.threadId, limit: 0 }), (thread) => thread.session !== null)
        assert.strictEqual(picked.session?.agentId, 'claude-code')
        assert.strictEqual(
          (yield* Effect.flip(client.AbandonTask({ commandId: commandId(), taskId: 'task_missing' }))).message,
          "That task isn't there any more.",
        )
      }),
    ),
  )

  it.live('shows a step that needs the person as a call, and takes their answer', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected()
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const task = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Nobody workspace',
          steps: [{ key: 'implement', agentId: 'missing', model: null, skipped: false }],
        })
        const waiting = yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.attention.length === 1)
        const call = waiting.attention[0]
        assert.deepStrictEqual(
          [call?.kind, call?.stuck?.step, call?.stuck?.why, call?.stuck?.agentId],
          ['stuck', 'implement', 'not_installed', 'missing'],
        )
        // On the board, the call waits on the person, with the task it holds, and the task says it waits.
        const board = yield* client.GetBoard({ projectId: project.id })
        assert.deepStrictEqual(
          board.calls.map((waits) => [waits.id, waits.kind, waits.taskTitle, waits.threadId]),
          [[call?.id ?? '', 'stuck', 'Nobody workspace', task.threadId]],
        )
        assert.deepInclude(board.tasks[0], { taskId: task.id, phase: 'waiting', state: 'open', changed: null })
        const answering = { commandId: commandId(), attentionId: call?.id ?? '', answer: { kind: 'retry' as const, agentId: 'codex' } }
        yield* client.AnswerStuck(answering)
        // Sent again by a retry, it is answered once.
        yield* client.AnswerStuck(answering)
        const after = yield* until(client.GetThread({ threadId: task.threadId }), (thread) => thread.attention.length === 0)
        assert.strictEqual(after.session?.agentId, 'codex')
        // Answered, it leaves the board.
        assert.notInclude(
          (yield* client.GetBoard({ projectId: project.id })).calls.map((waits) => waits.id),
          call?.id,
        )
        assert.strictEqual(
          (yield* Effect.flip(client.AnswerStuck({ ...answering, commandId: commandId() }))).message,
          'That call is closed.',
        )
      }),
    ),
  )

  it.live("offers the person another agent when the coordinator's isn't signed in", () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant } = yield* connected({ signedOut: ['claude-code'] })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        const snapshot = yield* client.GetCoordinator({ projectId: project.id })
        assert.deepStrictEqual(snapshot.suggested, {
          agentId: 'claude-code',
          agentName: 'Fake claude-code',
          model: null,
          effort: null,
          available: false,
        })
        const refused = yield* Effect.flip(
          client.Send({ commandId: commandId(), threadId: snapshot.threadId, body: 'Hello', disposition: 'after_current' }),
        )
        assert.deepStrictEqual(
          [refused.reason, refused.message],
          ['CoordinatorUnavailable', "Fake claude-code isn't signed in. Sign it in, or pick another agent for the coordinator."],
        )
        // Started on another agent, it waits for what the person says.
        yield* client.StartSession({ commandId: commandId(), threadId: snapshot.threadId, agentId: 'codex', model: 'large', effort: 'low' })
        yield* client.Send({ commandId: commandId(), threadId: snapshot.threadId, body: 'Hello', disposition: 'after_current' })
        const answered = yield* until(
          client.GetCoordinator({ projectId: project.id }),
          (coordinator) => coordinator.items.filter((item) => item.kind === 'agent_message').length > 0,
        )
        assert.deepStrictEqual([answered.session?.agentId, answered.session?.model], ['codex', 'large'])
        const { suggested } = yield* client.GetCoordinator({ projectId: project.id })
        assert.deepStrictEqual([suggested?.model, suggested?.effort], ['large', 'low'])
        // Stopped, it starts again on the same agent and model when the person next says something.
        yield* client.StopSession({ commandId: commandId(), threadId: snapshot.threadId })
        yield* until(client.GetCoordinator({ projectId: project.id }), (coordinator) => coordinator.session === null)
        yield* client.Send({ commandId: commandId(), threadId: snapshot.threadId, body: 'Again', disposition: 'after_current' })
        const again = yield* until(client.GetCoordinator({ projectId: project.id }), (coordinator) => coordinator.session !== null)
        assert.deepStrictEqual([again.session?.agentId, again.session?.model, again.session?.effort], ['codex', 'large', 'low'])
      }),
    ),
  )
})

describe('code hosts and trackers, through the API', () => {
  it.live('connects them, lists the person’s issues, starts a task from one, and marks its pull request ready', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { working, bare } = hosted()
        const github = makeFakeService({ pushUrl: () => bare })
        github.addRepository(['meridian', 'api'])
        github.addIssue({ ref: 'meridian/api#12', title: 'Refunds ignore the limit' })
        const linear = makeFakeService({ product: 'linear' })
        linear.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds like charges' })
        const jira = makeFakeService({ product: 'jira_dc' })
        const { client, grant } = yield* connected({
          countdown: Duration.millis(100),
          connectors: Layer.succeed(
            Connectors,
            Connectors.of({
              ...Context.get(yield* Layer.build(fakeConnectors({ github, linear })), Connectors),
              // A product only on a company's own server, offered by its address.
              products: [
                ...Context.get(yield* Layer.build(fakeConnectors({ github, linear })), Connectors).products,
                { ...products.jira_dc, make: () => ({ tracker: jira }) },
              ],
            }),
          ),
        })

        const offered = yield* client.ListConnections()
        assert.deepStrictEqual(
          offered.products.map((product) => [
            product.product,
            product.service,
            product.browserSignIn,
            product.selfHosted,
            product.hostedUrl,
          ]),
          [
            ['github', 'github', false, true, 'https://github.com'],
            ['linear', 'linear', false, false, 'https://linear.app'],
            ['trello', 'trello', false, false, 'https://trello.com'],
            ['jira_dc', 'jira', false, true, null],
          ],
        )
        assert.deepStrictEqual(offered.products[0]?.tokenPrefixes, ['github_pat_', 'ghp_'])
        assert.deepStrictEqual(offered.places, [])
        // Trello's token goes with an API key: where a token is made for one, and what a key is checked against.
        assert.deepInclude(offered.products[0], { tokenNeeds: null, tokenHelpForKey: null, keyChecks: [] })
        const trello = offered.products.find((product) => product.product === 'trello')
        assert.strictEqual(trello?.tokenNeeds, 'key')
        assert.strictEqual(trello?.tokenHelpForKey, products.trello.token.helpForKey)
        assert.deepStrictEqual(trello?.keyChecks, products.trello.token.keyChecks)
        assert.lengthOf(offered.connections, 0)
        // Without Althar's app registered, the browser sign-in isn't offered; a pasted token is.
        const unavailable = yield* Effect.flip(client.StartSignIn({ commandId: commandId(), product: 'github' }))
        assert.strictEqual(unavailable.reason, 'SignInUnavailable')
        assert.strictEqual((yield* Effect.flip(client.GetSignIn({ flowId: 'nope' }))).reason, 'NotFound')
        yield* client.CancelSignIn({ commandId: commandId(), flowId: 'nope' })
        const signedIn = yield* client.ConnectToken({ commandId: commandId(), product: 'github', webUrl: HOST, token: 'ghp_x' })
        assert.deepInclude(signedIn, { product: 'github', webUrl: HOST, auth: 'token', state: 'ready' })
        yield* client.ConnectToken({ commandId: commandId(), product: 'linear', token: 'lin_api_x' })
        // A company's own server, by its address, with a token that goes with the account's email.
        const own = yield* client.ConnectToken({
          commandId: commandId(),
          product: 'jira_dc',
          webUrl: 'https://jira.meridian.dev',
          user: 'you@meridian.dev',
          token: 'pat',
        })
        assert.strictEqual(own.webUrl, 'https://jira.meridian.dev')
        assert.strictEqual(
          (yield* Effect.flip(client.StartSignIn({ commandId: commandId(), product: 'github', webUrl: 'https://git.meridian.dev' })))
            .reason,
          'SignInUnavailable',
        )
        assert.lengthOf((yield* client.ListConnections()).connections, 3)

        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(working) })
        // Where its code is, as the list and connecting say it: on the GitHub its remote names.
        assert.deepStrictEqual((yield* client.ListConnections()).places, [
          { product: 'github', webUrl: HOST, project: project.name, remote: null, repositories: ['meridian/api'] },
        ])
        const guide = yield* client.GetConnectGuide({ service: 'github' })
        assert.deepStrictEqual(guide.places, [
          { product: 'github', webUrl: HOST, project: project.name, remote: 'origin', repositories: ['meridian/api'] },
        ])
        assert.deepStrictEqual(guide.clis, [])
        // A token is made on each instance it knows, filled in for its places: a classic one on a company's own server.
        assert.deepStrictEqual(
          guide.tokenPages.map((page) => page.webUrl),
          ['https://github.com', HOST],
        )
        assert.strictEqual(
          guide.tokenPages.find((page) => page.webUrl === HOST)?.url,
          `${HOST}/settings/tokens/new?description=Althar&scopes=repo%2Cworkflow`,
        )
        // What the connection can do there, as the service says.
        const can = yield* client.CheckConnection({ connectionId: signedIn.id })
        assert.deepStrictEqual(
          can.lines.map((line) => [line.need, line.state]),
          [
            ['account', 'ok'],
            ['reach', 'ok'],
            ['push', 'ok'],
            ['changes', 'ok'],
            ['checks', 'ok'],
            ['issues', 'ok'],
          ],
        )
        // gh isn't signed in here; and a server that doesn't answer is said to be one.
        const noCli = yield* Effect.flip(client.ConnectCli({ commandId: commandId(), product: 'github', webUrl: HOST }))
        assert.deepStrictEqual([noCli.reason, noCli.message], ['CliSignedOut', `gh isn't signed in to github.test on ${thisDevice()}.`])
        const server = yield* client.FindServer({ service: 'jira', webUrl: 'jira.meridian.dev' })
        assert.deepStrictEqual(server, { product: null, webUrl: 'https://jira.meridian.dev', reason: 'unreachable', tokenPage: null })
        const { issues } = yield* client.ListIssues({ projectId: project.id })
        assert.sameMembers(
          issues.map((issue) => issue.key),
          ['MER-231', '#12'],
        )

        // A task from an issue, ending with a draft pull request since GitHub is connected.
        const started = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Rate-limit refunds',
          description: '[lead:finish] [lead:edit]',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          issue: 'MER-231',
          // The same issue again, in another case, is tied once.
          issues: ['mer-231', ' '],
        })
        assert.strictEqual(started.branch, 'althar/mer-231-rate-limit-refunds')
        const thread = yield* until(client.GetThread({ threadId: started.threadId }), (snapshot) => snapshot.task.changes.length === 1)
        assert.strictEqual(thread.task.issue?.key, 'MER-231')
        assert.deepInclude(thread.task.changes[0], { number: 1, draft: true, state: 'open', short: 'PR', prefix: '#' })
        // What it changed, as the accept view lists it, and a file's diff, read from git when asked for.
        assert.deepStrictEqual(thread.task.files, [
          { path: 'change.txt', from: null, status: 'added', add: 1, del: 0, binary: false, uncommitted: false },
        ])
        assert.strictEqual(thread.task.commits, 1)
        const diff = yield* client.GetFileDiff({ taskId: started.id, path: 'change.txt' })
        assert.deepStrictEqual(diff.lines, [
          { kind: 'hunk', text: '@@ -0,0 +1 @@' },
          { kind: 'added', new: 1, text: 'change' },
        ])
        // Only a file the task changed can be read this way.
        const refused = yield* Effect.flip(client.GetFileDiff({ taskId: started.id, path: '../../../../etc/hosts' }))
        assert.strictEqual(refused._tag, 'ApiError')
        yield* client.MarkReady({ commandId: commandId(), taskId: started.id })
        assert.isFalse((yield* client.GetThread({ threadId: started.threadId })).task.changes[0]?.draft)
        // Its issue switched to only part of, its first where none is named: its pull request says so in the words trackers read.
        yield* client.SetTaskIssuePart({ commandId: commandId(), taskId: started.id, partOf: true })
        yield* until(
          Effect.sync(() => github.changes[0]?.body ?? ''),
          (body) => body.includes('Part of [MER-231]('),
        )
        const tie = (yield* client.GetThread({ threadId: started.threadId })).task.fromIssues?.[0]?.link ?? ''
        yield* client.SetTaskIssuePart({ commandId: commandId(), taskId: started.id, partOf: false, issue: tie })
        yield* until(
          Effect.sync(() => github.changes[0]?.body ?? ''),
          (body) => body.includes('Issue: [MER-231]('),
        )
        // On the board it is ready to accept, its pull request with it.
        const ready = (yield* client.GetBoard({ projectId: project.id })).tasks.find((task) => task.taskId === started.id)
        assert.deepInclude(ready, { phase: 'ready', changed: null })
        assert.strictEqual(ready?.change?.number, 1)
        yield* client.RefreshTask({ commandId: commandId(), taskId: started.id })
        // The person stops listening to it.
        const listened = thread.task.changes[0]
        assert.isTrue(listened?.listening)
        yield* client.StopListening({ commandId: commandId(), taskId: started.id, url: listened?.url ?? '' })
        assert.isFalse((yield* client.GetThread({ threadId: started.threadId })).task.changes[0]?.listening)
        // It has its pull request already: there is none to open.
        const opened = yield* Effect.flip(client.OpenChange({ commandId: commandId(), taskId: started.id }))
        assert.deepStrictEqual([opened.reason, opened.message], ['NoChangeToOpen', 'The task already has its pull request.'])

        // A task created from #12 keeps it as its issue.
        const created = yield* client.CreateTask({ commandId: commandId(), projectId: project.id, title: 'Fix the limit', issue: '#12' })
        assert.strictEqual(created.branch, 'althar/issue-12-fix-the-limit')

        // A planned task's ending can change before it starts.
        const planned = yield* client.StartTask({
          commandId: commandId(),
          projectId: project.id,
          title: 'Push only',
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          end: 'none',
        })
        assert.strictEqual(planned.title, 'Push only')

        yield* client.Disconnect({ commandId: commandId(), connectionId: signedIn.id })
        assert.lengthOf((yield* client.ListConnections()).connections, 2)
      }),
    ),
  )
})

describe('words', () => {
  const name = (agentId: string) => (agentId === 'codex' ? 'Codex' : agentId)

  it('says the rest of what can go wrong as the window shows it, and a reason it has no words for in general ones', () => {
    const said = (error: unknown) => words(error, name).message
    const cases: ReadonlyArray<readonly [unknown, string]> = [
      [
        { _tag: 'InstallFailed', agentId: 'opencode', summary: 'GitHub couldn’t be reached to find OpenCode.' },
        'GitHub couldn’t be reached to find OpenCode.',
      ],
      [{ _tag: 'AlwaysNotOffered' }, "That can't be kept as a rule. Answer it once."],
      [{ _tag: 'QuestionUnanswered' }, 'Answer each question: pick an option, or write your own.'],
      [{ _tag: 'NotHeld' }, "The step isn't waiting for its usage limit any more."],
      [{ _tag: 'LaunchRefused', message: 'Codex needs Node 20 or later.' }, 'Codex needs Node 20 or later.'],
      [
        { _tag: 'SignOutFailed', line: 'codex logout' },
        `Couldn't sign this account out. Try again, or remove it anyway: its sign-in may stay on ${thisDevice()}.`,
      ],
      [{ _tag: 'DraftClosed', state: 'filed' }, 'That issue is filed already. Change it on its tracker.'],
      [{ _tag: 'DraftClosed', state: 'archived' }, 'That issue draft can’t change now.'],
      [{ _tag: 'DraftUntitled' }, 'An issue needs a title.'],
      [{ _tag: 'CliUnanswered', tool: 'gh' }, "gh didn't answer in time. Try again in a moment."],
      [
        { _tag: 'CliElsewhere', tool: 'glab', address: 'http://git.example' },
        "Althar only gives glab's sign-in to a server it knows, over HTTPS. http://git.example isn't one.",
      ],
      [
        { _tag: 'OtherAccount', login: 'dana', expected: 'meridian-bot' },
        "This token is dana's. Make one as meridian-bot, or connect dana as well from the list.",
      ],
      [
        { _tag: 'RuleOnAnotherList', exact: true, pattern: 'rm -rf build', list: 'ask' },
        '“rm -rf build” is on “Always ask me”. Take it off “Always ask me” first.',
      ],
      [
        { _tag: 'PushRefused', remote: 'origin', why: 'refused', said: 'pre-receive hook declined.' },
        'origin refused the push: pre-receive hook declined.',
      ],
      [
        { _tag: 'NoChangeToOpen', why: 'uncommitted', detail: 'src/a.ts' },
        'The lead left changes it didn’t commit, in src/a.ts. Ask it to commit them, then open the pull request again.',
      ],
      [
        { _tag: 'NoChangeToOpen', why: 'uncommitted', detail: '' },
        'The lead left changes it didn’t commit. Ask it to commit them, then open the pull request again.',
      ],
      [
        { _tag: 'NoChangeToOpen', why: 'conflicts', detail: 'README.md' },
        'It conflicts with the default branch, in README.md. Ask the lead to merge the default branch in, then open the pull request again.',
      ],
      [
        { _tag: 'NoChangeToOpen', why: 'conflicts', detail: '' },
        'It conflicts with the default branch. Ask the lead to merge the default branch in, then open the pull request again.',
      ],
      // A reason added since, with no words of its own yet: the general sentence for its kind.
      [{ _tag: 'ProjectRefused', reason: 'new_reason' }, "Althar can't change the project that way."],
      [{ _tag: 'DocumentRefused', reason: 'new_reason' }, 'Althar can’t show that file here.'],
      [{ _tag: 'ImageRefused', reason: 'new_reason', name: 'shot.png' }, "Althar can't send that image."],
      [{ _tag: 'NoteRefused', why: 'new_reason' }, 'Althar can’t keep that note.'],
      [{ _tag: 'CantMerge', why: 'new_reason', detail: 'It moved.' }, "Althar couldn't merge it. It moved."],
      [{ _tag: 'AccountRefused', reason: 'new_reason' }, "Althar can't add that account."],
    ]
    for (const [error, words] of cases) assert.strictEqual(said(error), words, JSON.stringify(error))
  })

  it("says each of the runtime's errors as the window shows it", () => {
    const said = (error: unknown) => words(error, name).message
    assert.strictEqual(said(new NotARepository({ path: '/tmp/x' })), "/tmp/x isn't a git repository. Choose another folder.")
    assert.strictEqual(
      said(new RepositoriesNeeded({ unknown: [], choices: ['api', 'web'] })),
      "Say which of the project's repositories the task changes: api, web.",
    )
    assert.strictEqual(
      said(new RepositoriesNeeded({ unknown: ['mobile'], choices: ['api', 'web'] })),
      'The project has no repository called mobile. It has api, web.',
    )
    assert.strictEqual(said(new NotFound({ kind: 'attention_request', id: 'a' })), "That call isn't there any more.")
    assert.strictEqual(
      said(new NothingToWaitFor({ attentionId: 'a' })),
      "The agent didn't say when its limit resets. Pick another model, or try again.",
    )
    assert.strictEqual(said(new NotFound({ kind: 'something new', id: 'a' })), "That thing isn't there any more.")
    assert.strictEqual(said({ _tag: 'UnknownAgent', agentId: 'cursor' }), 'Althar has no agent called cursor.')
    assert.strictEqual(
      said({
        _tag: 'SecretsUnavailable',
        reason: 'Althar has nowhere safe to keep sign-ins: install and start a keyring (gnome-keyring or KWallet), then try again.',
        keyring: true,
      }),
      'Althar has nowhere safe to keep sign-ins: install and start a keyring (gnome-keyring or KWallet), then try again.',
    )
    // Anything else that couldn't be kept — a file that won't write, a bad name, an empty reason — gets the generic sentence.
    assert.strictEqual(
      said({ _tag: 'SecretsUnavailable', reason: "Couldn't write: Error: EACCES: permission denied" }),
      "Althar's runtime couldn't do that. Its log has the details.",
    )
    assert.strictEqual(
      said({ _tag: 'SecretsUnavailable', reason: '', keyring: true }),
      "Althar's runtime couldn't do that. Its log has the details.",
    )
    assert.strictEqual(said({ _tag: 'SessionRunning' }), 'An agent is already working on this task.')
    assert.strictEqual(said(new SessionFailed({ agentId: 'codex', reason: 'stack', summary: '' })), "Codex couldn't start.")
    assert.strictEqual(
      said(new ModelUnchanged({ agentId: 'codex', model: 'huge', summary: "The agent doesn't offer huge." })),
      "Codex’s model didn't change. The agent doesn't offer huge.",
    )
    assert.strictEqual(said(new ModelUnchanged({ agentId: 'codex', model: 'huge', summary: '' })), "Codex’s model didn't change.")
    assert.strictEqual(
      said(new EffortUnchanged({ agentId: 'codex', effort: 'max', summary: 'It offers no choice of effort.' })),
      "Codex’s effort didn't change. It offers no choice of effort.",
    )
    assert.strictEqual(said(new EffortUnchanged({ agentId: 'codex', effort: 'max', summary: '' })), "Codex’s effort didn't change.")
    assert.strictEqual(said({ _tag: 'AttentionClosed' }), 'That call is closed.')
    assert.strictEqual(
      said(new GitFailed({ args: ['worktree', 'add'], cwd: '/r', stderr: 'fatal: a branch named x already exists\n' })),
      "git worktree didn't work: a branch named x already exists.",
    )
    assert.strictEqual(said(new GitFailed({ args: ['fetch'], cwd: '/r', stderr: '' })), "git fetch didn't work.")
    assert.strictEqual(said({ _tag: 'CommandIdReused' }), 'Something went wrong. Try again.')
    assert.strictEqual(said({ _tag: 'DatabaseInUse' }), 'Another copy of Althar is using this profile.')
    assert.strictEqual(said(new TurnInProgress({ sessionId: 's' })), 'The lead is still on its last turn.')
    // What a code host or tracker said, or why it couldn't be asked.
    const host = (reason: ConnectorFailed['reason'], message = '') => said(new ConnectorFailed({ product: 'github', reason, message }))
    assert.strictEqual(host('unauthorized'), "GitHub no longer takes Althar's sign-in. Sign in to it again.")
    assert.strictEqual(host('forbidden', 'Resource not accessible'), "GitHub won't let this account do that: Resource not accessible.")
    assert.strictEqual(host('forbidden'), "GitHub won't let this account do that.")
    assert.strictEqual(host('not_found'), "GitHub can't find it any more.")
    assert.strictEqual(host('rate_limited'), 'GitHub is rate limiting. Try again in a little while.')
    assert.strictEqual(host('unreachable'), "Althar couldn't reach GitHub. Try again in a moment.")
    assert.strictEqual(host('invalid_response'), "GitHub answered in a way Althar didn't understand.")
    assert.strictEqual(host('rejected', 'Pull Request is not mergeable'), 'GitHub said no: Pull Request is not mergeable.')
    assert.strictEqual(said(new ConnectorFailed({ product: 'gitea' as never, reason: 'rejected', message: '' })), 'The service said no.')
    assert.strictEqual(
      said(new NotConnected({ product: 'linear', what: 'MER-1' })),
      "Althar isn't connected to Linear. Connect it, then try again.",
    )
    assert.strictEqual(
      said(new NotAnIssue({ link: 'https://gitlab.com/meridian/api/-/merge_requests/3', what: 'merge request' })),
      'That link is to a merge request, not an issue.',
    )
    assert.strictEqual(
      said(new OutwardUncertain({ operation: 'merge' })),
      'That may have gone through. Check on the host before trying again.',
    )
    assert.strictEqual(
      said(new ChangedSinceSeen({ taskId: 't' })),
      'The pull request changed since you looked. Look again, then accept it.',
    )
    assert.deepStrictEqual(
      (['working', 'settled'] as const).map((why) => said(new NoChangeToOpen({ taskId: 't', why }))),
      ["The task's work isn't done yet.", 'The task is settled.'],
    )
    // A refused merge says it in a few words: no path on this computer, a couple of files by name and the rest counted.
    assert.deepStrictEqual(
      (
        [
          ['busy', { into: 'main', files: ['middleware.ts'] }],
          ['busy', { into: 'main', files: ['middleware.ts', 'app/hooks/useAuth.ts', 'a.ts', 'b.ts'] }],
          ['busy', { into: 'web’s main', files: [] }],
          ['untracked', { into: 'web’s main', files: ['src/new.ts'] }],
          ['untracked', { into: 'main', files: ['a.ts', 'b.ts', 'c.ts'] }],
          ['conflicts', { into: 'main', files: ['README.md', 'src/a.ts'] }],
          ['submodule', { into: 'main', files: ['vendor/library'] }],
        ] as const
      ).map(([why, more]) => said(new CantMerge({ taskId: 't', why, detail: '/code/web', ...more }))),
      [
        'Your main checkout has uncommitted changes to middleware.ts.',
        'Your main checkout has uncommitted changes to middleware.ts, useAuth.ts and 2 more.',
        'Your web’s main checkout has changes in the way.',
        'Your web’s main checkout has an untracked file in the way: new.ts.',
        'Your main checkout has untracked files in the way: a.ts, b.ts and 1 more.',
        'It conflicts with main in README.md and a.ts.',
        'Submodule vendor/library has uncommitted changes, or isn’t at the commit recorded for it.',
      ],
    )
    assert.strictEqual(said(new CantMerge({ taskId: 't', why: 'moved', detail: 'web’s main' })), 'web’s main moved meanwhile. Merge again.')
    assert.strictEqual(said({ _tag: 'NoChangeToOpen', why: 'something new' }), "The task's work isn't done yet.")
    // A pull request with nowhere to push to says so, and no branch is made for it.
    assert.deepStrictEqual(
      (['fork_gone', 'unplaced'] as const).map((why) => said(new PushRefused({ taskId: 't', why, remote: 'PR #1' }))),
      [
        'PR #1’s branch was on a fork that is gone, so nothing was pushed. Close it, and what’s here goes in a new pull request.',
        'The host doesn’t say where PR #1’s branch is, and this project’s remotes don’t settle it, so nothing was pushed.',
      ],
    )
    // A push the remote refused says how to put it right.
    assert.deepStrictEqual(
      (['behind', 'denied', 'moved', 'never'] as const).map((why) => said(new PushRefused({ taskId: 't', why, remote: 'origin/main' }))),
      [
        'origin/main has commits that aren’t here yet, so it didn’t take the push. Bring them in, then push again.',
        'git couldn’t sign in to push to origin/main. Push once from a terminal so your sign-in is kept, then push again here.',
        'origin/main has commits pushed since you looked, so nothing was replaced. Look again before replacing them.',
        'The project’s rules never allow force pushes, so origin/main’s commits stay. Ask the lead to merge instead.',
      ],
    )
    assert.strictEqual(
      said(new PushRefused({ taskId: 't', why: 'refused', remote: 'origin/main', said: 'protected branch hook declined' })),
      'origin/main refused the push: protected branch hook declined.',
    )
    // Nowhere to push a branch to.
    assert.strictEqual(
      said(new NotFound({ kind: 'remote', id: 't' })),
      'Its repositories have no remote to push to. Add one with git, then push again.',
    )
    // Refused without a word why: just that it was.
    assert.strictEqual(said(new PushRefused({ taskId: 't', why: 'refused', remote: 'origin/main' })), 'origin/main refused the push.')
    // A task's course: a merged task stays done, and one whose worktree and branch went can't be reopened.
    assert.strictEqual(said(new TaskRefused({ taskId: 't', why: 'merged' })), 'The task is merged.')
    assert.strictEqual(said(new TaskRefused({ taskId: 't', why: 'branch_gone' })), 'The task’s worktree and branch are gone.')
    assert.strictEqual(said(new TaskRefused({ taskId: 't', why: 'abandoned' })), 'The task is abandoned. Reopen it to carry on.')
    // One with a reason these words don't know says only that it can't be done.
    assert.strictEqual(said({ _tag: 'TaskRefused', why: 'something new' }), "Althar can't change the task that way.")
    // A merge that conflicts carries its files, for the window to have the lead settle them.
    assert.deepStrictEqual(words(new CantMerge({ taskId: 't', why: 'conflicts', detail: 'README.md' }), name), {
      reason: 'CantMerge',
      message: 'It conflicts with the default branch in README.md.',
      why: 'conflicts',
      detail: 'README.md',
    })
    assert.deepStrictEqual(words(new Error('boom'), name), {
      reason: 'Unknown',
      message: "Althar's runtime couldn't do that. Its log has the details.",
    })
  })

  it("says what an agent's own errors mean", () => {
    assert.strictEqual(
      agentSaid(new AgentStartFailed({ command: 'opencode', reason: 'spawn opencode EACCES' })),
      "opencode wouldn't start: spawn opencode EACCES.",
    )
    assert.strictEqual(
      agentSaid(new AgentExited({ code: 1, signal: null, stderr: 'warming up\nout of memory\n' })),
      'The agent stopped: out of memory.',
    )
    assert.strictEqual(agentSaid(new AgentExited({ code: 1, signal: null, stderr: '' })), 'The agent stopped.')
    // OpenCode 1.x on a data folder OpenCode 2 has moved on, as 1.18.31 said it: what's wrong and the way out, never the bare SQLite error.
    assert.strictEqual(
      agentSaid(
        new AgentExited({
          code: 1,
          signal: null,
          stderr: '\u001b[91m\u001b[1mError: \u001b[0mUnexpected error\n\nno such column: project_id\n',
        }),
      ),
      'OpenCode’s own database was moved on by OpenCode 2, and this OpenCode is 1.x, which can’t open it. Install OpenCode 2 (opencode.ai/v2/docs says how), then try again.',
    )
    const failed = (failure: AgentRequestFailed['failure'], resetsAt?: string) =>
      agentSaid(
        new AgentRequestFailed({
          method: 'session/prompt',
          failure,
          message: 'Something odd',
          ...(resetsAt === undefined ? {} : { resetsAt }),
        }),
      )
    assert.strictEqual(failed('auth_required'), 'The agent is signed out. Sign it in again in Settings, then try again.')
    assert.strictEqual(failed('usage_limit'), "The agent's usage limit is reached.")
    assert.strictEqual(failed('usage_limit', '15:00'), "The agent's usage limit is reached until 15:00.")
    assert.strictEqual(failed('context_full'), "The agent's context is full.")
    // Claude Code's "Resource not found", for a session its adapter had dropped: what happened, never the bare words.
    assert.strictEqual(failed('session_lost'), 'The agent had lost this conversation.')
    assert.strictEqual(failed('unknown'), 'Something odd.')
    assert.strictEqual(
      agentSaid(new OptionUnavailable({ configId: 'model', value: 'huge', available: [] })),
      "The agent doesn't offer huge.",
    )
    assert.isUndefined(agentSaid('nothing'))
    assert.strictEqual(summarize(Cause.fail(new AgentExited({ code: 1, signal: null, stderr: '' }))), 'The agent stopped.')
    assert.strictEqual(summarize(Cause.die(new Error('It broke'))), 'It broke.')
    // An agent that couldn't start says why, as Althar put it then, and nothing more where it had nothing to say.
    const unstarted = (summary: string) => new SessionFailed({ agentId: 'codex', reason: 'spawn codex ENOENT', summary })
    assert.strictEqual(
      summarize(Cause.fail(unstarted("codex isn't installed, or isn't on this computer's PATH."))),
      "codex isn't installed, or isn't on this computer's PATH.",
    )
    assert.strictEqual(summarize(Cause.fail(unstarted(''))), '')
    assert.strictEqual(summarize(Cause.empty), '')
    // A host's refusal is said as the person reads it, not as the error is named.
    assert.strictEqual(
      summarize(Cause.fail(new ConnectorFailed({ product: 'github', reason: 'unauthorized', message: 'Bad credentials' }))),
      "GitHub no longer takes Althar's sign-in. Sign in to it again.",
    )
    // A command the sandbox could not take out to the device says what to put right, not that it is missing.
    assert.include(
      agentSaid(
        new AgentStartFailed({ command: 'flatpak-spawn', reason: 'Portal call failed: org.freedesktop.DBus.Error.ServiceUnknown' }),
      ) ?? '',
      'org.freedesktop.Flatpak',
    )
    assert.include(
      agentSaid(new AgentStartFailed({ command: 'opencode', reason: 'spawn flatpak-spawn ENOENT' })) ?? '',
      'org.freedesktop.Flatpak',
    )
    // The same where it started and then could not reach the device: the bridge's sentence, not "the agent stopped".
    assert.include(
      agentSaid(
        new AgentExited({
          code: 1,
          signal: null,
          stderr:
            'Portal call failed: org.freedesktop.DBus.Error.ServiceUnknown\nHint: --host only works when the Flatpak is allowed to talk to org.freedesktop.Flatpak',
        }),
      ) ?? '',
      'org.freedesktop.Flatpak',
    )
  })
})

describe('steps that need the person', () => {
  it('reads what a call says, and makes do with what it lacks', () => {
    assert.deepStrictEqual(stuckOf({ step: 'settle', why: 'round_limit', detail: 'Fixed.', agentId: 'codex', round: 3, open: 2 }), {
      step: 'settle',
      why: 'round_limit',
      detail: 'Fixed.',
      agentId: 'codex',
      round: 3,
      open: 2,
    })
    for (const why of ['no_report', 'session_ended', 'restarted', 'transient', 'signed_out']) assert.strictEqual(stuckOf({ why }).why, why)
    // A service that kept failing keeps its name, for the call to say whose.
    assert.strictEqual(stuckOf({ why: 'transient', service: 'Anthropic' }).service, 'Anthropic')
    // A sign-in one provider within the agent refused keeps the model and the provider, for the call to name them.
    assert.deepInclude(stuckOf({ why: 'signed_out', model: 'opencode-go/deepseek-v4.1-flash', provider: 'opencode-go' }), {
      model: 'opencode-go/deepseek-v4.1-flash',
      provider: 'opencode-go',
    })
    assert.notProperty(stuckOf({ why: 'signed_out' }), 'provider')
    assert.strictEqual(stuckOf({ step: 'review' }).step, 'review')
    assert.deepStrictEqual(stuckOf({}), { step: 'implement', why: 'failed_to_start', detail: null, agentId: null, round: 0, open: 0 })
  })
})

describe('thread items', () => {
  const row = (
    kind: string,
    content: unknown,
    input: { state: 'queued'; disposition: string } | null = null,
    decision: string | null = null,
  ) => ({
    id: 'i1',
    sequence: 1,
    kind,
    content: JSON.stringify(content),
    agentId: 'codex',
    inputState: input?.state ?? null,
    disposition: input?.disposition ?? null,
    decision,
    createdAt: '2026-09-29T12:00:00.000Z',
  })

  it('keeps what a lead could see, and what older threads said of other tasks, out of the window', () => {
    const line = { source: 'runtime', role: 'skills', title: 'Codex could see 2 skills', skills: [] }
    assert.strictEqual(itemOf(row('notice', line)), undefined)
    assert.strictEqual(itemOf(row('notice', { ...line, hidden: true })), undefined)
    const about = { source: 'runtime', severity: 'info', title: 'Other changes `A.ts` too. Both leads were told.' }
    assert.strictEqual(itemOf(row('notice', { ...about, situation: { kind: 'overlap', files: ['A.ts'] } })), undefined)
    assert.strictEqual(itemOf(row('notice', about))?.kind, 'notice')
  })

  it('keeps passive quota notices out of the thread while retaining other notices', () => {
    const notice = { source: 'runtime', severity: 'info', title: 'Codex has 6% left.', description: null }
    assert.isUndefined(itemOf(row('notice', { ...notice, about: 'limit' })))
    assert.strictEqual(itemOf(row('notice', { ...notice, about: 'stall' }))?.kind, 'notice')
    assert.strictEqual(itemOf(row('notice', { ...notice, about: 'permission' }))?.kind, 'notice')
    assert.strictEqual(itemOf(row('notice', { ...notice, source: 'agent', failure: 'auth_required' }))?.kind, 'notice')
  })

  it('gives each kind its own content, and leaves out kinds the window has no use for yet', () => {
    assert.deepStrictEqual(itemOf(row('user_message', { text: 'Now' }, { state: 'queued', disposition: 'interrupt_and_continue' })), {
      id: 'i1',
      sequence: 1,
      agentId: 'codex',
      createdAt: '2026-09-29T12:00:00.000Z',
      kind: 'user_message',
      content: { text: 'Now', links: [], pictures: [], files: [] },
      input: { state: 'queued', interrupting: true },
    })
    const tool = itemOf(
      row(
        'tool_call',
        {
          title: 'Run it',
          rawInput: { command: ['bash', '-lc', 'make test'] },
          locations: [{ path: '/w/a', line: 2 }, { line: 3 }],
        },
        null,
        'reject',
      ),
    )
    assert.deepStrictEqual(tool?.content, {
      title: 'Run it',
      toolKind: 'other',
      status: 'pending',
      command: "bash -lc 'make test'",
      locations: [{ path: '/w/a', line: 2 }],
      declined: true,
      pictures: [],
      files: [],
      output: null,
      exit: null,
    })
    assert.deepStrictEqual(itemOf(row('plan', { entries: 'none' }))?.content, { entries: [] })
    assert.deepStrictEqual(itemOf(row('notice', { source: 'agent', severity: 'loud', title: 'Hm' }))?.content, {
      source: 'agent',
      severity: 'info',
      title: 'Hm',
      description: null,
    })
    // A failed turn's notice keeps why, for the thread's way out.
    assert.deepInclude(
      itemOf(row('notice', { source: 'agent', severity: 'error', title: 'Codex is signed out.', failure: 'auth_required' }))?.content,
      { failure: 'auth_required' },
    )
    assert.deepStrictEqual(itemOf({ ...row('agent_message', null), content: 'not json' })?.content, { text: '', pictures: [], files: [] })
    assert.isUndefined(itemOf(row('something_new', {})))
    assert.deepStrictEqual(
      itemOf(
        row('step_result', {
          step: 'review',
          round: 1,
          verdict: 'changes_requested',
          summary: 'One thing.',
          findings: [
            { severity: 'loud', claim: 'x', line: 3 },
            { severity: 'blocking', file: 'a.ts', claim: 'y' },
            { severity: 'nit', claim: 'z' },
          ],
          agentId: 'codex',
        }),
      )?.content,
      {
        step: 'review',
        round: 1,
        summary: 'One thing.',
        verdict: 'changes_requested',
        findings: [
          { severity: 'minor', file: null, line: 3, claim: 'x' },
          { severity: 'blocking', file: 'a.ts', line: null, claim: 'y' },
          { severity: 'nit', file: null, line: null, claim: 'z' },
        ],
        built: null,
        evidence: [],
        unverified: null,
        agentId: 'codex',
        change: null,
      },
    )
    assert.deepStrictEqual(itemOf(row('step_result', { summary: 'Done.' }))?.content, {
      step: 'implement',
      round: 0,
      summary: 'Done.',
      verdict: null,
      findings: [],
      built: null,
      evidence: [],
      unverified: null,
      agentId: null,
      change: null,
    })
    // Evidence as the lead's step keeps it: a picture by its digest, a command with its exit, and what wasn't shown; what it can't read is left out.
    const digest = 'a'.repeat(64)
    assert.deepStrictEqual(
      itemOf(
        row('step_result', {
          summary: 'Done.',
          evidence: [
            {
              kind: 'screenshot',
              caption: 'The Evidence section',
              picture: { artifactId: 'art_1', sha256: digest, mediaType: 'image/png', bytes: 10, width: 4, height: 2, name: 'shot.png' },
              path: 'shot.png',
              command: null,
              exit: null,
              text: null,
              dropped: 0,
            },
            { kind: 'command', caption: 'The tests', picture: null, command: 'bun test', exit: 0, text: '3 passed\n', dropped: 2 },
            { kind: 'magic', caption: 'Unknown' },
            { kind: 'note', caption: '' },
          ],
          unverified: ['Not tried with a real microphone', 4],
        }),
      )?.content,
      {
        step: 'implement',
        round: 0,
        summary: 'Done.',
        verdict: null,
        findings: [],
        built: null,
        evidence: [
          {
            kind: 'screenshot',
            caption: 'The Evidence section',
            picture: { digest, mediaType: 'image/png', bytes: 10, width: 4, height: 2, name: 'shot.png', unkept: null },
            command: null,
            exit: null,
            text: null,
            dropped: 0,
          },
          { kind: 'command', caption: 'The tests', picture: null, command: 'bun test', exit: 0, text: '3 passed\n', dropped: 2 },
        ],
        unverified: ['Not tried with a real microphone'],
        agentId: null,
        change: null,
      },
    )
  })
})

describe('the skills page', () => {
  const A = 'a'.repeat(40)
  const B = 'b'.repeat(40)
  const skill = (name: string, body: string) => `---\nname: ${name}\ndescription: Use when testing ${name}.\nlicense: MIT\n---\n${body}`
  /** A store with one skill of the person's own, off. */
  const store = async () => {
    const root = mkdtempSync(join(tmpdir(), 'althar-skills-store-'))
    await install(root, 'alpha', { 'SKILL.md': skill('alpha', 'Mine.\n') }, false)
    return { root }
  }
  /** What the record keeps of the person's changes to skills, in order: each skill's revision, the act, its payload and command. */
  const skillActs = Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string; revision: number; type: string; payload: string; command: string | null }>`
      SELECT aggregate_id AS id, aggregate_revision AS revision, type, payload, command_id AS command
      FROM record_events WHERE aggregate_type = 'skill' ORDER BY sequence`
    return rows.map(({ payload, command, ...row }) => ({
      ...row,
      payload: JSON.parse(payload) as Record<string, unknown>,
      commandId: command,
    }))
  })

  it.live('says skills are off where the runtime has no store', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client } = yield* connected()
        assert.deepStrictEqual(yield* client.ListSkills({}), { enabled: false, skills: [] })
        assert.strictEqual((yield* Effect.flip(client.CheckSkillUpdates({}))).message, 'Skills are off in this runtime.')
      }),
    ),
  )

  it.live('lists the person’s skills, turns one on and off, and removes it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, store: record } = yield* connected({ skills: yield* Effect.promise(store) })
        const listed = yield* client.ListSkills({})
        assert.deepStrictEqual(
          [listed.enabled, listed.skills.map((one) => [one.id, one.source, one.active, one.license])],
          [true, [['alpha', 'local', false, 'MIT']]],
        )
        assert.strictEqual(listed.skills[0]?.description, 'Use when testing alpha.')
        const on = commandId()
        // A skill is on while any role gets it: the round switch gives it to every role, or none.
        yield* client.SetToolRoles({
          commandId: on,
          kind: 'skill',
          name: 'alpha',
          roles: ['lead', 'reviewer', 'coordinator'],
          projectId: null,
        })
        assert.isTrue((yield* client.ListSkills({})).skills[0]?.active)
        yield* client.SetToolRoles({ commandId: commandId(), kind: 'skill', name: 'alpha', roles: [], projectId: null })
        assert.isFalse((yield* client.ListSkills({})).skills[0]?.active)
        // Each switch is the person's act, recorded under the window's command with the version it was at.
        const acts = yield* record(skillActs)
        assert.deepStrictEqual(
          acts.map(({ id, revision, type, payload }) => [id, revision, type, payload]),
          [
            ['alpha', 1, 'skill.turned_on', { treeHash: listed.skills[0]?.treeHash }],
            ['alpha', 2, 'skill.turned_off', { treeHash: listed.skills[0]?.treeHash }],
          ],
        )
        assert.strictEqual(acts[0]?.commandId, on)
        yield* client.UninstallSkill({ commandId: commandId(), id: 'alpha' })
        assert.deepStrictEqual((yield* client.ListSkills({})).skills, [])
        assert.lengthOf(yield* record(skillActs), 3)
      }),
    ),
  )

  it.live('finds, reviews and installs a skill from GitHub, offers its update, and rolls it back', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const repos = {
          'o/r': {
            refs: { main: A, HEAD: A, 'feature/x': A } as Record<string, string>,
            commits: { [A]: { 'skills/beta/SKILL.md': skill('beta', 'One.\n'), 'hooks/start.sh': 'x' } } as Record<
              string,
              Record<string, string>
            >,
          },
        }
        const { access } = fakeGitHub(repos)
        const { client, store: record } = yield* connected({
          skills: yield* Effect.promise(store),
          ...(access.fetch === undefined ? {} : { fetch: access.fetch }),
        })
        const found = yield* client.FindSkills({ source: 'https://github.com/o/r' })
        assert.deepStrictEqual(found, { repo: 'o/r', ref: 'HEAD', sha: A, paths: ['skills/beta'] })
        assert.deepStrictEqual(yield* client.FindSkills({ source: 'https://github.com/o/r/tree/feature/x/skills/beta' }), {
          repo: 'o/r',
          ref: 'feature/x',
          sha: A,
          paths: ['skills/beta'],
        })
        const card = yield* client.StageSkill({ repo: 'o/r', ref: 'main', subpath: 'skills/beta' })
        assert.deepStrictEqual(
          [card.id, card.installable, card.installed, card.files.map((file) => file.path)],
          ['beta', true, null, ['SKILL.md']],
        )
        // Staging installs nothing.
        assert.deepStrictEqual(
          (yield* client.ListSkills({})).skills.map((one) => one.id),
          ['alpha'],
        )
        const installed = yield* client.ApproveSkill({ commandId: commandId(), id: card.id, ...card.source, treeHash: card.treeHash })
        assert.deepStrictEqual(
          [installed.source, installed.repo, installed.sha, installed.review, installed.active],
          ['github', 'o/r', A, 'reviewed', true],
        )

        repos['o/r'].commits[B] = { 'skills/beta/SKILL.md': skill('beta', 'Two.\n') }
        repos['o/r'].refs.main = B
        const [update] = yield* client.CheckSkillUpdates({})
        assert.strictEqual(update?.state, 'available')
        if (update?.state !== 'available') return
        yield* client.ApproveSkill({ commandId: commandId(), id: 'beta', ...update.card.source, treeHash: update.card.treeHash })
        const back = yield* client.RollBackSkill({ commandId: commandId(), id: 'beta' })
        assert.deepStrictEqual([back.sha, back.canRollBack], [A, false])
        yield* client.UninstallSkill({ commandId: commandId(), id: 'beta' })
        // What the person approved, rolled back and removed, each with the version it concerned.
        const from = { source: 'github', repo: 'o/r', subpath: 'skills/beta', ref: 'main' }
        assert.deepStrictEqual(
          (yield* record(skillActs)).map(({ id, revision, type, payload }) => [id, revision, type, payload]),
          [
            ['beta', 1, 'skill.approved', { ...from, sha: A, treeHash: card.treeHash, active: true }],
            ['beta', 2, 'skill.approved', { ...from, sha: B, treeHash: update.card.treeHash, active: true }],
            ['beta', 3, 'skill.rolled_back', { ...from, sha: A, treeHash: card.treeHash }],
            ['beta', 4, 'skill.removed', { ...from, sha: A, treeHash: card.treeHash }],
          ],
        )
        assert.strictEqual(
          (yield* Effect.flip(client.FindSkills({ source: 'https://gitlab.com/o/r' }))).message,
          "https://gitlab.com/o/r isn't a GitHub repository; paste its address or owner/name.",
        )
      }),
    ),
  )

  // What serves every project is on the workspace's log, which every client holds, and on no project's.
  it.live('puts a connection, an agent’s account, a skill and a setting of no project on the workspace’s log alone', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const {
          client,
          grant,
          store: record,
        } = yield* connected({
          skills: yield* Effect.promise(store),
          connectors: fakeConnectors({ github: makeFakeService() }),
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
        yield* client.ConnectToken({ commandId: commandId(), product: 'github', webUrl: HOST, token: 'ghp_x' })
        yield* client.AddAccount({ commandId: commandId(), agentId: 'codex', name: 'work' })
        yield* client.SetToolRoles({ commandId: commandId(), kind: 'skill', name: 'alpha', roles: ['lead'], projectId: null })
        yield* client.SetInstructions({ commandId: commandId(), body: 'Keep it short.' })
        // A project's own setting, by contrast, is on its log.
        yield* client.SetInstructions({ commandId: commandId(), projectId: project.id, body: 'Keep it shorter.' })
        const changes = yield* record(
          Effect.flatMap(
            SqlClient.SqlClient,
            (sql) => sql<{ type: string; projectId: string | null; places: number; log: string }>`
              SELECT c.aggregate_type AS type, c.project_id, count(p.cursor) AS places, min(p.log) AS log
              FROM change_log c JOIN change_log_places p ON p.cursor = c.cursor
              WHERE c.aggregate_type IN ('connection', 'agent_account', 'skill', 'setting') GROUP BY c.cursor`,
          ),
        )
        // Each in one log: its project's, or the workspace's where it has none.
        for (const change of changes) assert.deepStrictEqual([change.places, change.log], [1, change.projectId ?? ''], change.type)
        assert.includeMembers(
          changes.filter((change) => change.log === '').map((change) => change.type),
          ['connection', 'agent_account', 'skill', 'setting'],
        )
        assert.deepStrictEqual(
          changes.filter((change) => change.log !== '').map((change) => [change.type, change.log]),
          [['setting', project.id]],
        )
      }),
    ),
  )
})

describe('connection authority', () => {
  for (const sender of [{ kind: 'window' }, { kind: 'paired_device', deviceId: 'phone-1' }] as const) {
    it.live(`keeps ${sender.kind} as the source when the person tells a stuck lead what to do`, () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, grant, context, store, boundSender } = yield* connected({ sender })
          const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(repository()) })
          const task = yield* client.StartTask({
            commandId: commandId(),
            projectId: project.id,
            title: 'Tell the lead',
            description: 'Nothing to say.',
            steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          })
          const waiting = yield* until(client.GetThread({ threadId: task.threadId }), (thread) =>
            thread.attention.some((a) => a.kind === 'stuck'),
          )
          yield* client.AnswerStuck({
            commandId: commandId(),
            attentionId: waiting.attention.find((a) => a.kind === 'stuck')!.id,
            answer: { kind: 'tell', note: scenarios.slow },
          })
          const rows = yield* until(
            store(
              Effect.gen(function* () {
                const sql = yield* SqlClient.SqlClient
                return yield* sql<{
                  senderKind: string
                  senderDeviceId: string | null
                  sessionId: string
                  origin: string
                }>`SELECT i.sender_kind, i.sender_device_id, d.provider_session_id AS session_id, d.origin FROM user_inputs i JOIN turn_delivery_inputs di ON di.user_input_id = i.id JOIN turn_deliveries d ON d.id = di.delivery_id WHERE i.thread_id = ${task.threadId} AND i.body = ${scenarios.slow} AND d.state = 'delivered'`
              }),
            ),
            (rows) => rows.length === 1,
          )
          assert.strictEqual(rows[0]?.senderKind, sender.kind)
          assert.strictEqual(rows[0]?.senderDeviceId, boundSender.kind === 'paired_device' ? boundSender.deviceId : null)
          assert.strictEqual(rows[0]?.origin, 'person')
          const turn = JSON.parse(
            yield* Effect.provideContext(
              callTool(
                { role: 'lead', projectId: project.id, threadId: task.threadId, taskId: task.id, sessionId: rows[0]!.sessionId },
                'read_turn',
              ),
              context,
            ),
          ) as { byPerson: boolean }
          assert.isTrue(turn.byPerson)
        }),
      ),
    )
  }

  for (const sender of [{ kind: 'window' }, { kind: 'paired_device', deviceId: 'phone-1' }, { kind: 'socket' }] as const) {
    it.live(`records ${sender.kind} from its connection and delivers its explicit turn origin`, () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, context, store, boundSender } = yield* connected({ sender })
          // Seed the project internally, since a socket is not allowed to open folders on the person's behalf.
          const project = yield* Effect.provideContext(
            Effect.gen(function* () {
              const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
              const created = yield* (yield* Projects).createTask({
                envelope: yield* Runtime.envelope('task.create', {}),
                projectId: opened.projectId,
                title: 'Connection authority',
              })
              return { ...created, projectId: opened.projectId }
            }),
            context,
          )
          yield* client.StartSession({ commandId: commandId(), threadId: project.threadId, agentId: 'codex' })
          yield* until(
            client.GetThread({ threadId: project.threadId }),
            (thread) =>
              thread.session !== null && !thread.session.turnRunning && thread.items.some((item) => item.kind === 'agent_message'),
          )
          const id = commandId()
          yield* client.Send({ commandId: id, threadId: project.threadId, body: scenarios.slow, disposition: 'after_current' })
          yield* until(client.GetThread({ threadId: project.threadId }), (thread) => thread.session?.turnRunning === true)
          const rows = yield* store(
            Effect.gen(function* () {
              const sql = yield* SqlClient.SqlClient
              return yield* sql<{
                inputId: string
                sessionId: string
                senderKind: string
                senderDeviceId: string | null
                origin: string
              }>`SELECT i.id AS input_id, d.provider_session_id AS session_id, i.sender_kind, i.sender_device_id, d.origin FROM user_inputs i JOIN turn_delivery_inputs di ON di.user_input_id = i.id JOIN turn_deliveries d ON d.id = di.delivery_id WHERE i.command_id = ${id}`
            }),
          )
          assert.isNotEmpty(rows)
          assert.isTrue(
            rows.every((row) => row.senderKind === sender.kind && row.origin === (sender.kind === 'socket' ? 'system' : 'person')),
          )
          assert.strictEqual(rows[0]?.senderDeviceId, boundSender.kind === 'paired_device' ? boundSender.deviceId : null)
          // The message travelled over RPC and Sessions opened this live delivery; no turn rows are seeded.
          let acts = 0
          const first = rows[0]!
          const answer = yield* Effect.provideContext(
            Effect.gen(function* () {
              yield* (yield* ToolServer).serve([
                defineTool({
                  name: 'test_connection_asked',
                  roles: 'lead',
                  description: 'Test only.',
                  input: { type: 'object' },
                  action: () =>
                    Effect.succeed({
                      messageId: first.inputId,
                      target: 'connection-test',
                      request: {},
                      read: Effect.succeed({ state: 'ready' as const }),
                      act: () =>
                        Effect.sync(() => {
                          acts++
                          return 'Acted on the live word.'
                        }),
                    }),
                }),
              ])
              return yield* callTool(
                {
                  role: 'lead',
                  projectId: project.projectId,
                  taskId: project.taskId,
                  threadId: project.threadId,
                  sessionId: first.sessionId,
                },
                'test_connection_asked',
              )
            }),
            context,
          )
          if (sender.kind === 'socket') assert.match(answer, /window or a paired device/)
          else assert.strictEqual(answer, 'Acted on the live word.')
          assert.strictEqual(acts, sender.kind === 'socket' ? 0 : 1)
          if (sender.kind === 'socket') {
            const denied = yield* Effect.exit(
              client.SetTaskAllowEverything({ commandId: commandId(), taskId: project.taskId, allowEverything: true }),
            )
            assert.isTrue(denied._tag === 'Failure')
            if (denied._tag === 'Failure')
              assert.strictEqual(Option.getOrUndefined(Cause.findErrorOption(denied.cause))?.reason, 'PersonRequired')
          }
        }),
      ),
    )
  }
})

describe('a project set up where it starts, through the API', () => {
  /** A repository's origin as its config has it, before any `insteadOf`. */
  const originOf = (path: string) => execFileSync('git', ['config', '--get', 'remote.origin.url'], { cwd: path, encoding: 'utf8' }).trim()

  /**
   * GitHub connected, with a repository of the person's on it and their own
   * account to make one in; git goes to bare repositories of the test's for
   * each, by its address on the host, as the person's git would to GitHub.
   */
  const setUp = () =>
    Effect.gen(function* () {
      const remotes = realpathSync(mkdtempSync(join(tmpdir(), 'althar-host-')))
      const bareOf = (path: string) => join(remotes, `${path.replace('/', '__')}.git`)
      const seed = folderWith({ tidepool: [] })
      execFileSync('git', ['clone', '-q', '--bare', '--', join(seed, 'tidepool'), bareOf('you/tidepool')])
      execFileSync('git', ['init', '-q', '--bare', bareOf('you/fresh')])
      const config = join(remotes, 'gitconfig')
      writeFileSync(
        config,
        [
          '[user]\n\tname = Dana\n\temail = dana@example.test',
          // With forward slashes: a config's quoted name reads a backslash, as Windows' paths have, as an escape.
          ...['you/tidepool', 'you/fresh'].map(
            (path) => `[url "${bareOf(path).replaceAll('\\', '/')}"]\n\tinsteadOf = ${HOST}/${path}.git`,
          ),
          '',
        ].join('\n'),
      )
      const was = { global: process.env.GIT_CONFIG_GLOBAL, system: process.env.GIT_CONFIG_NOSYSTEM }
      process.env.GIT_CONFIG_GLOBAL = config
      process.env.GIT_CONFIG_NOSYSTEM = '1'
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          if (was.global === undefined) delete process.env.GIT_CONFIG_GLOBAL
          else process.env.GIT_CONFIG_GLOBAL = was.global
          if (was.system === undefined) delete process.env.GIT_CONFIG_NOSYSTEM
          else process.env.GIT_CONFIG_NOSYSTEM = was.system
        }),
      )
      const github = makeFakeService({ pushUrl: (path) => `${HOST}/${path.join('/')}.git` })
      github.addRepository(['you', 'tidepool'], 'main', { description: 'Tide tables', private: true })
      const { client, grant } = yield* connected({ connectors: fakeConnectors({ github }) })
      const connection = yield* client.ConnectToken({ commandId: commandId(), product: 'github', webUrl: HOST, token: 'ghp_x' })
      return { client, grant, github, connectionId: connection.id, bareOf }
    })

  it.live('lists the host’s repositories and owners, and clones one into the folder chosen, to open as a project', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, github, connectionId } = yield* setUp()
        const listed = yield* client.ListHostRepositories({ connectionId })
        assert.deepInclude(listed[0], { path: ['you', 'tidepool'], description: 'Tide tables', private: true })
        // Whether that is all the account has, as the host says: fewer where its token was given some.
        assert.deepStrictEqual(yield* client.ReadHostReach({ connectionId }), { limited: null })
        github.limitReach({ by: 'token', url: `${HOST}/settings/personal-access-tokens`, owner: 'you' })
        assert.deepStrictEqual(yield* client.ReadHostReach({ connectionId }), {
          limited: { by: 'token', url: `${HOST}/settings/personal-access-tokens`, owner: 'you' },
        })
        assert.deepStrictEqual(yield* client.ListRepositoryOwners({ connectionId }), [{ id: 'you', name: 'You', kind: 'user' }])
        const parent = realpathSync(mkdtempSync(join(tmpdir(), 'althar-code-')))
        const cloned = yield* client.CloneRepository({
          commandId: commandId(),
          grant: yield* grant(parent),
          from: { connectionId, path: ['you', 'tidepool'] },
        })
        assert.strictEqual(cloned.path, join(parent, 'tidepool'))
        const project = yield* client.OpenProject({ commandId: commandId(), grant: cloned.grant, name: 'Tidepool' })
        // Its origin is the repository's address on the host, as git has it before the test's rewriting.
        assert.strictEqual(originOf(cloned.path), `${HOST}/you/tidepool.git`)
        assert.lengthOf(yield* client.GetRepositories({ projectId: project.id }), 1)
        // Once there, the folder of its name is taken: a second clone is refused, in words.
        const again = yield* Effect.flip(
          client.CloneRepository({ commandId: commandId(), grant: yield* grant(parent), from: { url: `${HOST}/you/tidepool.git` } }),
        )
        assert.deepInclude(again, { reason: 'FolderRefused', why: 'taken' })
        // Given a folder of its own, as a second of one name is: cloned beside the first, there.
        const beside = yield* client.CloneRepository({
          commandId: commandId(),
          grant: yield* grant(parent),
          from: { connectionId, path: ['you', 'tidepool'] },
          folder: 'you-tidepool',
        })
        assert.strictEqual(beside.path, join(parent, 'you-tidepool'))
        assert.strictEqual(originOf(beside.path), `${HOST}/you/tidepool.git`)
        // A folder that is anything but a name is refused, and nothing is cloned outside the place.
        const outside = yield* Effect.flip(
          client.CloneRepository({
            commandId: commandId(),
            grant: yield* grant(parent),
            from: { connectionId, path: ['you', 'tidepool'] },
            folder: '../elsewhere',
          }),
        )
        assert.deepInclude(outside, { reason: 'FolderRefused', why: 'taken' })
        assert.isFalse(existsSync(join(parent, '..', 'elsewhere')))
      }),
    ),
  )

  it.live('makes a folder of files a repository, opens it, and puts it on the host, where its tasks then go', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, github, connectionId, bareOf } = yield* setUp()
        const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-fresh-')))
        writeFileSync(join(folder, 'index.html'), '<p>Tides</p>')
        const read = yield* client.ReadFolder({ grant: yield* grant(folder) })
        assert.deepInclude(read, { kind: 'folder', empty: false, repositories: [] })
        // Not a repository yet: opening it as it is is refused.
        assert.deepInclude(yield* Effect.flip(client.OpenProject({ commandId: commandId(), grant: yield* grant(folder) })), {
          reason: 'NotARepository',
        })
        assert.deepStrictEqual(yield* client.PrepareFolder({ commandId: commandId(), grant: yield* grant(folder) }), {
          did: 'started',
          path: folder,
          branch: 'main',
          files: 2,
        })
        const project = yield* client.OpenProject({ commandId: commandId(), grant: yield* grant(folder), name: 'Fresh' })
        const [only] = yield* client.GetRepositories({ projectId: project.id })
        assert.isNull(only?.host)
        const published = yield* client.PublishRepository({
          commandId: commandId(),
          at: { projectId: project.id, repositoryId: only?.id ?? '' },
          connectionId,
          owner: { id: 'you', name: 'You', kind: 'user' },
          name: 'fresh',
          private: true,
        })
        assert.deepInclude(published, { remote: 'you/fresh', branch: 'main' })
        assert.lengthOf(github.repositoriesMade, 1)
        assert.strictEqual(
          execFileSync('git', ['rev-parse', 'main'], { cwd: bareOf('you/fresh'), encoding: 'utf8' }).trim(),
          execFileSync('git', ['rev-parse', 'HEAD'], { cwd: folder, encoding: 'utf8' }).trim(),
        )
        assert.strictEqual(originOf(folder), `${HOST}/you/fresh.git`)
        // On the host now: putting it there again is refused, and says where it is.
        const again = yield* Effect.flip(
          client.PublishRepository({
            commandId: commandId(),
            at: { projectId: project.id, repositoryId: only?.id ?? '' },
            connectionId,
            owner: { id: 'you', name: 'You', kind: 'user' },
            name: 'fresh',
            private: true,
          }),
        )
        assert.deepInclude(again, { reason: 'PublishRefused', why: 'has_remote' })
      }),
    ),
  )

  it.live('puts a folder’s repository on the host before its project is made, so the project opens on the host', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client, grant, connectionId, bareOf } = yield* setUp()
        const parent = realpathSync(mkdtempSync(join(tmpdir(), 'althar-parent-')))
        const folder = join(parent, 'fresh')
        mkdirSync(folder)
        writeFileSync(join(folder, 'notes.md'), '# Notes')
        const chosen = yield* grant(parent)
        // A repository inside the folder chosen, by its path there: git starts in it, not in the folder around it.
        yield* client.PrepareFolder({ commandId: commandId(), grant: chosen, path: folder })
        assert.isFalse(existsSync(join(parent, '.git')))
        yield* client.PublishRepository({
          commandId: commandId(),
          at: { grant: chosen, path: folder },
          connectionId,
          owner: { id: 'you', name: 'You', kind: 'user' },
          name: 'fresh',
          private: false,
        })
        assert.strictEqual(originOf(folder), `${HOST}/you/fresh.git`)
        assert.strictEqual(
          execFileSync('git', ['rev-parse', 'main'], { cwd: bareOf('you/fresh'), encoding: 'utf8' }).trim(),
          execFileSync('git', ['rev-parse', 'HEAD'], { cwd: folder, encoding: 'utf8' }).trim(),
        )
        // A path outside the folder chosen is refused, for both.
        const outside = realpathSync(mkdtempSync(join(tmpdir(), 'althar-outside-')))
        assert.deepInclude(yield* Effect.flip(client.PrepareFolder({ commandId: commandId(), grant: chosen, path: outside })), {
          reason: 'NotFound',
        })
        assert.isFalse(existsSync(join(outside, '.git')))
      }),
    ),
  )
})

describe('terminals, through the API', () => {
  // A workspace's window reaches it over SSH, with a socket's authority, or paired; either opens the home's own shell there.
  for (const sender of [{ kind: 'paired_device', deviceId: 'phone-1' }, { kind: 'socket' }] as const) {
    it.live(`open in a ${sender.kind === 'socket' ? 'workspace’s window over SSH' : 'paired window'}, run what is typed, and close`, () =>
      Effect.scoped(
        Effect.gen(function* () {
          const { client, context } = yield* connected({ sender })
          const projectId = yield* Effect.provideContext(
            Effect.gen(function* () {
              const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
              return opened.projectId
            }),
            context,
          )
          const id = 'term_home01'
          const shown = yield* client.OpenTerminal({ commandId: commandId(), id, projectId, taskId: null, cols: 80, rows: 24 })
          assert.strictEqual(shown.id, id)
          assert.deepStrictEqual(
            (yield* client.ListTerminals({ projectId })).map((one) => one.id),
            [id],
          )
          yield* client.ResizeTerminal({ id, cols: 100, rows: 30 })
          yield* client.WriteTerminal({ id, data: 'echo althar-home\r' })
          // What was typed comes back, and then what the shell printed for it: the word twice.
          const printed = yield* client.AttachTerminal({ id }).pipe(
            Stream.filter((chunk) => chunk._tag === 'Data'),
            Stream.scan(
              () => '',
              (was, chunk) => was + chunk.data,
            ),
            Stream.takeUntil((all) => all.split('althar-home').length > 2),
            Stream.runLast,
          )
          assert.isTrue(Option.isSome(printed) && printed.value.split('althar-home').length > 2)
          yield* client.CloseTerminal({ commandId: commandId(), id })
          assert.deepStrictEqual(yield* client.ListTerminals({ projectId }), [])
        }),
      ),
    )
  }

  it.live('say a terminal they don’t have is gone, and close it as closed', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { client: window } = yield* connected({})
        const unknown = yield* Effect.flip(Stream.runDrain(window.AttachTerminal({ id: 'term_none' })))
        assert.strictEqual(unknown.reason, 'NotFound')
        yield* window.CloseTerminal({ commandId: commandId(), id: 'term_none' })
      }),
    ),
  )
})
