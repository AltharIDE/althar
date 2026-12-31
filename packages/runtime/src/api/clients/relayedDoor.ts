import { createServer, type IncomingMessage } from 'node:http'
import { isIPv4, isIPv6 } from 'node:net'
import type { Duplex } from 'node:stream'
import { createSecureContext, TLSSocket } from 'node:tls'

import { type ApiError, readRelayPass, relayNamesOf } from '@althar/contracts'
import {
  relayLink,
  type RelayAnswer,
  type RelayClient,
  type RelayDoor,
  type RelayKey,
  type RelayLink,
  type RelayLinkEvent,
  type RelayLinkOptions,
  tlsPublicKeyPin,
} from '@althar/transport-node'
import { Clock, Data, Effect, Queue, type Scope } from 'effect'

import { Background } from '../../kit/background/background'
import { DevicePairings } from './devicePairings'
import { Instance } from '../../store/instance/instance'
import { doorway, type HomeCertificate, MAX_BODY, rejected, reply, type Services } from './networkApi'

/*
 * The workspace's door for phones that come through Althar's relay
 * (apps/relay/PROTOCOL.md, section 9). The link hands it each stream the
 * relay opens; the phone's TLS runs inside it to the workspace's own certificate
 * and key, the ones it pinned when it paired, so the relay reads nothing.
 * Behind this door are only the challenge and the API: pairing, the approval
 * pages and the workspace's info stay on its own network, so the relay never
 * introduces a device. It needs no listener of its own, and works whether or
 * not the workspace's network listener is up.
 *
 * Anyone who knows the workspace's relay name can knock, and the name is in the
 * clear in every phone's TLS. So no number of strangers may keep out a phone
 * that has proved its key: a stream past the device proof is never let go to
 * make room, and a full door makes room by letting go of a stream that isn't,
 * the oldest of whichever network holds the most of them. One allocation only
 * ever displaces its own; a phone's connecting stream goes only once every
 * other network is down to as few as it has.
 */

/** Streams the relay may hold open to this workspace at once, of the 256 a link allows. */
const MAX_RELAYED = 64
/** Of those, from one phone's address. */
const PER_CLIENT = 8
/** New streams from one address a minute: above the relay's own 20, so the relay's limit is the one a phone meets. */
const PER_MINUTE = 30
/** Addresses and networks remembered; past this, the least recently seen with nothing open is forgotten. */
const REMEMBERED = 256
/** For TLS through a stream the relay brought, as the workspace's own listener allows. */
const HANDSHAKE_WITHIN = 10_000
/** From the relay's stream to the API, through TLS, the request and the upgrade; or the challenge answered. */
const THROUGH_WITHIN = 20_000

/** An address's eight groups of 16 bits, IPv6 only. */
const groupsOf = (address: string): ReadonlyArray<number> => {
  const [head = '', tail] = address.split('::')
  const groups = (part: string) => (part === '' ? [] : part.split(':').flatMap((group) => (group.includes('.') ? ['0', '0'] : [group])))
  const left = groups(head)
  const right = tail === undefined ? [] : groups(tail)
  return [...left, ...Array.from({ length: Math.max(0, 8 - left.length - right.length) }, () => '0'), ...right].map((group) =>
    Number.parseInt(group, 16),
  )
}
/** An address lower-cased, an IPv4 address in IPv6 dress as itself; or the IPv6 address, for its groups. */
const addressOf = (address: string): { readonly v4: string } | { readonly v6: ReadonlyArray<number> } | { readonly other: string } => {
  const given = address.toLowerCase()
  if (isIPv4(given)) return { v4: given }
  const mapped = /^::ffff:(\d{1,3}(?:\.\d{1,3}){3})$/.exec(given)?.[1]
  if (mapped !== undefined && isIPv4(mapped)) return { v4: mapped }
  return isIPv6(given) ? { v6: groupsOf(given) } : { other: given }
}
const prefix = (groups: ReadonlyArray<number>, length: 48 | 64) =>
  `${groups
    .slice(0, length / 16)
    .map((group) => group.toString(16))
    .join(':')}::/${length}`

/**
 * Whose limits a relayed phone counts against: its address as the relay
 * asserts it, or its network's /64 for IPv6, which a phone is given whole,
 * so one stranger can't take a fresh address for each try.
 */
export const relayedClientKey = (address: string): string => {
  const read = addressOf(address)
  return 'v4' in read ? read.v4 : 'v6' in read ? prefix(read.v6, 64) : read.other
}

/**
 * The network a relayed phone's address belongs to, for sharing out a full
 * door: an IPv6 /48, the most one site is given, or an IPv4 address, which
 * already costs a stranger one each.
 */
