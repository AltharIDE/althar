import { createServer } from 'node:https'
import { randomBytes, X509Certificate } from 'node:crypto'
import { type IncomingMessage, type ServerResponse, STATUS_CODES } from 'node:http'
import type { Duplex } from 'node:stream'

import {
  API_VERSION,
  type ApiError,
  ClientChallenge,
  ClientDeviceId,
  type ClientIdentity,
  ClientSignature,
  WorkspaceId,
  NetworkWorkspaceInfo,
  PairingRegistration,
  PairingResult,
  codedError,
} from '@althar/contracts'
import { httpsOrigin, tlsPublicKeyPin, untilPortCloses, webSocketServer, webSocketPort, webSocketHeartbeat } from '@althar/transport-node'
import { Clock, Effect, Layer, Schema, type Scope } from 'effect'

import { connection } from '../api'
import { ClientIdentities } from './identities'
import { DevicePairings } from './devicePairings'
import { Instance } from '../../store/instance/instance'
import { networkPermissionApprovals } from './networkPermissionApprovals'
import { permissionApprovalPage } from './permissionApprovalPage'
import type { ApprovalCredentials } from './permissionApprovals'

const MAX_CONNECTIONS = 32
/** What the listener's TLS asks besides its certificate, as it opens and as its certificate is renewed. */
const SERVED = { minVersion: 'TLSv1.2' } as const
export const MAX_BODY = 16 * 1024
/** Asked before a device and the workspace agree on a version: its id keeps the key `homeId` a device of another release sends. */
const ChallengeRequest = Schema.Struct({ workspaceId: WorkspaceId, deviceId: ClientDeviceId }).pipe(
  Schema.encodeKeys({ workspaceId: 'homeId' }),
)
const Proof = Schema.Struct({ challenge: ClientChallenge, signature: ClientSignature })
export const rejected = () => codedError({ _tag: 'ConnectionRefused', why: 'refused' })
export type Services = Layer.Services<ReturnType<typeof connection>> | DevicePairings

/** The workspace's TLS certificate and its key, PEM: what its listener and its relayed door serve. */
export interface HomeCertificate {
  readonly certificate: Buffer
  readonly key: Buffer
  /** The certificate of the workspace's own authority that signed it, PEM, where one did: pairing codes carry it as clients' root. */
  readonly authority?: Buffer
}

/** The workspace's listener, open: its port, and the certificate it serves made again, from the same key, before it ends. */
export interface NetworkListener {
  readonly port: number
  /**
   * Serves this certificate to every connection from now on, those open keeping theirs, and pairing codes carry it.
   * Its key is the one the listener was opened with, so every paired client's pin still holds.
   */
  readonly useCertificate: (renewed: HomeCertificate) => Effect.Effect<void, ApiError>
}

export interface NetworkApiOptions {
  readonly origin: string
  readonly address: string
  readonly port: number
  readonly certificate: Buffer
  readonly key: Buffer
  readonly authority?: Buffer
  readonly version: string
  readonly approvalCredentials?: ApprovalCredentials
}

/**
 * How a pairing code has clients trust what the workspace serves: its key's pin, the certificate, and the authority that
 * signed it, where one did. An authority that didn't sign it is refused, never carried: a client would turn the code away.
 */
const trustOf = (served: HomeCertificate) => {
  const certificate = new X509Certificate(served.certificate)
  const authority = served.authority === undefined ? undefined : new X509Certificate(served.authority)
  if (authority !== undefined && !(certificate.checkIssued(authority) && certificate.verify(authority.publicKey)))
    throw new Error('The authority given did not sign the certificate')
  return {
    tlsKeyPin: tlsPublicKeyPin(served.certificate),
    tlsCertificate: certificate.raw.toString('base64url'),
    ...(authority === undefined ? {} : { tlsAuthority: authority.raw.toString('base64url') }),
  }
}

const body = (request: IncomingMessage) =>
  Effect.tryPromise({
    try: (signal) =>
      new Promise<unknown>((resolve, reject) => {
        const chunks: Buffer[] = []
        let bytes = 0
        const abort = () => {
          request.destroy()
          reject(new Error('Cancelled request'))
        }
        signal.addEventListener('abort', abort, { once: true })
        const remove = () => signal.removeEventListener('abort', abort)
        request.once('close', remove)
        request.once('error', reject)
        request.once('aborted', () => reject(new Error('Interrupted request')))
        request.on('data', (chunk: Buffer) => {
          bytes += chunk.length
          if (bytes > MAX_BODY) {
            request.destroy()
            reject(new Error('Oversized request'))
            return
          }
          chunks.push(chunk)
        })
        request.once('end', () => {
          remove()
          try {
            resolve(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.concat(chunks, bytes))))
          } catch {
            reject(new Error('Malformed request'))
          }
        })
      }),
    catch: rejected,
  })

