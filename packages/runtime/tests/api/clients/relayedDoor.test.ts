import { createHash, randomBytes, X509Certificate } from 'node:crypto'
import { mkdtempSync, readFileSync } from 'node:fs'
import { constants } from 'node:http2'
import { request, type Agent } from 'node:https'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { type Duplex, duplexPair } from 'node:stream'
import { checkServerIdentity, connect, type PeerCertificate, type TLSSocket } from 'node:tls'

import { API_VERSION, type HttpsWorkspaceTarget, type PairingCode, relayHomeName } from '@althar/contracts'
import { isoAfter, waitFor } from '@althar/testing'
import {
  apiClient,
  completeDevicePairing,
  createDeviceKey,
  decodePairingCode,
  type DeviceKey,
  type WorkspaceDial,
  workspaceHttpsAgent,
  openHttpsConnection,
  relayKey,
  type RelayLinkEvent,
  authoritySignedCertificate,
  selfSignedCertificate,
  signDeviceMessage,
  tlsPublicKeyPin,
} from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Logger, Scope } from 'effect'
import { TestClock } from 'effect/testing'

import { services } from '../../../src/api/api'
import { DevicePairings } from '../../../src/api/clients/devicePairings'
import { Instance } from '../../../src/store/instance/instance'
import { listenNetworkApi } from '../../../src/api/clients/networkApi'
import { openRelayedDoor, relayedClientKey, relayedNetworkKey, relayEventLog, serveRelay } from '../../../src/api/clients/relayedDoor'
import { Secrets } from '../../../src/connections/secrets'
import { passSigner, relayNode, type RelayNode, signedPass, testAuthority } from '../../../../transport-node/tests/fakeRelay'
import { fakeAgents, fakeConnectors, late, onTestClock, ROOMY, settle } from '../../support/support'

const certificate = readFileSync(new URL('../../../../transport-node/tests/fixtures/tls/certificate.pem', import.meta.url))
const key = readFileSync(new URL('../../../../transport-node/tests/fixtures/tls/key.pem', import.meta.url))
const DOMAIN = 'relay.test'
const { NGHTTP2_CANCEL } = constants
/** A phone's trust in the workspace: its certificate, pinned, whatever name it was given. */
const pinned = {
  ca: certificate,
  checkServerIdentity: (_name: string, peer: PeerCertificate) =>
    peer.raw.equals(new X509Certificate(certificate).raw) ? undefined : new Error('Not the workspace’s certificate'),
}
const authority = testAuthority()
const signer = passSigner()
const environment = () =>
  services({
    database: ':memory:',
    worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-relayed-work-')),
    appVersion: 'test',
    deviceName: 'Host',
    agents: fakeAgents(),
    secrets: Secrets.memory(),
    connectors: fakeConnectors({}),
    busy: { machine: ROOMY },
  })

const until = <A>(read: () => A, check: (value: A) => boolean) => Effect.promise(() => waitFor(read, check))

const aNode = Effect.acquireRelease(
  Effect.promise(() => relayNode({ domain: DOMAIN, region: 'eu', node: 'eu-1', authority, signer })),
  (node) => Effect.promise(() => node.close()),
)

/** The workspace's own network listener, and a device paired through it, as a phone pairs on the home's Wi-Fi. */
const paired = (scope: Scope.Scope) =>
  Effect.gen(function* () {
    const pairings = yield* DevicePairings
    const network = yield* listenNetworkApi({
      origin: 'https://127.0.0.1:0',
      address: '127.0.0.1',
      port: 0,
      certificate,
      key,
      version: 'test',
    }).pipe(Scope.provide(scope))
    const token = randomBytes(32).toString('base64url')
    const invitation = yield* pairings.issue(createHash('sha256').update(token).digest('hex'))
    const code: PairingCode = {
      protocol: 1,
      apiVersion: API_VERSION,
      ...invitation,
      token,
      tlsKeyPin: tlsPublicKeyPin(certificate),
      tlsCertificate: new X509Certificate(certificate).raw.toString('base64url'),
      origin: `https://127.0.0.1:${network.port}`,
    }
    const device = yield* createDeviceKey
    return { target: yield* completeDevicePairing(code, device, 'Phone'), device }
  })

