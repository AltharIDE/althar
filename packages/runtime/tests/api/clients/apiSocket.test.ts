import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { MessageChannel } from 'node:worker_threads'

import { API_VERSION, Api, clientProtocol, emitterPort } from '@althar/contracts'
import { makeFakeService } from '@althar/connectors/testing'
import { holds, SCREENSHOT_PNG } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Fiber, Layer, Option, Scope, Stream } from 'effect'
import { RpcClient } from 'effect/rpc'
import { SqlClient } from 'effect/sql'
import { authenticateApiClient, openApiSocket } from '@althar/transport-node'

import { services } from '../../../src/api/api'
import { listenLocalApi } from '../../../src/api/clients/apiSocket'
import { artifactPath } from '../../../src/kit/files/artifactFiles'
import { ClientIdentities } from '../../../src/api/clients/identities'
import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Secrets } from '../../../src/connections/secrets'
import { callTool, fakeAgents, fakeConnectors, HOST, repository, ROOMY, until } from '../../support/support'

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

describe('the authenticated private API', () => {
  it.live('never signs a challenge for another home, device or API version', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const homeId = `home_${'1'.repeat(32)}`
        const deviceId = `dev_${'2'.repeat(32)}`
        const challenge = { protocol: 1, homeId, deviceId, apiVersion: API_VERSION, nonce: 'A'.repeat(43), expiresAt: Date.now() + 30_000 }
        for (const changed of [
          { homeId: `home_${'3'.repeat(32)}` },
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
            authenticateApiClient(emitterPort(channel.port2), homeId, {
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

  it.live('rejects a successful handshake for another home or version, or one that upgrades launch-secret authority', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const homeId = `home_${'1'.repeat(32)}`
        const identity = { homeId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' }
        for (const changed of [
          { identity: { ...identity, homeId: `home_${'4'.repeat(32)}` } },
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
            authenticateApiClient(emitterPort(channel.port2), homeId, { kind: 'secret', secret: '0'.repeat(64) }),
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
      yield* authenticateApiClient(port, first.homeId, { kind: 'secret', secret: first.secret })
      const api = yield* client(port)
      yield* api.GetConnectionInfo({})
      const second = yield* listenLocalApi(profile)
      assert.notStrictEqual(first.secret, second.secret)
      yield* Scope.close(launch, Exit.void)
      assert.isTrue(Exit.isFailure(yield* Effect.exit(api.GetConnectionInfo({}))))
      assert.deepStrictEqual(JSON.parse(readFileSync(join(profile, 'api', 'endpoint.json'), 'utf8')), second)
      assert.strictEqual((yield* Effect.flip(openApiSocket(first.address))).reason, 'SocketUnavailable')
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('publishes a private endpoint and gives a launch-secret client only socket authority', () =>
    Effect.gen(function* () {
      const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
      const endpoint = yield* listenLocalApi(profile)
      const published = JSON.parse(readFileSync(join(profile, 'api', 'endpoint.json'), 'utf8'))
      assert.deepStrictEqual(published, endpoint)
      if (process.platform !== 'win32') {
        assert.strictEqual(statSync(join(profile, 'api')).mode & 0o777, 0o700)
        assert.strictEqual(statSync(join(profile, 'api', 'endpoint.json')).mode & 0o777, 0o600)
        assert.strictEqual(statSync(endpoint.address).mode & 0o777, 0o600)
      }
      const port = yield* openApiSocket(endpoint.address)
      const identity = yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
      assert.strictEqual(identity.role, 'socket')
      const api = yield* client(port)
      assert.strictEqual((yield* api.GetConnectionInfo({})).identity.homeId, endpoint.homeId)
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
      const identity = yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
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
      assert.strictEqual((yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })).role, 'socket')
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
      assert.strictEqual((yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })).role, 'socket')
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

  it.live('shows a socket its home’s own MCP servers and skills, as a home set up with althar-host has them', () => {
    // As apps/host sets a home up: its skills' store in its profile, and its agents' settings in its user's own folder.
    const profile = mkdtempSync(join(tmpdir(), 'althar-api-profile-'))
    const home = mkdtempSync(join(tmpdir(), 'althar-socket-user-'))
    return Effect.gen(function* () {
      const endpoint = yield* listenLocalApi(profile)
      const port = yield* openApiSocket(endpoint.address)
      assert.strictEqual((yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })).role, 'socket')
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
    'sets a goal for a socket, the home’s own or a device paired with a code, that drives its lead as the socket’s messages do',
    () => {
      const gate = holds()
      return Effect.gen(function* () {
        const projects = yield* Projects
        const sql = yield* SqlClient.SqlClient
        const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
        const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
        // The home's own socket, as a window over SSH reaches it, and a device paired with a code, as a phone or a window
        // on another computer is: both sockets, which give the person's word to nothing.
        const operator = yield* openApiSocket(endpoint.address)
        yield* authenticateApiClient(operator, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
        const pair = generateKeyPairSync('ed25519')
        const publicKey = pair.publicKey.export({ format: 'jwk' }).x
        if (publicKey === undefined) throw new Error('Missing Ed25519 public key')
        const registered = yield* (yield* ClientIdentities).register({ name: 'Phone', publicKey, role: 'socket' })
        const paired = yield* openApiSocket(endpoint.address)
        yield* authenticateApiClient(paired, endpoint.homeId, {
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
      yield* authenticateApiClient(port, endpoint.homeId, {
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
      yield* authenticateApiClient(reconnected, endpoint.homeId, {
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

  it.live('gives a socket and a paired device a picture the home keeps, through their own authenticated connections', () => {
    // A home's store holding a lead's screenshot, as the runtime keeps it by its digest.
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
      yield* authenticateApiClient(socket, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
      const read = yield* (yield* client(socket)).ReadPicture({ digest })
      assert.deepStrictEqual(Buffer.from(read.bodyBase64, 'base64'), png)
      // A phone or a desktop paired over HTTPS: its own device key.
      const pair = generateKeyPairSync('ed25519')
      const publicKey = pair.publicKey.export({ format: 'jwk' }).x ?? ''
      const registered = yield* identities.register({ name: 'Phone', publicKey, role: 'paired_device' })
      const paired = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(paired, endpoint.homeId, {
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

  it.live('refuses wrong launch secrets, homes and protocol versions before serving any RPC', () =>
    Effect.gen(function* () {
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      const wrongSecret = yield* openApiSocket(endpoint.address)
      assert.isTrue(
        Exit.isFailure(yield* Effect.exit(authenticateApiClient(wrongSecret, endpoint.homeId, { kind: 'secret', secret: '0'.repeat(64) }))),
      )
      const wrongHome = yield* openApiSocket(endpoint.address)
      assert.isTrue(
        Exit.isFailure(
          yield* Effect.exit(authenticateApiClient(wrongHome, `home_${'0'.repeat(32)}`, { kind: 'secret', secret: endpoint.secret })),
        ),
      )
      const wrongVersion = yield* openApiSocket(endpoint.address)
      assert.isTrue(
        Exit.isFailure(
          yield* Effect.exit(authenticateApiClient(wrongVersion, endpoint.homeId, { kind: 'secret', secret: endpoint.secret }, 999)),
        ),
      )
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('asks for a fresh snapshot for cursors from another home or beyond the current history', () =>
    Effect.gen(function* () {
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      const port = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
      const api = yield* client(port)
      const other = yield* Effect.flip(
        Stream.runHead(api.WatchFrom({ position: { homeId: `home_${'0'.repeat(32)}`, cursor: 0, checkpoint: null } })),
      )
      assert.strictEqual(other.reason, 'SnapshotRequired')
      const ahead = yield* Effect.flip(
        Stream.runHead(api.WatchFrom({ position: { homeId: endpoint.homeId, cursor: Number.MAX_SAFE_INTEGER, checkpoint: null } })),
      )
      assert.strictEqual(ahead.reason, 'SnapshotRequired')
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('replays changes after a snapshot and detects a restored history even when the numeric cursor matches', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      const port = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
      const api = yield* client(port)
      const snapshot = yield* api.ListProjects()
      assert.isDefined(snapshot.position)
      if (snapshot.position === undefined) throw new Error('Missing snapshot position')
      yield* sql`INSERT INTO change_log (aggregate_type, aggregate_id, aggregate_revision, changed_at) VALUES ('project', 'test', 1, '2026-11-14T00:00:00.000Z')`
      const replay = Option.getOrUndefined(
        yield* Stream.runHead(Stream.filter(api.WatchFrom({ position: snapshot.position }), (event) => event._tag === 'Changed')),
      )
      assert.strictEqual(replay?._tag, 'Changed')
      if (replay?._tag !== 'Changed' || replay.checkpoint === undefined) throw new Error('Missing durable change')
      const saved = { homeId: endpoint.homeId, cursor: replay.cursor, checkpoint: replay.checkpoint }
      yield* sql`UPDATE change_log SET checkpoint = lower(hex(randomblob(16))) WHERE cursor = ${saved.cursor}`
      const refused = yield* Effect.flip(Stream.runHead(api.WatchFrom({ position: saved })))
      assert.strictEqual(refused.reason, 'SnapshotRequired')
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )

  it.live('requires a new snapshot when saved history was pruned or a zero cursor claims a checkpoint', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const endpoint = yield* listenLocalApi(mkdtempSync(join(tmpdir(), 'althar-api-profile-')))
      const port = yield* openApiSocket(endpoint.address)
      yield* authenticateApiClient(port, endpoint.homeId, { kind: 'secret', secret: endpoint.secret })
      const api = yield* client(port)
      const zero = { homeId: endpoint.homeId, cursor: 0, checkpoint: null }
      const invalid = yield* Effect.flip(Stream.runHead(api.WatchFrom({ position: { ...zero, checkpoint: '0'.repeat(32) } })))
      assert.strictEqual(invalid.reason, 'SnapshotRequired')
      yield* sql`INSERT INTO change_log (aggregate_type, aggregate_id, aggregate_revision, changed_at) VALUES ('project', 'first', 1, '2026-11-14T00:00:00.000Z')`
      const position = (yield* api.GetConnectionInfo({})).position
      yield* sql`INSERT INTO change_log (aggregate_type, aggregate_id, aggregate_revision, changed_at) VALUES ('project', 'second', 1, '2026-11-14T00:00:00.000Z')`
      yield* sql`DELETE FROM change_log WHERE cursor = ${position.cursor}`
      const missing = yield* Effect.flip(Stream.runHead(api.WatchFrom({ position })))
      assert.strictEqual(missing.reason, 'SnapshotRequired')
      yield* sql`DELETE FROM change_log WHERE cursor < (SELECT max(cursor) FROM change_log)`
      const pruned = yield* Effect.flip(Stream.runHead(api.WatchFrom({ position: zero })))
      assert.strictEqual(pruned.reason, 'SnapshotRequired')
    }).pipe(Effect.scoped, Effect.provide(environment)),
  )
})