export const reply = (response: ServerResponse, status: number, value: unknown) => {
  if (response.destroyed || response.writableEnded) return
  response.writeHead(status, { 'content-type': 'application/json', 'cache-control': 'no-store', 'x-content-type-options': 'nosniff' })
  response.end(JSON.stringify(value))
}

/**
 * A way in to the workspace: its own network's listener, or the relay. Both run
 * the same authentication, challenge and upgrade to the API; a door says who
 * may knock at it, whom its limits count against, and what else is behind it.
 */
export interface Door {
  /** Whether a request is for this door: its Host, and its Origin where a browser sent one. */
  readonly addressed: (request: IncomingMessage) => boolean
  /** Who a request's limits count against. */
  readonly client: (request: IncomingMessage) => string
  /**
   * Serves an admitted request: the challenge, which every door serves the
   * same, and whatever else is behind this one. Failing is refusing.
   */
  readonly routes: (
    request: IncomingMessage,
    response: ServerResponse,
    shared: Shared,
  ) => Effect.Effect<void, unknown, Services | Scope.Scope>
  /** Told when a connection becomes the API's, so a door that limits how long one may take knows it is through. */
  readonly upgraded?: (socket: Duplex) => void
  /** Requests it serves at once, before it turns more away: 16. */
  readonly inFlight?: number
  /** What an upgrade to anything but the API answers: 403 on the workspace's own network, as it always has. */
  readonly elsewhere?: 403 | 404
}

/** What every door does the same for the request in hand. */
export interface Shared {
  /** Answers `POST /v1/connections/challenge`. */
  readonly challenge: Effect.Effect<void, unknown>
  /** The paired device the request's proof is from, consuming the proof. */
  readonly authenticate: Effect.Effect<ClientIdentity, unknown>
}

