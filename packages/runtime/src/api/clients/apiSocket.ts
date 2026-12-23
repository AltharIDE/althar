import { randomBytes, timingSafeEqual } from 'node:crypto'
import * as fs from 'node:fs/promises'
import { createServer, type Socket } from 'node:net'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { API_VERSION, ApiError, ClientChallenge, ClientSignature, WorkspaceId, clientChallengeMessage, codedError } from '@althar/contracts'
import { cleanUp } from '@althar/provider-adapters'
import { Cause, Effect, Layer, Option, Schema, type Scope } from 'effect'

import { connection } from '../api'
import { ClientIdentities } from './identities'
import { Instance } from '../../store/instance/instance'
import { senderOf } from '../../store/instance/clientContext'

import {
  AUTH_FRAME_LIMIT,
  LocalApiEndpoint,
  MAX_SOCKET_FRAME,
  type SocketPort,
  readFrame as read,
  socketPort,
  untilPortCloses,
} from '@althar/transport-node'
const MAX_CONNECTIONS = 32
const failed = () => codedError({ _tag: 'DeviceRefused', why: 'connection_unauthenticated' }, { reason: 'AuthenticationFailed' })
const unavailable = () => codedError({ _tag: 'ConnectionRefused', why: 'no_socket' }, { reason: 'SocketUnavailable' })
const Hello = Schema.Struct({
  type: Schema.Literal('Hello'),
  protocol: Schema.Literal(1),
  workspaceId: WorkspaceId,
  apiVersion: Schema.Int,
  auth: Schema.Union([
    Schema.Struct({ kind: Schema.Literal('secret'), secret: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)) }),
    Schema.Struct({ kind: Schema.Literal('device'), deviceId: Schema.String }),
  ]),
})
const Proof = Schema.Struct({ type: Schema.Literal('Proof'), challenge: ClientChallenge, signature: ClientSignature })

type ConnectionServices = Layer.Services<ReturnType<typeof connection>>

const accept = (port: SocketPort, secret: string, admin: boolean) =>
  Effect.gen(function* () {
    const identities = yield* ClientIdentities
    const instance = yield* Instance
    const identity = yield* Effect.gen(function* () {
      const hello = yield* Schema.decodeUnknownEffect(Hello)(yield* read(port)).pipe(Effect.mapError(failed))
      if (hello.workspaceId !== instance.workspaceId || hello.apiVersion !== API_VERSION) return yield* failed()
      if (hello.auth.kind === 'secret') {
        if (!timingSafeEqual(Buffer.from(secret, 'hex'), Buffer.from(hello.auth.secret, 'hex'))) return yield* failed()
        return { workspaceId: instance.workspaceId, actorId: instance.personId, deviceId: instance.deviceId, role: 'socket' as const }
      }
      const challenge = yield* identities.challenge(hello.auth.deviceId)
      port.post(Schema.encodeSync(ClientChallenge)(challenge))
      const proof = yield* Schema.decodeUnknownEffect(Proof)(yield* read(port)).pipe(Effect.mapError(failed))
      if (clientChallengeMessage(proof.challenge) !== clientChallengeMessage(challenge)) return yield* failed()
      return yield* identities.authenticate(proof.challenge, proof.signature)
    }).pipe(Effect.timeoutOrElse({ duration: '10 seconds', orElse: () => Effect.fail(failed()) }))
    yield* identities.check(identity)
    port.setFrameLimit(MAX_SOCKET_FRAME)
    port.post({ type: 'Authenticated', identity, apiVersion: API_VERSION })
    yield* untilPortCloses(port, Layer.launch(connection(port, senderOf(identity), identity, { admin })))
  })

/** How a workspace listens on its private socket (`listenLocalApi`). */
export interface LocalApiOptions {
  /** Direct pairing settings active on this host process, for its clients to read in the descriptor. */
  readonly networkFingerprint?: string
  /**
   * Whether the person's own clients on it may make the calls whose rules say `admin`: pairing a device, the phone, the
   * relay and workers. A workspace's service lets them, as its own operator and a window over SSH reach it only so; the
   * desktop's socket doesn't, as anything running as the person reaches it while Althar is open (ADR-048). Yes unless said.
   */
  readonly admin?: boolean
}

