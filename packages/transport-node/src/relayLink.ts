import { lookup } from 'node:dns/promises'
import {
  constants as http2,
  createServer as createHttp2,
  type IncomingHttpHeaders,
  type ServerHttp2Session,
  type ServerHttp2Stream,
} from 'node:http2'
import { isIP } from 'node:net'
import type { Duplex } from 'node:stream'
import { connect, type TLSSocket } from 'node:tls'

import {
  RELAY_PASS_RENEWAL,
  RelayDomain,
  readRelayPass,
  relayHomeName,
  relayLinkName,
  relayRegionHost,
  type RelayPass,
} from '@althar/contracts'
import { Cause, Clock, Deferred, Effect, Exit, Queue, Random, Schema, Scope } from 'effect'

import { transportError, type TransportError } from './errors'
import {
  RELAY_EXPORTER_LABEL,
  RELAY_FRAME_LIMIT,
  RELAY_LINK_ALPN,
  RELAY_PREAMBLE,
  RelayAnswer,
  RelayDisplaced,
  RelayDraining,
  RelayExpiring,
  RelayRefused,
  relayFrame,
  relayFrameReader,
  relayLinkProof,
  relayMessage,
  relayRefusal,
  type RelayKey,
  type RelayRefusal,
  type RelayWelcome,
} from './relayFrames'

/*
 * A home's link to Althar's relay (apps/relay/PROTOCOL.md, section 3): one
 * outbound TLS 1.3 connection, proved with the home's relay key and its pass,
 * that then carries HTTP/2 with the roles turned round, the relay opening a
 * stream for each phone it brings. The link answers each with the home's
 * door and hands the stream on; it never reads what a phone sends, which is
 * TLS to the home's own key. It keeps itself up: it relinks after a loss with
 * full-jitter backoff, moves off a node that is draining, and stands back for
 * a minute when a newer link for the home displaces it.
 */

const CONTROL_AUTHORITY = 'control.althar-link:0'
/** Connecting, TLS, the hello and its answer (PROTOCOL.md, section 8). */
const LINK_DEADLINE = '10 seconds'
const BACKOFF_FIRST = 1_000
const BACKOFF_MOST = 60_000
/** A link up this long has proved itself: the next loss starts the backoff again. */
const STEADY = 60_000
/** How long a home stays off a node that said it is draining. */
const AVOID_DRAINING = 5 * 60_000
/** How long a displaced home waits before it links again. */
const DISPLACED_WAIT = 60_000
/** A draining node closes what is left after 60 s; past this, the home closes it itself. */
const RETIRING_MOST = 90_000
/** How often the home asks again for a pass it still needs. */
const ASK_AGAIN = 60 * 60_000
/** How long after a GOAWAY the home waits for the control stream to say why. */
const GOAWAY_REASON = '2 seconds'
/** What the home queues on the control stream before it gives up on a relay that doesn't read it. */
const CONTROL_BACKLOG = 4 * RELAY_FRAME_LIMIT
const AVOIDED_MOST = 64
/** A link drained sooner than this after its welcome counts as lost: a relay can't keep a home relinking without a pause. */
const DRAINED_TOO_SOON = 10_000
/** Drained links kept for their phones at once; past this, a drained link closes at once. */
const RETIRING_LINKS_MOST = 4
const STREAM_WINDOW = 1024 * 1024
const CONNECTION_WINDOW = 16 * 1024 * 1024

/** Full jitter: anywhere up to 1 s before the first retry, doubling each time to at most 60 s. `random` is in [0, 1). */
export const relayBackoff = (attempt: number, random: number): number =>
  Math.floor(random * Math.min(BACKOFF_MOST, BACKOFF_FIRST * 2 ** Math.min(Math.max(attempt, 0), 6)))

/** A phone the relay brings: who it says the phone is, for limits and logs, never as proof of anything. */
export interface RelayClient {
  /** The phone's address as the relay sees it, IPv4 dotted or IPv6, lower-case. */
  readonly address: string
  /** The relay node the phone reached. */
  readonly node: string
}

/** Whether the home takes a phone: with where its stream goes, or turned away as over its limits (429) or full (503). */
export type RelayAnswer = { readonly status: 200; readonly take: (stream: Duplex) => void } | { readonly status: 429 | 503 }
export type RelayDoor = (client: RelayClient) => RelayAnswer

