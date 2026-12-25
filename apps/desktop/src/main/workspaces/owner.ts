import { ClientDeviceId, WorkspaceId } from '@althar/contracts'
import { sshClaimArguments } from '@althar/transport-node'
import { Schema } from 'effect'

import type { SshWorkspaceTarget } from '../../workspaces/workspaces'
import type { connectionCredentials } from './credentials'
import type { Ran, RunOptions } from './setup'

/*
 * The person's window made its workspace's owner (docs/decisions/foundations.md, "A paired window is the person on its
 * workspace"). As the window installs a workspace over SSH, and each time it updates one, it offers the workspace a key of
 * its own, made for that workspace: the workspace's `claim-owner` stops its service, enrolls the key while no agent runs,
 * and starts it again, or says the key is its owner's already. The window then signs in through its SSH bridge with that
 * key, as the person. A workspace with another owner, or of a release from before owners, refuses, and the window goes on
 * as the SSH account's socket, as before: the refusal is only logged, and neither the setup nor the update waits on it.
 */

/** What `claim-owner --json` says: the workspace, by its id under its key from before, and the owner's device there. */
const Claimed = Schema.Struct({ homeId: WorkspaceId, deviceId: ClientDeviceId, enrolled: Schema.Boolean })

/** As long as the workspace's service takes to stop and start again, and a little more. */
const LONGEST = 3 * 60_000

/** Its result, its last line of JSON. */
const claimedIn = (stdout: string) => {
  for (const line of stdout.split('\n').reverse()) {
    try {
      return Schema.decodeUnknownSync(Claimed)(JSON.parse(line))
    } catch {
      // Not its result.
    }
  }
  return undefined
}

export const workspaceOwners = ({
  credentials,
  run,
  name,
  log,
}: {
  readonly credentials: Pick<ReturnType<typeof connectionCredentials>, 'ownerKey' | 'ownerTaken'>
  /** Runs the ssh the window's connection runs, by its arguments, so the claim reaches the workspace as the window does. */
  readonly run: (args: ReadonlyArray<string>, options: RunOptions) => Promise<Ran>
  /** This computer's, as the workspace lists its owner's device. */
  readonly name: string
  readonly log: (line: string) => void
}) => ({
  /** Makes this window the workspace's owner where the workspace takes it; whether it is. It never throws. */
  claim: async (target: SshWorkspaceTarget, workspaceId: string, signal: AbortSignal): Promise<boolean> => {
    try {
      const key = await credentials.ownerKey(workspaceId)
      const ran = await run(sshClaimArguments(target, { publicKey: key.publicKey, name }), { signal, timeout: LONGEST })
      const claimed = ran.code === 0 ? claimedIn(ran.stdout) : undefined
      if (claimed === undefined) {
        log(
          `${target.target} didn’t take this window as its workspace’s owner (exit ${ran.code ?? 'timed out'}): ${ran.stderr.trim().slice(-1_000)}`,
        )
        return false
      }
      // The workspace the window reaches must be the one it means: a key is never taken as another's owner.
      if (claimed.homeId !== workspaceId) {
        log(`${target.target} answered as another workspace than ${workspaceId} when this window claimed it.`)
        return false
      }
      await credentials.ownerTaken(workspaceId, key.publicKey, claimed.deviceId)
      if (claimed.enrolled) log(`This window is now the owner of ${workspaceId}, as ${claimed.deviceId}.`)
      return true
    } catch (error) {
      log(`This window couldn’t claim ${workspaceId}: ${error instanceof Error ? error.message : String(error)}`)
      return false
    }
  },
})