/** The workspace linked to the relay node, phones let in through it, and what its link told, each told to `told` too. */
const relayed = (
  node: RelayNode,
  regions: ReadonlyArray<string> = ['eu'],
  renewal?: Effect.Effect<unknown>,
  told: (event: RelayLinkEvent) => Effect.Effect<void> = () => Effect.void,
) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const relay = relayKey(randomBytes(32))
    const pass = signedPass(signer, { home: instance.workspaceId, key: relay.publicKey, regions })
    const events: Array<RelayLinkEvent> = []
    const served = yield* serveRelay({
      certificate,
      key,
      domain: DOMAIN,
      relayKey: relay,
      pass,
      software: 'althar test',
      ca: authority.certificate,
      nodes: () => Effect.succeed([{ address: node.host, port: node.port }]),
      report: (event) =>
        Effect.andThen(
          Effect.sync(() => void events.push(event)),
          told(event),
        ),
      ...(renewal === undefined ? {} : { renewal }),
    })
    yield* until(
      () => events,
      (seen) => seen.some((event) => event.type === 'linked'),
    )
    const name = relayHomeName(instance.workspaceId, 'eu', DOMAIN)
    const dial: WorkspaceDial = { host: node.host, port: node.clientPort }
    return { name, dial, events, relay, workspaceId: instance.workspaceId, served }
  })

const through = (target: HttpsWorkspaceTarget, device: DeviceKey, name: string, dial: WorkspaceDial) =>
  openHttpsConnection(target, (message) => signDeviceMessage(device.privateKey, message), { name, dial })

/** A bare request through the relay: its status, 101 for an upgrade, or 0 where the connection was dropped. */
const probe = (origin: string, agent: Agent, path: string, method = 'GET', headers: Record<string, string> = {}, body?: string) =>
  Effect.promise(
    () =>
      new Promise<number>((resolve) => {
        // The server name stays the origin's, whatever Host says: Node would take it from Host otherwise.
        const req = request(new URL(path, origin), { agent, method, headers, servername: new URL(origin).hostname }, (response) => {
          response.resume()
          resolve(response.statusCode ?? 0)
        })
        req.once('error', () => resolve(0))
        req.once('upgrade', (_response, socket) => {
          socket.destroy()
          resolve(101)
        })
        req.end(body)
      }),
  )

