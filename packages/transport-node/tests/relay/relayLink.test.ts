import { randomBytes, X509Certificate } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { constants, type OutgoingHttpHeaders } from 'node:http2'
import type { Duplex } from 'node:stream'
import { connect, createSecureContext, createServer as createTlsServer, type PeerCertificate, type Server, TLSSocket } from 'node:tls'

import { relayHomeName, relayWorkerName } from '@althar/contracts'
import { waitFor } from '@althar/testing'
import { isoAfter } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Random, Scope } from 'effect'
import { TestClock } from 'effect/testing'

import { RELAY_LINK_ALPN, relayKey } from '../../src/relay/relayFrames'
import { relayLink, type RelayAnswer, type RelayClient, type RelayLinkEvent, type RelayNodeAddress } from '../../src/relay/relayLink'
import {
  type NodeLink,
  passSigner,
  type PassFields,
  relayNode,
  type RelayNode,
  type RelayNodeOptions,
  signedPass,
  silentHop,
  testAuthority,
} from '../fakeRelay'

const certificate = readFileSync(new URL('../fixtures/tls/certificate.pem', import.meta.url))
const key = readFileSync(new URL('../fixtures/tls/key.pem', import.meta.url))
const DOMAIN = 'relay.test'
/** A phone's trust in the workspace: its certificate, pinned, whatever name it was given. */
const pinned = {
  ca: certificate,
  checkServerIdentity: (_name: string, peer: PeerCertificate) =>
    peer.raw.equals(new X509Certificate(certificate).raw) ? undefined : new Error('Not the workspace’s certificate'),
}
const { NGHTTP2_CANCEL } = constants
const authority = testAuthority()
const signer = passSigner()
/** Half of every backoff, and the second of two nodes. */
const half: Random.Random = { nextIntUnsafe: () => 0, nextDoubleUnsafe: () => 0.5 }

const until = <A>(read: () => A, check: (value: A) => boolean) => Effect.promise(() => waitFor(read, check))

const aNode = (options: Partial<RelayNodeOptions> = {}) =>
  Effect.acquireRelease(
    Effect.promise(() => relayNode({ domain: DOMAIN, region: 'eu', node: 'eu-1', authority, signer, ...options })),
    (node) => Effect.promise(() => node.close()),
  )
const at = (node: RelayNode): RelayNodeAddress => ({ address: node.host, port: node.port })

/** A workspace: its id, its relay key, and passes for it. */
const aHome = (regions: ReadonlyArray<string> = ['eu']) => {
  const workspaceId = `home_${randomBytes(16).toString('hex')}`
  const relay = relayKey(randomBytes(32))
  return {
    workspaceId,
    relay,
    pass: (fields: Partial<PassFields> = {}) => signedPass(signer, { home: workspaceId, key: relay.publicKey, regions, ...fields }),
  }
}

/** A door that echoes what each phone says inside its TLS, and answers as it is told, else 200. */
const echoDoor = () => {
  const clients: Array<RelayClient> = []
  const statuses: Array<429 | 503> = []
  const secureContext = createSecureContext({ cert: certificate, key })
  const door = (client: RelayClient): RelayAnswer => {
    clients.push(client)
    const status = statuses.shift()
    if (status !== undefined) return { status }
    return {
      status: 200,
      take: (stream: Duplex) => {
        const socket = new TLSSocket(stream, { isServer: true, secureContext })
        socket.on('error', () => socket.destroy())
        socket.on('data', (data: Buffer) => socket.write(data))
      },
    }
  }
  return { door, clients, statuses }
}

/** A phone through the relay to a name: what it hears back for what it says, or null where it is turned away. */
const phone = (node: RelayNode, name: string, said = 'hello') =>
  Effect.promise(
    () =>
      new Promise<string | null>((resolve) => {
        const socket = connect({ host: node.host, port: node.clientPort, servername: name, ...pinned })
        socket.once('secureConnect', () => socket.write(said))
        socket.once('data', (data: Buffer) => {
          resolve(data.toString())
          socket.destroy()
        })
        socket.once('error', () => resolve(null))
        socket.once('close', () => resolve(null))
      }),
  )

/** A phone that stays connected: what it hears back for each thing it says, or null once it is cut off. */
const heldPhone = (node: RelayNode, name: string) =>
  Effect.acquireRelease(
    Effect.promise(
      () =>
        new Promise<TLSSocket>((resolve, reject) => {
          const socket = connect({ host: node.host, port: node.clientPort, servername: name, ...pinned })
          socket.once('secureConnect', () => resolve(socket))
          socket.once('error', reject)
        }),
    ),
    (socket) => Effect.sync(() => socket.destroy()),
  ).pipe(
    Effect.map(
      (socket) => (said: string) =>
        Effect.promise(
          () =>
            new Promise<string | null>((resolve) => {
              socket.once('data', (data: Buffer) => resolve(data.toString()))
              socket.once('close', () => resolve(null))
              socket.write(said)
            }),
        ),
    ),
  )

