import { createHash, randomBytes, X509Certificate } from 'node:crypto'
import { mkdtempSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { request, type Agent } from 'node:https'
import { connect } from 'node:tls'

import { API_VERSION, ClientChallenge, clientChallengeMessage, type PairingCode } from '@althar/contracts'
import {
  apiClient,
  completeDevicePairing,
  createDeviceKey,
  decodePairingCode,
  openHttpsConnection,
  signDeviceMessage,
  tlsPublicKeyPin,
  workspaceHttpsAgent,
  authoritySignedCertificate,
  newAuthority,
} from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Option, Schema, Scope, Stream } from 'effect'

import { services } from '../../../src/api/api'
import { DevicePairings } from '../../../src/api/clients/devicePairings'
import { Instance } from '../../../src/store/instance/instance'
import { ClientIdentities } from '../../../src/api/clients/identities'
import { listenNetworkApi } from '../../../src/api/clients/networkApi'
import { Secrets } from '../../../src/connections/secrets'
import { Projects } from '../../../src/workspace/projects/projects'
import { envelope } from '../../../src/store/records/envelope'
import { fakeAgents, fakeConnectors, repository, ROOMY } from '../../support/support'

const certificate = readFileSync(new URL('../../../../transport-node/tests/fixtures/tls/certificate.pem', import.meta.url))
const key = readFileSync(new URL('../../../../transport-node/tests/fixtures/tls/key.pem', import.meta.url))
const pin = tlsPublicKeyPin(certificate)
const commandId = () => `cmd_${randomBytes(16).toString('hex')}`
const environment = services({
  database: ':memory:',
  worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-network-work-')),
  appVersion: 'test',
  deviceName: 'Host',
  agents: fakeAgents(),
  secrets: Secrets.memory(),
  connectors: fakeConnectors({}),
  busy: { machine: ROOMY },
})
const home = Effect.gen(function* () {
  const instance = yield* Instance
  const pairings = yield* DevicePairings
  const network = yield* listenNetworkApi({
    origin: 'https://127.0.0.1:0',
    address: '127.0.0.1',
    port: 0,
    certificate,
    key,
    version: 'test',
  })
  const token = randomBytes(32).toString('base64url')
  const invitation = yield* pairings.issue(createHash('sha256').update(token).digest('hex'))
  const code: PairingCode = {
    protocol: 1,
    apiVersion: API_VERSION,
    ...invitation,
    token,
    tlsKeyPin: pin,
    tlsCertificate: new X509Certificate(certificate).raw.toString('base64url'),
    origin: `https://127.0.0.1:${network.port}`,
  }
  return { instance, pairings, code }
})

const probe = (origin: string, agent: Agent, headers: Record<string, string> = {}, path = '/v1/info', body?: string) =>
  Effect.promise(
    () =>
      new Promise<number>((resolve) => {
        const req = request(
          new URL(path, origin),
          {
            agent,
            method: body === undefined ? 'GET' : 'POST',
            headers,
          },
          (response) => {
            response.resume()
            resolve(response.statusCode ?? 0)
          },
        )
        req.once('error', () => resolve(0))
        req.once('upgrade', (_response, socket) => {
          socket.destroy()
          resolve(101)
        })
        req.end(body)
      }),
  )

