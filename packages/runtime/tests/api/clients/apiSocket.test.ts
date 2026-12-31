import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { API_VERSION, Api, clientProtocol, emitterPort, type FeedPosition, type FeedPositions, type HeardEvent } from '@althar/contracts'
import type { AggregateType, ProjectId } from '@althar/domain'
import { Ledger } from '@althar/persistence-sqlite'
import { makeFakeService } from '@althar/connectors/testing'
import { holds, SCREENSHOT_PNG } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Fiber, Layer, Queue, Schema, Scope, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { LocalApiEndpoint, authenticateApiClient, openApiSocket } from '@althar/transport-node'

import { services } from '../../../src/api/api'
import { listenLocalApi } from '../../../src/api/clients/apiSocket'
import { artifactPath } from '../../../src/kit/files/artifactFiles'
import { ClientIdentities } from '../../../src/api/clients/identities'
import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { wirePositions } from '../../../src/read/queries/feed'
import * as Runtime from '../../../src/runtime'
import { Secrets } from '../../../src/connections/secrets'
import { callTool, fakeAgents, fakeConnectors, HOST, repository, ROOMY, settle, until } from '../../support/support'

const commandId = () => `cmd_${randomBytes(16).toString('hex')}`
const options = {
  database: ':memory:',
  worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-socket-work-')),
  appVersion: 'test',
  deviceName: 'Host',
  agents: fakeAgents(),
  secrets: Secrets.memory(),
  connectors: fakeConnectors({}),
  busy: { machine: ROOMY },
}
const environment = services(options)

const client = (port: Parameters<typeof clientProtocol>[0]) =>
  Effect.gen(function* () {
    const protocol = yield* Layer.build(clientProtocol(port))
    return yield* RpcClient.make(Api).pipe(Effect.provideContext(protocol))
  })

/** A client of the workspace's API over its socket, as a window on another computer has, with the launch secret. */
const overSocket = Effect.gen(function* () {
  const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
  const port = yield* openApiSocket(endpoint.address)
  yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
  return yield* client(port)
})

/** A project made straight in the store, with no change of its own: its id. */
const project = (name: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { personId } = yield* Instance
    const id = `proj_${randomBytes(16).toString('hex')}`
    yield* sql`INSERT INTO projects ${sql.insert({ id, name, slug: `${name.toLowerCase()}-${id.slice(-6)}`, createdByActorId: personId, createdAt: '2026-12-09T01:00:00.000Z' })}`
    return id
  })

/** A change on the feed as the ledger writes one: of a project, or of none, by the id of what changed. */
const changeOf = (projectId: string | undefined, aggregateId: string, aggregateType: AggregateType = 'thread_item') =>
  Effect.flatMap(Ledger, (ledger) =>
    ledger.notify({
      ...(projectId === undefined ? {} : { projectId: projectId as ProjectId }),
      aggregateType,
      aggregateId,
      aggregateRevision: 1,
    }),
  )

/**
 * Each project's own calls said by the card watcher, as it says them the first time a change of no task comes in a
 * project since Althar started (cardWatcher.ts): a `card` on the project's log, which lands whenever the watcher's round
 * comes. Settled before a test reads where the logs stand, it takes none of the places the test counts after.
 */
const callsSaid = (...projects: ReadonlyArray<string>) =>
  Effect.andThen(
    Effect.forEach(projects, (projectId) => changeOf(projectId, `said_${projectId}`), { discard: true }),
    settle(),
  )

/** Where `positions` stand in each log, by the log. */
const placesOf = (positions: FeedPositions) => (log: string) => positions.logs.find((place) => place.log === log)?.sequence ?? 0

/** An event heard, as a test says it: a change by its log, place and what changed; a log to read again by why, and where it goes on. */
type Told = readonly ['changed', string, number, string] | readonly ['restart', string, string, number | null]

/**
 * What a watch hears, from now until the test ends: the next `n` changes of the test's own making (made by `changeOf`, or
 * a project's own) and logs to read again, as they come; and the place it last heard in each log, as a client keeps it.
 * Not a project's calls, which the card watcher says on its log as its first change of no task comes (`card`), when it
 * comes to it.
 */
const hearing = <E>(stream: Stream.Stream<HeardEvent, E>, workspaceId = '') =>
  Effect.gen(function* () {
    const heard = yield* Queue.unbounded<Told>()
    const kept = new Map<string, FeedPosition>()
    yield* Effect.forkScoped(
      Stream.runForEach(stream, (event) => {
        if (event._tag === 'Changed') {
          kept.set(event.log, { log: event.log, sequence: event.sequence, checkpoint: event.checkpoint })
          return /^(x_|proj_)/.test(event.aggregateId) && event.aggregateType !== 'card'
            ? Queue.offer(heard, ['changed', event.log, event.sequence, event.aggregateId])
            : Effect.void
        }
        if (event._tag === 'SnapshotRequired') {
          if (event.position !== null) kept.set(event.log, event.position)
          return Queue.offer(heard, ['restart', event.log, event.why, event.position?.sequence ?? null])
        }
        return Effect.void
      }),
    )
    return {
      next: (n: number) =>
        Effect.timeout(
          Effect.forEach(Array.from({ length: n }), () => Queue.take(heard)),
          '10 seconds',
        ),
      positions: (): FeedPositions => ({ workspaceId, logs: [...kept.values()] }),
    }
  })