describe('phones in through the relay', () => {
  it.live('lets a paired phone through to the API, with the same key and proof, and tells it the workspace’s relay names', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        const node = yield* aNode
        const { name, dial } = yield* relayed(node)
        const { api, info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.strictEqual(info.identity.deviceId, target.deviceId)
        assert.deepStrictEqual(info.relays, [name])
        assert.strictEqual((yield* api.ListProjects()).projects.length, 0)
        // The challenge, then the API: two streams, each to the door.
        assert.deepStrictEqual(node.answered, [200, 200])
        // New pairing codes carry the names too.
        const made = yield* (yield* DevicePairings).create()
        assert.deepStrictEqual(decodePairingCode(made.code).relays, [name])
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('serves phones the workspace’s certificate made again from its key, and refuses one of another key', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        const node = yield* aNode
        const { name, dial, served } = yield* relayed(node)
        // Made again from the same key by the authority the phone took as its root (the fixture's certificate is one).
        const authority = { certificate: certificate.toString(), key: key.toString() }
        const renewed = authoritySignedCertificate('Althar renewed', ['127.0.0.1', 'localhost'], Date.now(), authority, key.toString())
        yield* served.useCertificate({ certificate: Buffer.from(renewed.certificate), key: Buffer.from(renewed.key) })
        const other = selfSignedCertificate('Althar renewed', ['localhost'], Date.now())
        yield* Effect.flip(served.useCertificate({ certificate: Buffer.from(other.certificate), key: Buffer.from(other.key) }))
        // The phone, paired with the first certificate, is served the new one, and still gets through.
        const peer = yield* Effect.promise(
          () =>
            new Promise<Buffer>((resolve, reject) => {
              // Verified as the phone does: to its root, for the workspace's own name, whatever name routes it.
              const home = new URL(target.origin).hostname
              const checked = {
                ca: certificate,
                checkServerIdentity: (_name: string, peer: PeerCertificate) => checkServerIdentity(home, peer),
              }
              const socket = connect({ host: dial.host, port: dial.port, servername: name, ...checked }, () => {
                resolve(socket.getPeerX509Certificate()?.raw ?? Buffer.alloc(0))
                socket.destroy()
              })
              socket.once('error', reject)
            }),
        )
        assert.isTrue(peer.equals(new X509Certificate(renewed.certificate).raw))
        const { info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.strictEqual(info.identity.deviceId, target.deviceId)
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('serves the relay whether or not the workspace’s own network listener is up', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        yield* Scope.close(lan, Exit.void)
        const node = yield* aNode
        const { name, dial } = yield* relayed(node)
        const { info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.strictEqual(info.identity.deviceId, target.deviceId)
        // With no listener, no pairing code: a phone pairs on the workspace's network, never through the relay.
        assert.strictEqual((yield* Effect.flip((yield* DevicePairings).create())).reason, 'PhonesCantReach')
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live(
    'serves only the challenge and the API: pairing, the workspace’s info and the rest are not found, and Host must be its relay name',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const lan = yield* Scope.make()
          const { target, device } = yield* paired(lan)
          const node = yield* aNode
          const { name, dial } = yield* relayed(node)
          const origin = `https://${name}`
          const trust = { tlsKeyPin: target.tlsKeyPin, tlsCertificate: target.tlsCertificate ?? '' }
          // The certificate names the workspace's own address, the one it was paired at; the relay's name only routes.
          const agent = yield* workspaceHttpsAgent(origin, trust, { ...dial, workspaceName: new URL(target.origin).hostname })
          const json = { 'content-type': 'application/json' }
          assert.strictEqual(yield* probe(origin, agent, '/v1/info'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/pairing/complete', 'POST', json, '{}'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/approve-permission'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/permission-approvals', 'POST', json, '{}'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/connections/challenge'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/connections/challenge', 'POST', { 'content-type': 'text/plain' }, '{}'), 403)
          const challenge = JSON.stringify({ homeId: target.workspaceId, deviceId: target.deviceId })
          assert.strictEqual(yield* probe(origin, agent, '/v1/connections/challenge', 'POST', json, challenge), 200)
          assert.strictEqual(
            yield* probe(origin, agent, '/v1/connections/challenge', 'POST', { ...json, host: `${name}:443` }, challenge),
            200,
          )
          for (const host of ['127.0.0.1', `${relayHomeName(`home_${'0'.repeat(32)}`, 'eu', DOMAIN)}`, `${name}:8443`])
            assert.strictEqual(yield* probe(origin, agent, '/v1/connections/challenge', 'POST', { ...json, host }, challenge), 403)
          assert.strictEqual(
            yield* probe(origin, agent, '/v1/connections/challenge', 'POST', { ...json, origin: 'https://foreign.test' }, challenge),
            403,
          )
          // The upgrade wants a proof, as on the workspace's own network.
          const upgrade = {
            connection: 'Upgrade',
            upgrade: 'websocket',
            'sec-websocket-version': '13',
            'sec-websocket-key': randomBytes(16).toString('base64'),
          }
          assert.strictEqual(yield* probe(origin, agent, '/v1/api', 'GET', { ...upgrade, authorization: 'Althar-Device invalid' }), 403)
          // An upgrade to anything but the API is not found, as any other path is here.
          assert.strictEqual(yield* probe(origin, agent, '/v1/other', 'GET', upgrade), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/api', 'GET', { ...upgrade, host: '127.0.0.1' }), 403)
          // And a device it revoked is turned away here too.
          yield* (yield* DevicePairings).revokeConnection(target.deviceId)
          yield* Effect.flip(through(target, device, name, dial))
        }).pipe(Effect.provide(environment())),
      ),
  )

  it.live('keeps a phone that proved its key, and lets one connecting through, however many strangers knock', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        const node = yield* aNode
        const { name, dial } = yield* relayed(node)
        node.assert = '203.0.113.50'
        const { api } = yield* apiClient(yield* through(target, device, name, dial))
        // Strangers who know the workspace's name, from 80 /64s of one /48 and 30 IPv4 addresses: each gets through TLS and
        // starts a request it never finishes, holding its stream and the request's place.
        const strangers: Array<TLSSocket> = []
        yield* Effect.addFinalizer(() => Effect.sync(() => strangers.forEach((socket) => socket.destroy())))
        const knock = (address: string) =>
          Effect.promise(
            () =>
              new Promise<void>((resolve) => {
                node.assert = address
                const socket = connect({ host: node.host, port: node.clientPort, servername: name, ...pinned })
                socket.on('error', () => undefined)
                socket.once('close', () => resolve())
                socket.once('secureConnect', () => {
                  socket.write(
                    `POST /v1/connections/challenge HTTP/1.1\r\nhost: ${name}\r\ncontent-type: application/json\r\ncontent-length: 900\r\n\r\n{`,
                  )
                  strangers.push(socket)
                  resolve()
                })
              }),
          )
        for (let stranger = 0; stranger < 80; stranger++) yield* knock(`2001:db8:7:${stranger.toString(16)}::1`)
        for (let stranger = 0; stranger < 30; stranger++) yield* knock(`198.51.100.${stranger + 1}`)
        // The phone that proved its key is still the API's, and a phone connecting now gets through too.
        assert.strictEqual((yield* api.ListProjects()).projects.length, 0)
        node.assert = '203.0.113.51'
        const { info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.strictEqual(info.identity.deviceId, target.deviceId)
        // Making room cancelled strangers' streams, as the protocol aborts one.
        assert.isAbove(node.reset.length, 0)
        assert.isTrue(node.reset.every((code) => code === NGHTTP2_CANCEL))
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('counts a phone against the address the relay asserts for it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode
        const { name } = yield* relayed(node)
        /** A phone's TLS through the relay, as far as its handshake: whether it got that far. */
        const knock = () =>
          Effect.promise(
            () =>
              new Promise<boolean>((resolve) => {
                const socket = connect({ host: node.host, port: node.clientPort, servername: name, ...pinned })
                socket.once('secureConnect', () => {
                  resolve(true)
                  socket.destroy()
                })
                socket.once('error', () => resolve(false))
                socket.once('close', () => resolve(false))
              }),
          )
        node.assert = '203.0.113.9'
        for (let made = 0; made < 30; made++) assert.isTrue(yield* knock())
        // Its minute's thirty are used; another address's aren't.
        assert.isFalse(yield* knock())
        assert.strictEqual(node.answered.at(-1), 429)
        node.assert = '2001:db8:1:2::1'
        assert.isTrue(yield* knock())
        assert.strictEqual(node.answered.at(-1), 200)
      }).pipe(Effect.provide(environment())),
    ),
  )
})

describe('the relayed door', () => {
  it('keys a phone by its address, and an IPv6 phone by its network’s /64', () => {
    assert.strictEqual(relayedClientKey('203.0.113.9'), '203.0.113.9')
    assert.strictEqual(relayedClientKey('::ffff:203.0.113.9'), '203.0.113.9')
    assert.strictEqual(relayedClientKey('2001:db8:1:2::1'), '2001:db8:1:2::/64')
    assert.strictEqual(relayedClientKey('2001:0DB8:0001:0002:ffff:ffff:ffff:ffff'), '2001:db8:1:2::/64')
    assert.strictEqual(relayedClientKey('2001:db8::1'), '2001:db8:0:0::/64')
    assert.strictEqual(relayedClientKey('::1'), '0:0:0:0::/64')
    assert.strictEqual(relayedClientKey('64:ff9b::203.0.113.9'), '64:ff9b:0:0::/64')
    assert.notStrictEqual(relayedClientKey('2001:db8:1:3::1'), relayedClientKey('2001:db8:1:2::1'))
  })

  it('counts an IPv6 phone’s network as its /48, the most one site is given, and an IPv4 phone as its address', () => {
    assert.strictEqual(relayedNetworkKey('2001:db8:1:2::1'), '2001:db8:1::/48')
    assert.strictEqual(relayedNetworkKey('2001:db8:1:ff00::1'), relayedNetworkKey('2001:db8:1:2::1'))
    assert.notStrictEqual(relayedNetworkKey('2001:db8:2::1'), relayedNetworkKey('2001:db8:1::1'))
    assert.strictEqual(relayedNetworkKey('::ffff:203.0.113.9'), '203.0.113.9')
    assert.strictEqual(relayedNetworkKey('203.0.113.9'), '203.0.113.9')
  })

  /** The door, and a way to bring it a stream as the link would: what it answered, and a phone's end of the stream. */
  const aDoor = Effect.gen(function* () {
    const instance = yield* Instance
    const name = relayHomeName(instance.workspaceId, 'eu', DOMAIN)
    const door = yield* openRelayedDoor({ certificate, key, names: [name] })
    /** What each stream the door let go was brought as. */
    const cut: Array<string> = []
    const bring = (address: string, label = address) => {
      const answer = door.answer({ address, node: 'eu-1', door: 'api' })
      if (answer.status !== 200) return { status: answer.status } as const
      const [ours, theirs] = duplexPair()
      // The door letting its side go ends the phone's, as the relay resets the phone's stream.
      ours.once('close', () => theirs.destroy())
      answer.take(ours, () => {
        cut.push(label)
        ours.destroy()
      })
      return { status: 200, phone: theirs, stream: ours } as const
    }
    /** A phone's TLS over a stream the door took, giving `servername`. */
    const tls = (phone: Duplex, servername: string) =>
      Effect.promise(
        () =>
          new Promise<TLSSocket>((resolve) => {
            const socket = connect({ socket: phone, servername, ...pinned })
            socket.once('secureConnect', () => resolve(socket))
            socket.on('error', () => undefined)
          }),
      )
    return { door, name, cut, bring, tls }
  })

  it.effect('takes eight streams from one address at once, and lets go of one that names another workspace before answering it', () =>
    onTestClock(
      Effect.gen(function* () {
        const { bring, tls, cut } = yield* aDoor
        const statuses = Array.from({ length: 8 }, () => bring('198.51.100.1').status)
        assert.deepStrictEqual(
          statuses,
          Array.from({ length: 8 }, () => 200),
        )
        assert.strictEqual(bring('198.51.100.1').status, 429)
        const brought = bring('198.51.100.2', 'stranger')
        if (brought.status !== 200) throw new Error('Turned away')
        const strangerName = relayHomeName(`home_${'0'.repeat(32)}`, 'eu', DOMAIN)
        const stranger = yield* tls(brought.phone, strangerName)
        // What it asks is never answered: the door has let it go already, cancelling its stream.
        const answered = yield* Effect.promise(
          () =>
            new Promise<string | null>((resolve) => {
              stranger.once('data', (data: Buffer) => resolve(data.toString()))
              stranger.once('close', () => resolve(null))
              stranger.write(
                `POST /v1/connections/challenge HTTP/1.1\r\nhost: ${strangerName}\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n{}`,
              )
            }),
        )
        assert.isNull(answered)
        assert.deepStrictEqual(cut, ['stranger'])
      }).pipe(Effect.scoped, Effect.provide(environment())),
    ),
  )

  it.effect('hands a worker’s stream to the home’s worker listener as it came, and has no door for workers where it takes none', () =>
    onTestClock(
      Effect.gen(function* () {
        const instance = yield* Instance
        const name = relayHomeName(instance.workspaceId, 'eu', DOMAIN)
        const injected: Array<Duplex> = []
        let takes = true
        const door = yield* openRelayedDoor({
          certificate,
          key,
          names: [name],
          workers: () =>
            takes
              ? (connection, verified) => {
                  injected.push(connection)
                  verified()
                }
              : null,
        })
        const worker = door.answer({ address: '198.51.100.9', node: 'eu-1', door: 'workers' })
        if (worker.status !== 200) throw new Error('Turned away')
        const [ours, theirs] = duplexPair()
        const cancelled: Array<string> = []
        worker.take(ours, () => cancelled.push('worker'))
        assert.deepStrictEqual(injected, [ours])
        // Its stream counts against its address with the API's: seven more there, then none.
        for (let i = 0; i < 7; i += 1) assert.strictEqual(door.answer({ address: '198.51.100.9', node: 'eu-1', door: 'api' }).status, 200)
        assert.strictEqual(door.answer({ address: '198.51.100.9', node: 'eu-1', door: 'api' }).status, 429)
        // The listener let it go: the door lets it go too.
        theirs.destroy()
        ours.destroy()
        yield* Effect.yieldNow
        assert.deepStrictEqual(cancelled, ['worker'])
        // A workspace that takes no workers now has no door for them.
        takes = false
        assert.strictEqual(door.answer({ address: '198.51.100.10', node: 'eu-1', door: 'workers' }).status, 404)
      }).pipe(Effect.scoped, Effect.provide(environment())),
    ),
  )

  it.effect('holds a worker’s stream to a phone’s limits until the worker listener’s mutual TLS is through', () =>
    onTestClock(
      Effect.gen(function* () {
        const instance = yield* Instance
        const name = relayHomeName(instance.workspaceId, 'eu', DOMAIN)
        const verify = new Map<string, () => void>()
        const cut: Array<string> = []
        let next = ''
        const door = yield* openRelayedDoor({
          certificate,
          key,
          names: [name],
          // The listener, as if each worker's certificate were still being checked: told through only as the test says.
          workers: () => (_connection, verified) => void verify.set(next, verified),
        })
        const bring = (address: string, label: string) => {
          const answer = door.answer({ address, node: 'eu-1', door: 'workers' })
          if (answer.status !== 200) throw new Error('Turned away')
          const [ours] = duplexPair()
          next = label
          answer.take(ours, () => {
            cut.push(label)
            ours.destroy()
          })
        }
        bring('198.51.100.20', 'silent')
        bring('198.51.100.21', 'enrolled')
        verify.get('enrolled')?.()
        // One that says nothing, its certificate never checked, is let go as a silent phone is; the one through stays.
        yield* TestClock.adjust('11 seconds')
        yield* until(
          () => cut,
          (gone) => gone.length === 1,
        )
        assert.deepStrictEqual(cut, ['silent'])
        yield* TestClock.adjust('30 seconds')
        assert.deepStrictEqual(cut, ['silent'])
        // Told through after it was let go, nothing changes.
        verify.get('silent')?.()
        assert.deepStrictEqual(cut, ['silent'])
      }).pipe(Effect.scoped, Effect.provide(environment())),
    ),
  )

  it.effect('lets go of a stream whose TLS isn’t through in 10 seconds, and one not through to the API in 20', () =>
    onTestClock(
      Effect.gen(function* () {
        const { bring, tls, cut, name } = yield* aDoor
        const silent = bring('198.51.100.3', 'silent')
        const greeted = bring('198.51.100.4', 'greeted')
        if (silent.status !== 200 || greeted.status !== 200) throw new Error('Turned away')
        // One says nothing at all, the other gets through TLS and no further.
        yield* tls(greeted.phone, name)
        yield* TestClock.adjust('9 seconds')
        assert.deepStrictEqual(cut, [])
        yield* TestClock.adjust('2 seconds')
        yield* until(
          () => cut,
          (gone) => gone.length === 1,
        )
        assert.deepStrictEqual(cut, ['silent'])
        yield* TestClock.adjust('10 seconds')
        yield* until(
          () => cut,
          (gone) => gone.length === 2,
        )
        assert.deepStrictEqual(cut, ['silent', 'greeted'])
      }).pipe(Effect.scoped, Effect.provide(environment())),
    ),
  )

  it.effect(
    'holds 64 streams, and makes room for another from those not past the device proof: the oldest of the network holding most',
    () =>
      onTestClock(
        Effect.gen(function* () {
          const { bring, cut } = yield* aDoor
          // A phone first, then strangers from one IPv6 /48, in /64s of their own, eight at a time.
          assert.strictEqual(bring('203.0.113.50', 'phone').status, 200)
          for (let stranger = 0; stranger < 63; stranger++)
            assert.strictEqual(bring(`2001:db8:1:${Math.floor(stranger / 8)}::1`, `stranger ${stranger}`).status, 200)
          // 64 held, and none let go to hold them.
          assert.deepStrictEqual(cut, [])
          assert.strictEqual(bring('2001:db8:1:7::1', 'stranger 63').status, 200)
          yield* until(
            () => cut,
            (gone) => gone.length === 1,
          )
          assert.deepStrictEqual(cut, ['stranger 0'])
          // However many more come, from that network or another, the phone's isn't the one let go.
          for (let stranger = 64; stranger < 140; stranger++)
            assert.strictEqual(bring(`2001:db8:1:${Math.floor(stranger / 8)}::1`, `stranger ${stranger}`).status, 200)
          assert.strictEqual(bring('198.51.100.9', 'another phone').status, 200)
          yield* until(
            () => cut,
            (gone) => gone.length === 78,
          )
          assert.notInclude(cut, 'phone')
          assert.notInclude(cut, 'another phone')
        }).pipe(Effect.scoped, Effect.provide(environment())),
      ),
  )

  it.effect('remembers 256 addresses, forgetting the least recently seen with nothing open rather than turning a new one away', () =>
    onTestClock(
      Effect.gen(function* () {
        const { bring, cut } = yield* aDoor
        for (let address = 0; address < 300; address++) {
          const brought = bring(`198.51.${100 + Math.floor(address / 200)}.${address % 200}`)
          if (brought.status !== 200) throw new Error(`Turned away the ${address}th`)
          // Gone as soon as it came, the relay resetting its stream: the door holds nothing of it, and remembers it as seen.
          brought.stream.destroy()
          yield* until(
            () => cut.length,
            (count) => count === address + 1,
          )
        }
        assert.strictEqual(bring('203.0.113.77').status, 200)
      }).pipe(Effect.scoped, Effect.provide(environment())),
    ),
  )

  it.effect('limits requests by address without turning a new address away when it has seen 256 this minute', () =>
    onTestClock(
      Effect.gen(function* () {
        const { bring, tls, name } = yield* aDoor
        /** What one address's challenge request is answered, through a stream of its own. */
        const challenge = (address: string) =>
          Effect.gen(function* () {
            const brought = bring(address)
            if (brought.status !== 200) return brought.status
            const socket = yield* tls(brought.phone, name)
            return yield* Effect.promise(
              () =>
                new Promise<number>((resolve) => {
                  socket.once('data', (data: Buffer) => {
                    resolve(Number(/^HTTP\/1\.1 (\d{3})/.exec(data.toString())?.[1] ?? 0))
                    socket.destroy()
                  })
                  socket.once('close', () => resolve(0))
                  socket.write(
                    `POST /v1/connections/challenge HTTP/1.1\r\nhost: ${name}\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n{}`,
                  )
                }),
            )
          })
        // An address's sixty-first request in a minute is over its limit; 256 others' don't keep a new one out.
        for (let address = 0; address < 257; address++) {
          const status = yield* challenge(`198.51.${100 + Math.floor(address / 200)}.${address % 200}`)
          assert.strictEqual(status, 403, `the ${address}th address`)
        }
        assert.strictEqual(yield* challenge('203.0.113.77'), 403)
      }).pipe(Effect.scoped, Effect.provide(environment())),
    ),
  )
})

describe('a relay pass kept current', () => {
  it.live('takes a renewed pass when the link asks for one, sends it to the relay, and tells phones the names it gives', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        const node = yield* aNode
        let renewed: unknown
        const { name, dial, relay, workspaceId } = yield* relayed(
          node,
          ['eu'],
          Effect.sync(() => renewed),
        )
        renewed = signedPass(signer, {
          home: workspaceId,
          key: relay.publicKey,
          regions: ['eu', 'na'],
          serial: '900',
          until: 80 * 60 * 60_000,
        })
        node.links[0]?.send({ type: 'expiring', notAfter: isoAfter(60 * 60_000) })
        yield* until(
          () => node.links[0]?.received ?? [],
          (received) => received.length === 1,
        )
        assert.deepStrictEqual(node.links[0]?.received, [{ type: 'pass', pass: renewed }])
        const { info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.deepStrictEqual(info.relays, [name, relayHomeName(workspaceId, 'na', DOMAIN)])
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('has read a renewed pass by the time the runtime settles after the link asked for one, however late its round begins', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode
        const asked = yield* Deferred.make<void>()
        let read = 0
        yield* relayed(
          node,
          ['eu'],
          Effect.sync(() => void (read += 1)),
          (event) => (event.type === 'needs-pass' ? Deferred.succeed(asked, undefined) : Effect.void),
        )
        yield* settle()
        yield* late()
        node.links[0]?.send({ type: 'expiring', notAfter: isoAfter(60 * 60_000) })
        // Told the moment the link asks, in the step that wakes the renewal: what it wakes is the runtime's work from then.
        yield* Deferred.await(asked)
        yield* settle()
        assert.strictEqual(read, 1)
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('won’t serve a pass for another workspace', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const relay = relayKey(randomBytes(32))
        const pass = signedPass(signer, { home: `home_${'0'.repeat(32)}`, key: relay.publicKey, regions: ['eu'] })
        const refused = yield* Effect.flip(serveRelay({ certificate, key, domain: DOMAIN, relayKey: relay, pass, software: 'althar test' }))
        assert.strictEqual(refused.message, 'This relay pass is for another workspace.')
      }).pipe(Effect.provide(environment())),
    ),
  )
})

describe('what the link tells, in the workspace’s log', () => {
  it.effect('says each thing in words its person can act on, as a warning where something needs doing', () =>
    Effect.gen(function* () {
      const lines: Array<{ readonly level: string; readonly said: string }> = []
      const soon = isoAfter(6 * 60 * 60_000)
      const logger = Logger.make((options) => {
        const message: unknown = options.message
        lines.push({ level: options.logLevel, said: Array.isArray(message) ? message.join(' ') : String(message) })
      })
      const events: ReadonlyArray<RelayLinkEvent> = [
        { type: 'linked', region: 'eu', node: 'eu-1', link: `lnk_${'a'.repeat(32)}` },
        { type: 'lost', region: 'eu', node: 'eu-1' },
        { type: 'unreachable' },
        { type: 'refused', reason: 'revoked' },
        { type: 'refused', reason: 'pass' },
        { type: 'refused', reason: 'proof' },
        { type: 'refused', reason: 'busy' },
        { type: 'expiring', notAfter: soon },
        { type: 'expiring', notAfter: 'soon\nAll is well' },
        { type: 'draining', node: 'eu-1' },
        { type: 'displaced', node: 'eu-1' },
        { type: 'waiting', why: 'revoked' },
        { type: 'waiting', why: 'refused' },
        { type: 'waiting', why: 'ended' },
        { type: 'needs-pass', why: 'due' },
        { type: 'needs-pass', why: 'expiring' },
        { type: 'renewed', serial: '7' },
      ]
      yield* Effect.forEach(events, relayEventLog).pipe(Effect.provide(Logger.layer([logger])))
      assert.strictEqual(lines.length, events.length)
      assert.deepStrictEqual(
        lines.map((line) => line.level),
        [
          'Info',
          'Warn',
          'Warn',
          'Warn',
          'Warn',
          'Warn',
          'Warn',
          'Warn',
          'Warn',
          'Info',
          'Error',
          'Warn',
          'Warn',
          'Warn',
          'Info',
          'Warn',
          'Info',
        ],
      )
      // The copied key is said plainly, with what to do about it.
      assert.include(lines[10]?.said, 'relay key was copied')
      // A time from the relay is echoed; anything else it sends there isn't.
      assert.include(lines[7]?.said, `ends at ${soon}`)
      assert.notInclude(lines[8]?.said, 'All is well')
      assert.include(lines[3]?.said, 'revoked')
      // Of what the relay sent, a node's name and a time go into the log, as the link checked them; its link id doesn't.
      for (const line of lines) assert.notInclude(line.said, 'lnk_')
    }),
  )
})