export const relayedNetworkKey = (address: string): string => {
  const read = addressOf(address)
  return 'v4' in read ? read.v4 : 'v6' in read ? prefix(read.v6, 48) : read.other
}

export interface RelayedDoorOptions {
  /** The workspace's TLS certificate and key: the ones its network listener uses, and its phones pinned. */
  readonly certificate: Buffer
  readonly key: Buffer
  /** The workspace's relay names, in order: the only names a phone may give in TLS and Host here. */
  readonly names: ReadonlyArray<string>
  /**
   * The workspace's door for its workers (PROTOCOL.md, section 9): its worker listener, which takes a connection whose TLS
   * hasn't begun and runs it as one on its port, mutual TLS and all. None where the workspace takes no workers now.
   */
  readonly workers?: () => ((connection: Duplex, verified: () => void) => void) | null
}

export interface RelayedDoor {
  /** What the link asks for each phone the relay brings. */
  readonly answer: RelayDoor
  /** A renewed pass named other regions: phones may use these names from now on. */
  readonly rename: (names: ReadonlyArray<string>) => Effect.Effect<void>
  /** The workspace's certificate made again from the same key: phones the relay brings from now on are served it. */
  readonly useCertificate: (renewed: HomeCertificate) => Effect.Effect<void, ApiError>
}

/** What the door has seen of an address or a network this minute, and holds of it now. */
interface Seen {
  until: number
  count: number
  open: number
  /** Of those open, the ones not yet past the device proof. */
  waiting: number
}

/** A stream the door took, from its answer until it closes. */
interface Relayed {
  /** Which door it asked for by name: the API's, or the workers'. */
  readonly door: RelayClient['door']
  readonly key: string
  readonly client: Seen
  readonly network: Seen
  readonly at: number
  /** Its TLS is through. */
  secure: boolean
  /** Past the device proof, and the API's: never let go to make room. */
  through: boolean
  /** The relay name its phone gave in TLS. */
  name?: string
  socket?: TLSSocket
  cancel?: () => void
  done: boolean
}