describe('the authenticated private API', () => {
  it.live('never signs a challenge for another workspace, device or API version', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workspaceId = `home_${'1'.repeat(32)}`
        const deviceId = `dev_${'2'.repeat(32)}`
        const challenge = {
          protocol: 1,
          workspaceId,
          deviceId,
          apiVersion: API_VERSION,
          nonce: 'A'.repeat(43),
          expiresAt: Date.now() + 30_000,
        }
        for (const changed of [
          { workspaceId: `home_${'3'.repeat(32)}` },
          { deviceId: `dev_${'4'.repeat(32)}` },
          { apiVersion: API_VERSION + 1 },
        ]) {
          const channel = new MessageChannel()
          yield* Effect.addFinalizer(() =>
            Effect.sync(() => {
              channel.port1.close()
              channel.port2.close()
            }),
          )
          channel.port1.on('message', () => channel.port1.postMessage({ ...challenge, ...changed }))
          let signed = false
          const refused = yield* Effect.flip(
            authenticateApiClient(emitterPort(channel.port2), workspaceId, {
              kind: 'device',
              deviceId,
              sign: () =>
                Effect.sync(() => {
                  signed = true
                  return 'A'.repeat(86)
                }),
            }),
          )
          assert.strictEqual(refused.reason, 'AuthenticationFailed')
          assert.isFalse(signed)
        }
      }),
    ),
  )

  it.live('rejects a successful handshake for another workspace or version, or one that upgrades launch-secret authority', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const workspaceId = `home_${'1'.repeat(32)}`
        const identity = { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' }
        for (const changed of [
          { identity: { ...identity, workspaceId: `home_${'4'.repeat(32)}` } },
          { apiVersion: API_VERSION + 1 },
          { identity: { ...identity, role: 'window' } },
        ]) {
          const channel = new MessageChannel()
          yield* Effect.addFinalizer(() =>
            Effect.sync(() => {
              channel.port1.close()
              channel.port2.close()
            }),
          )
          channel.port1.on('message', () =>
            channel.port1.postMessage({ type: 'Authenticated', identity, apiVersion: API_VERSION, ...changed }),
          )
          const refused = yield* Effect.flip(
            authenticateApiClient(emitterPort(channel.port2), workspaceId, { kind: 'secret', secret: '0'.repeat(64) }),
          )
          assert.strictEqual(refused.reason, 'AuthenticationFailed')
        }
      }),
    ),
  )

  it.live.skipIf(process.platform === 'win32')('refuses a symlink in place of its private endpoint directory', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
      const external = mkdtempSync(join(tmpdir(), 'althar-api-external-'))
      symlinkSync(external, join(profile, 'api'), 'dir')
      const error = yield* Effect.flip(listenLocalApi(profile))
      assert.strictEqual(error.reason, 'SocketUnavailable')
      assert.isFalse(existsSync(join(external, 'endpoint.json')))
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('retires a launch’s socket and clients without deleting a newer endpoint descriptor', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
      mkdirSync(join(profile, 'api'), { mode: 0o755 })
      const launch = yield* Scope.make()
      yield* Effect.addFinalizer(() => Scope.close(launch, Exit.void))
      const first = yield* listenLocalApi(profile).pipe(Scope.provide(launch))
      const port = yield* openApiSocket(first.address)
      yield* authenticateApiClient(port, first.workspaceId, { kind: 'secret', secret: first.secret })
      const api = yield* client(port)
      yield* api.GetConnectionInfo({})
      const second = yield* listenLocalApi(profile)
      assert.notStrictEqual(first.secret, second.secret)
      yield* Scope.close(launch, Exit.void)
      assert.isTrue(Exit.isFailure(yield* Effect.exit(api.GetConnectionInfo({}))))
      assert.deepStrictEqual(
        JSON.parse(readFileSync(join(profile, 'api', 'endpoint.json'), 'utf8')),
        Schema.encodeSync(LocalApiEndpoint)(second),
      )
      assert.strictEqual((yield* Effect.flip(openApiSocket(first.address))).reason, 'SocketUnavailable')
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('publishes a private endpoint and gives a launch-secret client only socket authority', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
      const endpoint = yield* listenLocalApi(profile)
      const published = JSON.parse(readFileSync(join(profile, 'api', 'endpoint.json'), 'utf8'))
      assert.deepStrictEqual(published, Schema.encodeSync(LocalApiEndpoint)(endpoint))
      if (process.platform !== 'win32') {
        assert.strictEqual(statSync(join(profile, 'api')).mode & 0o777, 0o700)
        assert.strictEqual(statSync(join(profile, 'api', 'endpoint.json')).mode & 0o777, 0o600)
        assert.strictEqual(statSync(endpoint.address).mode & 0o777, 0o600)
      }
      const port = yield* openApiSocket(endpoint.address)
      const identity = yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
      assert.strictEqual(identity.role, 'socket')
      const api = yield* client(port)
      assert.strictEqual((yield* api.GetConnectionInfo({})).identity.workspaceId, endpoint.workspaceId)
      assert.strictEqual(
        (yield* Effect.flip(api.RevokeClientDevice({ commandId: commandId(), deviceId: identity.deviceId }))).reason,
        'PersonRequired',
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('takes no call only the person’s own may make where its listener says so, as the desktop’s does, and says so', () =>
    Effect.gen(function* () {
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')), { admin: false })
      const port = yield* openApiSocket(endpoint.address)
      const identity = yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
      assert.strictEqual(identity.role, 'socket')
      const api = yield* client(port)
      // Anything running as the person reaches the desktop's socket: it pairs no device and opens no way in from elsewhere.
      const calls = (yield* api.GetConnectionInfo({})).calls ?? []
      for (const tag of ['SetPhoneAccess', 'CreatePairingCode', 'IssueDevicePairing', 'SetRelayReach', 'AddWorker'])
        assert.notInclude(calls, tag)
      for (const tag of ['ListProjects', 'SetAgentsAtOnce']) assert.include(calls, tag)
      const refused = (effect: Effect.Effect<unknown, unknown>) =>
        Effect.map(Effect.flip(effect), (error) => (error as { readonly reason?: string }).reason)
      assert.strictEqual(yield* refused(api.SetPhoneAccess({ commandId: commandId(), on: true })), 'Forbidden')
      assert.strictEqual(yield* refused(api.CreatePairingCode({})), 'Forbidden')
      assert.strictEqual(yield* refused(api.SetRelayReach({ commandId: commandId(), on: true })), 'Forbidden')
      // What a socket may make, it still makes.
      yield* api.ListProjects()
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('lets a socket set its home up: connect a code host or a tracker with a token and add an agent’s account', () => {
    const github = makeFakeService()
    return Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
      const endpoint = yield* listenLocalApi(profile)
      const port = yield* openApiSocket(endpoint.address)
      assert.strictEqual(
        (yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })).role,
        'socket',
      )
      const api = yield* client(port)
      const calls = (yield* api.GetConnectionInfo({})).calls ?? []
      for (const tag of ['ConnectToken', 'StartSignIn', 'AddAccount', 'StartAccountSignIn']) assert.include(calls, tag)
      // A socket on the home's own computer is the person's own: it pairs devices and adds workers, and is told so.
      for (const tag of ['IssueDevicePairing', 'AddWorker', 'RemoveWorker']) assert.include(calls, tag)
      const connected = yield* api.ConnectToken({ commandId: commandId(), product: 'github', webUrl: HOST, token: 'ghp_x' })
      assert.strictEqual(connected.product, 'github')
      assert.isTrue((yield* api.ListConnections()).connections.some((one) => one.id === connected.id))
      const account = yield* api.AddAccount({ commandId: commandId(), agentId: 'codex', name: 'work' })
      assert.strictEqual(account.name, 'work')
      // A tracker's too, as from the person's own window: connected, checked, signed in again and removed. It follows only
      // the sign-ins it started.
      const refused = (effect: Effect.Effect<unknown, unknown>) =>
        Effect.map(Effect.flip(effect), (error) => (error as { readonly reason?: string }).reason)
      const linear = yield* api.ConnectToken({ commandId: commandId(), product: 'linear', token: 'lin_api_x' })
      assert.strictEqual(linear.product, 'linear')
      yield* api.GetConnectGuide({ service: 'jira' })
      const instance = yield* Instance
      const tracker = yield* (yield* Connections).connectToken({ product: 'linear', token: 'lin_api_y', actorId: instance.personId })
      yield* api.CheckConnection({ connectionId: tracker.id })
      yield* api.Disconnect({ commandId: commandId(), connectionId: tracker.id })
      assert.isFalse((yield* api.ListConnections()).connections.some((one) => one.id === tracker.id))
      assert.strictEqual(yield* refused(api.GetSignIn({ flowId: 'flow_not_its_own' })), 'PersonRequired')
      // Its own code host's, it checks and removes.
      yield* api.CheckConnection({ connectionId: connected.id })
      yield* api.Disconnect({ commandId: commandId(), connectionId: connected.id })
      // A project's tracker is set from there too.
      assert.include(calls, 'SetProjectTracker')
    }).pipe(
      Effect.scoped,
      Effect.provide(
        services({
          ...options,
          accountsRoot: mkdtempSync(join(tmpdir(), 'althar-socket-accounts-')),
          connectors: fakeConnectors({ github, linear: makeFakeService({ product: 'linear' }) }),
        }),
      ),
    )
  })

  it.live('lets a socket change its home’s own settings and a project’s, but not let reviews post themselves', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
      const endpoint = yield* listenLocalApi(profile)
      const port = yield* openApiSocket(endpoint.address)
      assert.strictEqual(
        (yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })).role,
        'socket',
      )
      const api = yield* client(port)
      const calls = (yield* api.GetConnectionInfo({})).calls ?? []
      for (const tag of ['SetAgentsAtOnce', 'GetTaskFolders']) assert.include(calls, tag)
      yield* api.SetAgentsAtOnce({ commandId: commandId(), count: 3 })
      const refused = (effect: Effect.Effect<unknown, unknown>) =>
        Effect.map(Effect.flip(effect), (error) => (error as { readonly reason?: string }).reason)
      // Letting team reviews post themselves, with no press of the person's, is their word.
      assert.strictEqual(yield* refused(api.SetPostTeamReviews({ commandId: commandId(), on: true })), 'PersonRequired')
      assert.notInclude(calls, 'SetPostTeamReviews')
      const settings = yield* api.GetSettings({})
      assert.strictEqual(settings.agentsAtOnce.count, 3)
      assert.isFalse(settings.postTeamReviews)
      yield* api.GetTaskFolders({})
      // Everything else is set from there as from the person's own window: outside code, folders, presets, a project's rules.
      yield* api.SetRunOutside({ commandId: commandId(), to: 'full' })
      assert.strictEqual((yield* api.GetSettings({})).runOutside, 'full')
      yield* api.CleanUpFolders({ commandId: commandId() })
      for (const tag of ['SetProjectRules', 'SetRepository', 'RemoveTaskFolder', 'RemovePreset', 'RemoveProject'])
        assert.include(calls, tag)
      assert.notStrictEqual(
        yield* refused(api.SetProjectRules({ commandId: commandId(), projectId: 'proj_x', allowEverything: true })),
        'PersonRequired',
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('shows a socket its home’s own MCP servers and skills, as a workspace set up with althar-host has them', () => {
    // As apps/host sets a workspace up: its skills' store in its profile, and its agents' settings in its user's own folder.
    const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
    const home = mkdtempSync(join(tmpdir(), 'althar-socket-user-'))
    return Effect.gen(function* () {
      const endpoint = yield* listenLocalApi(profile)
      const port = yield* openApiSocket(endpoint.address)
      assert.strictEqual(
        (yield* authenticateApiClient(port, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })).role,
        'socket',
      )
      const api = yield* client(port)
      const tools = yield* api.GetAgentTools({ projectId: null })
      assert.isTrue(tools.enabled)
      assert.isTrue((yield* api.ListSkills({})).enabled)
      // A server's sign-in opens a browser where its agent runs: not from another computer's window.
      assert.strictEqual(
        (yield* Effect.flip(api.SignInToolServer({ commandId: commandId(), agent: 'claude', name: 'linear' }))).reason,
        'PersonRequired',
      )
    }).pipe(
      Effect.scoped,
      Effect.provide(
        services({
          ...options,
          skills: { root: join(profile, 'skills') },
          agentConfigs: { homeDir: home, folder: join(profile, 'agent-sync') },
        }),
      ),
    )
  })

  it.live(
    'sets a goal for a socket, the workspace’s own or a device paired with a code, that drives its lead as the socket’s messages do',
    () => {
      const gate = holds()
      return Effect.gen(function* () {
        const projects = yield* Projects
        const sql = yield* SqlClient.SqlClient
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
        // The workspace's own socket, as a window over SSH reaches it, and a device paired with a code, as a phone or a window
        // on another computer is: both sockets, which give the person's word to nothing.
        const operator = yield* openApiSocket(endpoint.address)
        yield* authenticateApiClient(operator, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
        const pair = generateKeyPairSync('ed25519')
        const publicKey = pair.publicKey.export({ format: 'jwk' }).x
        if (publicKey === undefined) throw new Error('Missing Ed25519 public key')
        const registered = yield* (yield* ClientIdentities).register({ name: 'Phone', publicKey, role: 'socket' })
        const paired = yield* openApiSocket(endpoint.address)
        yield* authenticateApiClient(paired, endpoint.workspaceId, {
          kind: 'device',
          deviceId: registered.deviceId,
          sign: (message) => Effect.sync(() => sign(null, Buffer.from(message), pair.privateKey).toString('base64url')),
        })
        for (const port of [operator, paired]) {
          const api = yield* client(port)
          const info = yield* api.GetConnectionInfo({})
          assert.strictEqual(info.identity.role, 'socket')
          // Told it may, so its window offers /goal and the goal's controls.
          for (const tag of ['SetThreadGoal', 'Send']) assert.include(info.calls ?? [], tag)
          const task = yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', {}),
            projectId: project.projectId,
            title: 'Check the release',
            draft: true,
            plain: true,
          })
          const objective = 'Verify production [lead:slowly]'
          const set = yield* api.SetThreadGoal({
            commandId: commandId(),
            threadId: task.threadId,
            control: { action: 'set', objective },
            lead: { agentId: 'codex' },
          })
          assert.strictEqual(set?.status, 'active')
          // Its thread says it was set from another connection, not as the person's own.
          const lines = (yield* api.GetThread({ threadId: task.threadId })).items.flatMap((item) =>
            item.kind === 'notice' ? [item.content.title] : [],
          )
          assert.include(lines, `A goal was set from another connection: ${objective}`)
          // Kept as the socket's, and its turns are Althar's, as a socket's message's are: never the person's.
          const [round] = yield* until(
            sql<{ id: string; sessionId: string; origin: string; prompt: string }>`
            SELECT id, provider_session_id AS session_id, origin, prompt FROM turn_deliveries
            WHERE thread_id = ${task.threadId} AND goal_round = 1 AND state = 'delivered'`,
            (rows) => rows.length > 0,
          )
          const [kept] = yield* sql<{ setBy: string }>`SELECT set_by FROM thread_goals WHERE thread_id = ${task.threadId}`
          assert.strictEqual(kept?.setBy, 'socket')
          assert.strictEqual(round?.origin, 'system')
          // Its lead isn't told the person set it, and its turn gives no tool their word.
          assert.include(round?.prompt ?? '', 'set through the local socket')
          assert.notInclude(round?.prompt ?? '', 'The person set')
          const lead = {
            role: 'lead' as const,
            projectId: project.projectId,
            taskId: task.taskId,
            threadId: task.threadId,
            sessionId: round?.sessionId ?? '',
          }
          assert.deepInclude(JSON.parse(yield* callTool(lead, 'read_turn')), {
            turnId: round?.id,
            origin: 'system',
            byPerson: false,
            messages: [],
          })
          // /goal said to its lead works as from the window: never sent to the lead, and kept as the socket's too.
          yield* api.Send({ commandId: commandId(), threadId: task.threadId, body: '/goal pause', disposition: 'after_current' })
          assert.strictEqual((yield* api.GetThread({ threadId: task.threadId, limit: 0 })).task.goal?.status, 'paused')
          const staging = 'Verify staging [lead:slowly]'
          yield* api.Send({ commandId: commandId(), threadId: task.threadId, body: `/goal ${staging}`, disposition: 'after_current' })
          assert.strictEqual((yield* api.GetThread({ threadId: task.threadId, limit: 0 })).task.goal?.objective, staging)
          assert.strictEqual(
            (yield* sql<{ setBy: string }>`SELECT set_by FROM thread_goals WHERE thread_id = ${task.threadId}`)[0]?.setBy,
            'socket',
          )
          yield* api.SetThreadGoal({ commandId: commandId(), threadId: task.threadId, control: { action: 'clear' } })
          assert.isNull((yield* api.GetThread({ threadId: task.threadId, limit: 0 })).task.goal)
          const [said] = yield* sql<{ inputs: number }>`
          SELECT count(*) AS inputs FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE '/goal%'`
          assert.strictEqual(said?.inputs, 0)
        }
        gate.open('[lead:slowly]')
      }).pipe(Effect.scoped, Effect.provide(services({ ...options, agents: fakeAgents({}, [], { codex: { holds: gate } }) })))
    },
  )

  it.live('authenticates a device key, records the client device, and revokes its live connection', () =>
    Effect.gen(function* () {
      const identities = yield* ClientIdentities
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const pair = generateKeyPairSync('ed25519')
      const publicKey = pair.publicKey.export({ format: 'jwk' }).x
      if (publicKey === undefined) throw new Error('Missing Ed25519 public key')
      const registered = yield* identities.register({ name: 'Paired desktop', publicKey, role: 'paired_device' })
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      const port = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(port, endpoint.workspaceId, {
        kind: 'device',
        deviceId: registered.deviceId,
        sign: (message) => Effect.sync(() => sign(null, Buffer.from(message), pair.privateKey).toString('base64url')),
      })
      const api = yield* client(port)
      const info = yield* api.GetConnectionInfo({})
      assert.strictEqual(info.identity.deviceId, registered.deviceId)
      assert.strictEqual(info.hostDeviceId, instance.deviceId)
      const id = commandId()
      yield* api.LeftHome({ commandId: id })
      const [receipt] = yield* sql<{ deviceId: string }>`SELECT device_id FROM api_commands WHERE command_id = ${id}`
      assert.strictEqual(receipt?.deviceId, registered.deviceId)
      const [host] = yield* sql<{ looked: string | null }>`SELECT home_looked_at AS looked FROM devices WHERE id = ${instance.deviceId}`
      assert.isNull(host?.looked)
      const reconnected = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(reconnected, endpoint.workspaceId, {
        kind: 'device',
        deviceId: registered.deviceId,
        sign: (message) => Effect.sync(() => sign(null, Buffer.from(message), pair.privateKey).toString('base64url')),
      })
      const second = yield* client(reconnected)
      const sentinel = '2000-01-01T00:00:00.000Z'
      yield* sql`UPDATE devices SET home_looked_at = ${sentinel} WHERE id = ${registered.deviceId}`
      yield* second.LeftHome({ commandId: id })
      const [kept] = yield* sql<{ looked: string }>`SELECT home_looked_at AS looked FROM devices WHERE id = ${registered.deviceId}`
      assert.strictEqual(kept?.looked, sentinel)
      const watching = yield* Deferred.make<void>()
      const stream = yield* Effect.forkChild(Stream.runForEach(api.WatchAttention({}), () => Deferred.succeed(watching, undefined)))
      yield* Deferred.await(watching)
      yield* identities.revoke(registered.deviceId)
      assert.isTrue(Exit.isFailure(yield* Fiber.await(stream)))
      assert.isTrue(Exit.isFailure(yield* Effect.exit(api.GetConnectionInfo({}))))
      assert.isTrue(Exit.isFailure(yield* Effect.exit(second.LeftHome({ commandId: id }))))
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('gives a socket and a paired device a picture the workspace keeps, through their own authenticated connections', () => {
    // A workspace's store holding a lead's screenshot, as the runtime keeps it by its digest.
    const artifacts = mkdtempSync(join(tmpdir(), 'althar-socket-artifacts-'))
    const png = Buffer.from(SCREENSHOT_PNG, 'base64')
    const digest = createHash('sha256').update(png).digest('hex')
    mkdirSync(join(artifactPath(artifacts, digest), '..'), { recursive: true })
    writeFileSync(artifactPath(artifacts, digest), png)
    return Effect.gen(function* () {
      const identities = yield* ClientIdentities
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      // A window on another computer, over SSH: the launch secret's socket authority.
      const socket = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(socket, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret })
      const read = yield* (yield* client(socket)).ReadPicture({ digest })
      assert.deepStrictEqual(Buffer.from(read.bodyBase64, 'base64'), png)
      // A phone or a desktop paired over HTTPS: its own device key.
      const pair = generateKeyPairSync('ed25519')
      const publicKey = pair.publicKey.export({ format: 'jwk' }).x ?? ''
      const registered = yield* identities.register({ name: 'Phone', publicKey, role: 'paired_device' })
      const paired = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(paired, endpoint.workspaceId, {
        kind: 'device',
        deviceId: registered.deviceId,
        sign: (message) => Effect.sync(() => sign(null, Buffer.from(message), pair.privateKey).toString('base64url')),
      })
      const phone = yield* client(paired)
      assert.strictEqual((yield* phone.ReadPicture({ digest })).mediaType, 'image/png')
      // Revoked, it reads nothing more.
      yield* identities.revoke(registered.deviceId)
      assert.isTrue(Exit.isFailure(yield* Effect.exit(phone.ReadPicture({ digest }))))
    }).pipe(Effect.scoped, Effect.provide(services({ ...options, artifactsRoot: artifacts })))
  })

  it.live('refuses wrong launch secrets, workspaces and protocol versions before serving any RPC', () =>
    Effect.gen(function* () {
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      const wrongSecret = yield* openApiSocket(endpoint.address)
      assert.isTrue(
        Exit.isFailure(
          yield* Effect.exit(authenticateApiClient(wrongSecret, endpoint.workspaceId, { kind: 'secret', secret: '0'.repeat(64) })),
        ),
      )
      const wrongWorkspace = yield* openApiSocket(endpoint.address)
      assert.isTrue(
        Exit.isFailure(
          yield* Effect.exit(authenticateApiClient(wrongWorkspace, `home_${'0'.repeat(32)}`, { kind: 'secret', secret: endpoint.secret })),
        ),
      )
      const wrongVersion = yield* openApiSocket(endpoint.address)
      assert.isTrue(
        Exit.isFailure(
          yield* Effect.exit(authenticateApiClient(wrongVersion, endpoint.workspaceId, { kind: 'secret', secret: endpoint.secret }, 999)),
        ),
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live(
    'refuses a watch from another workspace’s places, and reads again a log its place is ahead of or no log here, the others going on',
    () =>
      Effect.gen(function* () {
        const api = yield* overSocket
        const elsewhere = `home_${'0'.repeat(32)}`
        const other = yield* Effect.flip(
          Stream.runHead(
            api.WatchFrom({ positions: { workspaceId: elsewhere, logs: [{ log: elsewhere, sequence: 0, checkpoint: null }] } }),
          ),
        )
        assert.strictEqual(other.reason, 'SnapshotRequired')
        const a = yield* project('Alpha')
        yield* callsSaid(a)
        yield* changeOf(a, 'x_a1')
        const { positions, identity } = yield* api.GetConnectionInfo({})
        const home = identity.workspaceId
        const at = placesOf(positions)
        const gone = `proj_${'0'.repeat(32)}`
        const heard = yield* hearing(
          api.WatchFrom({
            positions: {
              workspaceId: home,
              logs: [
                ...positions.logs.map((place) => (place.log === a ? { ...place, sequence: Number.MAX_SAFE_INTEGER } : place)),
                { log: gone, sequence: 3, checkpoint: '1'.repeat(32) },
              ],
            },
          }),
        )
        assert.deepStrictEqual(yield* heard.next(2), [
          ['restart', a, 'elsewhere', at(a)],
          ['restart', gone, 'elsewhere', null],
        ])
        yield* changeOf(a, 'x_a2')
        yield* changeOf(undefined, 'x_h1')
        assert.deepStrictEqual(yield* heard.next(2), [
          ['changed', a, at(a) + 1, 'x_a2'],
          ['changed', home, at(home) + 1, 'x_h1'],
        ])
      }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('replays what each log missed from its own place, and reads again only a log whose history was restored', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const api = yield* overSocket
      const [a, b] = [yield* project('Alpha'), yield* project('Beta')]
      yield* callsSaid(a, b)
      // Where each log stood as the window read: the workspace's own and each project's.
      const { positions } = yield* api.ListProjects()
      assert.isDefined(positions)
      const home = (yield* api.GetConnectionInfo({})).identity.workspaceId
      const at = placesOf(positions)
      assert.sameMembers(
        positions.logs.map((place) => place.log),
        [home, a, b],
      )
      yield* changeOf(a, 'x_1')
      yield* changeOf(b, 'x_2')
      yield* changeOf(undefined, 'x_3')
      yield* changeOf(a, 'x_4')
      // A project's own change: on its log alone, which every client that lists it holds.
      yield* changeOf(b, b, 'project')
      const replayed = yield* hearing(api.WatchFrom({ positions }), home)
      assert.deepStrictEqual(yield* replayed.next(5), [
        ['changed', a, at(a) + 1, 'x_1'],
        ['changed', b, at(b) + 1, 'x_2'],
        ['changed', home, at(home) + 1, 'x_3'],
        ['changed', a, at(a) + 2, 'x_4'],
        ['changed', b, at(b) + 2, b],
      ])
      // The client keeps each log's last place; then a's history is restored as another, at the same place.
      const saved = replayed.positions()
      const last = saved.logs.find((place) => place.log === a)
      yield* sql`UPDATE change_log SET checkpoint = lower(hex(randomblob(16))) WHERE checkpoint = ${last?.checkpoint ?? ''}`
      const resumed = yield* hearing(api.WatchFrom({ positions: saved }))
      const [restart] = yield* resumed.next(1)
      assert.deepStrictEqual(restart?.slice(0, 3), ['restart', a, 'mismatch'])
      assert.strictEqual(restart?.[3], at(a) + 2)
      // The others go on from where the client stood, and so does a, from where it is now.
      yield* changeOf(b, 'x_5')
      yield* changeOf(a, 'x_6')
      assert.deepStrictEqual(yield* resumed.next(2), [
        ['changed', b, at(b) + 3, 'x_5'],
        ['changed', a, at(a) + 3, 'x_6'],
      ])
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('reads again a log older than it keeps, or one whose place before its first claims a change, and goes on with the rest', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const api = yield* overSocket
      const [a, b, c] = [yield* project('Alpha'), yield* project('Beta'), yield* project('Gamma')]
      yield* callsSaid(a, b, c)
      for (const id of ['x_1', 'x_2', 'x_3']) yield* changeOf(a, id)
      for (const id of ['x_c1', 'x_c2', 'x_c3']) yield* changeOf(c, id)
      const { positions, identity } = yield* api.GetConnectionInfo({})
      const home = identity.workspaceId
      const at = placesOf(positions)
      // The place before c's last, as a client that heard it holds it: a change of c's, with its checkpoint.
      const [before] = yield* sql<{ checkpoint: string }>`
        SELECT c.checkpoint FROM change_log_places p JOIN change_log c ON c.cursor = p.cursor WHERE p.log = ${c} AND p.sequence = ${at(c) - 1}`
      // a's log and c's keep only their last change, as a history pruned would: c's place is older than it keeps, not another's.
      yield* sql`DELETE FROM change_log_places WHERE (log = ${a} AND sequence < ${at(a)}) OR (log = ${c} AND sequence < ${at(c)})`
      const heard = yield* hearing(
        api.WatchFrom({
          positions: {
            workspaceId: home,
            logs: positions.logs.map((place) =>
              place.log === a
                ? { ...place, sequence: 0, checkpoint: null }
                : place.log === c
                  ? { ...place, sequence: at(c) - 1, checkpoint: before?.checkpoint ?? null }
                  : place.log === home
                    ? { ...place, sequence: 0, checkpoint: '0'.repeat(32) }
                    : place,
            ),
          },
        }),
      )
      assert.sameDeepMembers(
        (yield* heard.next(3)).map((event) => event.slice(0, 4)),
        [
          ['restart', home, 'mismatch', at(home)],
          ['restart', a, 'too_old', at(a)],
          ['restart', c, 'too_old', at(c)],
        ],
      )
      yield* changeOf(b, 'x_4')
      yield* changeOf(a, 'x_5')
      yield* changeOf(undefined, 'x_6')
      yield* changeOf(c, 'x_c4')
      assert.deepStrictEqual(yield* heard.next(4), [
        ['changed', b, at(b) + 1, 'x_4'],
        ['changed', a, at(a) + 1, 'x_5'],
        ['changed', home, at(home) + 1, 'x_6'],
        ['changed', c, at(c) + 1, 'x_c4'],
      ])
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('reads again a log whose history moves under the watch, from where it is now, while the others go on', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const api = yield* overSocket
      const [a, b] = [yield* project('Alpha'), yield* project('Beta')]
      yield* callsSaid(a, b)
      const { positions } = yield* api.GetConnectionInfo({})
      const at = placesOf(positions)
      const heard = yield* hearing(api.WatchFrom({ positions }))
      // Once the watch is live, a's next change lands ten places on, as a log moved elsewhere and back would.
      yield* changeOf(b, 'x_0')
      assert.deepStrictEqual(yield* heard.next(1), [['changed', b, at(b) + 1, 'x_0']])
      yield* sql.withTransaction(
        Effect.andThen(
          changeOf(a, 'x_1'),
          sql`UPDATE change_log_places SET sequence = sequence + 10 WHERE log = ${a} AND sequence > ${at(a)}`,
        ),
      )
      yield* changeOf(b, 'x_2')
      yield* changeOf(a, 'x_3')
      assert.deepStrictEqual(
        (yield* heard.next(3)).map((event) => event.slice(0, 4)),
        [
          ['restart', a, 'moved', at(a) + 11],
          ['changed', b, at(b) + 2, 'x_2'],
          ['changed', a, at(a) + 12, 'x_3'],
        ],
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('sends the log of a project made while a connection watches from its start, and has one that missed its changes read it', () =>
    Effect.gen(function* () {
      const api = yield* overSocket
      const { positions } = yield* api.ListProjects()
      assert.isDefined(positions)
      const home = (yield* api.GetConnectionInfo({})).identity.workspaceId
      const watching = yield* hearing(api.WatchFrom({ positions }))
      // Once it hears a change of the workspace's, the watch is open.
      yield* changeOf(undefined, 'x_0')
      assert.deepStrictEqual(yield* watching.next(1), [['changed', home, placesOf(positions)(home) + 1, 'x_0']])
      const c = yield* project('Gamma')
      yield* changeOf(c, c, 'project')
      yield* changeOf(c, 'x_1')
      // Its own log alone, from its start: the client learns of the project there.
      const [made, then] = yield* watching.next(2)
      assert.deepStrictEqual(made, ['changed', c, 1, c])
      assert.deepStrictEqual([then?.[0], then?.[1], then?.[3]], ['changed', c, 'x_1'])
      // A client that stood before it was made, coming back, holds no place in it: it is told to read it, from where it
      // stands, and it goes on from there, the workspace's log from its place; a project with no change yet comes from its start.
      const d = yield* project('Delta')
      const back = yield* hearing(api.WatchFrom({ positions }))
      const [told] = yield* back.next(1)
      assert.deepStrictEqual(told?.slice(0, 3), ['restart', c, 'unheld'])
      yield* changeOf(c, 'x_2')
      yield* changeOf(d, 'x_3')
      const [missed, onC, onD] = yield* back.next(3)
      assert.deepStrictEqual(missed, ['changed', home, placesOf(positions)(home) + 1, 'x_0'])
      assert.deepStrictEqual([onC?.[1], onC?.[3]], [c, 'x_2'])
      assert.isAbove(Number(onC?.[2]), Number(told?.[3]))
      assert.deepStrictEqual(onD, ['changed', d, 1, 'x_3'])
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('says a project archived after a read in the places it read at, so a client that listed it hears it go', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const api = yield* overSocket
      const [a, b] = [yield* project('Alpha'), yield* project('Beta')]
      yield* callsSaid(a, b)
      const { positions, identity } = yield* api.GetConnectionInfo({})
      const home = identity.workspaceId
      const at = placesOf(positions)
      yield* changeOf(a, 'x_1')
      yield* changeOf(b, 'x_2')
      const archive = (id: string) =>
        Effect.andThen(sql`UPDATE projects SET archived_at = '2026-12-09T02:00:00.000Z' WHERE id = ${id}`, changeOf(id, id, 'project'))
      // b archived before a read, a between the read and where it says each log stood.
      yield* archive(b)
      const read = yield* queries.cursor
      yield* archive(a)
      const { places } = yield* queries.positionsAt(read)
      assert.sameMembers(
        places.map((place) => place.log),
        ['', a],
      )
      assert.strictEqual(places.find((place) => place.log === a)?.sequence, at(a) + 1)
      // Watching from them, the client hears a go, on its log; b's, which it doesn't hold, is only followed.
      const heard = yield* hearing(api.WatchFrom({ positions: wirePositions(home, places) }))
      assert.deepStrictEqual(yield* heard.next(1), [['changed', a, at(a) + 2, a]])
      yield* changeOf(b, 'x_3')
      assert.deepStrictEqual(yield* heard.next(1), [['changed', b, at(b) + 3, 'x_3']])
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('lists no project archived before a read, though its log changes after it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const a = yield* project('Alpha')
      yield* changeOf(a, 'x_1')
      yield* sql`UPDATE projects SET archived_at = '2026-12-09T02:00:00.000Z' WHERE id = ${a}`
      yield* changeOf(a, a, 'project')
      const read = yield* queries.cursor
      // Its log goes on after the read, a card or a fact of it, though the project itself is long gone.
      yield* changeOf(a, 'x_2')
      const { places } = yield* queries.positionsAt(read)
      assert.deepStrictEqual(
        places.map((place) => place.log),
        [''],
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('numbers each log without gaps as many write at once, what is of no project on the workspace’s log', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const api = yield* overSocket
      const [a, b] = [yield* project('Alpha'), yield* project('Beta')]
      yield* callsSaid(a, b)
      const { positions, identity } = yield* api.GetConnectionInfo({})
      const home = identity.workspaceId
      const at = placesOf(positions)
      const heard = yield* hearing(api.WatchFrom({ positions }))
      // Changes of two projects and of none from many fibers at once, every fifth in a transaction that fails.
      const kinds = ['connection', 'skill', 'setting'] as const
      yield* Effect.forEach(
        Array.from({ length: 60 }, (_, n) => n),
        (n) => {
          const write = changeOf(
            [a, b, undefined][n % 3],
            `x_${n}`,
            n % 3 === 2 ? kinds[n % 9 === 2 ? 0 : n % 9 === 5 ? 1 : 2] : 'thread_item',
          )
          return n % 5 === 4 ? Effect.ignore(sql.withTransaction(Effect.andThen(write, Effect.fail('failed')))) : write
        },
        { concurrency: 'unbounded', discard: true },
      )
      const events = yield* heard.next(48)
      for (const log of [a, b, home]) {
        const of = events.filter((event) => event[1] === log)
        assert.lengthOf(of, 16)
        assert.deepStrictEqual(
          of.map((event) => event[2]),
          of.map((_, n) => at(log) + n + 1),
        )
      }
      // In the store too, the workspace's with no project's changes alone.
      const kept = yield* sql<{ log: string; type: string; projectId: string | null }>`
        SELECT p.log, c.aggregate_type AS type, c.project_id FROM change_log_places p JOIN change_log c ON c.cursor = p.cursor
        WHERE c.aggregate_id LIKE 'x!_%' ESCAPE '!'`
      assert.isTrue(
        kept.every((row) => (row.log === '') === (row.projectId === null) && (row.log === '') === kinds.some((kind) => kind === row.type)),
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )
})