/** A door's handlers, with its own limits: what its server calls for each request and each upgrade. */
export const doorway = (door: Door) =>
  Effect.gen(function* () {
    const identities = yield* ClientIdentities
    const instance = yield* Instance
    const context = yield* Effect.context<Services | Scope.Scope>()
    const scope = yield* Effect.scope
    const active = new Set<ReturnType<typeof webSocketPort>>()
    const buckets = new Map<string, { until: number; count: number }>()
    const inFlightMost = door.inFlight ?? 16
    let inFlight = 0
    const admit = (request: IncomingMessage) =>
      Effect.gen(function* () {
        const now = yield* Clock.currentTimeMillis
        for (const [ip, bucket] of buckets) if (bucket.until <= now) buckets.delete(ip)
        const ip = door.client(request)
        let bucket = buckets.get(ip)
        if (bucket === undefined) {
          // The least recently seen is forgotten, so strangers knocking from many addresses can't keep a new one out.
          const oldest = buckets.size >= 256 ? buckets.keys().next() : undefined
          if (oldest !== undefined && oldest.done !== true) buckets.delete(oldest.value)
          bucket = { until: now + 60_000, count: 0 }
        } else buckets.delete(ip)
        buckets.set(ip, bucket)
        bucket.count++
        return bucket.count <= 60
      })
    /** Turns a WebSocket upgrade down with a status rather than a dropped connection, which reads as an unreachable workspace. */
    const refuse = (socket: Duplex, status: 403 | 404 | 429 | 503) => {
      if (socket.destroyed || !socket.writable) return void socket.destroy()
      // Closed once it's written: a few bytes, so that is at once.
      socket.end(`HTTP/1.1 ${status} ${STATUS_CODES[status]}\r\nconnection: close\r\ncontent-length: 0\r\n\r\n`, () => socket.destroy())
    }
    const authenticate = (request: IncomingMessage) =>
      Effect.gen(function* () {
        const authorization = request.headers.authorization ?? ''
        if (authorization.length > 4096 || !authorization.startsWith('Althar-Device ')) return yield* rejected()
        const encoded = authorization.slice('Althar-Device '.length)
        if (!/^[A-Za-z0-9_-]+$/.test(encoded)) return yield* rejected()
        const proof = yield* Schema.decodeUnknownEffect(Proof)(
          JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(Buffer.from(encoded, 'base64url'))),
        )
        const identity = yield* identities.authenticate(proof.challenge, proof.signature)
        if (identity.role !== 'socket') return yield* rejected()
        yield* identities.check(identity)
        return identity
      })
    const challenge = (request: IncomingMessage, response: ServerResponse) =>
      Effect.gen(function* () {
        const input = yield* Schema.decodeUnknownEffect(ChallengeRequest)(yield* body(request))
        if (input.workspaceId !== instance.workspaceId) return yield* rejected()
        reply(response, 200, Schema.encodeSync(ClientChallenge)(yield* identities.challenge(input.deviceId)))
      })
    const run = (effect: Effect.Effect<void, unknown, Services | Scope.Scope>) =>
      Effect.runFork(
        Effect.forkIn(
          effect.pipe(
            Effect.provideContext(context),
            Effect.catchCause(() => Effect.void),
          ),
          scope,
        ),
      )
    const request = (request: IncomingMessage, response: ServerResponse) => {
      if (!door.addressed(request) || inFlight >= inFlightMost) {
        reply(response, 403, { error: 'ConnectionRefused' })
        request.resume()
        return
      }
      inFlight++
      run(
        Effect.gen(function* () {
          if (!(yield* admit(request))) {
            reply(response, 429, { error: 'TryLater' })
            return
          }
          yield* door.routes(request, response, { challenge: challenge(request, response), authenticate: authenticate(request) })
        }).pipe(
          Effect.timeout('10 seconds'),
          Effect.catchCause(() =>
            Effect.sync(() => {
              reply(response, 403, { error: 'ConnectionRefused' })
              request.resume()
            }),
          ),
          Effect.ensuring(
            Effect.sync(() => {
              inFlight--
            }),
          ),
        ),
      )
    }
    const ws = webSocketServer()
    const upgrade = (request: IncomingMessage, socket: Duplex, head: Buffer) => {
      if (!door.addressed(request)) return refuse(socket, 403)
      if (request.url !== '/v1/api' || request.method !== 'GET') return refuse(socket, door.elsewhere ?? 403)
      if (inFlight >= inFlightMost || active.size >= MAX_CONNECTIONS) return refuse(socket, 503)
      inFlight++
      let upgraded = false
      // Said before the socket closes, so a phone can tell a refusal from a lost network.
      let status: 403 | 429 | 503 = 403
      run(
        Effect.gen(function* () {
          if (!(yield* admit(request))) {
            status = 429
            return yield* rejected()
          }
          const identity = yield* authenticate(request)
          if (socket.destroyed) return yield* rejected()
          // Full by now: the phone was let in, so it's told to come back, as at the door.
          if (active.size >= MAX_CONNECTIONS) {
            status = 503
            return yield* rejected()
          }
          ws.handleUpgrade(request, socket, head, (webSocket) => {
            upgraded = true
            request.socket.setTimeout(0)
            door.upgraded?.(socket)
            const port = webSocketPort(webSocket)
            active.add(port)
            webSocket.once('close', () => active.delete(port))
            run(
              Effect.scoped(
                Effect.gen(function* () {
                  yield* webSocketHeartbeat(webSocket)
                  port.post({ type: 'Authenticated', identity, apiVersion: API_VERSION })
                  yield* untilPortCloses(port, Layer.launch(connection(port, { kind: 'socket' }, identity)))
                }),
              ).pipe(
                Effect.ensuring(
                  Effect.sync(() => {
                    active.delete(port)
                    port.close()
                  }),
                ),
              ),
            )
          })
        }).pipe(
          Effect.timeout('10 seconds'),
          Effect.ensuring(
            Effect.sync(() => {
              inFlight--
              if (!upgraded) refuse(socket, status)
            }),
          ),
        ),
      )
    }
    yield* Effect.addFinalizer(() =>
      Effect.sync(() => {
        for (const port of active) port.close()
        ws.close()
      }),
    )
    return { request, upgrade }
  })

