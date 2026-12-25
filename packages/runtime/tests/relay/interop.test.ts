import { type ChildProcess, spawn } from 'node:child_process'
import { createHash, generateKeyPairSync, randomBytes, sign, X509Certificate } from 'node:crypto'
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer as createHttps, request } from 'node:https'
import { createServer as createTcp } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import type { Duplex } from 'node:stream'
import { connect, createServer as createTls } from 'node:tls'

import { waitFor } from '@althar/testing'
import { API_VERSION, canonicalJson, type PairingCode, relayHomeName, relayLinkName, relayWorkerName } from '@althar/contracts'
import {
  apiClient,
  completeDevicePairing,
  createDeviceKey,
  type WorkspaceDial,
  workspaceHttpsAgent,
  issueCertificate,
  newKey,
  openWorkspaceConnection,
  openHttpsConnection,
  relayKey,
  type RelayLinkEvent,
  signDeviceMessage,
  tlsPublicKeyPin,
} from '@althar/transport-node'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Scope } from 'effect'

import { services } from '../../src/api/api'
import { DevicePairings } from '../../src/api/clients/devicePairings'
import { Instance } from '../../src/store/instance/instance'
import { listenNetworkApi } from '../../src/api/clients/networkApi'
import { serveRelay } from '../../src/api/clients/relayedDoor'
import { Secrets } from '../../src/connections/secrets'
import { passSigner, signedPass, testAuthority } from '../../../transport-node/tests/fakeRelay'
import { fakeAgents, fakeConnectors, ROOMY } from '../support/support'

/*
 * The workspace and the real relay together. The relay's own tests and the workspace's
 * fake relay each check one side against PROTOCOL.md; these run the relay
 * (apps/relay, Rust) as its own process, the workspace's link and relayed door as
 * the runtime runs them, and a paired phone through both, so a difference in
 * how the two read the protocol fails here. `cargo build -p althar-relay`
 * first; ALTHAR_RELAY names another build.
 */

const RELAY = process.env.ALTHAR_RELAY ?? new URL('../../../../target/debug/althar-relay', import.meta.url).pathname
const DOMAIN = 'relay.test'
const REGION = 'eu'
const ROOT_DOMAIN = 'althar.relay-trust.v1\n'

const certificate = readFileSync(new URL('../../../transport-node/tests/fixtures/tls/certificate.pem', import.meta.url))
const key = readFileSync(new URL('../../../transport-node/tests/fixtures/tls/key.pem', import.meta.url))

const environment = () =>
  services({
    database: ':memory:',
    worktreeRoot: mkdtempSync(join(tmpdir(), 'althar-relay-interop-work-')),
    appVersion: 'test',
    deviceName: 'Host',
    agents: fakeAgents(),
    secrets: Secrets.memory(),
    connectors: fakeConnectors({}),
    busy: { machine: ROOMY },
  })

/** A port free on loopback a moment ago, for the relay's configuration, which names its ports. */
const freePort = () =>
  new Promise<number>((resolve, reject) => {
    const server = createTcp()
    server.once('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      const port = address !== null && typeof address === 'object' ? address.port : 0
      server.close(() => resolve(port))
    })
  })

const base64url = (bytes: Buffer) => bytes.toString('base64url')
const at = (offset: number) => new Date(Date.now() + offset).toISOString()

/** Althar Cloud's side of trust: a root, the pass-signing key it vouches for, and the bundles it signs. */
const trustRoot = () => {
  const root = generateKeyPairSync('ed25519')
  const signer = passSigner()
  const signerKey = base64url(signer.publicKey.export({ type: 'spki', format: 'der' }).subarray(-32))
  const bundle = (seq: number, revoked: { readonly homes?: ReadonlyArray<string> } = {}) => {
    const body = {
      v: 1,
      seq,
      issuedAt: at(-60_000),
      expiresAt: at(7 * 24 * 60 * 60_000),
      keys: [{ kid: signer.kid, key: signerKey, from: at(-60 * 60_000), until: at(30 * 24 * 60 * 60_000) }],
      revoked: { homes: [...(revoked.homes ?? [])], serials: [] },
    }
    const sig = sign(null, Buffer.from(ROOT_DOMAIN + canonicalJson(body), 'utf8'), root.privateKey)
    return JSON.stringify({ bundle: body, sig: base64url(sig) })
  }
  return { rootKey: base64url(root.publicKey.export({ type: 'spki', format: 'der' }).subarray(-32)), signer, bundle }
}

