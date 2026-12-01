import { createServer, type IncomingMessage } from 'node:http'
import { isIPv4, isIPv6 } from 'node:net'
import type { Duplex } from 'node:stream'
import { createSecureContext, TLSSocket } from 'node:tls'

import { ApiError, readRelayPass, relayNamesOf } from '@althar/contracts'
import {
  relayLink,
  type RelayAnswer,
  type RelayClient,
  type RelayDoor,
  type RelayKey,
  type RelayLink,
  type RelayLinkEvent,
  type RelayLinkOptions,
} from '@althar/transport-node'
import { Clock, Effect, Queue, type Scope } from 'effect'

import { DevicePairings } from './DevicePairings'
import { Instance } from './Instance'
import { doorway, MAX_BODY, rejected, reply, type Services } from './networkApi'

/*
 * The home's door for phones that come through Althar's relay
 * (apps/relay/PROTOCOL.md, section 9). The link hands it each stream the
 * relay opens; the phone's TLS runs inside it to the home's own certificate
 * and key, the ones it pinned when it paired, so the relay reads nothing.
 * Behind this door are only the challenge and the API: pairing, the approval
 * pages and the home's info stay on its own network, so the relay never
 * introduces a device. It needs no listener of its own, and works whether or
 * not the home's network listener is up.
 */

/** Streams the relay may hold open to this home at once, of the 256 a link allows. */
const MAX_RELAYED = 64
/** Of those, from one phone's address. */
const PER_CLIENT = 8
/** New streams from one address a minute: above the relay's own 20, so the relay's limit is the one a phone meets. */
const PER_MINUTE = 30
const MAX_CLIENTS = 256
/** From the relay's stream to the API, through TLS, the request and the upgrade; or the challenge answered. */
const THROUGH_WITHIN = 20_000

/**
 * Whose limits a relayed phone counts against: its address as the relay
 * asserts it, or its network's /64 for IPv6, which a phone is given whole,
 * so one stranger can't take a fresh address for each try.
 */
export const relayedClientKey = (address: string): string => {
  const given = address.toLowerCase()
  if (isIPv4(given)) return given
  const mapped = /^::ffff:(\d{1,3}(?:\.\d{1,3}){3})$/.exec(given)?.[1]
  if (mapped !== undefined && isIPv4(mapped)) return mapped
  if (!isIPv6(given)) return given
  const [head = '', tail] = given.split('::')
  const groups = (part: string) => (part === '' ? [] : part.split(':').flatMap((group) => (group.includes('.') ? ['0', '0'] : [group])))
  const left = groups(head)
  const right = tail === undefined ? [] : groups(tail)
  const all = [...left, ...Array.from({ length: Math.max(0, 8 - left.length - right.length) }, () => '0'), ...right]
  return `${all
    .slice(0, 4)
    .map((group) => Number.parseInt(group, 16).toString(16))
    .join(':')}::/64`
}

export interface RelayedDoorOptions {
  /** The home's TLS certificate and key: the ones its network listener uses, and its phones pinned. */
  readonly certificate: Buffer
  readonly key: Buffer
  /** The home's relay names, in order: the only names a phone may give in TLS and Host here. */
  readonly names: ReadonlyArray<string>
}

export interface RelayedDoor {
  /** What the link asks for each phone the relay brings. */
  readonly answer: RelayDoor
  /** A renewed pass named other regions: phones may use these names from now on. */
  readonly rename: (names: ReadonlyArray<string>) => Effect.Effect<void>
}

