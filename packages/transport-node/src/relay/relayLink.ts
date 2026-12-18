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
  relayWorkerName,
  relayLinkName,
  relayRegionHost,
  type RelayPass,
} from '@althar/contracts'
import { Cause, Clock, Deferred, Effect, Exit, Queue, Random, Schema, Scope } from 'effect'

import { transportError, type TransportError } from '../stream/errors'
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
 * A workspace's link to Althar's relay (apps/relay/PROTOCOL.md, section 3): one
 * outbound TLS 1.3 connection, proved with the workspace's relay key and its pass,
 * that then carries HTTP/2 with the roles turned round, the relay opening a
 * stream for each phone it brings. The link answers each with the workspace's
 * door and hands the stream on; it never reads what a phone sends, which is
 * TLS to the home's own key. It keeps itself up: it relinks after a loss with
 * full-jitter backoff, moves off a node that is draining, and stands back for
 * a minute when a newer link for the workspace displaces it.
 */

const CONTROL_AUTHORITY = 'control.althar-link:0'
/** Connecting, TLS, the hello and its answer (PROTOCOL.md, section 8). */
const LINK_DEADLINE = '10 seconds'
const BACKOFF_FIRST = 1_000
const BACKOFF_MOST = 60_000
/** A link up this long has proved itself: the next loss starts the backoff again. */
const STEADY = 60_000
/** How long a workspace stays off a node that said it is draining. */
const AVOID_DRAINING = 5 * 60_000
/** How long a displaced workspace waits before it links again. */
const DISPLACED_WAIT = 60_000
/** A draining node closes what is left after 60 s; past this, the workspace closes it itself. */
const RETIRING_MOST = 90_000
/** How often the workspace asks again for a pass it still needs. */
const ASK_AGAIN = 60 * 60_000
/** How long after a GOAWAY the workspace waits for the control stream to say why. */
const GOAWAY_REASON = '2 seconds'
/** What the workspace queues on the control stream before it gives up on a relay that doesn't read it. */
const CONTROL_BACKLOG = 4 * RELAY_FRAME_LIMIT
const AVOIDED_MOST = 64
/** A link drained sooner than this after its welcome counts as lost: a relay can't keep a workspace relinking without a pause. */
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
  /** Which of the workspace's doors it asked for by name (PROTOCOL.md, section 1): its API (`h-`), or its workers' (`w-`). */
  readonly door: 'api' | 'workers'
}

/**
 * Whether the workspace takes a phone: with where its stream goes, or turned away as
 * over its limits (429), full (503), or with no such door (404: a workspace that takes no workers). A door that lets a stream go calls
 * `cancel`, which aborts it as the protocol says, with RST_STREAM CANCEL.
 */
export type RelayAnswer =
  | { readonly status: 200; readonly take: (stream: Duplex, cancel: () => void) => void }
  | { readonly status: 404 | 429 | 503 }
export type RelayDoor = (client: RelayClient) => RelayAnswer

/** What happens to a link, for the workspace's log and, where it matters, its person. */
export type RelayLinkEvent =
  | { readonly type: 'linked'; readonly region: string; readonly node: string; readonly link: string }
  | { readonly type: 'lost'; readonly region: string; readonly node: string }
  | { readonly type: 'unreachable' }
  | { readonly type: 'refused'; readonly reason: RelayRefusal }
  | { readonly type: 'expiring'; readonly notAfter: string }
  | { readonly type: 'draining'; readonly node: string }
  /** A newer link for this workspace authenticated: another computer holds its relay key. */
  | { readonly type: 'displaced'; readonly node: string; readonly at?: string }
  /**
   * The workspace should get a new pass now (from Althar Cloud, where it renews
   * them): its 12 hours are up, the relay says it is ending, it has ended, or
   * the relay refused it or said it was revoked. Asked again each hour until
   * one comes.
   */
  | { readonly type: 'needs-pass'; readonly why: PassNeed }
  /** No link until a new pass: this one has ended, or the relay refused it or said it was revoked. */
  | { readonly type: 'waiting'; readonly why: Exclude<PassNeed, 'due' | 'expiring'> }
  | { readonly type: 'renewed'; readonly serial: string }

/** Why the workspace needs a new pass. `refused`: the relay took this one as ended or not Althar Cloud's. */
export type PassNeed = 'due' | 'expiring' | 'ended' | 'refused' | 'revoked'

