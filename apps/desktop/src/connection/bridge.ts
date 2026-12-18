import { emitterPort, type ClientIdentity, type PortLike } from '@althar/contracts'
import { join } from 'node:path'
import { openWorkspaceConnection, openSshConnection, signDeviceMessage, type DeviceKey, type SshRuntime } from '@althar/transport-node'
import { Deferred, Effect } from 'effect'

import type { RemoteWorkspace } from '../workspaces/workspaces'

/** The system's ssh, or, in a build from source given one (ALTHAR_SSH_TOOLS, set only by main there), that folder's. */
export const sshRuntime = (): SshRuntime => {
  const tools = process.env.ALTHAR_SSH_TOOLS
  return tools === undefined || tools === '' ? {} : { executable: join(tools, 'ssh') }
}

/** Runs in a utility process: decoding and copying remote RPC frames never occupies the desktop's main thread. */
export const bridgeWorkspace = (workspace: RemoteWorkspace, front: PortLike, ready: (identity: ClientIdentity) => void, key?: DeviceKey) =>
  Effect.scoped(
    Effect.gen(function* () {
      if (workspace.https !== undefined && key === undefined)
        return yield* Effect.fail(new Error('Pair this workspace again to create a connection key.'))
      const connection =
        workspace.https === undefined
          ? yield* openSshConnection({ ...workspace.ssh, workspaceId: workspace.workspaceId }, sshRuntime())
          : yield* openWorkspaceConnection(workspace.https, (message) => signDeviceMessage(key?.privateKey ?? '', message))
      const done = yield* Deferred.make<void>()
      const end = () => {
        Deferred.doneUnsafe(done, Effect.void)
      }
      const input = front.listen((message) => connection.port.post(message))
      const output = connection.port.listen((message) => front.post(message))
      const frontClosed = front.closed?.(end)
      const backClosed = connection.port.closed(end)
      yield* Effect.addFinalizer(() =>
        Effect.sync(() => {
          input()
          output()
          frontClosed?.()
          backClosed()
          front.close?.()
        }),
      )
      ready(connection.identity)
      yield* Deferred.await(done)
    }),
  )

export type ConnectionPort = Parameters<typeof emitterPort>[0]
