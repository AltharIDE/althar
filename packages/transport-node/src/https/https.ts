import { createHash, timingSafeEqual, X509Certificate } from 'node:crypto'
import type { ClientRequest } from 'node:http'
import { Agent, request } from 'node:https'
import type { Duplex } from 'node:stream'
import type { ConnectionOptions, TLSSocket } from 'node:tls'

import { Clock, Effect, Schema } from 'effect'
import { HomeTlsTrust, TLS_CERTIFICATE_MAX_BYTES } from '@althar/contracts'

import { transportError } from '../stream/errors'

export const httpsOrigin = (given: string): string => {
  try {
    if (
      given.length > 2048 ||
      /\s/u.test(given) ||
      Array.from(given).some((character) => character.charCodeAt(0) < 32 || character.charCodeAt(0) === 127)
    )
      throw new Error('Invalid origin')
    const url = new URL(given)
    if (
      url.protocol !== 'https:' ||
      url.username !== '' ||
      url.password !== '' ||
      url.pathname !== '/' ||
      url.search !== '' ||
      url.hash !== ''
    )
      throw new Error('Invalid origin')
    return url.origin
  } catch {
    throw transportError('InvalidConnection', 'Use an HTTPS home address without a path, credentials or query.')
  }
}

const keyPinOf = (certificate: X509Certificate) =>
  createHash('sha256')
    .update(certificate.publicKey.export({ format: 'der', type: 'spki' }))
    .digest()

export const tlsPublicKeyPin = (certificate: string | Buffer): string => keyPinOf(new X509Certificate(certificate)).toString('hex')

/**
 * The home's key pin, from a pairing code or a saved connection. A code carries
 * the certificate it was made with too, which a client before this one trusted
 * by its bytes; a client now reads it only to check that it is well formed and
 * holds the pinned key, and trusts the home by the pin alone, so a certificate
 * the home made again from the same key, as it does before one ends, still
 * connects.
 */
export const pairedPin = (given: HomeTlsTrust): Buffer => {
  const trust = Schema.decodeUnknownSync(HomeTlsTrust)(given)
  const pin = Buffer.from(trust.tlsKeyPin, 'hex')
  if (trust.tlsCertificate === undefined) return pin
  const bytes = Buffer.from(trust.tlsCertificate, 'base64url')
  if (bytes.length > TLS_CERTIFICATE_MAX_BYTES || bytes.toString('base64url') !== trust.tlsCertificate)
    throw new Error('Invalid home certificate')
  const certificate = new X509Certificate(bytes)
  if (!certificate.raw.equals(bytes) || !timingSafeEqual(keyPinOf(certificate), pin))
    throw new Error('The home certificate does not match its key pin')
  return pin
}

/**
 * Where a client dials when that isn't the origin's own address: its relay
 * region's, for a home reached through Althar's relay. TLS and Host still
 * name the origin, the home's relay name, and the pin still decides.
 */
export interface HomeDial {
  readonly host: string
  readonly port: number
}

/** How long a pinned connection's TLS handshake may take, from its start, before it is let go. */
const HANDSHAKE_TIMEOUT = 10_000

/** Node's agent as a request reaches it, which its types leave out. */
interface AddsRequests {
  addRequest: (request: ClientRequest, options: object) => void
}

type Connect = (options: ConnectionOptions, made?: (error: Error | null, socket?: Duplex) => void) => Duplex | undefined

/** Node's own connection, with its TLS options and the origin's server name, to another address. */
const dialing = (agent: Agent, dial: HomeDial | undefined) => {
  if (dial === undefined) return agent
  const connection = agent.createConnection.bind(agent) as Connect
  ;(agent as { createConnection: Connect }).createConnection = (options, made) =>
    connection({ ...options, host: dial.host, port: dial.port }, made)
  return agent
}

/**
 * A home's certificate is self-signed and no authority vouches for it, so its
 * chain proves nothing; what does is the key. The handshake proves the server
 * holds the key its certificate names, and this hands the request a
 * connection only once that key is the pinned one and the certificate is in
 * its dates: before then no HTTP byte is sent.
 */
const pinning = (agent: Agent, pin: Buffer, now: () => number, deadline: (late: () => void) => void) => {
  // A connection still in its handshake is the agent's to close too, as its request is cancelled or its scope ends:
  // Node's agent holds it only once it is handed over.
  const handshaking = new Set<TLSSocket>()
  const destroy = agent.destroy.bind(agent)
  agent.destroy = () => {
    for (const socket of handshaking) socket.destroy()
    handshaking.clear()
    destroy()
  }
  // The request a connection is made for, as Node makes it while the request is added: cancelling the request lets the
  // connection go too, which Node, handing a request its connection only once the handshake ends, can't close itself.
  let asking: ClientRequest | undefined
  const addRequest = (agent as unknown as AddsRequests).addRequest.bind(agent)
  ;(agent as unknown as AddsRequests).addRequest = (request, options) => {
    asking = request
    try {
      addRequest(request, options)
    } finally {
      asking = undefined
    }
  }
  const connection = agent.createConnection.bind(agent) as Connect
  ;(agent as { createConnection: Connect }).createConnection = (options, made) => {
    const socket = connection({ ...options, rejectUnauthorized: false, checkServerIdentity: () => undefined }) as TLSSocket
    handshaking.add(socket)
    const request = asking
    let settled = false
    const settle = (error: Error | null, handed?: Duplex) => {
      if (settled) return
      settled = true
      handshaking.delete(socket)
      made?.(error, handed)
    }
    // However slowly a peer sends, a handshake past its deadline is let go.
    deadline(() => {
      if (settled) return
      settle(new Error('The home did not finish its secure handshake.'))
      socket.destroy()
    })
    if (request !== undefined) {
      // A request cancelled before it has a connection says so to nothing: Node only marks it, for when one comes.
      const cancel = request.destroy.bind(request)
      request.destroy = (error?: Error) => {
        cancel(error)
        if (!settled) {
          settle(error ?? new Error('The request was cancelled before its secure handshake ended.'))
          socket.destroy()
        }
        return request
      }
    }
    socket.once('error', (error) => settle(error))
    socket.once('close', () => settle(new Error('The connection closed before its secure handshake ended.')))
    socket.once('secureConnect', () => {
      if (pinned(socket, pin, now())) return settle(null, socket)
      settle(new Error('The home certificate does not match this pairing.'))
      socket.destroy()
    })
    return undefined
  }
  return agent
}