/** A stream the relay opens itself: the status the workspace answers, or how the workspace closed it. */
const opened = (link: NodeLink, headers: OutgoingHttpHeaders) =>
  Effect.promise(
    () =>
      new Promise<number | string>((resolve) => {
        const stream = link.session.request(headers)
        stream.on('error', () => undefined)
        stream.once('response', (answer) => resolve(Number(answer[':status'])))
        stream.once('close', () => resolve(`closed ${stream.rstCode}`))
      }),
  )

/** A link to `nodes`, and what it told and where it looked. */
const linked = (
  home: ReturnType<typeof aHome>,
  door: ReturnType<typeof echoDoor>['door'],
  nodes: (host: string) => ReadonlyArray<RelayNodeAddress>,
) =>
  Effect.gen(function* () {
    const events: Array<RelayLinkEvent> = []
    const looked: Array<string> = []
    const link = yield* relayLink({
      workspaceId: home.workspaceId,
      domain: DOMAIN,
      key: home.relay,
      pass: home.pass(),
      software: 'althar test',
      door,
      ca: authority.certificate,
      nodes: (host) =>
        Effect.sync(() => {
          looked.push(host)
          return nodes(host)
        }),
      report: (event) =>
        Effect.sync(() => {
          events.push(event)
        }),
    })
    const told = (type: RelayLinkEvent['type']) => events.filter((event) => event.type === type).length
    return { link, events, looked, told }
  })

