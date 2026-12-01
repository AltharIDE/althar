import { createHash, randomBytes, X509Certificate } from 'node:crypto'
import { mkdtempSync, readFileSync } from 'node:fs'
import { request, type Agent } from 'node:https'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { duplexPair } from 'node:stream'
import { connect, type TLSSocket } from 'node:tls'

import { API_VERSION, type HttpsHomeTarget, type PairingCode, relayHomeName } from '@althar/contracts'
import { isoAfter, waitFor } from '@althar/testing'
import {
  apiClient,
  completeDevicePairing,
  createDeviceKey,
  decodePairingCode,
  type DeviceKey,
  type HomeDial,
  homeHttpsAgent,
  openHttpsConnection,
  relayKey,
  type RelayLinkEvent,
  signDeviceMessage,
  tlsPublicKeyPin,
} from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Logger, Scope } from 'effect'
import { TestClock } from 'effect/testing'

import { services } from '../src/Api'
import { DevicePairings } from '../src/DevicePairings'
import { Instance } from '../src/Instance'
import { listenNetworkApi } from '../src/networkApi'
import { openRelayedDoor, relayedClientKey, relayEventLog, serveRelay } from '../src/relayedDoor'
import { Secrets } from '../src/Secrets'
import { passSigner, relayNode, type RelayNode, signedPass, testAuthority } from '../../transport-node/tests/fakeRelay'
import { fakeAgents, fakeConnectors, onTestClock, ROOMY } from './support'

const certificate = readFileSync(new URL('../../transport-node/tests/fixtures/tls/certificate.pem', import.meta.url))
const key = readFileSync(new URL('../../transport-node/tests/fixtures/tls/key.pem', import.meta.url))
const DOMAIN = 'relay.test'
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

/** The home's own network listener, and a device paired through it, as a phone pairs on the home's Wi-Fi. */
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

/** The home linked to the relay node, phones let in through it, and what its link told. */
const relayed = (node: RelayNode, regions: ReadonlyArray<string> = ['eu'], renewal?: Effect.Effect<unknown>) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const relay = relayKey(randomBytes(32))
    const pass = signedPass(signer, { home: instance.homeId, key: relay.publicKey, regions })
    const events: Array<RelayLinkEvent> = []
    yield* serveRelay({
      certificate,
      key,
      domain: DOMAIN,
      relayKey: relay,
      pass,
      software: 'althar test',
      ca: authority.certificate,
      nodes: () => Effect.succeed([{ address: node.host, port: node.port }]),
      report: (event) => Effect.sync(() => void events.push(event)),
      ...(renewal === undefined ? {} : { renewal }),
    })
    yield* until(
      () => events,
      (seen) => seen.some((event) => event.type === 'linked'),
    )
    const name = relayHomeName(instance.homeId, 'eu', DOMAIN)
    const dial: HomeDial = { host: node.host, port: node.clientPort }
    return { name, dial, events, relay, homeId: instance.homeId }
  })