/** Whether the connection's certificate holds the pinned key and is in its dates now. */
const pinned = (socket: TLSSocket, pin: Buffer, now: number) => {
  try {
    const leaf = socket.getPeerX509Certificate()
    return leaf !== undefined && Date.parse(leaf.validFrom) <= now && Date.parse(leaf.validTo) > now && timingSafeEqual(keyPinOf(leaf), pin)
  } catch {
    // An unreadable peer certificate cannot authenticate the home.
    return false
  }
}

/** The operator supplies the key pin in the pairing code; without one, the home's certificate is a public authority's. */
export const homeHttpsAgent = (origin: string, trust?: HomeTlsTrust, dial?: HomeDial) =>
  Effect.acquireRelease(
    Effect.gen(function* () {
      yield* Effect.try({ try: () => httpsOrigin(origin), catch: () => transportError('InvalidConnection', 'Use an HTTPS home address.') })
      const options = { keepAlive: false, maxSockets: 4, maxTotalSockets: 4, minVersion: 'TLSv1.2', rejectUnauthorized: true } as const
      if (trust === undefined) return dialing(new Agent(options), dial)
      const clock = yield* Clock.Clock
      const pin = yield* Effect.try({
        try: () => pairedPin(trust),
        catch: () => transportError('InvalidConnection', 'This home certificate or pin is invalid. Pair the home again.'),
      })
      // No session is resumed: a resumed one shows no certificate to check the pin against.
      const agent = new Agent({ ...options, maxCachedSessions: 0 })
      const scope = yield* Effect.scope
      // Each handshake's deadline, on the agent's clock and in its scope: let go with it.
      const deadline = (late: () => void) =>
        void Effect.runFork(
          Effect.forkIn(
            Effect.sleep(HANDSHAKE_TIMEOUT).pipe(Effect.andThen(Effect.sync(late)), Effect.provideService(Clock.Clock, clock)),
            scope,
          ),
        )
      return pinning(dialing(agent, dial), pin, () => clock.currentTimeMillisUnsafe(), deadline)
    }),
    (agent) => Effect.sync(() => agent.destroy()),
  )

/** Small bootstrap messages only. RPC uses the separately bounded persistent stream. Redirects are never followed. */
export const httpsJson = (origin: string, path: string, agent: Agent, body?: unknown, authorization?: string) =>
  Effect.tryPromise({
    try: (signal) =>
      new Promise<unknown>((resolve, reject) => {
        const bytes = body === undefined ? undefined : Buffer.from(JSON.stringify(body))
        if (bytes !== undefined && bytes.length > 16 * 1024) return reject(new Error('Oversized request'))
        const req = request(
          new URL(path, httpsOrigin(origin)),
          {
            agent,
            signal,
            method: body === undefined ? 'GET' : 'POST',
            headers: {
              accept: 'application/json',
              ...(bytes === undefined ? {} : { 'content-type': 'application/json', 'content-length': bytes.length }),
              ...(authorization === undefined ? {} : { authorization }),
            },
          },
          (response) => {
            const chunks: Buffer[] = []
            let total = 0
            response.on('data', (chunk: Buffer) => {
              total += chunk.length
              if (total > 16 * 1024) {
                response.destroy()
                req.destroy()
                reject(new Error('Oversized response'))
                return
              }
              chunks.push(chunk)
            })
            response.once('error', reject)
            response.once('aborted', () => reject(new Error('Interrupted response')))
            response.once('end', () => {
              try {
                if (response.statusCode !== 200 || response.headers['content-type']?.split(';')[0] !== 'application/json')
                  throw new Error('Rejected request')
                resolve(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks, total))))
              } catch {
                reject(new Error('Invalid home response'))
              }
            })
          },
        )
        req.once('error', reject)
        req.end(bytes)
      }),
    catch: () =>
      transportError('HostUnavailable', 'The home did not accept this secure request. Check its address, certificate and pairing code.'),
  }).pipe(
    Effect.timeoutOrElse({
      duration: '10 seconds',
      orElse: () => Effect.fail(transportError('HostUnavailable', 'The home did not answer in time.')),
    }),
  )