describe('a workspace’s link to the relay', () => {
  it.live('links with its pass as given and a proof bound to its TLS session, and brings each phone to the door', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode()
        const home = aHome()
        const pass = home.pass({ more: { note: 'a field this workspace doesn’t know, which the signature covers' } })
        const { door, clients, statuses } = echoDoor()
        const events: Array<RelayLinkEvent> = []
        const scope = yield* Scope.make()
        yield* relayLink({
          workspaceId: home.workspaceId,
          domain: DOMAIN,
          key: home.relay,
          pass,
          software: 'althar test',
          door,
          ca: authority.certificate,
          nodes: () => Effect.succeed([at(node)]),
          report: (event) => Effect.sync(() => void events.push(event)),
        }).pipe(Scope.provide(scope))
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'linked'),
        )
        // The node checked the pass's signature over every field it was sent, and the proof against its own TLS session.
        assert.deepStrictEqual(
          node.hellos.map((hello) => hello.answer),
          ['welcome'],
        )
        assert.deepStrictEqual(node.hellos[0]?.pass, pass)
        const name = relayHomeName(home.workspaceId, 'eu', DOMAIN)
        assert.strictEqual(yield* phone(node, name), 'hello')
        assert.deepStrictEqual(clients, [{ address: '127.0.0.1', node: 'eu-1', door: 'api' }])
        node.assert = '2001:DB8::7'
        assert.strictEqual(yield* phone(node, name, 'again'), 'again')
        assert.deepStrictEqual(clients[1], { address: '2001:db8::7', node: 'eu-1', door: 'api' })
        // A worker asks for the workspace's door for its workers by its w- name: the door hears which.
        node.assert = undefined
        yield* phone(node, relayWorkerName(home.workspaceId, 'eu', DOMAIN), 'worker')
        assert.deepStrictEqual(clients[2], { address: '127.0.0.1', node: 'eu-1', door: 'workers' })
        statuses.push(429, 503)
        assert.isNull(yield* phone(node, name))
        assert.isNull(yield* phone(node, name))
        assert.deepStrictEqual(node.answered, [200, 200, 200, 429, 503])
        // Closing its scope closes the link.
        yield* Scope.close(scope, Exit.void)
        yield* Effect.promise(() => node.links[0]?.closed ?? Promise.resolve())
      }),
    ),
  )

  it.live('turns away a stream for another name, one without the phone’s address, and anything but CONNECT', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode()
        const home = aHome()
        const { door, clients } = echoDoor()
        yield* linked(home, door, () => [at(node)])
        const link = yield* until(
          () => node.links[0],
          (one) => one !== undefined,
        )
        if (link === undefined) return
        const name = relayHomeName(home.workspaceId, 'eu', DOMAIN)
        const phoneAt = { 'althar-client': '198.51.100.4', 'althar-relay-node': 'eu-1' } as const
        assert.strictEqual(
          yield* opened(link, {
            ':method': 'CONNECT',
            ':authority': `${relayHomeName(`home_${'0'.repeat(32)}`, 'eu', DOMAIN)}:443`,
            ...phoneAt,
          }),
          404,
        )
        assert.strictEqual(
          yield* opened(link, { ':method': 'CONNECT', ':authority': `${relayHomeName(home.workspaceId, 'na', DOMAIN)}:443`, ...phoneAt }),
          404,
        )
        assert.strictEqual(yield* opened(link, { ':method': 'CONNECT', ':authority': `${name}:8443`, ...phoneAt }), 404)
        for (const asserted of [
          { 'althar-relay-node': 'eu-1' },
          { 'althar-client': '198.51.100.4' },
          { ...phoneAt, 'althar-client': 'phone.example' },
          { ...phoneAt, 'althar-client': 'fe80::1%eth0' },
          { ...phoneAt, 'althar-relay-node': 'eu 1' },
        ])
          assert.strictEqual(yield* opened(link, { ':method': 'CONNECT', ':authority': `${name}:443`, ...asserted }), 400)
        assert.strictEqual(yield* opened(link, { ':method': 'CONNECT', ':authority': 'control.althar-link:0' }), 'closed 1')
        assert.strictEqual(yield* opened(link, { ':method': 'GET', ':path': '/', ':authority': `${name}:443`, ...phoneAt }), 'closed 1')
        // None of those reached the door, and the link holds: a phone still gets through.
        assert.deepStrictEqual(clients, [])
        assert.strictEqual(yield* phone(node, name), 'hello')
        assert.strictEqual(node.links.length, 1)
      }),
    ),
  )

  it.live('sends a renewed pass on the control stream, and takes only one for this workspace and key that ends later', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode()
        const home = aHome()
        const { link, told } = yield* linked(home, echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        const renewed = home.pass({ serial: '77', until: 80 * 60 * 60_000 })
        yield* link.renew(renewed)
        yield* until(
          () => node.links[0]?.received ?? [],
          (received) => received.length === 1,
        )
        assert.deepStrictEqual(node.links[0]?.received, [{ type: 'pass', pass: renewed }])
        assert.strictEqual((yield* link.pass).serial, '77')
        // The same pass again is nothing new.
        yield* link.renew(renewed)
        const other = aHome()
        for (const [given, words] of [
          [other.pass(), 'This relay pass is for another workspace.'],
          [
            signedPass(signer, { home: home.workspaceId, key: other.relay.publicKey, regions: ['eu'] }),
            'This relay pass is for another relay key.',
          ],
          [home.pass({ serial: '78', until: 70 * 60 * 60_000 }), 'This relay pass ends before the one the workspace holds.'],
          [home.pass({ serial: '79', from: -2 * 60_000, until: -60_000 }), 'This relay pass has ended.'],
          [{ pass: 'no' }, 'This relay pass can’t be read. Get a new one for this workspace.'],
        ] as const)
          assert.strictEqual((yield* Effect.flip(link.renew(given))).message, words)
        // The relink after a loss is made with the renewed pass.
        node.links[0]?.close()
        yield* until(
          () => node.hellos.length,
          (count) => count === 2,
        )
        assert.deepStrictEqual(node.hellos[1]?.pass, renewed)
        assert.strictEqual(node.links[0]?.received.length, 1)
      }),
    ),
  )

  it.live('links with a pass whose signer named its key in a form of its own, as a self-hosted relay’s may', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const selfHosted = passSigner('self-hosted signer #2')
        const node = yield* aNode({ signer: selfHosted })
        const home = aHome()
        const events: Array<RelayLinkEvent> = []
        yield* relayLink({
          workspaceId: home.workspaceId,
          domain: DOMAIN,
          key: home.relay,
          pass: signedPass(selfHosted, { home: home.workspaceId, key: home.relay.publicKey, regions: ['eu'] }),
          software: 'althar test',
          door: echoDoor().door,
          ca: authority.certificate,
          nodes: () => Effect.succeed([at(node)]),
          report: (event) => Effect.sync(() => void events.push(event)),
        })
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'linked'),
        )
        assert.deepStrictEqual(
          node.hellos.map((hello) => hello.answer),
          ['welcome'],
        )
      }),
    ),
  )

  it.live('won’t start with a pass for another workspace or key, or a domain that isn’t one', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const home = aHome()
        const other = aHome()
        const options = { workspaceId: home.workspaceId, domain: DOMAIN, key: home.relay, software: 'althar test', door: echoDoor().door }
        assert.strictEqual(
          (yield* Effect.flip(relayLink({ ...options, pass: other.pass() }))).message,
          'This relay pass is for another workspace.',
        )
        assert.strictEqual(
          (yield* Effect.flip(relayLink({ ...options, key: other.relay, pass: home.pass() }))).message,
          'This relay pass is for another relay key.',
        )
        assert.strictEqual(
          (yield* Effect.flip(relayLink({ ...options, domain: 'Relay Test', pass: home.pass() }))).message,
          'Use the relay’s domain, such as althar-relay.net.',
        )
      }),
    ),
  )

  it.live('closes a link whose relay opens anything before its control stream', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const home = aHome()
        const name = relayHomeName(home.workspaceId, 'eu', DOMAIN)
        const node = yield* aNode({
          openFirst: { ':method': 'CONNECT', ':authority': `${name}:443`, 'althar-client': '198.51.100.4', 'althar-relay-node': 'eu-1' },
        })
        const { door, clients } = echoDoor()
        const { told } = yield* linked(home, door, () => [at(node)])
        // At least once: the workspace links again after its backoff, and this relay does the same thing again.
        yield* until(
          () => told('lost'),
          (count) => count >= 1,
        )
        yield* Effect.promise(() => node.links[0]?.closed ?? Promise.resolve())
        assert.deepStrictEqual(clients, [])
      }),
    ),
  )

  it.live(
    'ignores what it doesn’t know in a control message, asks for a new pass when told it’s ending, and closes the link on a message it knows written wrong',
    () =>
      Effect.scoped(
        Effect.gen(function* () {
          const node = yield* aNode()
          const home = aHome()
          const { told, events } = yield* linked(home, echoDoor().door, () => [at(node)])
          yield* until(
            () => told('linked'),
            (count) => count === 1,
          )
          // A message of a type it doesn't know is ignored, and so are fields it doesn't know; one it knows, written wrong, ends the link.
          node.links[0]?.send({ type: 'news', about: 'something later' })
          node.links[0]?.send({ type: 'expiring', notAfter: isoAfter(60 * 60_000), renewAt: 'a field from later' })
          // It tells of the ending, then asks for a pass, each reported in turn: the ask is the last of it.
          yield* until(
            () => events,
            (seen) => seen.some((event) => event.type === 'needs-pass' && event.why === 'expiring'),
          )
          assert.strictEqual(told('expiring'), 1)
          // Said again, it is nothing new: the workspace acts on it once a pass.
          for (let again = 0; again < 5; again++) node.links[0]?.send({ type: 'expiring', notAfter: isoAfter(60 * 60_000) })
          // An instant in any form but the protocol's is a message written wrong.
          node.links[0]?.send({ type: 'expiring', notAfter: 'tomorrow' })
          yield* Effect.promise(() => node.links[0]?.closed ?? Promise.resolve())
          // The workspace tells of the loss as its end of the link closes, which the node may see first.
          yield* until(
            () => told('lost'),
            (count) => count >= 1,
          )
          assert.strictEqual(told('lost'), 1)
          assert.strictEqual(told('expiring'), 1)
          assert.strictEqual(events.filter((event) => event.type === 'needs-pass').length, 1)
        }),
      ),
  )
})