interface Relay {
  readonly host: string
  readonly port: number
  readonly signer: ReturnType<typeof passSigner>
  readonly authority: ReturnType<typeof testAuthority>
  /** Publishes the next trust bundle where the node fetches it, every second. */
  publish(revoked: { readonly homes?: ReadonlyArray<string> }): void
  /** What the node has written to its log so far. */
  readonly log: () => string
  readonly process: ChildProcess
}

/** A relay node of its own, `althar-relay` with a certificate authority, a trust root and a bundle server made for it. */
const aRelay = Effect.acquireRelease(
  Effect.promise(async (): Promise<Relay> => {
    if (!existsSync(RELAY)) throw new Error(`No relay at ${RELAY}: run \`cargo build -p althar-relay\`, or set ALTHAR_RELAY.`)
    const folder = mkdtempSync(join(tmpdir(), 'althar-relay-interop-'))
    const authority = testAuthority()
    const link = newKey()
    const linkName = relayLinkName(REGION, DOMAIN)
    writeFileSync(join(folder, 'ca.pem'), authority.certificate)
    writeFileSync(
      join(folder, 'link.pem'),
      issueCertificate({
        name: linkName,
        publicKey: link.publicKey,
        use: { kind: 'server', hosts: [linkName] },
        issuer: authority,
        now: Date.now(),
      }),
    )
    writeFileSync(join(folder, 'link.key'), link.key, { mode: 0o600 })

    // Where the node fetches its bundles, as from Althar Cloud: HTTPS, under the same authority.
    const trust = trustRoot()
    let seq = 1
    let published = trust.bundle(seq)
    writeFileSync(join(folder, 'trust.json'), published)
    const served = newKey()
    const server = createHttps(
      {
        cert: issueCertificate({
          name: 'localhost',
          publicKey: served.publicKey,
          use: { kind: 'server', hosts: ['localhost'] },
          issuer: authority,
          now: Date.now(),
        }),
        key: served.key,
      },
      (_request, response) => {
        response.writeHead(200, { 'content-type': 'application/json' })
        response.end(published)
      },
    )
    const trustPort = await new Promise<number>((resolve) =>
      server.listen(0, '127.0.0.1', () => {
        const address = server.address()
        resolve(address !== null && typeof address === 'object' ? address.port : 0)
      }),
    )

    const port = await freePort()
    const admin = await freePort()
    const config = join(folder, 'relay.toml')
    writeFileSync(
      config,
      [
        `domain = "${DOMAIN}"`,
        `region = "${REGION}"`,
        'node = "eu-1"',
        'proxy_protocol = "off"',
        '[listen]',
        `public = "127.0.0.1:${port}"`,
        `admin = "127.0.0.1:${admin}"`,
        '[tls]',
        'certificate = "link.pem"',
        'key = "link.key"',
        '[trust]',
        `root = "${trust.rootKey}"`,
        `url = "https://localhost:${trustPort}/v1/relay/trust"`,
        'ca = "ca.pem"',
        'state = "trust.json"',
        'every_seconds = 1',
        '[drain]',
        'grace_seconds = 1',
        'timeout_seconds = 5',
        '[log]',
        'format = "text"',
        'level = "info"',
        'client_addresses = true',
        '',
      ].join('\n'),
    )

    const child = spawn(RELAY, ['--config', config], { stdio: ['ignore', 'pipe', 'pipe'] })
    let log = ''
    child.stdout?.on('data', (chunk: Buffer) => (log += chunk.toString('utf8')))
    child.stderr?.on('data', (chunk: Buffer) => (log += chunk.toString('utf8')))
    child.once('exit', () => server.close())
    // Ready once it answers its readiness check: listening, with a bundle in force.
    const status = await waitFor(
      () =>
        child.exitCode !== null
          ? -1
          : fetch(`http://127.0.0.1:${admin}/readyz`).then(
              (response) => response.status,
              () => 0,
            ),
      (answer) => answer === 200 || answer === -1,
      'the relay to answer its readiness check',
    ).catch((error: unknown) => {
      throw new Error(`${String(error)}\nThe relay logged:\n${log}`)
    })
    if (status === -1) throw new Error(`The relay stopped at once:\n${log}`)
    return {
      host: '127.0.0.1',
      port,
      signer: trust.signer,
      authority,
      publish: (revoked) => {
        seq += 1
        published = trust.bundle(seq, revoked)
      },
      log: () => log,
      process: child,
    }
  }),
  (relay) =>
    Effect.promise(
      () =>
        new Promise<void>((resolve) => {
          if (relay.process.exitCode !== null || relay.process.signalCode !== null) return resolve()
          const killer = setTimeout(() => relay.process.kill('SIGKILL'), 10_000)
          relay.process.once('exit', () => {
            clearTimeout(killer)
            resolve()
          })
          relay.process.kill('SIGTERM')
        }),
    ),
)