/** The relayed door, open for as long as its scope is. */
export const openRelayedDoor = (given: RelayedDoorOptions): Effect.Effect<RelayedDoor, ApiError, Services | Scope.Scope> =>
  Effect.gen(function* () {
    const pairings = yield* DevicePairings
    const clock = yield* Clock.Clock
    const secureContext = yield* Effect.try({
      try: () => createSecureContext({ cert: given.certificate, key: given.key, minVersion: 'TLSv1.2' }),
      catch: rejected,
    })
    let names = new Set(given.names.map((name) => name.toLowerCase()))
    let open = true
    /** Streams let in and not yet closed, from the answer on. */
    let held = 0
    /** Each relayed connection: whose limits it counts against, the name it asked for, and when the relay brought it. */
    const relayed = new Map<Duplex, { readonly client: string; name?: string; readonly at: number }>()
    const clients = new Map<string, { until: number; count: number; open: number }>()

    const doors = yield* doorway({
      addressed: (request) => {
        const name = relayed.get(request.socket)?.name
        const host = request.headers.host?.toLowerCase()
        const origin = request.headers.origin
        return (
          name !== undefined &&
          (host === name || host === `${name}:443`) &&
          (origin === undefined || origin.toLowerCase() === `https://${name}`)
        )
      },
      client: (request) => relayed.get(request.socket)?.client ?? '',
      // Only the challenge, and the API's upgrade (doorway's); the rest is the home's own network's.
      routes: (request, response, { challenge }) =>
        Effect.gen(function* () {
          if (request.method !== 'POST' || request.url !== '/v1/connections/challenge') return reply(response, 404, { error: 'NotFound' })
          if (request.headers['content-type']?.split(';')[0] !== 'application/json') return yield* rejected()
          yield* challenge
        }),
      upgraded: (socket) => {
        // Through: the API's own heartbeat keeps it from here.
        const connection = relayed.get(socket)
        if (connection !== undefined) relayed.set(socket, { ...connection, at: Number.POSITIVE_INFINITY })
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

    const take = (stream: Duplex, client: string, counted: { open: number }) => {
      let released = false
      const release = () => {
        if (released) return
        released = true
        counted.open--
        held--
      }
      let socket: TLSSocket
      try {
        socket = new TLSSocket(stream, { isServer: true, secureContext, ALPNProtocols: ['http/1.1'], requestCert: false })
      } catch {
        release()
        return void stream.destroy()
      }
      relayed.set(socket, { client, at: clock.currentTimeMillisUnsafe() })
      socket.on('error', () => socket.destroy())
      socket.once('close', () => {
        relayed.delete(socket)
        release()
        stream.destroy()
      })
      stream.once('close', () => socket.destroy())
      socket.once('secure', () => {
        // The relay routed by this name; it is one of the home's, or nothing here is for it.
        const name = typeof socket.servername === 'string' ? socket.servername.toLowerCase().replace(/\.$/, '') : ''
        const connection = relayed.get(socket)
        if (!open || connection === undefined || !names.has(name)) return void socket.destroy()
        connection.name = name
        server.emit('connection', socket)
      })
    }

    const answer: RelayDoor = (client: RelayClient): RelayAnswer => {
      if (!open || held >= MAX_RELAYED) return { status: 503 }
      const now = clock.currentTimeMillisUnsafe()
      for (const [key, seen] of clients) if (seen.until <= now && seen.open === 0) clients.delete(key)
      const key = relayedClientKey(client.address)
      let seen = clients.get(key)
      if (seen === undefined) {
        if (clients.size >= MAX_CLIENTS) return { status: 503 }
        seen = { until: now + 60_000, count: 0, open: 0 }
        clients.set(key, seen)
      }
      if (seen.until <= now) {
        seen.until = now + 60_000
        seen.count = 0
      }
      if (seen.count >= PER_MINUTE || seen.open >= PER_CLIENT) return { status: 429 }
      seen.count++
      seen.open++
      held++
      const counted = seen
      return { status: 200, take: (stream) => take(stream, key, counted) }
    }

    // A connection the relay brought that isn't through to the API in time is let go: its slot is a phone's.
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          yield* Effect.sleep('5 seconds')
          const now = yield* Clock.currentTimeMillis
          for (const [socket, connection] of relayed) if (now - connection.at >= THROUGH_WITHIN) socket.destroy()
        }),
      ),
    )
    yield* pairings.relayed([...given.names])
    yield* Effect.addFinalizer(() =>
      Effect.gen(function* () {
        open = false
        for (const socket of relayed.keys()) socket.destroy()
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
    }
  })

/** How often the home looks for a renewed pass where its pass is kept, besides whenever the link asks for one. */
const RENEWAL_LOOK = '10 minutes'

/** What a link's event says in the home's log, in words its person can act on. */
export const relayEventLog = (event: RelayLinkEvent): Effect.Effect<void> => {
  switch (event.type) {
    case 'linked':
      return Effect.logInfo(`Linked to Althar’s relay at ${event.node}, in ${event.region}: phones can reach this home through it.`)
    case 'lost':
      return Effect.logWarning(`The link to the relay at ${event.node} was lost. Linking again.`)
    case 'unreachable':
      return Effect.logWarning('Althar’s relay can’t be reached from here. Trying again.')
    case 'refused':
      return Effect.logWarning(
        event.reason === 'revoked'
          ? 'The relay refused this home’s pass: it was revoked. Phones can’t reach this home through the relay until it has a new pass.'
          : event.reason === 'expired' || event.reason === 'pass'
            ? 'The relay refused this home’s pass as ended or unknown to it. Trying again; a renewed pass fixes it.'
            : event.reason === 'proof'
              ? 'The relay refused this home’s relay key: it doesn’t match the pass. Trying again.'
              : 'The relay turned the link away for now. Trying again.',
      )
    case 'expiring': {
      // The relay's words for when: echoed only where they read as a time, so it can't write lines of its own here.
      const when = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,3})?Z$/.test(event.notAfter) ? `at ${event.notAfter}` : 'soon'
      return Effect.logWarning(`This home’s relay pass ends ${when}, and the relay hasn’t had a renewal. Looking for one now.`)
    }
    case 'draining':
      return Effect.logInfo(`The relay node ${event.node} is going away. Linking to another.`)
    case 'displaced':
      // A security event: two computers hold one relay key.
      return Effect.logError(
        'Another computer linked to the relay with this home’s relay key, so this home was cut off. If you didn’t move this home, its relay key was copied: make a new key and get a new pass for it. Linking again in a minute.',
      )
    case 'waiting':
      return Effect.logWarning(
        event.why === 'revoked'
          ? 'This home’s relay pass was revoked. Phones can’t reach it through the relay until it has a new one.'
          : event.why === 'refused'
            ? 'The relay won’t take this home’s pass. Phones can’t reach it through the relay until it has a new one.'
            : 'This home’s relay pass has ended. Phones can’t reach it through the relay until it has a new one.',
      )
    case 'needs-pass':
      return event.why === 'due'
        ? Effect.logInfo('This home’s relay pass is due for renewal. Looking for a new one.')
        : Effect.logWarning('This home needs a new relay pass. Looking for one.')
    case 'renewed':
      return Effect.logInfo('Gave the relay this home’s renewed pass.')
  }
}