describe('a link’s streams and passes', () => {
  it.live('aborts with CANCEL a stream the door lets go or can’t take', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode()
        const home = aHome()
        let decide: 'cancel' | 'throw' = 'cancel'
        const door = (): RelayAnswer =>
          decide === 'throw'
            ? (() => {
                throw new Error('A door that breaks')
              })()
            : { status: 200, take: (_stream, cancel) => cancel() }
        const { told } = yield* linked(home, door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        const name = relayHomeName(home.workspaceId, 'eu', DOMAIN)
        assert.isNull(yield* phone(node, name))
        decide = 'throw'
        assert.isNull(yield* phone(node, name))
        yield* until(
          () => node.reset,
          (codes) => codes.length === 2,
        )
        assert.deepStrictEqual(node.reset, [NGHTTP2_CANCEL, NGHTTP2_CANCEL])
      }),
    ),
  )

  it.live('gives the relay a renewal that came while its link was being made, once the control stream opens', () =>
    Effect.scoped(
      Effect.gen(function* () {
        const node = yield* aNode({ holdControl: true })
        const home = aHome()
        const { link, told } = yield* linked(home, echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        const renewed = home.pass({ serial: '41', until: 80 * 60 * 60_000 })
        yield* link.renew(renewed)
        // Nothing to give it to yet, so nothing said to have been given.
        assert.strictEqual(told('renewed'), 0)
        node.links[0]?.openControl()
        yield* until(
          () => node.links[0]?.received ?? [],
          (received) => received.length === 1,
        )
        assert.deepStrictEqual(node.links[0]?.received, [{ type: 'pass', pass: renewed }])
        yield* until(
          () => told('renewed'),
          (count) => count === 1,
        )
      }),
    ),
  )

  it.effect('takes a refusal on the control stream as of the pass the relay had last, which it links with no more', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300 })
        const home = aHome()
        const { link, looked, told, events } = yield* linked(home, echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        yield* link.renew(home.pass({ serial: '42', until: 80 * 60 * 60_000 }))
        yield* until(
          () => node.links[0]?.received.length ?? 0,
          (count) => count === 1,
        )
        // Revoked: the renewal the relay was given, not the pass the link was made with.
        node.links[0]?.send({ type: 'refused', reason: 'revoked' })
        yield* until(
          () => told('refused'),
          (count) => count === 1,
        )
        yield* TestClock.adjust(500)
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'waiting' && event.why === 'revoked'),
        )
        yield* TestClock.adjust('10 minutes')
        assert.strictEqual(looked.length, 1)
        assert.strictEqual((yield* link.pass).serial, '42')
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('goes on with the pass that holds now until a renewal that hasn’t started does, then gives the relay that', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300 })
        const home = aHome()
        const { link, told } = yield* linked(home, echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        const first = (yield* link.pass).serial
        // Starting in two minutes: within one ping interval, so the link needs no pings answered meanwhile.
        yield* link.renew(home.pass({ serial: '43', from: 2 * 60_000, until: 80 * 60 * 60_000 }))
        assert.strictEqual((yield* link.pass).serial, first)
        // A relink meanwhile is made with the pass that holds.
        node.links[0]?.close()
        yield* until(
          () => told('lost'),
          (count) => count === 1,
        )
        yield* TestClock.adjust(500)
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
        assert.strictEqual(node.hellos[1]?.serial, first)
        assert.deepStrictEqual(node.links[1]?.received, [])
        // Once it has started, the relay is given it.
        yield* TestClock.adjust('3 minutes')
        yield* until(
          () => node.links[1]?.received.length ?? 0,
          (count) => count === 1,
        )
        assert.strictEqual((yield* link.pass).serial, '43')
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )
})