/** What happens to a link, for the home's log and, where it matters, its person. */
export type RelayLinkEvent =
  | { readonly type: 'linked'; readonly region: string; readonly node: string; readonly link: string }
  | { readonly type: 'lost'; readonly region: string; readonly node: string }
  | { readonly type: 'unreachable' }
  | { readonly type: 'refused'; readonly reason: RelayRefusal }
  | { readonly type: 'expiring'; readonly notAfter: string }
  | { readonly type: 'draining'; readonly node: string }
  /** A newer link for this home authenticated: another computer holds its relay key. */
  | { readonly type: 'displaced'; readonly node: string; readonly at?: string | number }
  /**
   * The home should get a new pass now (from Althar Cloud, where it renews
   * them): its 12 hours are up, the relay says it is ending, it has ended, or
   * the relay refused it or said it was revoked. Asked again each hour until
   * one comes.
   */
  | { readonly type: 'needs-pass'; readonly why: PassNeed }
  /** No link until a new pass: this one has ended, or the relay refused it or said it was revoked. */
  | { readonly type: 'waiting'; readonly why: Exclude<PassNeed, 'due' | 'expiring'> }
  | { readonly type: 'renewed'; readonly serial: string }

/** Why the home needs a new pass. `refused`: the relay took this one as ended or not Althar Cloud's. */
export type PassNeed = 'due' | 'expiring' | 'ended' | 'refused' | 'revoked'

export interface RelayLinkOptions {
  readonly homeId: string
  /** The relay's zone: `althar-relay.net`, or a self-hosted relay's. */
  readonly domain: string
  readonly key: RelayKey
  /** The signed pass as it was loaded. It is sent on exactly as given: its signature covers every field. */
  readonly pass: unknown
  /** What the home runs, for the relay's logs: `althar-host 0.3.3`. */
  readonly software: string
  readonly door: RelayDoor
  readonly report?: (event: RelayLinkEvent) => Effect.Effect<void>
  /** Trust only this certificate authority, a self-hosted relay's or a test's, rather than the system's. */
  readonly ca?: string | Buffer
  /** Where a region's nodes are: its name, `<region>.<domain>`, as the system resolves it, on port 443. Tests give their own. */
  readonly nodes?: (host: string) => Effect.Effect<ReadonlyArray<RelayNodeAddress>, unknown>
}

/** One node of a region, where a link connects. */
export interface RelayNodeAddress {
  readonly address: string
  readonly port: number
}

export interface RelayLink {
  /**
   * Takes a renewed pass for the same home and key: the live link sends it to
   * the relay, and every link from now on is made with it.
   */
  readonly renew: (pass: unknown) => Effect.Effect<void, TransportError>
  /** The pass the link holds now. */
  readonly pass: Effect.Effect<RelayPass>
}

interface Held {
  readonly raw: unknown
  readonly pass: RelayPass
  readonly issuedAt: number
  readonly notBefore: number
  readonly notAfter: number
}

interface Open {
  readonly socket: TLSSocket
  readonly welcome: RelayWelcome
  /** What the link holds: closed when it ends. */
  readonly scope: Scope.Closeable
  /** Where the node is, its address and port, to stay off it if it drains. */
  readonly where: string
}

/** How one link ended. One that is retiring keeps its streams a while after, with nothing new on it. */
type Ending =
  | { readonly kind: 'lost'; readonly retire: boolean }
  | { readonly kind: 'draining' }
  | { readonly kind: 'displaced'; readonly at?: string | number }
  | { readonly kind: 'refused'; readonly reason: RelayRefusal }

const UNREACHABLE = { kind: 'unreachable' } as const
const LOST: Ending = { kind: 'lost', retire: false }

const passWords = (reason: 'malformed' | 'other_home' | 'other_key') =>
  reason === 'malformed'
    ? 'This relay pass can’t be read. Get a new one for this home.'
    : reason === 'other_home'
      ? 'This relay pass is for another home.'
      : 'This relay pass is for another relay key.'

const systemNodes = (host: string) =>
  Effect.tryPromise(() => lookup(host, { all: true, verbatim: true })).pipe(
    Effect.map((all) => all.map((one): RelayNodeAddress => ({ address: one.address, port: 443 }))),
  )