/** A wait in the test, which, if it gives up, says what the relay logged too. */
const awaited = <A>(relay: Relay, wait: Promise<A>) =>
  Effect.promise(() =>
    wait.catch((error: unknown) => {
      throw new Error(`${String(error)}\nThe relay logged:\n${relay.log()}`)
    }),
  )

/** A phone paired on the workspace's own network, as on its Wi-Fi. */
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

/** The workspace linked to the relay with a pass its trust root vouches for, and what its link told. */
const linked = (relay: Relay, workers?: () => ((connection: Duplex, verified: () => void) => void) | null) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const relayed = relayKey(randomBytes(32))
    const events: Array<RelayLinkEvent> = []
    yield* serveRelay({
      certificate,
      key,
      domain: DOMAIN,
      relayKey: relayed,
      pass: signedPass(relay.signer, { home: instance.workspaceId, key: relayed.publicKey, regions: [REGION] }),
      software: 'althar interop',
      ca: relay.authority.certificate,
      nodes: () => Effect.succeed([{ address: relay.host, port: relay.port }]),
      report: (event) => Effect.sync(() => void events.push(event)),
      ...(workers === undefined ? {} : { workers }),
    })
    yield* awaited(
      relay,
      waitFor(() => events.some((event) => event.type === 'linked'), Boolean, 'the workspace to link'),
    )
    const dial: WorkspaceDial = { host: relay.host, port: relay.port }
    return { workspaceId: instance.workspaceId, name: relayHomeName(instance.workspaceId, REGION, DOMAIN), dial, events }
  })

/** The workspace's certificate, which a phone pins: a handshake that ends in it reached this workspace. */
const workspaceCertificate = new X509Certificate(certificate).raw

/** Whether a TLS handshake for `name` through the relay reaches the workspace, by the certificate its phones pin. */
const handshake = (relay: Relay, name: string) =>
  Effect.promise(
    () =>
      new Promise<boolean>((resolve) => {
        const socket = connect({
          host: relay.host,
          port: relay.port,
          servername: name,
          ALPNProtocols: ['http/1.1'],
          ca: certificate,
          checkServerIdentity: (_name, peer) =>
            peer.raw.equals(workspaceCertificate) ? undefined : new Error('Not the workspace’s certificate'),
        })
        socket.once('secureConnect', () => {
          resolve(true)
          socket.destroy()
        })
        socket.once('error', () => resolve(false))
        socket.once('close', () => resolve(false))
      }),
  )