/** The relayed door, open for as long as its scope is. */
export const openRelayedDoor = (given: RelayedDoorOptions): Effect.Effect<RelayedDoor, ApiError, Services | Scope.Scope> =>
  Effect.gen(function* () {
    const pairings = yield* DevicePairings
    const clock = yield* Clock.Clock
    const contextOf = (served: HomeCertificate) =>
      Effect.try({
        try: () => createSecureContext({ cert: served.certificate, key: served.key, minVersion: 'TLSv1.2' }),
        catch: rejected,
      })
    let secureContext = yield* contextOf(given)
    const pin = tlsPublicKeyPin(given.certificate)
    let names = new Set(given.names.map((name) => name.toLowerCase()))
    let open = true
    /** What the door holds, oldest first. */
    const held = new Set<Relayed>()
    /** The same, by each one's TLS socket, as a request comes in on it. */
    const bySocket = new Map<Duplex, Relayed>()
    const clients = new Map<string, Seen>()
    const networks = new Map<string, Seen>()

    /** What the door knows of a key, most recently seen last; a new one makes room by forgetting one with nothing open. */
    const seenOf = (map: Map<string, Seen>, key: string, now: number): Seen | undefined => {
      let seen = map.get(key)
      if (seen !== undefined) map.delete(key)
      else {
        if (map.size >= REMEMBERED)
          for (const [old, kept] of map)
            if (kept.open === 0) {
              map.delete(old)
              break
            }
        // Never reached: no more are open than the door holds, a quarter of what it remembers.
        if (map.size >= REMEMBERED) return undefined
        seen = { until: now + 60_000, count: 0, open: 0, waiting: 0 }
      }
      if (seen.until <= now) {
        seen.until = now + 60_000
        seen.count = 0
      }
      map.set(key, seen)
      return seen
    }
    const release = (stream: Relayed) => {
      if (stream.done) return
      stream.done = true
      held.delete(stream)
      if (stream.socket !== undefined) bySocket.delete(stream.socket)
      for (const seen of [stream.client, stream.network]) {
        seen.open--
        if (!stream.through) seen.waiting--
      }
    }
    /** Lets a stream go, once: the relay's stream is cancelled first, as ending the TLS over it would end it plainly. */
    const cut = (stream: Relayed) => {
      if (stream.done) return
      release(stream)
      stream.cancel?.()
      stream.socket?.destroy()
    }
    /** Room for one more, made from the streams not past the device proof: the oldest of the network, then the address, holding most. */
    const makeRoom = () => {
      let chosen: Relayed | undefined
      for (const stream of held) {
        if (stream.through) continue
        if (
          chosen === undefined ||
          stream.network.waiting > chosen.network.waiting ||
          (stream.network.waiting === chosen.network.waiting && stream.client.waiting > chosen.client.waiting)
        )
          chosen = stream
      }
      if (chosen === undefined) return false
      cut(chosen)
      return true
    }

    const doors = yield* doorway({
      addressed: (request) => {
        const name = bySocket.get(request.socket)?.name
        const host = request.headers.host?.toLowerCase()
        const origin = request.headers.origin
        return (
          name !== undefined &&
          (host === name || host === `${name}:443`) &&
          (origin === undefined || origin.toLowerCase() === `https://${name}`)
        )
      },
      client: (request) => bySocket.get(request.socket)?.key ?? '',
      // Each stream carries one request at a time, so the door's own cap is the one that counts, and eviction frees it.
      inFlight: MAX_RELAYED,
      // Only the challenge, and the API's upgrade (doorway's); the rest is the workspace's own network's.
      elsewhere: 404,
      routes: (request, response, { challenge }) =>
        Effect.gen(function* () {
          if (request.method !== 'POST' || request.url !== '/v1/connections/challenge') return reply(response, 404, { error: 'NotFound' })
          if (request.headers['content-type']?.split(';')[0] !== 'application/json') return yield* rejected()
          yield* challenge
        }),
      upgraded: (socket) => {
        // Past the device proof: the API's own heartbeat keeps it from here, and no stranger's knock lets it go.
        const stream = bySocket.get(socket)
        if (stream === undefined || stream.through) return
        stream.through = true
        stream.client.waiting--
        stream.network.waiting--
      },
    })
    // Never bound: the link hands it each relayed connection once its TLS is through. A server that isn't listening
    // keeps none of its own request deadlines, so the sweep below is what bounds a slow request; a quiet one closes here.
    const server = createServer({ maxHeaderSize: MAX_BODY, keepAliveTimeout: 5_000 }, doors.request)
    server.timeout = 10_000
    server.maxHeadersCount = 32
    server.maxRequestsPerSocket = 4
    server.on('upgrade', (request: IncomingMessage, socket: Duplex, head: Buffer) => doors.upgrade(request, socket, head))
    server.on('clientError', (_error, socket: Duplex) => socket.destroy())

    const take = (stream: Relayed, duplex: Duplex, cancel: () => void) => {
      stream.cancel = cancel
      // Let go before it was taken, to make room for another.
      if (stream.done) return cancel()
      if (stream.door === 'workers') return toWorkers(stream, duplex)
      let socket: TLSSocket
      try {
        socket = new TLSSocket(duplex, { isServer: true, secureContext, ALPNProtocols: ['http/1.1'], requestCert: false })
      } catch {
        return cut(stream)
      }
      stream.socket = socket
      bySocket.set(socket, stream)
      socket.on('error', () => socket.destroy())
      socket.once('close', () => cut(stream))
      duplex.once('close', () => socket.destroy())
      socket.once('secure', () => {
        // The relay routed by this name; it is one of the workspace's, or nothing here is for it.
        const name = typeof socket.servername === 'string' ? socket.servername.toLowerCase().replace(/\.$/, '') : ''
        if (!open || stream.done || !names.has(name)) return cut(stream)
        stream.secure = true
        stream.name = name
        server.emit('connection', socket)
      })
    }

    /**
     * A worker's stream goes to the home's worker listener as it came, its TLS not yet begun. Until the listener's mutual
     * TLS is through, the worker's certificate checked, it waits as a phone's does before its device proof: let go if
     * it isn't through in time, and first to make room. Through, it is held as a phone past its proof is.
     */
    const toWorkers = (stream: Relayed, duplex: Duplex) => {
      const inject = given.workers?.() ?? null
      if (!open || inject === null) return cut(stream)
      duplex.once('close', () => cut(stream))
      try {
        inject(duplex, () => {
          if (stream.done || stream.through) return
          stream.secure = true
          stream.through = true
          stream.client.waiting--
          stream.network.waiting--
        })
      } catch {
        cut(stream)
      }
    }

    const answer: RelayDoor = (client: RelayClient): RelayAnswer => {
      if (!open) return { status: 503 }
      // A workspace that takes no workers has no door for them.
      if (client.door === 'workers' && (given.workers?.() ?? null) === null) return { status: 404 }
      const now = clock.currentTimeMillisUnsafe()
      const key = relayedClientKey(client.address)
      const byClient = seenOf(clients, key, now)
      const byNetwork = seenOf(networks, relayedNetworkKey(client.address), now)
      if (byClient === undefined || byNetwork === undefined) return { status: 503 }
      if (byClient.count >= PER_MINUTE || byClient.open >= PER_CLIENT) return { status: 429 }
      // Full only when every stream it holds is past the device proof.
      if (held.size >= MAX_RELAYED && !makeRoom()) return { status: 503 }
      byClient.count++
      for (const seen of [byClient, byNetwork]) {
        seen.open++
        seen.waiting++
      }
      const stream: Relayed = {
        door: client.door,
        key,
        client: byClient,
        network: byNetwork,
        at: now,
        secure: false,
        through: false,
        done: false,
      }
      held.add(stream)
      return { status: 200, take: (duplex, cancel) => take(stream, duplex, cancel) }
    }

    // A stream whose TLS isn't through in 10 seconds, or that isn't through to the API in 20, is let go.
    yield* (yield* Background).every(
      'relayedDoor.sweep',
      '1 second',
      Effect.gen(function* () {
        const now = yield* Clock.currentTimeMillis
        for (const stream of held)
          if (!stream.through && (now - stream.at >= THROUGH_WITHIN || (!stream.secure && now - stream.at >= HANDSHAKE_WITHIN))) cut(stream)
      }),
    )
    yield* pairings.relayed([...given.names])
    yield* Effect.addFinalizer(() =>
      Effect.gen(function* () {
        open = false
        for (const stream of held) cut(stream)
        yield* pairings.relayed(null)
      }),
    )
    return {
      answer,
      rename: (next) =>
        Effect.gen(function* () {
          names = new Set(next.map((name) => name.toLowerCase()))
          yield* pairings.relayed([...next])
        }),
      useCertificate: (renewed) =>
        Effect.gen(function* () {
          // Another key would turn every paired phone away: only the same key's certificate is served.
          if (tlsPublicKeyPin(renewed.certificate) !== pin) return yield* rejected()
          secureContext = yield* contextOf(renewed)
        }).pipe(Effect.catchDefect(() => rejected())),
    }
  })