const nodeKey = (node: RelayNodeAddress) => `${node.address} ${node.port}`

/** The phone the relay says it brings, if what it says is an address and a node's name. */
const clientOf = (headers: IncomingHttpHeaders): RelayClient | undefined => {
  const address = headers['althar-client']
  const node = headers['althar-relay-node']
  if (typeof address !== 'string' || typeof node !== 'string') return undefined
  // A zone (fe80::1%eth0) is the relay's own business, and no key for a limit.
  if (address.length > 45 || address.includes('%') || isIP(address) === 0 || !/^[A-Za-z0-9._-]{1,64}$/.test(node)) return undefined
  return { address: address.toLowerCase(), node }
}

/** Exactly `size` bytes from a socket that isn't flowing, leaving whatever follows where HTTP/2 reads it next. */
const readExactly = (socket: TLSSocket, size: number) =>
  Effect.callback<Buffer, Error>((resume) => {
    const stop = () => {
      socket.off('readable', attempt)
      socket.off('end', ended)
      socket.off('close', ended)
    }
    const attempt = () => {
      const chunk: unknown = socket.read(size)
      if (chunk === null) return
      stop()
      // At the end of the stream read gives what is left, which may be less.
      resume(Buffer.isBuffer(chunk) && chunk.length === size ? Effect.succeed(chunk) : Effect.fail(new Error('The relay closed the link')))
    }
    const ended = () => {
      stop()
      resume(Effect.fail(new Error('The relay closed the link')))
    }
    socket.on('readable', attempt)
    socket.once('end', ended)
    socket.once('close', ended)
    attempt()
    return Effect.sync(stop)
  })

/** Written and flushed: HTTP/2 can't take a socket with a write still queued in its TLS layer (Node asserts and exits). */
const written = (socket: TLSSocket, bytes: Buffer) =>
  Effect.callback<void, Error>((resume) => {
    socket.write(bytes, (error) => resume(error == null ? Effect.void : Effect.fail(error)))
  })

