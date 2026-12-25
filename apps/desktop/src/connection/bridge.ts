import { emitterPort, type ClientIdentity, type PortLike } from '@althar/contracts'
import { join } from 'node:path'
import {
  openWorkspaceConnection,
  openSshConnection,
  openWslConnection,
  signDeviceMessage,
  type DeviceKey,
  type SshRuntime,
} from '@althar/transport-node'
import { Deferred, Effect } from 'effect'
import { words } from '@althar/words'
import type { TransportError } from '@althar/transport-node'

import type { RemoteWorkspace } from '../workspaces/workspaces'

/** The system's ssh, or, in a build from source given one (ALTHAR_SSH_TOOLS, set only by main there), that folder's. */
export const sshRuntime = (): SshRuntime => {
  const tools = process.env.ALTHAR_SSH_TOOLS
  return tools === undefined || tools === '' ? {} : { executable: join(tools, 'ssh') }
}

/** A WSL distro's failures, by the transport's code: in words of the app's own, naming the distro. */
const IN_WSL: Partial<Record<TransportError['reason'], (distro: string) => string>> = {
  WslDistroMissing: (distro) => words.main.processes.connection.wsl.missing(distro),
  WslNotInstalled: () => words.main.processes.connection.wsl.notInstalled,
  WslWontStart: (distro) => words.main.processes.connection.wsl.wontStart(distro),
  HostUnavailable: (distro) => words.main.processes.connection.wsl.silent(distro),
}

/** Says a transport's failure as the window shows it: a WSL distro's by its code, a server's in the transport's own message. */
export const problemOf = (error: TransportError, distro?: string) => {
  const said = distro === undefined ? undefined : IN_WSL[error.reason]
  return said === undefined || distro === undefined ? error.message : said(distro)
}

/**
 * Runs in a utility process: decoding and copying remote RPC frames never occupies the desktop's main thread. Over SSH,
 * given the window's device and key as its workspace's owner, it signs in through the bridge as the person; where the
 * workspace refuses them (another owner now, its store restored, a release from before owners), as the SSH account's
 * socket, as before (docs/decisions/foundations.md, "A paired window is the person on its workspace").
 */
export const bridgeWorkspace = (
  workspace: RemoteWorkspace,
  front: PortLike,
  ready: (identity: ClientIdentity) => void,
  key?: DeviceKey,
  owner?: { readonly deviceId: string; readonly key: DeviceKey },
) =>
  Effect.scoped(
    Effect.gen(function* () {
      if (workspace.https !== undefined && key === undefined)
        return yield* Effect.fail(new Error('Pair this workspace again to create a connection key.'))
      const connection =
        workspace.wsl !== undefined
          ? yield* openWslConnection({ ...workspace.wsl, workspaceId: workspace.workspaceId })
          : workspace.https === undefined
            ? yield* openSshConnection(
                { ...workspace.ssh, workspaceId: workspace.workspaceId },
                sshRuntime(),
                owner === undefined
                  ? undefined
                  : { deviceId: owner.deviceId, sign: (message) => signDeviceMessage(owner.key.privateKey, message) },
              )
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