/** How often the workspace looks for a renewed pass where its pass is kept, besides whenever the link asks for one. */
const RENEWAL_LOOK = '10 minutes'

/**
 * What a link's event says in the workspace's log, in words its person can act on.
 * Two things in it are the relay's own text: a node's name, which the link
 * takes only as `[A-Za-z0-9._-]{1,64}`, and the time a pass ends, which it
 * takes only as an instant in the protocol's form. Neither can carry a line
 * break or anything but those characters.
 */
export const relayEventLog = (event: RelayLinkEvent): Effect.Effect<void> => {
  switch (event.type) {
    case 'linked':
      return Effect.logInfo(`Linked to Althar’s relay at ${event.node}, in ${event.region}: phones can reach this workspace through it.`)
    case 'lost':
      return Effect.logWarning(`The link to the relay at ${event.node} was lost. Linking again.`)
    case 'unreachable':
      return Effect.logWarning('Althar’s relay can’t be reached from here. Trying again.')
    case 'refused':
      return Effect.logWarning(
        event.reason === 'revoked'
          ? 'The relay refused this workspace’s pass: it was revoked. Phones can’t reach this workspace through the relay until it has a new pass.'
          : event.reason === 'expired' || event.reason === 'pass'
            ? 'The relay refused this workspace’s pass as ended or unknown to it. Trying again; a renewed pass fixes it.'
            : event.reason === 'proof'
              ? 'The relay refused this workspace’s relay key: it doesn’t match the pass. Trying again.'
              : 'The relay turned the link away for now. Trying again.',
      )
    case 'expiring': {
      // The link takes nothing but an instant here; checked again, as this is what goes into the log.
      const when = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{3})?Z$/.test(event.notAfter) ? `at ${event.notAfter}` : 'soon'
      return Effect.logWarning(`This workspace’s relay pass ends ${when}, and the relay hasn’t had a renewal. Looking for one now.`)
    }
    case 'draining':
      return Effect.logInfo(`The relay node ${event.node} is going away. Linking to another.`)
    case 'displaced':
      // A security event: two computers hold one relay key.
      return Effect.logError(
        'Another computer linked to the relay with this workspace’s relay key, so this workspace was cut off. If you didn’t move this workspace, its relay key was copied: make a new key and get a new pass for it. Linking again in a minute.',
      )
    case 'waiting':
      return Effect.logWarning(
        event.why === 'revoked'
          ? 'This workspace’s relay pass was revoked. Phones can’t reach it through the relay until it has a new one.'
          : event.why === 'refused'
            ? 'The relay won’t take this workspace’s pass. Phones can’t reach it through the relay until it has a new one.'
            : 'This workspace’s relay pass has ended. Phones can’t reach it through the relay until it has a new one.',
      )
    case 'needs-pass':
      return event.why === 'due'
        ? Effect.logInfo('This workspace’s relay pass is due for renewal. Looking for a new one.')
        : Effect.logWarning('This workspace needs a new relay pass. Looking for one.')
    case 'renewed':
      return Effect.logInfo('Gave the relay this workspace’s renewed pass.')
  }
}