describe('a link keeps itself up', () => {
  it.effect('tries each region in its pass’s order, and backs off when none links: no nodes, one it can’t trust, or silence', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        // A TLS server whose certificate isn't from the relay's authority, and a node that reads the hello and says nothing.
        const stranger = yield* Effect.acquireRelease(
          Effect.promise(
            () =>
              new Promise<Server>((resolve) => {
                const server = createTlsServer({ cert: certificate, key, ALPNProtocols: [RELAY_LINK_ALPN] }, (socket) => socket.destroy())
                server.on('tlsClientError', () => undefined)
                server.listen(0, '127.0.0.1', () => resolve(server))
              }),
          ),
          (server) => Effect.promise(() => new Promise((resolve) => server.close(resolve))),
        )
        const address = stranger.address()
        const strangerAt = { address: '127.0.0.1', port: address !== null && typeof address === 'object' ? address.port : 0 }
        const silent = yield* aNode()
        silent.refusals.push('silence')
        // The first time round, no node in eu at all; then the silent one. In na, always the stranger.
        let round = 0
        const { looked, told } = yield* linked(aHome(['eu', 'na']), echoDoor().door, (host) =>
          host === 'na.relay.test' ? [strangerAt] : round++ === 0 ? [] : [at(silent)],
        )
        yield* until(
          () => told('unreachable'),
          (count) => count === 1,
        )
        assert.deepStrictEqual(looked, ['eu.relay.test', 'na.relay.test'])
        yield* TestClock.adjust(500)
        // The silent node has its hello, and the workspace waits ten seconds for an answer before it moves on.
        yield* until(
          () => silent.hellos.length,
          (count) => count === 1,
        )
        yield* TestClock.adjust(9_999)
        assert.strictEqual(looked.length, 3)
        yield* TestClock.adjust(1)
        yield* until(
          () => told('unreachable'),
          (count) => count === 2,
        )
        assert.deepStrictEqual(looked, ['eu.relay.test', 'na.relay.test', 'eu.relay.test', 'na.relay.test'])
        assert.strictEqual(told('linked'), 0)
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('backs off with full jitter after each refusal, and starts again once a link has held a minute', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        // Pings every 300 s: none in this test's few minutes, so none needs an answer.
        const node = yield* aNode({ pingSeconds: 300 })
        node.refusals.push('busy', 'busy', 'busy')
        const { looked, told } = yield* linked(aHome(), echoDoor().door, () => [at(node)])
        // Refused at once, then waits a random time up to 1 s, 2 s, 4 s: half of each, with this Random.
        for (const [index, wait] of [500, 1_000, 2_000].entries()) {
          yield* until(
            () => told('refused'),
            (count) => count === index + 1,
          )
          yield* TestClock.adjust(wait - 1)
          assert.strictEqual(looked.length, index + 1)
          yield* TestClock.adjust(1)
          assert.strictEqual(looked.length, index + 2)
        }
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        // Up a minute: its next loss starts the backoff again, at up to 1 s.
        yield* TestClock.adjust('60 seconds')
        node.links[0]?.close()
        yield* until(
          () => told('lost'),
          (count) => count === 1,
        )
        yield* TestClock.adjust(499)
        assert.strictEqual(looked.length, 4)
        yield* TestClock.adjust(1)
        assert.strictEqual(looked.length, 5)
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
        // Lost again at once: that link proved nothing, and the wait grows.
        node.links[1]?.close()
        yield* until(
          () => told('lost'),
          (count) => count === 2,
        )
        yield* TestClock.adjust(999)
        assert.strictEqual(looked.length, 5)
        yield* TestClock.adjust(1)
        assert.strictEqual(looked.length, 6)
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('leaves a draining node at once for another, stays off it five minutes, and starts its backoff again', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const first = yield* aNode({ node: 'eu-1', pingSeconds: 300 })
        const second = yield* aNode({ node: 'eu-2', pingSeconds: 300 })
        first.refusals.push('busy', 'busy')
        const home = aHome()
        // Of two nodes this Random takes the second: the first node here.
        const { looked, told, events } = yield* linked(home, echoDoor().door, () => [at(second), at(first)])
        for (const [index, wait] of [500, 1_000].entries()) {
          yield* until(
            () => told('refused'),
            (count) => count === index + 1,
          )
          yield* TestClock.adjust(wait)
        }
        assert.strictEqual(looked.length, 3)
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        assert.strictEqual(first.links.length, 1)
        const say = yield* heldPhone(first, relayHomeName(home.workspaceId, 'eu', DOMAIN))
        assert.strictEqual(yield* say('before'), 'before')
        // Drained after ten seconds up, as a node going away drains a link it has held.
        yield* TestClock.adjust('10 seconds')
        second.refusals.push('busy')
        first.links[0]?.drain()
        // Off to the other node with no wait at all, where a refusal now waits up to 1 s: the backoff started again.
        yield* until(
          () => told('refused'),
          (count) => count === 3,
        )
        assert.deepStrictEqual(
          second.hellos.map((hello) => hello.answer),
          ['busy'],
        )
        yield* TestClock.adjust(499)
        assert.strictEqual(second.hellos.length, 1)
        yield* TestClock.adjust(1)
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
        assert.strictEqual(second.links.length, 1)
        // The drained node saying the workspace was displaced is the workspace's own new link: nothing to tell. What it says next,
        // on the same stream, comes after, so by then the workspace has heard it.
        first.links[0]?.send({ type: 'displaced', at: '2026-11-30T14:20:00.000Z' })
        first.links[0]?.send({ type: 'expiring', notAfter: isoAfter(60 * 60_000) })
        yield* until(
          () => told('expiring'),
          (count) => count === 1,
        )
        assert.strictEqual(told('displaced'), 0)
        // The phone on the draining node keeps its stream until the node closes it.
        assert.strictEqual(yield* say('after'), 'after')
        // Lost: back to the same node, not the draining one, for five minutes.
        second.links[0]?.close()
        yield* until(
          () => told('lost'),
          (count) => count === 1,
        )
        yield* TestClock.adjust(1_000)
        yield* until(
          () => second.links.length,
          (count) => count === 2,
        )
        assert.strictEqual(first.hellos.length, 3)
        yield* TestClock.adjust('5 minutes')
        second.links[1]?.close()
        yield* until(
          () => told('lost'),
          (count) => count === 2,
        )
        yield* TestClock.adjust(500)
        yield* until(
          () => first.hellos.length,
          (count) => count === 4,
        )
        assert.isTrue(events.some((event) => event.type === 'draining' && event.node === 'eu-1'))
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('pauses before linking again with a relay that drains a link as soon as it makes it', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300 })
        const { looked, told } = yield* linked(aHome(), echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        node.links[0]?.drain()
        yield* until(
          () => told('draining'),
          (count) => count === 1,
        )
        // Not at once, but after half of up to 1 s, as after any loss; and not to that node, which is avoided.
        assert.strictEqual(looked.length, 1)
        yield* TestClock.adjust(500)
        assert.strictEqual(looked.length, 2)
        yield* until(
          () => told('unreachable'),
          (count) => count === 1,
        )
        // It is the region's only node, so after the next backoff the workspace tries it anyway.
        yield* TestClock.adjust(999)
        assert.strictEqual(looked.length, 2)
        yield* TestClock.adjust(1)
        assert.strictEqual(looked.length, 3)
        yield* until(
          () => node.hellos.length,
          (count) => count === 2,
        )
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('tries a region’s only node again after a backoff once it has drained, rather than waiting five minutes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300 })
        const { looked, told } = yield* linked(aHome(), echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        yield* TestClock.adjust('10 seconds')
        node.links[0]?.drain()
        // At once to another node, but there is none: the only one is being stayed off.
        yield* until(
          () => told('unreachable'),
          (count) => count === 1,
        )
        assert.strictEqual(looked.length, 2)
        yield* TestClock.adjust(499)
        assert.strictEqual(looked.length, 2)
        yield* TestClock.adjust(1)
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
        assert.strictEqual(node.hellos.length, 2)
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('drops a link whose relay opens no control stream within ten seconds', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300, withholdControl: true })
        const { told } = yield* linked(aHome(), echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        yield* TestClock.adjust(9_999)
        assert.strictEqual(told('lost'), 0)
        yield* TestClock.adjust(1)
        yield* until(
          () => told('lost'),
          (count) => count === 1,
        )
        yield* Effect.promise(() => node.links[0]?.closed ?? Promise.resolve())
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('says when it was displaced, and doesn’t link again for a minute', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300 })
        const { looked, told, events } = yield* linked(aHome(), echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        // Closing it, the relay sends GOAWAY, which HTTP/2 may put ahead of the message saying why.
        node.links[0]?.send({ type: 'displaced', at: '2026-11-30T14:20:00.000Z' })
        node.links[0]?.session.goaway()
        yield* until(
          () => told('displaced'),
          (count) => count === 1,
        )
        node.links[0]?.close()
        assert.deepStrictEqual(
          events.find((event) => event.type === 'displaced'),
          { type: 'displaced', node: 'eu-1', at: '2026-11-30T14:20:00.000Z' },
        )
        yield* TestClock.adjust(59_999)
        assert.strictEqual(looked.length, 1)
        yield* TestClock.adjust(1)
        assert.strictEqual(looked.length, 2)
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('takes a GOAWAY that nothing explains as a lost link, once the reason hasn’t come for two seconds', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 300 })
        const { told } = yield* linked(aHome(), echoDoor().door, () => [at(node)])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        const pings = node.links[0]?.pings ?? 0
        node.links[0]?.session.goaway()
        // A ping the relay answers after its GOAWAY shows the workspace has had the GOAWAY too.
        yield* Effect.promise(() => new Promise<void>((resolve) => void node.links[0]?.session.ping(() => resolve())))
        yield* TestClock.adjust(1_999)
        assert.strictEqual(told('lost'), 0)
        yield* TestClock.adjust(1)
        yield* until(
          () => told('lost'),
          (count) => count === 1,
        )
        assert.strictEqual(told('draining') + told('displaced'), 0)
        assert.strictEqual(node.links[0]?.pings, pings)
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('stays up while its pings are answered, and finds a link dead once two intervals pass without an answer', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const node = yield* aNode({ pingSeconds: 15 })
        const hop = yield* Effect.acquireRelease(
          Effect.promise(() => silentHop({ host: node.host, port: node.port })),
          (made) => Effect.promise(() => made.close()),
        )
        const home = aHome()
        const { door, clients } = echoDoor()
        const { looked, told } = yield* linked(home, door, () => [{ address: '127.0.0.1', port: hop.port }])
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        // Each ping answered: a stream the node opens after it saw the ping comes after its answer, so then the workspace has it.
        const name = relayHomeName(home.workspaceId, 'eu', DOMAIN)
        for (const pinged of [1, 2, 3]) {
          yield* TestClock.adjust('15 seconds')
          yield* until(
            () => node.links[0]?.pings ?? 0,
            (count) => count === pinged,
          )
          const link = node.links[0]
          if (link === undefined) return
          assert.strictEqual(
            yield* opened(link, {
              ':method': 'CONNECT',
              ':authority': `${name}:443`,
              'althar-client': '198.51.100.4',
              'althar-relay-node': 'eu-1',
            }),
            200,
          )
          assert.strictEqual(clients.length, pinged)
        }
        assert.strictEqual(told('lost'), 0)
        // The network drops the link without closing it: the next ping goes unanswered, and at two intervals it is dead.
        hop.silence()
        yield* TestClock.adjust('15 seconds')
        assert.strictEqual(told('lost'), 0)
        yield* TestClock.adjust('15 seconds')
        yield* until(
          () => told('lost'),
          (count) => count === 1,
        )
        yield* TestClock.adjust(500)
        assert.strictEqual(looked.length, 2)
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('asks for a new pass, and waits for it, once the relay refuses its pass as ended or revoked', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const home = aHome()
        const ending = home.pass({ serial: '5', until: 2 * 60_000 })
        const node = yield* aNode({ pingSeconds: 300, revoked: { serials: ['6'] } })
        const events: Array<RelayLinkEvent> = []
        const looked: Array<string> = []
        const link = yield* relayLink({
          workspaceId: home.workspaceId,
          domain: DOMAIN,
          key: home.relay,
          pass: ending,
          software: 'althar test',
          door: echoDoor().door,
          ca: authority.certificate,
          nodes: (host) => Effect.sync(() => (looked.push(host), [at(node)])),
          report: (event) => Effect.sync(() => void events.push(event)),
        })
        const told = (type: RelayLinkEvent['type']) => events.filter((event) => event.type === type).length
        const asked = () => events.flatMap((event) => (event.type === 'needs-pass' ? [event.why] : []))
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
        assert.deepStrictEqual(asked(), [])
        // At its end the relay closes the link, saying why: the workspace asks for a new pass, and links with this one no more.
        yield* TestClock.adjust('2 minutes')
        node.links[0]?.send({ type: 'refused', reason: 'expired' })
        yield* until(asked, (why) => why.length === 1)
        assert.deepStrictEqual(asked(), ['refused'])
        yield* TestClock.adjust(500)
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'waiting' && event.why === 'refused'),
        )
        yield* TestClock.adjust('10 minutes')
        assert.strictEqual(looked.length, 1)
        // A renewal the relay says was revoked: refused, asked for again, and never tried again.
        yield* link.renew(home.pass({ serial: '6' }))
        yield* until(
          () => told('refused'),
          (count) => count === 2,
        )
        yield* until(asked, (why) => why.length === 2)
        assert.deepStrictEqual(asked(), ['refused', 'revoked'])
        yield* TestClock.adjust(1_000)
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'waiting' && event.why === 'revoked'),
        )
        assert.deepStrictEqual(
          node.hellos.map((hello) => hello.answer),
          ['welcome', 'revoked'],
        )
        yield* TestClock.adjust('10 minutes')
        assert.strictEqual(looked.length, 2)
        // Still none an hour on: asked again.
        yield* TestClock.adjust('1 hour')
        assert.deepStrictEqual(asked(), ['refused', 'revoked', 'revoked'])
        // A new one, and the workspace links again.
        yield* link.renew(home.pass({ serial: '7' }))
        yield* until(
          () => told('linked'),
          (count) => count === 2,
        )
        assert.strictEqual(asked().length, 3)
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('asks for a new pass once its pass is 12 hours old, and each hour after until one comes', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const home = aHome()
        const events: Array<RelayLinkEvent> = []
        // No node answers here: asking for a pass is the link's whether or not it is up.
        const link = yield* relayLink({
          workspaceId: home.workspaceId,
          domain: DOMAIN,
          key: home.relay,
          pass: home.pass({ serial: '1', from: -11 * 60 * 60_000, until: 61 * 60 * 60_000 }),
          software: 'althar test',
          door: echoDoor().door,
          ca: authority.certificate,
          nodes: () => Effect.succeed([]),
          report: (event) => Effect.sync(() => void events.push(event)),
        })
        const asked = () => events.flatMap((event) => (event.type === 'needs-pass' ? [event.why] : []))
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'unreachable'),
        )
        // Signed a moment after the test's clock was set, so due a moment past the hour.
        yield* TestClock.adjust('59 minutes')
        assert.deepStrictEqual(asked(), [])
        yield* TestClock.adjust('2 minutes')
        yield* until(asked, (why) => why.length === 1)
        assert.deepStrictEqual(asked(), ['due'])
        yield* TestClock.adjust('1 hour')
        assert.deepStrictEqual(asked(), ['due', 'due'])
        yield* link.renew(home.pass({ serial: '2' }))
        yield* TestClock.adjust('2 hours')
        assert.deepStrictEqual(asked(), ['due', 'due'])
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )

  it.effect('asks for a new pass when the relay refuses it at the hello, and links with it no more', () =>
    Effect.scoped(
      Effect.gen(function* () {
        yield* TestClock.setTime(Date.now())
        const home = aHome()
        const node = yield* aNode({ pingSeconds: 300 })
        node.refusals.push('pass')
        const { link, looked, told, events } = yield* linked(home, echoDoor().door, () => [at(node)])
        yield* until(
          () => events,
          (seen) => seen.some((event) => event.type === 'needs-pass' && event.why === 'refused'),
        )
        yield* TestClock.adjust('30 minutes')
        assert.strictEqual(looked.length, 1)
        yield* link.renew(home.pass())
        yield* until(
          () => told('linked'),
          (count) => count === 1,
        )
      }).pipe(Effect.provideService(Random.Random, half)),
    ),
  )
})
