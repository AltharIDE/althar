import { Effect } from 'effect'

import { transportError } from '../stream/errors'
import { bridgeOf, statusOf } from '../ssh/ssh'
import { startProgram, type SshRuntime } from '../ssh/sshProcess'
import { wslArguments, wslEnvironment, wslProgram, wslText, type WslConnectionOptions, type WslTarget } from './wslArguments'

/*
 * Reaching a workspace in a WSL distro on this PC: wsl.exe runs the distro's althar-host as its user, whose stdio is the
 * bridge, as OpenSSH's is for a server (docs/decisions/desktop-app.md). No key, no host key, no network: WSL itself is
 * the way in, and only this Windows user's wsl.exe reaches their distros.
 */

const notInstalled = () => transportError('WslNotInstalled', 'WSL isn’t installed or turned on on this PC. Install it, then try again.')

/**
 * What wsl.exe's own failure says, by its error's code, which reads the same in every language Windows speaks: the distro
 * gone, WSL not installed or not turned on, or the distro not starting. None of its words reach an error.
 */
export const wslFailure = (output: Buffer | string) => {
  const said = wslText(output)
  if (/WSL_E_DISTRO_NOT_FOUND|WSL_E_DISTRIBUTION_NOT_FOUND/i.test(said))
    return transportError('WslDistroMissing', 'This WSL distro isn’t on this PC any more. Check its name in a terminal with wsl --list.')
  if (
    /WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED|WSL_E_NOT_INSTALLED|HCS_E_HYPERV_NOT_INSTALLED|VIRTUALIZATION|WSL_E_VM_MODE_INVALID_STATE/i.test(
      said,
    )
  )
    return notInstalled()
  if (/WSL_E_|Wsl\/|HCS_E_|E_ACCESSDENIED|E_UNEXPECTED/.test(said))
    return transportError('WslWontStart', 'Althar could not start WSL or its distro. Restart WSL, then try again.')
  return transportError('HostUnavailable', 'The workspace in WSL did not answer. Check its service there.')
}

export type WslRuntime = SshRuntime

const startWsl = (target: WslTarget, workspaceId: string | undefined, runtime: WslRuntime) =>
  startProgram(
    () => ({
      program: wslProgram(runtime.executable),
      args: wslArguments(target, workspaceId),
      environment: wslEnvironment(runtime.environment ?? process.env),
    }),
    wslFailure,
    notInstalled,
    runtime,
  )

/** Read-only discovery, as over SSH: nothing is trusted or paired, and the distro is started where it was stopped. */
export const inspectWslDistro = (target: WslTarget, runtime: WslRuntime = {}) =>
  Effect.scoped(
    Effect.flatMap(startWsl(target, undefined, runtime), (resource) =>
      statusOf(resource, 'The workspace in WSL did not return valid status information.'),
    ),
  ).pipe(
    Effect.timeoutOrElse({
      // A distro started cold, and its service with it, takes longer than a server that is up.
      duration: '60 seconds',
      orElse: () => Effect.fail(transportError('HostUnavailable', 'The workspace in WSL did not answer its status check.')),
    }),
  )

/** The workspace in the distro, as a stdio bridge: only the one named. */
export const openWslConnection = (target: WslConnectionOptions, runtime: WslRuntime = {}) =>
  Effect.flatMap(startWsl(target, target.workspaceId, runtime), (resource) => bridgeOf(resource, target.workspaceId))