export interface RelayOptions extends Pick<RelayedDoorOptions, 'certificate' | 'key' | 'workers'> {
  /** The relay's zone: althar-relay.net, or a self-hosted relay's. */
  readonly domain: string
  /** The workspace's relay key, which its pass names. */
  readonly relayKey: RelayKey
  /** The signed pass as it was loaded. */
  readonly pass: unknown
  /** What the workspace runs, for the relay's logs. */
  readonly software: string
  /** Reads the workspace's pass afresh from where its renewals land; none, and the pass is only ever the one given. */
  readonly renewal?: Effect.Effect<unknown, unknown>
  readonly ca?: RelayLinkOptions['ca']
  readonly nodes?: RelayLinkOptions['nodes']
  readonly report?: RelayLinkOptions['report']
}

/**
 * Why the workspace won't serve the relay: told to the host that asked, which says it as its configuration's fault. No
 * client hears it, so it is no ApiError.
 */
export class RelayRefused extends Data.TaggedError('RelayRefused')<{ readonly message: string }> {}

/** The workspace's relay, served: its link, and its door's certificate made again from the same key before it ends. */
export interface ServedRelay extends RelayLink {
  readonly useCertificate: RelayedDoor['useCertificate']
}

/**
 * Phones in through the relay: the relayed door, the link that brings them
 * to it, and the pass kept current, for as long as the scope is open. Fails
 * only on a pass that isn't this workspace's; one that has ended waits for its
 * renewal.
 */
export const serveRelay = (given: RelayOptions): Effect.Effect<ServedRelay, ApiError | RelayRefused, Services | Scope.Scope> =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const refused = (message: string) => new RelayRefused({ message })
    const first = readRelayPass(given.pass, { home: instance.workspaceId, key: given.relayKey.publicKey })
    if (!first.ok)
      return yield* refused(
        first.reason === 'other_workspace'
          ? 'This relay pass is for another workspace.'
          : first.reason === 'other_key'
            ? 'This relay pass is for another relay key.'
            : 'This relay pass can’t be read. Get a new one for this workspace.',
      )
    const door = yield* openRelayedDoor({
      certificate: given.certificate,
      key: given.key,
      names: relayNamesOf(instance.workspaceId, first.signed.pass.regions, given.domain),
      ...(given.workers === undefined ? {} : { workers: given.workers }),
    })
    // The link asking for a new pass, as the relay says the pass is ending or refuses it, sends the workspace to look for one at once.
    const asked = yield* Queue.dropping<void>(1)
    const report = given.report ?? relayEventLog
    const link = yield* relayLink({
      workspaceId: instance.workspaceId,
      domain: given.domain,
      key: given.relayKey,
      pass: given.pass,
      software: given.software,
      door: door.answer,
      report: (event) => Effect.andThen(report(event), event.type === 'needs-pass' ? Queue.offer(asked, undefined) : Effect.void),
      ...(given.ca === undefined ? {} : { ca: given.ca }),
      ...(given.nodes === undefined ? {} : { nodes: given.nodes }),
    }).pipe(Effect.mapError((error) => refused(error.message)))
    const renewal = given.renewal
    if (renewal !== undefined)
      yield* (yield* Background).run('relayedDoor.renewal', (loop) =>
        Effect.forever(
          Effect.gen(function* () {
            yield* loop.take(asked, RENEWAL_LOOK)
            yield* loop.round(
              Effect.gen(function* () {
                const read = yield* renewal
                const next = readRelayPass(read, { home: instance.workspaceId, key: given.relayKey.publicKey })
                if (!next.ok || next.signed.pass.serial === (yield* link.pass).serial) return
                yield* link.renew(read)
                yield* door.rename(relayNamesOf(instance.workspaceId, next.signed.pass.regions, given.domain))
              }).pipe(
                Effect.catch((error) =>
                  Effect.logWarning(
                    'This workspace’s renewed relay pass couldn’t be taken; it keeps the one it has.',
                    error instanceof Error ? error.message : 'Its pass couldn’t be read.',
                  ),
                ),
              ),
            )
          }),
        ),
      )
    return { ...link, useCertificate: door.useCertificate }
  })