/** Keeps a link to the home's relay for as long as its scope is open. */
export const relayLink = (options: RelayLinkOptions): Effect.Effect<RelayLink, TransportError, Scope.Scope> =>
  Effect.gen(function* () {
    const expected = { home: options.homeId, key: options.key.publicKey }
    const first = readRelayPass(options.pass, expected)
    if (!first.ok) return yield* transportError('InvalidConnection', passWords(first.reason))
    if (!Schema.is(RelayDomain)(options.domain))
      return yield* transportError('InvalidConnection', 'Use the relay’s domain, such as althar-relay.net.')
    const nodes = options.nodes ?? systemNodes
    const scope = yield* Effect.scope
    const clock = yield* Clock.Clock
    // Told in order, never holding the link up: a reporter that falls behind loses the oldest.
    const events = yield* Queue.sliding<RelayLinkEvent>(64)
    const told = (event: RelayLinkEvent) => {
      Queue.offerUnsafe(events, event)
    }
    if (options.report !== undefined) {
      const report = options.report
      yield* Effect.forkScoped(Effect.forever(Queue.take(events).pipe(Effect.flatMap(report))))
    }

    let held: Held = {
      raw: options.pass,
      pass: first.signed.pass,
      issuedAt: first.issuedAt,
      notBefore: first.notBefore,
      notAfter: first.notAfter,
    }
    /** Done, and made anew, each time the pass changes or the relay refuses it: what waits on the pass wakes. */
    let changed = yield* Deferred.make<void>()
    const change = Effect.gen(function* () {
      const was = changed
      changed = yield* Deferred.make<void>()
      yield* Deferred.succeed(was, undefined)
    })
    /** A pass the relay refused, by serial, and why: never linked with again. */
    let refused: { readonly serial: string; readonly why: 'refused' | 'revoked' } | undefined
    /** Sends a frame on the live link's control stream, while there is one. */
    let control: ((frame: Buffer) => void) | undefined
    /** Nodes that said they are draining, by address and port, until when. */
    const avoided = new Map<string, number>()
    /** Drained links still open for their phones. */
    let retiring = 0

    const renew = (raw: unknown) =>
      Effect.gen(function* () {
        const read = readRelayPass(raw, expected)
        if (!read.ok) return yield* transportError('InvalidConnection', passWords(read.reason))
        if (read.notAfter <= (yield* Clock.currentTimeMillis))
          return yield* transportError('InvalidConnection', 'This relay pass has ended.')
        if (read.signed.pass.serial === held.pass.serial) return
        if (read.notAfter < held.notAfter)
          return yield* transportError('InvalidConnection', 'This relay pass ends before the one the home holds.')
        const frame = yield* Effect.try({
          try: () => relayFrame({ type: 'pass', pass: raw }),
          catch: () => transportError('InvalidConnection', 'This relay pass is too long to send.'),
        })
        held = { raw, pass: read.signed.pass, issuedAt: read.issuedAt, notBefore: read.notBefore, notAfter: read.notAfter }
        control?.(frame)
        told({ type: 'renewed', serial: read.signed.pass.serial })
        yield* change
      })

    /** Why the pass held now won't link, if it won't: ended by the home's clock, or refused by the relay. */
    const unusable = (now: number) => (refused?.serial === held.pass.serial ? refused.why : now >= held.notAfter ? 'ended' : undefined)
    /** A pass the relay will take: waits out one that has ended or was refused until a new one comes, and one that hasn't started. */
    const usable = Effect.gen(function* () {
      let waiting = false
      for (;;) {
        const now = yield* Clock.currentTimeMillis
        const waitingFor = changed
        const why = unusable(now)
        if (why !== undefined) {
          if (!waiting) told({ type: 'waiting', why })
          waiting = true
          yield* Deferred.await(waitingFor)
        } else if (now < held.notBefore) yield* Effect.raceFirst(Deferred.await(waitingFor), Effect.sleep(held.notBefore - now))
        else return held
      }
    })
    /** The relay refusing the pass itself, as ended, not Althar Cloud's, or revoked: the home links with it no more. */
    const refusedPass = (reason: RelayRefusal, pass: Held) =>
      reason === 'pass' || reason === 'expired' || reason === 'revoked'
        ? Effect.suspend(() => {
            refused = { serial: pass.pass.serial, why: reason === 'revoked' ? 'revoked' : 'refused' }
            return change
          })
        : Effect.void
    // Asks for a new pass once the one held is 12 hours old or won't link, and each hour after, until one comes.
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          const now = yield* Clock.currentTimeMillis
          const waitingFor = changed
          const due = held.issuedAt + RELAY_PASS_RENEWAL
          const why = unusable(now) ?? (now >= due ? 'due' : undefined)
          if (why !== undefined) told({ type: 'needs-pass', why })
          const next = why === undefined ? Math.min(due, held.notAfter) - now : ASK_AGAIN
          yield* Effect.raceFirst(Deferred.await(waitingFor), Effect.sleep(next))
        }),
      ),
    )

    const tls = (node: RelayNodeAddress, region: string) =>
      Effect.acquireRelease(
        Effect.callback<TLSSocket, Error>((resume) => {
          const socket = connect({
            host: node.address,
            port: node.port,
            servername: relayLinkName(region, options.domain),
            ALPNProtocols: [RELAY_LINK_ALPN],
            minVersion: 'TLSv1.3',
            maxVersion: 'TLSv1.3',
            rejectUnauthorized: true,
            ...(options.ca === undefined ? {} : { ca: options.ca }),
          })
          // An error closes it, after as before it is open; none goes unheard.
          socket.on('error', () => socket.destroy())
          socket.once('error', (error) => resume(Effect.fail(error)))
          socket.once('close', () => resume(Effect.fail(new Error('The relay closed the connection'))))
          socket.once('secureConnect', () => {
            if (socket.alpnProtocol !== RELAY_LINK_ALPN || socket.getProtocol() !== 'TLSv1.3') {
              socket.destroy()
              return resume(Effect.fail(new Error('The relay offered another protocol')))
            }
            socket.setNoDelay(true)
            resume(Effect.succeed(socket))
          })
          return Effect.sync(() => socket.destroy())
        }),
        (socket) => Effect.sync(() => socket.destroy()),
      )

    /** One node of one region, through the hello: open and welcomed, refused, or out of reach. */
    const open = (region: string, pass: Held) =>
      Effect.gen(function* () {
        const linkScope = yield* Scope.fork(scope, 'sequential')
        const opened = yield* Effect.gen(function* () {
          const now = yield* Clock.currentTimeMillis
          for (const [node, until] of avoided) if (until <= now) avoided.delete(node)
          const found = (yield* nodes(relayRegionHost(region, options.domain))).filter(
            (node) =>
              isIP(node.address) !== 0 &&
              Number.isSafeInteger(node.port) &&
              node.port > 0 &&
              node.port < 65_536 &&
              !avoided.has(nodeKey(node)),
          )
          // Any of the region's nodes: the relay routes a phone to whichever holds the link.
          const node = found[Math.floor((yield* Random.next) * found.length)]
          if (node === undefined) return UNREACHABLE
          const socket = yield* tls(node, region).pipe(Scope.provide(linkScope))
          const hello = yield* Effect.try(() => {
            // The protocol exports with no context. In TLS 1.3 an empty one is the same thing (RFC 8446 §7.5), and Node's types want one.
            const proof = relayLinkProof(socket.exportKeyingMaterial(32, RELAY_EXPORTER_LABEL, Buffer.alloc(0)), options.key)
            return relayFrame({ type: 'hello', protocols: [1], pass: pass.raw, proof, software: options.software })
          })
          yield* written(socket, Buffer.concat([RELAY_PREAMBLE, hello]))
          const length = (yield* readExactly(socket, 4)).readUInt32BE(0)
          if (length === 0 || length > RELAY_FRAME_LIMIT) return UNREACHABLE
          const body = yield* readExactly(socket, length)
          const answer = yield* Schema.decodeUnknownEffect(RelayAnswer)(yield* Effect.try(() => relayMessage(body)))
          if (answer.type === 'refused') return { kind: 'refused', reason: relayRefusal(answer.reason) } as const
          const welcomed: Open = { socket, welcome: answer, scope: linkScope, where: nodeKey(node) }
          return { kind: 'open', open: welcomed } as const
        }).pipe(
          Effect.timeoutOrElse({ duration: LINK_DEADLINE, orElse: () => Effect.succeed(UNREACHABLE) }),
          // A peer that breaks the protocol is as good as out of reach; what it sent is never shown.
          Effect.catch(() => Effect.succeed(UNREACHABLE)),
        )
        if (opened.kind !== 'open') yield* Scope.close(linkScope, Exit.void)
        return opened
      })

    /** Serves one welcomed link until it ends, and says how. */
    const serve = (opened: Open, region: string) =>
      Effect.gen(function* () {
        const { socket, welcome } = opened
        const name = relayHomeName(options.homeId, region, options.domain)
        const ended = yield* Deferred.make<Ending>()
        const end = (ending: Ending) => {
          Deferred.doneUnsafe(ended, Effect.succeed(ending))
        }
        let drained = false
        let controlOpen = false
        const server = createHttp2({
          settings: { enablePush: false, maxConcurrentStreams: 256, initialWindowSize: STREAM_WINDOW, maxHeaderListSize: 16 * 1024 },
          maxHeaderListPairs: 64,
          maxOutstandingPings: 4,
          maxSessionMemory: 32,
        })
        // The server is never bound: it is how Node serves HTTP/2 on a socket the home opened, and it makes one session.
        const session = yield* Effect.acquireRelease(
          Effect.sync(() => {
            let made: ServerHttp2Session | undefined
            server.once('session', (one: ServerHttp2Session) => {
              made = one
            })
            try {
              server.emit('connection', socket)
              made?.setLocalWindowSize(CONNECTION_WINDOW)
            } catch {
              made?.destroy()
            }
            return made
          }),
          (made) => Effect.sync(() => made?.destroy()),
        ).pipe(Scope.provide(opened.scope))
        if (session === undefined || session.destroyed) {
          yield* Scope.close(opened.scope, Exit.void)
          return { ending: LOST, upFor: 0, node: welcome.node, where: opened.where }
        }
        session.on('error', () => end(LOST))
        session.once('close', () => end(LOST))
        // The relay will open no more streams here, and the ones open may finish. Why is said on the control stream,
        // but HTTP/2 sends GOAWAY ahead of data written before it, so the reason may come just after.
        const goneAway = yield* Deferred.make<void>()
        session.once('goaway', () => {
          Deferred.doneUnsafe(goneAway, Effect.void)
        })

        const onControl = (message: { readonly type: string }) => {
          switch (message.type) {
            case 'expiring': {
              const { notAfter } = Schema.decodeUnknownSync(RelayExpiring)(message)
              told({ type: 'expiring', notAfter })
              return told({ type: 'needs-pass', why: 'expiring' })
            }
            case 'draining':
              Schema.decodeUnknownSync(RelayDraining)(message)
              drained = true
              return end({ kind: 'draining' })
            case 'displaced': {
              const { at } = Schema.decodeUnknownSync(RelayDisplaced)(message)
              // Displaced by the link the home made itself on leaving a draining node: that is no copied key.
              if (drained) return
              return end({ kind: 'displaced', ...(at === undefined ? {} : { at }) })
            }
            case 'refused': {
              const { reason } = Schema.decodeUnknownSync(RelayRefused)(message)
              end({ kind: 'refused', reason: relayRefusal(reason) })
              return session.destroy()
            }
          }
        }
        const serveControl = (stream: ServerHttp2Stream) => {
          const read = relayFrameReader()
          stream.respond({ ':status': 200 })
          stream.on('data', (chunk: Buffer) => {
            try {
              for (const message of read(chunk)) onControl(message)
            } catch {
              // Too long, not JSON, or a message the home knows written wrong: the relay broke the protocol.
              end(LOST)
              session.destroy()
            }
          })
          stream.once('close', () => end(LOST))
          control = (frame) => {
            if (!stream.writable || stream.writableLength + frame.length > CONTROL_BACKLOG) return session.destroy()
            stream.write(frame)
          }
        }
        const turnAway = (stream: ServerHttp2Stream, status: number) => stream.respond({ ':status': status }, { endStream: true })
        const onStream = (stream: ServerHttp2Stream, headers: IncomingHttpHeaders) => {
          const authority = headers[':authority']?.toLowerCase()
          if (!controlOpen) {
            // The relay's first stream is its control stream, or this is no relay.
            if (headers[':method'] !== 'CONNECT' || authority !== CONTROL_AUTHORITY) {
              end(LOST)
              return session.destroy()
            }
            controlOpen = true
            return serveControl(stream)
          }
          if (headers[':method'] !== 'CONNECT' || authority === CONTROL_AUTHORITY) return stream.close(http2.NGHTTP2_PROTOCOL_ERROR)
          if (authority !== `${name}:443`) return turnAway(stream, 404)
          const client = clientOf(headers)
          if (client === undefined) return turnAway(stream, 400)
          const answer = options.door(client)
          if (answer.status !== 200) return turnAway(stream, answer.status)
          // Taken even if it closed just now: the door counts what it let in until that closes.
          try {
            stream.respond({ ':status': 200 })
          } finally {
            answer.take(stream)
          }
        }
        session.on('stream', (stream: ServerHttp2Stream, headers: IncomingHttpHeaders) => {
          stream.on('error', () => stream.destroy())
          // Nothing the relay sends, and nothing the door does with it, may throw out of Node's own callback.
          try {
            onStream(stream, headers)
          } catch {
            stream.destroy()
          }
        })

        // Each side pings; two intervals without an answer is a dead link.
        const interval = welcome.pingSeconds * 1000
        let answered = clock.currentTimeMillisUnsafe()
        yield* Effect.forkIn(
          Effect.gen(function* () {
            for (;;) {
              yield* Effect.sleep(interval)
              if ((yield* Clock.currentTimeMillis) - answered >= 2 * interval) return session.destroy()
              yield* Effect.sync(() => {
                try {
                  session.ping((error) => {
                    if (error == null) answered = clock.currentTimeMillisUnsafe()
                  })
                } catch {
                  session.destroy()
                }
              })
            }
          }),
          opened.scope,
        )

        // The relay opens its control stream first, and at once: a link without one can't be told anything, or renewed.
        yield* Effect.forkIn(
          Effect.sleep(LINK_DEADLINE).pipe(
            Effect.andThen(
              Effect.sync(() => {
                if (controlOpen) return
                end(LOST)
                session.destroy()
              }),
            ),
          ),
          opened.scope,
        )

        const linkedAt = yield* Clock.currentTimeMillis
        told({ type: 'linked', region, node: welcome.node, link: welcome.link })
        const ending = yield* Effect.raceFirst(
          Deferred.await(ended),
          // A GOAWAY whose reason doesn't follow soon is a link going away for none the home knows.
          Deferred.await(goneAway).pipe(
            Effect.andThen(
              Deferred.await(ended).pipe(
                Effect.timeoutOrElse({ duration: GOAWAY_REASON, orElse: () => Effect.succeed<Ending>({ kind: 'lost', retire: true }) }),
              ),
            ),
          ),
        )
        control = undefined
        const upFor = (yield* Clock.currentTimeMillis) - linkedAt
        if ((ending.kind === 'draining' || (ending.kind === 'lost' && ending.retire)) && retiring < RETIRING_LINKS_MOST) {
          retiring += 1
          // Kept for the phones on it until the node closes them, as it does after 60 s, or the home does after 90.
          yield* Effect.forkIn(
            Effect.raceFirst(
              Effect.callback<void>((resume) => {
                // Not `closed`: Node marks a session closed as it begins closing on the relay's GOAWAY, streams and all still open.
                if (session.destroyed) return resume(Effect.void)
                session.once('close', () => resume(Effect.void))
              }),
              Effect.sleep(RETIRING_MOST),
            ).pipe(
              Effect.ensuring(
                Effect.suspend(() => {
                  retiring -= 1
                  return Scope.close(opened.scope, Exit.void)
                }),
              ),
            ),
            scope,
          )
        } else yield* Scope.close(opened.scope, Exit.void)
        return { ending, upFor, node: welcome.node, where: opened.where }
      })

    /** Each region in the pass's order, until one links or turns the home away. */
    const once = (pass: Held) =>
      Effect.gen(function* () {
        for (const region of pass.pass.regions) {
          const opened = yield* open(region, pass)
          if (opened.kind === 'unreachable') continue
          if (opened.kind === 'refused') return opened
          const served = yield* serve(opened.open, region)
          return { kind: 'served', region, ...served } as const
        }
        return UNREACHABLE
      }).pipe(
        // Whatever goes wrong in one attempt, the home tries again: nothing but its scope ends the link.
        Effect.catchCause((cause) => (Cause.hasInterrupts(cause) ? Effect.failCause(cause) : Effect.succeed(UNREACHABLE))),
      )

    const maintain = Effect.gen(function* () {
      let attempt = 0
      const backoff = Effect.gen(function* () {
        const wait = relayBackoff(attempt, yield* Random.next)
        attempt += 1
        yield* Effect.sleep(wait)
      })
      for (;;) {
        const pass = yield* usable
        const outcome = yield* once(pass)
        if (outcome.kind === 'unreachable') {
          told({ type: 'unreachable' })
          yield* backoff
          continue
        }
        if (outcome.kind === 'refused') {
          told({ type: 'refused', reason: outcome.reason })
          yield* refusedPass(outcome.reason, pass)
          yield* backoff
          continue
        }
        const { ending, node, region } = outcome
        switch (ending.kind) {
          case 'draining': {
            told({ type: 'draining', node })
            const now = yield* Clock.currentTimeMillis
            if (avoided.size < AVOIDED_MOST) avoided.set(outcome.where, now + AVOID_DRAINING)
            // Off to another node at once, the backoff started again; but not for a link drained as soon as it was made.
            if (outcome.upFor >= DRAINED_TOO_SOON) attempt = 0
            else yield* backoff
            break
          }
          case 'displaced':
            told({ type: 'displaced', node, ...(ending.at === undefined ? {} : { at: ending.at }) })
            attempt = 0
            yield* Effect.sleep(DISPLACED_WAIT)
            break
          case 'refused':
            told({ type: 'refused', reason: ending.reason })
            yield* refusedPass(ending.reason, pass)
            yield* backoff
            break
          case 'lost':
            told({ type: 'lost', region, node })
            if (outcome.upFor >= STEADY) attempt = 0
            yield* backoff
        }
      }
    })
    yield* Effect.forkScoped(maintain)
    return { renew, pass: Effect.sync(() => held.pass) }
  })