describe('the workspace and the relay together', () => {
  it.live('take a paired phone through to its home’s API, and to nothing else', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        const relay = yield* aRelay
        const { name, dial, events } = yield* linked(relay)
        const welcome = events.find((event) => event.type === 'linked')
        assert.strictEqual(welcome?.type === 'linked' && `${welcome.region} ${welcome.node}`, `${REGION} eu-1`)
        assert.match(welcome?.type === 'linked' ? welcome.link : '', /^lnk_[0-9a-f]{32}$/)
        const sign = (message: string) => signDeviceMessage(device.privateKey, message)
        const { api, info } = yield* apiClient(yield* openHttpsConnection(target, sign, { name, dial }))
        assert.strictEqual(info.identity.deviceId, target.deviceId)
        assert.deepStrictEqual(info.relays, [name])
        assert.strictEqual((yield* api.ListProjects()).projects.length, 0)

        // Through the relay the workspace serves its challenge and its API alone.
        const origin = `https://${name}`
        const workspaceName = new URL(target.origin).hostname
        const trust = { tlsKeyPin: target.tlsKeyPin, tlsCertificate: target.tlsCertificate ?? '' }
        const agent = yield* workspaceHttpsAgent(origin, trust, { ...dial, workspaceName })
        const status = yield* Effect.promise(
          () =>
            new Promise<number>((resolve) => {
              const asked = request(new URL('/v1/info', origin), { agent, servername: name }, (response) => {
                response.resume()
                resolve(response.statusCode ?? 0)
              })
              asked.once('error', () => resolve(0))
              asked.end()
            }),
        )
        assert.strictEqual(status, 404)

        // A workspace that isn't linked, or doesn't exist, reads as nothing there at all.
        assert.isFalse(yield* handshake(relay, relayHomeName(`home_${'0'.repeat(32)}`, REGION, DOMAIN)))
        assert.isFalse(yield* handshake(relay, `h-${name.slice(2, 34)}.na.${DOMAIN}`))
        assert.isTrue(yield* handshake(relay, name))
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live(
    'take a worker through to its workspace’s worker port by its w- name, with mutual TLS, and no one without a worker’s certificate',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const relay = yield* aRelay
          // The workspace's worker authority, its certificate on the worker port, and a worker's from it, as enrolling gives them.
          const workerAuthority = testAuthority()
          const served = newKey()
          const enrolled = newKey()
          const now = Date.now()
          const workspaceName = 'home.althar.invalid'
          const port = createTls({
            cert: issueCertificate({
              name: workspaceName,
              publicKey: served.publicKey,
              use: { kind: 'server', hosts: [workspaceName] },
              issuer: workerAuthority,
              now,
            }),
            key: served.key,
            ca: workerAuthority.certificate,
            requestCert: true,
            rejectUnauthorized: true,
            ALPNProtocols: ['h2'],
          })
          const met: Array<string> = []
          // As the workspace's worker listener does: the door hears a worker is through once its certificate is.
          const told: Array<() => void> = []
          port.on('secureConnection', (socket) => {
            told.shift()?.()
            met.push(String(socket.getPeerCertificate().subject.CN))
            socket.end('the worker port')
          })
          port.on('tlsClientError', () => void told.shift())
          const { workspaceId } = yield* linked(relay, () => (connection, verified) => {
            told.push(verified)
            port.emit('connection', connection)
          })
          const name = relayWorkerName(workspaceId, REGION, DOMAIN)
          const certificate = issueCertificate({
            name: 'worker_1',
            publicKey: enrolled.publicKey,
            use: { kind: 'client' },
            issuer: workerAuthority,
            now,
          })
          /** A worker dialling the relay with the workspace's w- name, checking the workspace by the name it enrolled with: what it read. */
          const worker = (withCertificate: boolean) =>
            Effect.promise(
              () =>
                new Promise<string | null>((resolve) => {
                  let said = ''
                  const socket = connect({
                    host: relay.host,
                    port: relay.port,
                    servername: name,
                    ALPNProtocols: ['h2'],
                    ca: workerAuthority.certificate,
                    checkServerIdentity: (_given, peer) =>
                      peer.subject.CN === workspaceName ? undefined : new Error('Not the workspace’s worker port'),
                    ...(withCertificate ? { cert: certificate, key: enrolled.key } : {}),
                  })
                  socket.on('data', (data: Buffer) => (said += data.toString()))
                  socket.once('error', () => resolve(null))
                  socket.once('close', () => resolve(said === '' ? null : said))
                }),
            )
          assert.strictEqual(yield* worker(true), 'the worker port')
          assert.isNull(yield* worker(false))
          assert.deepStrictEqual(met, ['worker_1'])
        }).pipe(Effect.provide(environment())),
      ),
  )

  it.live('take a window away from its workspace’s network to the home through the relay, once its own address doesn’t answer', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const lan = yield* Scope.make()
        const { target, device } = yield* paired(lan)
        const relay = yield* aRelay
        const { name, dial } = yield* linked(relay)
        const sign = (message: string) => signDeviceMessage(device.privateKey, message)
        // On the workspace, its own address answers.
        const near = yield* apiClient(yield* openWorkspaceConnection({ ...target, relays: [name] }, sign, () => dial))
        assert.strictEqual(near.info.identity.deviceId, target.deviceId)
        // Away: its own address answers no more, and the relay takes it there, to the same key.
        yield* Scope.close(lan, Exit.void)
        const away = yield* apiClient(yield* openWorkspaceConnection({ ...target, relays: [name] }, sign, () => dial))
        assert.strictEqual(away.info.identity.deviceId, target.deviceId)
        assert.deepStrictEqual(away.info.relays, [name])
        assert.strictEqual((yield* away.api.ListProjects()).projects.length, 0)
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('let a workspace go as soon as a bundle revokes it, and the workspace waits for a new pass', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const relay = yield* aRelay
        const { workspaceId, name, events } = yield* linked(relay)
        assert.isTrue(yield* handshake(relay, name))
        relay.publish({ homes: [workspaceId] })
        yield* awaited(
          relay,
          waitFor(
            () => events.some((event) => event.type === 'refused' && event.reason === 'revoked'),
            Boolean,
            'the workspace to hear its pass was revoked',
          ),
        )
        // It asks for a new pass: told by the link's renewal, which wakes on the refusal a moment after it is said.
        yield* awaited(
          relay,
          waitFor(
            () => events.some((event) => event.type === 'needs-pass' && event.why === 'revoked'),
            Boolean,
            'the workspace to ask for a new pass',
          ),
        )
        // It doesn't link again with that pass: when its backoff is up, it waits for a new one.
        yield* awaited(
          relay,
          waitFor(
            () => events.some((event) => event.type === 'waiting' && event.why === 'revoked'),
            Boolean,
            'the workspace to wait for a new pass',
          ),
        )
        assert.strictEqual(events.filter((event) => event.type === 'linked').length, 1)
        assert.isFalse(yield* handshake(relay, name))
      }).pipe(Effect.provide(environment())),
    ),
  )

  it.live('tell a workspace that its node is draining before the node goes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const relay = yield* aRelay
        const { events } = yield* linked(relay)
        relay.process.kill('SIGTERM')
        yield* awaited(
          relay,
          waitFor(
            () => events.some((event) => event.type === 'draining' && event.node === 'eu-1'),
            Boolean,
            'the workspace to hear the node is draining',
          ),
        )
        // The reason came before the link ended: draining, never a bare loss.
        const ending = events.findIndex((event) => event.type === 'draining' || event.type === 'lost')
        assert.strictEqual(events[ending]?.type, 'draining')
      }).pipe(Effect.provide(environment())),
    ),
  )
})