export interface RelayOptions extends Pick<RelayedDoorOptions, 'certificate' | 'key'> {
  /** The relay's zone: althar-relay.net, or a self-hosted relay's. */
  readonly domain: string
  /** The home's relay key, which its pass names. */
  readonly relayKey: RelayKey
  /** The signed pass as it was loaded. */
  readonly pass: unknown
  /** What the home runs, for the relay's logs. */
  readonly software: string
  /** Reads the home's pass afresh from where its renewals land; none, and the pass is only ever the one given. */
  readonly renewal?: Effect.Effect<unknown, unknown>
  readonly ca?: RelayLinkOptions['ca']
  readonly nodes?: RelayLinkOptions['nodes']
  readonly report?: RelayLinkOptions['report']
}

/**
 * Phones in through the relay: the relayed door, the link that brings them
 * to it, and the pass kept current, for as long as the scope is open. Fails
 * only on a pass that isn't this home's; one that has ended waits for its
 * renewal.
 */
export const serveRelay = (given: RelayOptions): Effect.Effect<RelayLink, ApiError, Services | Scope.Scope> =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const refused = (message: string) => new ApiError({ reason: 'RelayPassInvalid', message })
    const first = readRelayPass(given.pass, { home: instance.homeId, key: given.relayKey.publicKey })
    if (!first.ok)
      return yield* refused(
        first.reason === 'other_home'
          ? 'This relay pass is for another home.'
          : first.reason === 'other_key'
            ? 'This relay pass is for another relay key.'
            : 'This relay pass can’t be read. Get a new one for this home.',
      )
    const door = yield* openRelayedDoor({
      certificate: given.certificate,
      key: given.key,
      names: relayNamesOf(instance.homeId, first.signed.pass.regions, given.domain),
    })
    // The link asking for a new pass, as the relay says the pass is ending or refuses it, sends the home to look for one at once.
    const asked = yield* Queue.dropping<void>(1)
    const report = given.report ?? relayEventLog
    const link = yield* relayLink({
      homeId: instance.homeId,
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
      yield* Effect.forkScoped(
        Effect.forever(
          Effect.gen(function* () {
            yield* Effect.raceFirst(Effect.sleep(RENEWAL_LOOK), Queue.take(asked))
            const read = yield* renewal
            const next = readRelayPass(read, { home: instance.homeId, key: given.relayKey.publicKey })
            if (!next.ok || next.signed.pass.serial === (yield* link.pass).serial) return
            yield* link.renew(read)
            yield* door.rename(relayNamesOf(instance.homeId, next.signed.pass.regions, given.domain))
          }).pipe(
            Effect.catch((error) =>
              Effect.logWarning(
                'This home’s renewed relay pass couldn’t be taken; it keeps the one it has.',
                error instanceof Error ? error.message : 'Its pass couldn’t be read.',
              ),
            ),
          ),
        ),
      )
    return link
  })