describe('direct HTTPS and WSS workspace connections', () => {
  it.live('makes a code a phone pairs with through its link, and says which device it paired', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { pairings, code: listening } = yield* home
        const made = yield* pairings.create()
        assert.strictEqual(made.link.startsWith('https://althar.ai/pair#1.'), true)
        // What the phone's camera hands the app: the link, read back into the code, pinned to the listener's certificate.
        const code = decodePairingCode(made.link)
        assert.strictEqual(code.origin, listening.origin)
        assert.strictEqual(code.tlsKeyPin, pin)
        assert.deepStrictEqual(yield* pairings.status(made.tokenHash), { state: 'waiting', expiresAt: made.expiresAt })
        const target = yield* completeDevicePairing(code, yield* createDeviceKey, 'iPhone')
        const status = yield* pairings.status(made.tokenHash)
        assert.strictEqual(status.state === 'paired' ? status.device.deviceId : null, target.deviceId)
        assert.strictEqual(status.state === 'paired' ? status.device.name : null, 'iPhone')
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('rejects foreign browser origins, host headers, malformed bodies and repeated device proofs before admitting RPC', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { code } = yield* home
        const agent = yield* workspaceHttpsAgent(code.origin, code)
        assert.strictEqual(yield* probe(code.origin, agent), 200)
        assert.strictEqual(yield* probe(code.origin, agent, { origin: 'https://foreign.test' }), 403)
        assert.strictEqual(yield* probe(code.origin, agent, { host: 'foreign.test' }), 403)
        assert.strictEqual(yield* probe(code.origin, agent, { 'content-type': 'application/json' }, '/v1/pairing/complete', '{'), 403)
        assert.strictEqual(yield* probe(code.origin, agent, { 'content-type': 'application/json' }, '/v1/missing', '{}'), 404)
        assert.strictEqual(yield* probe(code.origin, agent, { 'content-type': 'text/plain' }, '/v1/pairing/complete', '{}'), 403)
        assert.strictEqual(
          yield* probe(code.origin, agent, { 'content-type': 'application/json' }, '/v1/pairing/complete', 'x'.repeat(16 * 1024 + 1)),
          0,
        )
        const key = yield* createDeviceKey
        const target = yield* completeDevicePairing(code, key, 'Desktop')
        const identities = yield* ClientIdentities
        const challenge = yield* identities.challenge(target.deviceId)
        const signature = yield* signDeviceMessage(key.privateKey, clientChallengeMessage(challenge))
        const headers = {
          connection: 'Upgrade',
          upgrade: 'websocket',
          'sec-websocket-version': '13',
          'sec-websocket-key': randomBytes(16).toString('base64'),
          authorization: `Althar-Device ${Buffer.from(JSON.stringify({ challenge: Schema.encodeSync(ClientChallenge)(challenge), signature })).toString('base64url')}`,
        }
        // A refused upgrade says so with a status, so a phone tells it apart from a lost network.
        assert.strictEqual(yield* probe(code.origin, agent, { ...headers, authorization: 'Althar-Device invalid' }, '/v1/api'), 403)
        assert.strictEqual(yield* probe(code.origin, agent, { ...headers, host: 'foreign.test' }, '/v1/api'), 403)
        assert.strictEqual(yield* probe(code.origin, agent, headers, '/v1/api'), 101)
        assert.strictEqual(yield* probe(code.origin, agent, headers, '/v1/api'), 403)
        const statuses = yield* Effect.forEach(Array.from({ length: 60 }), () => probe(code.origin, agent))
        assert.include(statuses, 429)
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('pairs once and reconnects to the shared API without an invitation, relay or private socket secret', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { instance, code } = yield* home
        const key = yield* createDeviceKey
        const target = yield* completeDevicePairing(code, key, 'Desktop')
        const connect = Effect.scoped(
          Effect.gen(function* () {
            const connection = yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message))
            const { api, info } = yield* apiClient(connection)
            assert.strictEqual(info.identity.workspaceId, instance.workspaceId)
            assert.strictEqual(info.identity.deviceId, target.deviceId)
            assert.strictEqual(info.identity.role, 'socket')
            assert.strictEqual((yield* api.ListProjects()).projects.length, 0)
          }),
        )
        yield* connect
        yield* connect
        const retry = yield* completeDevicePairing(code, key, 'Desktop')
        assert.strictEqual(retry.deviceId, target.deviceId)
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('serves a certificate its authority made again from its key in place: a paired device still connects, and codes carry both', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const pairings = yield* DevicePairings
        const now = Date.now()
        const der = (pem: string) => new X509Certificate(pem).raw.toString('base64url')
        const authority = newAuthority('Althar workspace clients', now)
        const first = authoritySignedCertificate('Althar on 127.0.0.1', ['127.0.0.1'], now, authority)
        const network = yield* listenNetworkApi({
          origin: 'https://127.0.0.1:0',
          address: '127.0.0.1',
          port: 0,
          certificate: Buffer.from(first.certificate),
          key: Buffer.from(first.key),
          authority: Buffer.from(authority.certificate),
          version: 'test',
        })
        const device = yield* createDeviceKey
        const target = yield* completeDevicePairing(decodePairingCode((yield* pairings.create()).code), device, 'iPhone')
        assert.strictEqual(target.tlsCertificate, der(first.certificate))
        // The authority a client takes as its only root is kept with what it paired.
        assert.strictEqual(target.tlsAuthority, der(authority.certificate))

        const renewed = authoritySignedCertificate('Althar on 127.0.0.1', ['127.0.0.1'], now + 1_000, authority, first.key)
        const renewing = { key: Buffer.from(renewed.key), authority: Buffer.from(authority.certificate) }
        yield* network.useCertificate({ certificate: Buffer.from(renewed.certificate), ...renewing })
        const served = yield* Effect.promise(
          () =>
            new Promise<Buffer>((resolve, reject) => {
              // Verified to the authority alone, for the address it was reached at.
              const socket = connect({ host: '127.0.0.1', port: network.port, ca: authority.certificate }, () => {
                resolve(socket.getPeerX509Certificate()?.raw ?? Buffer.alloc(0))
                socket.destroy()
              })
              socket.once('error', reject)
            }),
        )
        assert.isTrue(served.equals(new X509Certificate(renewed.certificate).raw))
        // The device paired with the first certificate reconnects: the same authority, the same pin.
        const connection = yield* openHttpsConnection(target, (message) => signDeviceMessage(device.privateKey, message))
        assert.strictEqual((yield* apiClient(connection)).info.identity.deviceId, target.deviceId)
        // A code made now carries the certificate served, for a client that trusts its bytes, its authority, and the same pin.
        const code = decodePairingCode((yield* pairings.create()).code)
        assert.strictEqual(code.tlsCertificate, der(renewed.certificate))
        assert.strictEqual(code.tlsAuthority, der(authority.certificate))
        assert.strictEqual(code.tlsKeyPin, tlsPublicKeyPin(first.certificate))
        // Another key's certificate would turn every paired device away: it is refused, and the served one stays.
        const other = authoritySignedCertificate('Althar on 127.0.0.1', ['127.0.0.1'], now, authority)
        yield* Effect.flip(
          network.useCertificate({ certificate: Buffer.from(other.certificate), ...renewing, key: Buffer.from(other.key) }),
        )
        const after = decodePairingCode((yield* pairings.create()).code)
        assert.strictEqual(after.tlsCertificate, code.tlsCertificate)
        // Nor is an authority that didn't sign the certificate carried: a client would turn every code away.
        const foreign = newAuthority('Althar workspace clients', now)
        yield* Effect.flip(
          network.useCertificate({
            certificate: Buffer.from(renewed.certificate),
            ...renewing,
            authority: Buffer.from(foreign.certificate),
          }),
        )
        assert.strictEqual(decodePairingCode((yield* pairings.create()).code).tlsAuthority, code.tlsAuthority)
        yield* Effect.flip(
          listenNetworkApi({
            origin: 'https://127.0.0.1:0',
            address: '127.0.0.1',
            port: 0,
            certificate: Buffer.from(first.certificate),
            key: Buffer.from(first.key),
            authority: Buffer.from(foreign.certificate),
            version: 'test',
          }),
        )
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('never sends the invitation to a host with the wrong TLS key', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { code } = yield* home
        const key = yield* createDeviceKey
        yield* Effect.flip(completeDevicePairing({ ...code, tlsKeyPin: '0'.repeat(64) }, key, 'Desktop'))
        // The failed TLS connection did not consume the invitation.
        yield* completeDevicePairing(code, key, 'Desktop')
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('records a remote task exactly once and reads it after reconnecting with the saved device key', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { code } = yield* home
        const project = yield* (yield* Projects).open({ envelope: yield* envelope('project.open', {}), path: repository() })
        const key = yield* createDeviceKey
        const target = yield* completeDevicePairing(code, key, 'Desktop')
        const scope = yield* Scope.make()
        const { api } = yield* Effect.gen(function* () {
          return yield* apiClient(yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message)))
        }).pipe(Scope.provide(scope))
        const command = { commandId: commandId(), projectId: project.projectId, title: 'Created over WSS' }
        const task = yield* api.CreateTask(command)
        assert.strictEqual((yield* api.CreateTask(command)).id, task.id)
        yield* Scope.close(scope, Exit.void)
        const again = yield* apiClient(yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message)))
        assert.strictEqual(again.info.identity.deviceId, target.deviceId)
        assert.strictEqual((yield* again.api.GetThread({ threadId: task.threadId })).task.title, command.title)
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('opens a terminal for a paired window over WSS, runs what it types and streams back what it prints', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { code } = yield* home
        const project = yield* (yield* Projects).open({ envelope: yield* envelope('project.open', {}), path: repository() })
        const key = yield* createDeviceKey
        const target = yield* completeDevicePairing(code, key, 'Desktop')
        const { api, info } = yield* apiClient(yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message)))
        // The workspace tells the window it may: what the window's status line goes by.
        for (const tag of [
          'OpenTerminal',
          'ListTerminals',
          'AttachTerminal',
          'WriteTerminal',
          'ResizeTerminal',
          'CloseTerminal',
          'ListLaunches',
        ])
          assert.include(info.calls ?? [], tag)
        const id = 'term_paired01'
        yield* api.OpenTerminal({ commandId: commandId(), id, projectId: project.projectId, taskId: null, cols: 80, rows: 24 })
        assert.deepStrictEqual(
          (yield* api.ListTerminals({ projectId: project.projectId })).map((one) => one.id),
          [id],
        )
        yield* api.ResizeTerminal({ id, cols: 100, rows: 30 })
        yield* api.WriteTerminal({ id, data: 'echo althar-paired\r' })
        // The word in what was typed, echoed back, and again in what the shell printed for it.
        const printed = yield* api.AttachTerminal({ id }).pipe(
          Stream.filter((chunk) => chunk._tag === 'Data'),
          Stream.scan(
            () => '',
            (was, chunk) => was + chunk.data,
          ),
          Stream.takeUntil((all) => all.split('althar-paired').length > 2),
          Stream.runLast,
        )
        assert.isTrue(Option.isSome(printed) && printed.value.split('althar-paired').length > 2)
        yield* api.CloseTerminal({ commandId: commandId(), id })
        assert.deepStrictEqual(yield* api.ListTerminals({ projectId: project.projectId }), [])
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('refuses remote enrollment, key management and person-only authority through an authenticated connection', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { code } = yield* home
        const key = yield* createDeviceKey
        const target = yield* completeDevicePairing(code, key, 'Desktop')
        const { api } = yield* apiClient(yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message)))
        for (const action of [
          api.IssueDevicePairing({ commandId: commandId(), tokenHash: '1'.repeat(64) }),
          api.ListClientDevices({}),
          api.RevokeConnectionDevice({ commandId: commandId(), deviceId: target.deviceId }),
        ])
          assert.strictEqual((yield* Effect.flip(action.pipe(Effect.asVoid))).reason, 'Forbidden')
        assert.strictEqual(
          (yield* Effect.flip(api.RevokeClientDevice({ commandId: commandId(), deviceId: target.deviceId }))).reason,
          'PersonRequired',
        )
      }).pipe(Effect.provide(environment)),
    ),
  )

  it.live('closes a live connection on revocation and refuses reconnect and enrollment retries', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const { pairings, code } = yield* home
        const key = yield* createDeviceKey
        const target = yield* completeDevicePairing(code, key, 'Desktop')
        const connection = yield* openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message))
        yield* apiClient(connection)
        yield* pairings.revokeConnection(target.deviceId)
        yield* Effect.callback<void>((resume) => {
          const stop = connection.port.closed(() => resume(Effect.void))
          return Effect.sync(stop)
        })
        yield* Effect.flip(openHttpsConnection(target, (message) => signDeviceMessage(key.privateKey, message)))
        yield* Effect.flip(completeDevicePairing(code, key, 'Desktop'))
      }).pipe(Effect.provide(environment)),
    ),
  )
})
