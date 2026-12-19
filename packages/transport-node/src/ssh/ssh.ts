import { WorkspaceId, ClientDeviceId } from '@althar/contracts'
import { Effect, Schema } from 'effect'

import { AUTH_FRAME_LIMIT } from '../stream/authentication'
import { receiveBridgeIdentity } from './bridgeProtocol'
import { TransportError, transportError } from '../stream/errors'
import { startSsh, stopSsh, type SshProcess, type SshRuntime } from './sshProcess'
import { streamPort } from '../stream/streamPort'
import type { SshConnectionOptions, SshTarget } from './sshArguments'

/** `althar-host status --json`, as a host of any release prints it: its workspace's id under the key it had before, `homeId`. */
const RemoteStatus = Schema.Struct({
  state: Schema.Literal('ready'),
  workspaceId: WorkspaceId,
  hostDeviceId: ClientDeviceId,
  apiVersion: Schema.Int,
  version: Schema.String.check(Schema.isMaxLength(128)),
}).pipe(Schema.encodeKeys({ workspaceId: 'homeId' }))

/**
 * What a workspace's `althar-host status --json` says, read from the child that runs it, however it is reached (over SSH,
 * or into a WSL distro): bounded, and never its words in an error.
 */
export const statusOf = (resource: SshProcess, said: string) =>
  Effect.gen(function* () {
    resource.child.stdin.end()
    const bytes = yield* Effect.tryPromise({
      try: async () => {
        let size = 0
        const chunks: Buffer[] = []
        for await (const chunk of resource.child.stdout) {
          if (!Buffer.isBuffer(chunk)) throw new Error('Invalid output')
          size += chunk.length
          if (size > 16_384) throw new Error('Oversized output')
          chunks.push(chunk)
        }
        await resource.closed
        if (resource.child.exitCode !== 0) throw resource.failure()
        return Buffer.concat(chunks, size)
      },
      catch: (error) => (error instanceof TransportError ? error : resource.failure()),
    })
    const value = yield* Effect.try({
      try: () => JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)),
      catch: () => transportError('HostUnavailable', said),
    })
    return yield* Schema.decodeUnknownEffect(RemoteStatus)(value).pipe(Effect.mapError(() => transportError('HostUnavailable', said)))
  })

/** The stdio bridge on a child that runs `connect-stdio`: its port, once the workspace said who it is. */
export const bridgeOf = (resource: SshProcess, workspaceId: string) =>
  Effect.gen(function* () {
    const port = streamPort({ readable: resource.child.stdout, writable: resource.child.stdin, maximum: AUTH_FRAME_LIMIT })
    yield* Effect.addFinalizer(() => Effect.sync(() => port.close()))
    const identity = yield* receiveBridgeIdentity(port, workspaceId).pipe(
      Effect.catch((error) =>
        error instanceof TransportError ? Effect.fail(error) : Effect.flatMap(stopSsh(resource), () => Effect.fail(resource.failure())),
      ),
    )
    return { port, identity }
  })

/** Read-only discovery never opens a database on the client or establishes a trusted/paired device. */
export const inspectSshHost = (target: SshTarget, runtime: SshRuntime = {}) =>
  Effect.scoped(
    Effect.flatMap(startSsh(target, undefined, runtime), (resource) =>
      statusOf(resource, 'The remote host did not return valid status information.'),
    ),
  ).pipe(
    Effect.timeoutOrElse({
      duration: '30 seconds',
      orElse: () => Effect.fail(transportError('HostUnavailable', 'The SSH host did not answer its status check.')),
    }),
  )

/** The caller must select a known workspace before commands can cross this SSH connection. */
export const openSshConnection = (target: SshConnectionOptions, runtime: SshRuntime = {}) =>
  Effect.flatMap(startSsh(target, target.workspaceId, runtime), (resource) => bridgeOf(resource, target.workspaceId))