const through = (target: HttpsHomeTarget, device: DeviceKey, name: string, dial: HomeDial) =>
  openHttpsConnection({ ...target, origin: `https://${name}` }, (message) => signDeviceMessage(device.privateKey, message), dial)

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
  it.live('lets a paired phone through to the API, with the same key and proof, and tells it the home’s relay names', () =>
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

  it.live('serves the relay whether or not the home’s own network listener is up', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        yield* Scope.close(lan, Exit.void)
        const node = yield* aNode
        const { name, dial } = yield* relayed(node)
        const { info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.strictEqual(info.identity.deviceId, target.deviceId)
        // With no listener, no pairing code: a phone pairs on the home's network, never through the relay.
        assert.strictEqual((yield* Effect.flip((yield* DevicePairings).create())).reason, 'PhonesCantReach')
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live(
    'serves only the challenge and the API: pairing, the home’s info and the rest are not found, and Host must be its relay name',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const lan = yield* Scope.make()
          const { target, device } = yield* paired(lan)
          const node = yield* aNode
          const { name, dial } = yield* relayed(node)
          const origin = `https://${name}`
          const agent = yield* homeHttpsAgent(origin, { tlsKeyPin: target.tlsKeyPin, tlsCertificate: target.tlsCertificate ?? '' }, dial)
          const json = { 'content-type': 'application/json' }
          assert.strictEqual(yield* probe(origin, agent, '/v1/info'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/pairing/complete', 'POST', json, '{}'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/approve-permission'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/permission-approvals', 'POST', json, '{}'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/connections/challenge'), 404)
          assert.strictEqual(yield* probe(origin, agent, '/v1/connections/challenge', 'POST', { 'content-type': 'text/plain' }, '{}'), 403)
          const challenge = JSON.stringify({ homeId: target.homeId, deviceId: target.deviceId })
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
          // The upgrade wants a proof, as on the home's own network.
          const upgrade = {
            connection: 'Upgrade',
            upgrade: 'websocket',
            'sec-websocket-version': '13',
            'sec-websocket-key': randomBytes(16).toString('base64'),
          }
          assert.strictEqual(yield* probe(origin, agent, '/v1/api', 'GET', { ...upgrade, authorization: 'Althar-Device invalid' }), 403)
          assert.strictEqual(yield* probe(origin, agent, '/v1/api', 'GET', { ...upgrade, host: '127.0.0.1' }), 403)
          // And a device it revoked is turned away here too.
          yield* (yield* DevicePairings).revokeConnection(target.deviceId)
          yield* Effect.flip(through(target, device, name, dial))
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
                const socket = connect({ host: node.host, port: node.clientPort, servername: name, rejectUnauthorized: false })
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

  it.effect('holds at most 64 relayed streams and 8 from one address, and lets go of one not through in 20 seconds', () =>
    onTestClock(
      Effect.gen(function* () {
        const instance = yield* Instance
        const name = relayHomeName(instance.homeId, 'eu', DOMAIN)
        const door = yield* openRelayedDoor({ certificate, key, names: [name] })
        const answers = Array.from({ length: 8 }, () => door.answer({ address: '198.51.100.1', node: 'eu-1' }).status)
        assert.deepStrictEqual(
          answers,
          Array.from({ length: 8 }, () => 200),
        )
        assert.strictEqual(door.answer({ address: '198.51.100.1', node: 'eu-1' }).status, 429)
        // A phone that gives another home's name in TLS is let go as soon as it says so.
        const named = (servername: string) => {
          const answer = door.answer({ address: '198.51.100.2', node: 'eu-1' })
          if (answer.status !== 200) throw new Error('Turned away')
          const [ours, theirs] = duplexPair()
          // The door letting its side go ends the phone's, as the relay resets the phone's stream.
          ours.once('close', () => theirs.destroy())
          answer.take(ours)
          return Effect.promise(
            () =>
              new Promise<TLSSocket>((resolve) => {
                const socket = connect({ socket: theirs, servername, rejectUnauthorized: false })
                socket.once('secureConnect', () => resolve(socket))
                socket.on('error', () => undefined)
              }),
          )
        }
        const strangerName = relayHomeName(`home_${'0'.repeat(32)}`, 'eu', DOMAIN)
        const stranger = yield* named(strangerName)
        // What it asks is never answered: the door has let it go already.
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
        // One for this home that never gets through to the API is let go after 20 seconds.
        const idle = yield* named(name.toUpperCase())
        yield* TestClock.adjust('15 seconds')
        assert.isFalse(idle.destroyed || idle.readableEnded)
        yield* TestClock.adjust('10 seconds')
        yield* until(
          () => idle.destroyed || idle.readableEnded,
          (gone) => gone,
        )
        // Full: 64 at once, whoever they are from.
        for (let address = 10; address < 18; address++)
          for (let one = 0; one < 8; one++) door.answer({ address: `198.51.100.${address}`, node: 'eu-1' })
        assert.strictEqual(door.answer({ address: '198.51.100.99', node: 'eu-1' }).status, 503)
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
        const { name, dial, relay, homeId } = yield* relayed(
          node,
          ['eu'],
          Effect.sync(() => renewed),
        )
        renewed = signedPass(signer, { home: homeId, key: relay.publicKey, regions: ['eu', 'na'], serial: '900', until: 80 * 60 * 60_000 })
        node.links[0]?.send({ type: 'expiring', notAfter: 'soon' })
        yield* until(
          () => node.links[0]?.received ?? [],
          (received) => received.length === 1,
        )
        assert.deepStrictEqual(node.links[0]?.received, [{ type: 'pass', pass: renewed }])
        const { info } = yield* apiClient(yield* through(target, device, name, dial))
        assert.deepStrictEqual(info.relays, [name, relayHomeName(homeId, 'na', DOMAIN)])
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('won’t serve a pass for another home', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const relay = relayKey(randomBytes(32))
        const pass = signedPass(signer, { home: `home_${'0'.repeat(32)}`, key: relay.publicKey, regions: ['eu'] })
        const refused = yield* Effect.flip(serveRelay({ certificate, key, domain: DOMAIN, relayKey: relay, pass, software: 'althar test' }))
        assert.strictEqual(refused.message, 'This relay pass is for another home.')
      }).pipe(Effect.provide(environment())),
    ),
  )
})

describe('what the link tells, in the home’s log', () => {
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
      // Nothing an event carries from the relay but a node's name or a time goes into the log.
      for (const line of lines) assert.notInclude(line.said, 'lnk_')
    }),
  )
})