/** Opt-in HTTPS ingress. A device proof is consumed before upgrading to a large-frame RPC stream. */
export const listenNetworkApi = (given: NetworkApiOptions): Effect.Effect<NetworkListener, ApiError, Services | Scope.Scope> =>
  Effect.gen(function* () {
    const origin = new URL(httpsOrigin(given.origin))
    const pairings = yield* DevicePairings
    const instance = yield* Instance
    const approvals =
      given.approvalCredentials === undefined ? undefined : yield* networkPermissionApprovals(origin, given.approvalCredentials)
    const sockets = new Set<Duplex>()
    // The workspace's own network serves pairing, the workspace's info and the approval pages besides the challenge.
    const doors = yield* doorway({
      addressed: (request) =>
        request.headers.host?.toLowerCase() === origin.host &&
        (request.headers.origin === undefined || request.headers.origin === origin.origin),
      client: (request) => request.socket.remoteAddress ?? '',
      routes: (request, response, { challenge, authenticate }) =>
        Effect.gen(function* () {
          if (request.method === 'GET' && request.url === '/v1/info') {
            reply(
              response,
              200,
              Schema.encodeSync(NetworkWorkspaceInfo)({
                workspaceId: instance.workspaceId,
                hostDeviceId: instance.deviceId,
                apiVersion: API_VERSION,
                version: given.version,
              }),
            )
            return
          }
          if (
            approvals !== undefined &&
            request.method === 'GET' &&
            (request.url === '/approve-permission' || request.url === '/enroll-approval-key')
          ) {
            const nonce = randomBytes(18).toString('base64')
            response.writeHead(200, {
              'content-type': 'text/html; charset=utf-8',
              'cache-control': 'no-store',
              'content-security-policy': `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'`,
              'referrer-policy': 'no-referrer',
              'permissions-policy': 'publickey-credentials-create=(self), publickey-credentials-get=(self)',
              'x-content-type-options': 'nosniff',
              'x-frame-options': 'DENY',
            })
            response.end(permissionApprovalPage(nonce, request.url === '/enroll-approval-key'))
            return
          }
          if (request.method !== 'POST' || request.headers['content-type']?.split(';')[0] !== 'application/json') return yield* rejected()
          if (approvals !== undefined) {
            if (request.url === '/v1/permission-approvals') {
              const identity = yield* authenticate
              reply(response, 200, yield* approvals.begin(identity, yield* body(request)))
              return
            }
            if (request.url === '/v1/approval-keys') {
              reply(response, 200, yield* approvals.enroll(yield* authenticate))
              request.resume()
              return
            }
            if (request.headers.origin === origin.origin && request.url === '/v1/approval-keys/view') {
              reply(response, 200, yield* approvals.enrollmentOptions(yield* body(request)))
              return
            }
            if (request.headers.origin === origin.origin && request.url === '/v1/approval-keys/export') {
              reply(response, 200, yield* approvals.exportKey(yield* body(request)))
              return
            }
            if (request.url === '/v1/permission-approvals/result') {
              reply(response, 200, yield* approvals.result(yield* body(request)))
              return
            }
            if (request.headers.origin === origin.origin && request.url === '/v1/permission-approvals/view') {
              reply(response, 200, yield* approvals.view(yield* body(request)))
              return
            }
            if (request.headers.origin === origin.origin && request.url === '/v1/permission-approvals/answer') {
              yield* approvals.answer(yield* body(request))
              reply(response, 200, { accepted: true })
              return
            }
          }
          if (request.url === '/v1/connections/challenge') return yield* challenge
          if (request.url === '/v1/pairing/complete') {
            const input = yield* Schema.decodeUnknownEffect(PairingRegistration)(yield* body(request))
            const device = yield* pairings.complete(input)
            reply(response, 200, Schema.encodeSync(PairingResult)({ workspaceId: instance.workspaceId, apiVersion: API_VERSION, device }))
            return
          }
          reply(response, 404, { error: 'NotFound' })
        }),
    })
    const trusted = yield* Effect.try({ try: () => trustOf(given), catch: rejected })
    const server = createServer(
      {
        ...SERVED,
        cert: given.certificate,
        key: given.key,
        handshakeTimeout: 10_000,
        maxHeaderSize: MAX_BODY,
        requestTimeout: 10_000,
        headersTimeout: 10_000,
        keepAliveTimeout: 5_000,
      },
      doors.request,
    )
    server.maxConnections = 64
    server.maxHeadersCount = 32
    server.maxRequestsPerSocket = 100
    server.on('connection', (socket) => {
      sockets.add(socket)
      socket.once('close', () => sockets.delete(socket))
    })
    server.on('tlsClientError', () => undefined)
    server.on('upgrade', doors.upgrade)
    yield* Effect.addFinalizer(() =>
      Effect.promise(
        () =>
          new Promise<void>((resolve) => {
            for (const socket of sockets) socket.destroy()
            server.close(() => resolve())
          }),
      ),
    )
    yield* Effect.tryPromise({
      try: () =>
        new Promise<void>((resolve, reject) => {
          server.once('error', reject)
          server.listen(given.port, given.address, () => {
            server.off('error', reject)
            resolve()
          })
        }),
      catch: rejected,
    })
    server.on('error', () => {
      for (const socket of sockets) socket.destroy()
    })
    const address = server.address()
    if (address === null || typeof address === 'string') return yield* rejected()
    if (given.port === 0 && origin.port === '0') origin.port = String(address.port)
    // Pairing codes made from now carry where phones reach the workspace and how they trust it.
    const reach = (trust: ReturnType<typeof trustOf>) => pairings.reachable({ origin: origin.origin, ...trust })
    const pin = trusted.tlsKeyPin
    yield* reach(trusted)
    yield* Effect.addFinalizer(() => pairings.reachable(null))
    const useCertificate = (renewed: HomeCertificate) =>
      Effect.gen(function* () {
        const trust = trustOf(renewed)
        // Another key would turn every paired client away: only the same key's certificate is served.
        if (trust.tlsKeyPin !== pin) return yield* rejected()
        server.setSecureContext({ ...SERVED, cert: renewed.certificate, key: renewed.key })
        yield* reach(trust)
      }).pipe(Effect.catchDefect(() => rejected()))
    return { port: address.port, useCertificate }
  }).pipe(Effect.mapError(() => rejected()))
