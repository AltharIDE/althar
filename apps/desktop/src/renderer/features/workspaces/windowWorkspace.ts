import { socketCanCall } from '@althar/contracts'
import { words } from '@althar/words'

import { canCall } from '../../data/client'
import { useServices } from '../../data/Services'
import { device } from '../../shared/words/device'
import { useWorkspaceState } from './useWorkspaces'

/*
 * The workspace this window is on, as the screens that read its computer name it:
 * This Mac in this computer's own window, or a workspace of its own by its name
 * (studio), whose load, agents and workers are that workspace's. What a window on
 * it may do differs too: adding, changing and removing workers is for the
 * workspace's own operator (a window over SSH or through WSL, which reaches it as its operator)
 * or this computer's own window, as pairing a device is; a window on a device
 * paired over the network may not, and isn't offered either.
 */

export interface WindowWorkspaceName {
  /** As the person knows it: This Mac, or studio. */
  readonly name: string
  /** A workspace of its own, set up there with althar-host, rather than the workspace in this app. */
  readonly standalone: boolean
  /** Whether this window may add the workspace's workers, pick their projects and take them out: one on a paired device may not. */
  readonly canManageWorkers: boolean
  /** It may not because the workspace runs an older Althar, which lets no window over SSH manage its workers. */
  readonly olderWorkspace: boolean
  /** Whether this window may pair phones with the workspace and take them off, as its workspace says: one on a paired device may not. */
  readonly canPair: boolean
}

export const useWindowWorkspace = (): WindowWorkspaceName => {
  const { client, host } = useServices()
  const here = useWorkspaceState(host.workspaces)
  // Over SSH or through WSL, as its operator, where the workspace lets a socket manage workers: an older one doesn't, and its window says so.
  const connection = client.connection
  const operator = here?.current.kind === 'ssh' || here?.current.kind === 'wsl'
  const canManageWorkers =
    connection?.identity.role !== 'socket' || (operator && (connection.calls?.includes('RemoveWorker') ?? socketCanCall('RemoveWorker')))
  const olderWorkspace = connection?.identity.role === 'socket' && operator && !canManageWorkers
  const canPair = canCall(client, 'GetPhoneAccess')
  const may = { canManageWorkers, olderWorkspace, canPair }
  if (here !== null && here.current.kind !== 'local') return { name: here.current.workspace.name, standalone: true, ...may }
  if (client.connection === undefined) return { name: device.This, standalone: false, ...may }
  // On another workspace before main says which: never This Mac.
  return { name: text.thisWorkspace, standalone: true, ...may }
}

const text = words.app.connections.windowWorkspace