/** A fresh private socket per launch; the descriptor is published only after the server is listening. No network interface is opened. */
export const listenLocalApi = (
  profile: string,
  { networkFingerprint, admin = true }: LocalApiOptions = {},
): Effect.Effect<LocalApiEndpoint, ApiError, ConnectionServices | Scope.Scope> =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const context = yield* Effect.context<ConnectionServices>()
    const scope = yield* Effect.scope
    const directory = join(profile, 'api')
    yield* Effect.tryPromise({
      try: async () => {
        await fs.mkdir(directory, { recursive: true, mode: 0o700 })
        const stat = await fs.lstat(directory)
        if (!stat.isDirectory() || stat.isSymbolicLink() || (process.getuid !== undefined && stat.uid !== process.getuid()))
          throw new Error('The API directory is not private')
        await fs.chmod(directory, 0o700)
      },
      catch: unavailable,
    })
    const socketDirectory = yield* Effect.acquireRelease(
      Effect.tryPromise({ try: () => fs.mkdtemp(join(tmpdir(), 'althar-api-')), catch: unavailable }),
      (directory) => cleanUp(directory, "where the API's socket was"),
    )
    const address =
      process.platform === 'win32' ? `\\\\.\\pipe\\althar-${randomBytes(16).toString('hex')}` : join(socketDirectory, 'api.sock')
    const secret = randomBytes(32).toString('hex')
    const sockets = new Set<Socket>()
    const server = createServer((socket) => {
      if (sockets.size >= MAX_CONNECTIONS) return void socket.destroy()
      sockets.add(socket)
      socket.once('close', () => sockets.delete(socket))
      const port = socketPort(socket, AUTH_FRAME_LIMIT)
      const serving = Effect.scoped(accept(port, secret, admin)).pipe(
        Effect.provideContext(context),
        Effect.catchCause((cause) => {
          const error = Cause.findErrorOption(cause)
          return Cause.hasInterruptsOnly(cause) || (Option.isSome(error) && error.value instanceof ApiError)
            ? Effect.void
            : Effect.logWarning('A private API connection failed', cause)
        }),
        Effect.ensuring(Effect.sync(() => port.close())),
      )
      Effect.runFork(Effect.forkIn(serving, scope))
    })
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
          server.listen(address, () => {
            server.off('error', reject)
            resolve()
          })
        }),
      catch: unavailable,
    })
    server.on('error', () => {
      for (const socket of sockets) socket.destroy()
    })
    if (process.platform !== 'win32') yield* Effect.tryPromise({ try: () => fs.chmod(address, 0o600), catch: unavailable })
    const endpoint: LocalApiEndpoint = {
      protocol: 1,
      workspaceId: instance.workspaceId,
      apiVersion: API_VERSION,
      address,
      secret,
      ...(networkFingerprint === undefined ? {} : { networkFingerprint }),
    }
    const descriptor = join(directory, 'endpoint.json')
    const temporary = join(directory, `endpoint-${randomBytes(8).toString('hex')}.tmp`)
    yield* Effect.addFinalizer(() =>
      Effect.promise(async () => {
        // Files alone: the one written aside is usually renamed already.
        await fs.unlink(temporary).catch(() => undefined)
        const current: unknown = JSON.parse(await fs.readFile(descriptor, 'utf8'))
        if (typeof current === 'object' && current !== null && 'address' in current && current.address === address)
          await fs.unlink(descriptor).catch(() => undefined)
      }).pipe(Effect.ignore),
    )
    yield* Effect.tryPromise({
      try: async () => {
        await fs.writeFile(temporary, JSON.stringify(Schema.encodeSync(LocalApiEndpoint)(endpoint)), { flag: 'wx', mode: 0o600 })
        await fs.rename(temporary, descriptor)
      },
      catch: unavailable,
    })
    return endpoint
  }).pipe(Effect.mapError((error) => (error instanceof ApiError ? error : unavailable())))