export interface RelayLinkOptions {
  readonly workspaceId: string
  /** The relay's zone: `althar-relay.net`, or a self-hosted relay's. */
  readonly domain: string
  readonly key: RelayKey
  /** The signed pass as it was loaded. It is sent on exactly as given: its signature covers every field. */
  readonly pass: unknown
  /** What the workspace runs, for the relay's logs: `althar-host 0.3.3`. */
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
   * Takes a renewed pass for the same workspace and key: the live link sends it to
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
  | { readonly kind: 'displaced'; readonly at?: string }
  /** Refusing the pass the relay last had. */
  | { readonly kind: 'refused'; readonly reason: RelayRefusal; readonly pass: Held }

/** No node of any region linked; `avoided` where some were only being stayed off after draining. */
const UNREACHABLE = { kind: 'unreachable', avoided: false } as const
const AVOIDED = { kind: 'unreachable', avoided: true } as const

/** How one attempt went: no node linked, a node refused the pass, or a link served until it ended. */
type Outcome =
  | typeof UNREACHABLE
  | typeof AVOIDED
  | { readonly kind: 'refused'; readonly reason: RelayRefusal }
  | {
      readonly kind: 'served'
      readonly region: string
      readonly ending: Ending
      readonly upFor: number
      readonly node: string
      readonly where: string
    }
const LOST: Ending = { kind: 'lost', retire: false }

const passWords = (reason: 'malformed' | 'other_workspace' | 'other_key') =>
  reason === 'malformed'
    ? 'This relay pass can’t be read. Get a new one for this workspace.'
    : reason === 'other_workspace'
      ? 'This relay pass is for another workspace.'
      : 'This relay pass is for another relay key.'

const systemNodes = (host: string) =>
  Effect.tryPromise(() => lookup(host, { all: true, verbatim: true })).pipe(
    Effect.map((all) => all.map((one): RelayNodeAddress => ({ address: one.address, port: 443 }))),
  )
const nodeKey = (node: RelayNodeAddress) => `${node.address} ${node.port}`

/** The phone the relay says it brings, if what it says is an address and a node's name. */
const clientOf = (headers: IncomingHttpHeaders): Omit<RelayClient, 'door'> | undefined => {
  const address = headers['althar-client']
  const node = headers['althar-relay-node']
  if (typeof address !== 'string' || typeof node !== 'string') return undefined
  // A zone (fe80::1%eth0) is the relay's own business, and no key for a limit.
  if (address.length > 45 || address.includes('%') || isIP(address) === 0 || !/^[A-Za-z0-9._-]{1,64}$/.test(node)) return undefined
  return { address: address.toLowerCase(), node }
}

/** Aborts a stream as the protocol says (§3.5): RST_STREAM CANCEL, where destroying it would say NO_ERROR. */
const cancel = (stream: ServerHttp2Stream) => {
  try {
    stream.close(http2.NGHTTP2_CANCEL)
  } catch {
    stream.destroy()
  }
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
    const expected = { home: options.workspaceId, key: options.key.publicKey }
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
    /** A renewal that hasn't started yet: the workspace goes on with the pass it holds until it does. */
    let next: Held | undefined
    /** A pass the relay refused, by serial, and why: never linked with again. */
    let refused: { readonly serial: string; readonly why: 'refused' | 'revoked' } | undefined
    /** Gives the live link's relay a pass on its control stream, while there is one. */
    let control: ((pass: Held) => void) | undefined
    /** The serial of the last pass the relay said was ending: said once a pass, whatever it repeats. */
    let expiringTold: string | undefined
    /** Nodes that said they are draining, by address and port, until when. */
    const avoided = new Map<string, number>()
    /** Drained links still open for their phones. */
    let retiring = 0

    const renew = (raw: unknown) =>
      Effect.gen(function* () {
        const read = readRelayPass(raw, expected)
        if (!read.ok) return yield* transportError('InvalidConnection', passWords(read.reason))
        const now = yield* Clock.currentTimeMillis
        if (read.notAfter <= now) return yield* transportError('InvalidConnection', 'This relay pass has ended.')
        if (read.signed.pass.serial === held.pass.serial || read.signed.pass.serial === next?.pass.serial) return
        // One not started yet waits as the next; the workspace links with the newest pass that holds now.
        const starts = read.notBefore > now
        const replaces = starts ? next : held
        if (replaces !== undefined && read.notAfter < replaces.notAfter)
          return yield* transportError('InvalidConnection', 'This relay pass ends before the one the workspace holds.')
        yield* Effect.try({
          try: () => relayFrame({ type: 'pass', pass: raw }),
          catch: () => transportError('InvalidConnection', 'This relay pass is too long to send.'),
        })
        const renewal: Held = { raw, pass: read.signed.pass, issuedAt: read.issuedAt, notBefore: read.notBefore, notAfter: read.notAfter }
        if (starts) next = renewal
        else {
          held = renewal
          if (next !== undefined && next.notAfter <= renewal.notAfter) next = undefined
          control?.(held)
        }
        yield* change
      })
    /** The next pass, once it has started: the relay is given it, and the workspace links with it from now on. */
    const promote = Effect.gen(function* () {
      const now = yield* Clock.currentTimeMillis
      if (next === undefined || now < next.notBefore) return
      held = next
      next = undefined
      control?.(held)
      yield* change
    })

    /** Why the pass held now won't link, if it won't: ended by the workspace's clock, or refused by the relay. */
    const unusable = (now: number) => (refused?.serial === held.pass.serial ? refused.why : now >= held.notAfter ? 'ended' : undefined)
    /** A pass the relay will take: waits out one that has ended or was refused until a new one comes, and one that hasn't started. */
    const usable = Effect.gen(function* () {
      let waiting = false
      for (;;) {
        yield* promote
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
    /** The relay refusing the pass itself, as ended, not Althar Cloud's, or revoked: the workspace links with it no more. */
    const refusedPass = (reason: RelayRefusal, pass: Held) =>
      reason === 'pass' || reason === 'expired' || reason === 'revoked'
        ? Effect.suspend(() => {
            refused = { serial: pass.pass.serial, why: reason === 'revoked' ? 'revoked' : 'refused' }
            return change
          })
        : Effect.void
    // Asks for a new pass once the one held is 12 hours old or won't link, and each hour after, until one comes; and
    // moves to the next one as it starts.
    yield* Effect.forkScoped(
      Effect.forever(
        Effect.gen(function* () {
          yield* promote
          const now = yield* Clock.currentTimeMillis
          const waitingFor = changed
          const newest = next ?? held
          const due = newest.issuedAt + RELAY_PASS_RENEWAL
          // A renewal in hand is all the workspace needs until it starts.
          const why = next !== undefined ? undefined : (unusable(now) ?? (now >= due ? 'due' : undefined))
          if (why !== undefined) told({ type: 'needs-pass', why })
          const wake = why === undefined ? Math.min(due, newest.notAfter, next?.notBefore ?? newest.notAfter) - now : ASK_AGAIN
          yield* Effect.raceFirst(Deferred.await(waitingFor), Effect.sleep(Math.max(wake, 0)))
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
    const open = (region: string, pass: Held, anyNode: boolean) =>
      Effect.gen(function* () {
        const linkScope = yield* Scope.fork(scope, 'sequential')
        const opened = yield* Effect.gen(function* () {
          const now = yield* Clock.currentTimeMillis
          for (const [node, until] of avoided) if (until <= now) avoided.delete(node)
          const found = (yield* nodes(relayRegionHost(region, options.domain))).filter(
            (node) => isIP(node.address) !== 0 && Number.isSafeInteger(node.port) && node.port > 0 && node.port < 65_536,
          )
          const fresh = found.filter((node) => !avoided.has(nodeKey(node)))
          // Where every node is one the workspace is staying off, as a self-hosted relay's only node after it drained, they
          // are tried anyway once a backoff has passed, rather than waiting out the five minutes.
          const choices = fresh.length > 0 ? fresh : anyNode ? found : []
          if (choices.length === 0) return found.length > 0 ? AVOIDED : UNREACHABLE
          // Any of the region's nodes: the relay routes a phone to whichever holds the link.
          const node = choices[Math.floor((yield* Random.next) * choices.length)]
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
    const serve = (opened: Open, region: string, carried: Held) =>
      Effect.gen(function* () {
        const { socket, welcome } = opened
        const name = relayHomeName(options.workspaceId, region, options.domain)
        const workerName = relayWorkerName(options.workspaceId, region, options.domain)
        /** The pass this link's relay holds: the hello's, then each it is given. */
        let relayHas = carried
        const ended = yield* Deferred.make<Ending>()
        const end = (ending: Ending) => {
          Deferred.doneUnsafe(ended, Effect.succeed(ending))
        }
        let controlOpen = false
        const server = createHttp2({
          settings: { enablePush: false, maxConcurrentStreams: 256, initialWindowSize: STREAM_WINDOW, maxHeaderListSize: 16 * 1024 },
          maxHeaderListPairs: 64,
          maxOutstandingPings: 4,
          maxSessionMemory: 32,
        })
        // The server is never bound: it is how Node serves HTTP/2 on a socket the workspace opened, and it makes one session.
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
              // Acted on once a pass: a relay repeating it can't flood the log or the search for a renewal.
              if (expiringTold === relayHas.pass.serial) return
              expiringTold = relayHas.pass.serial
              told({ type: 'expiring', notAfter })
              return told({ type: 'needs-pass', why: 'expiring' })
            }
            case 'draining':
              Schema.decodeUnknownSync(RelayDraining)(message)
              return end({ kind: 'draining' })
            case 'displaced': {
              // A link's first ending stands: displaced after draining is the workspace's own new link elsewhere, no copied key.
              const { at } = Schema.decodeUnknownSync(RelayDisplaced)(message)
              return end({ kind: 'displaced', ...(at === undefined ? {} : { at }) })
            }
            case 'refused': {
              const { reason } = Schema.decodeUnknownSync(RelayRefused)(message)
              end({ kind: 'refused', reason: relayRefusal(reason), pass: relayHas })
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
              // Too long, not JSON, or a message the workspace knows written wrong: the relay broke the protocol.
              end(LOST)
              session.destroy()
            }
          })
          stream.once('close', () => end(LOST))
          const give = (pass: Held) => {
            let frame: Buffer
            try {
              frame = relayFrame({ type: 'pass', pass: pass.raw })
            } catch {
              return
            }
            if (!stream.writable || stream.writableLength + frame.length > CONTROL_BACKLOG) return session.destroy()
            stream.write(frame)
            relayHas = pass
            told({ type: 'renewed', serial: pass.pass.serial })
          }
          control = give
          // A renewal that came while this link was being made: the hello carried the pass before it.
          if (held.pass.serial !== relayHas.pass.serial && clock.currentTimeMillisUnsafe() < held.notAfter) give(held)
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
          const door = authority === `${name}:443` ? 'api' : authority === `${workerName}:443` ? 'workers' : null
          if (door === null) return turnAway(stream, 404)
          const client = clientOf(headers)
          if (client === undefined) return turnAway(stream, 400)
          const answer = options.door({ ...client, door })
          if (answer.status !== 200) return turnAway(stream, answer.status)
          // Taken even if it closed just now: the door counts what it let in until that closes.
          try {
            stream.respond({ ':status': 200 })
          } finally {
            answer.take(stream, () => cancel(stream))
          }
        }
        session.on('stream', (stream: ServerHttp2Stream, headers: IncomingHttpHeaders) => {
          stream.on('error', () => stream.destroy())
          // Nothing the relay sends, and nothing the door does with it, may throw out of Node's own callback.
          try {
            onStream(stream, headers)
          } catch {
            cancel(stream)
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
          // A GOAWAY whose reason doesn't follow soon is a link going away for none the workspace knows.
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
          // Kept for the phones on it until the node closes them, as it does after 60 s, or the workspace does after 90.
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

    /** Each region in the pass's order, until one links or turns the workspace away. */
    const once = (pass: Held, anyNode: boolean) =>
      Effect.gen(function* () {
        let avoidedOnly = false
        for (const region of pass.pass.regions) {
          const opened = yield* open(region, pass, anyNode)
          if (opened.kind === 'unreachable') {
            avoidedOnly ||= opened.avoided
            continue
          }
          if (opened.kind === 'refused') return opened
          const served = yield* serve(opened.open, region, pass)
          return { kind: 'served', region, ...served } as const
        }
        return avoidedOnly ? AVOIDED : UNREACHABLE
      }).pipe(
        // Whatever goes wrong in one attempt, the workspace tries again: nothing but its scope ends the link.
        Effect.catchCause((cause) => (Cause.hasInterrupts(cause) ? Effect.failCause(cause) : Effect.succeed(UNREACHABLE))),
      )

    const maintain = Effect.gen(function* () {
      let attempt = 0
      const backoff = Effect.gen(function* () {
        const wait = relayBackoff(attempt, yield* Random.next)
        attempt += 1
        yield* Effect.sleep(wait)
      })
      let anyNode = false
      for (;;) {
        const pass = yield* usable
        const outcome: Outcome = yield* once(pass, anyNode)
        anyNode = outcome.kind === 'unreachable' && outcome.avoided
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
            yield* refusedPass(ending.reason, ending.pass)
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
