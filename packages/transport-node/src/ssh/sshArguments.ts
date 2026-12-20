import { isAbsolute } from 'node:path'

import { API_VERSION, ClientDeviceId, ClientPublicKey, WorkspaceId } from '@althar/contracts'
import { Schema } from 'effect'

import { transportError } from '../stream/errors'

export interface SshTarget {
  readonly target: string
  readonly launcher?: string
  readonly profile?: string
  readonly configFile?: string
  readonly port?: number
}
export interface SshConnectionOptions extends SshTarget {
  readonly workspaceId: string
}
const invalid = () =>
  transportError('InvalidConnection', 'Use an SSH host name or alias, an absolute remote launcher/profile and a valid port.')
const clean = (value: string) =>
  value.length > 0 && value.length <= 4096 && !Array.from(value).some((char) => char.charCodeAt(0) < 32 || char.charCodeAt(0) === 127)
const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`

/**
 * OpenSSH owns config, ProxyJump, host-key pinning and local authentication. No shell fragments are accepted. A device
 * names the workspace's owner, whose window signs in through the bridge itself; without, the SSH account's socket authority.
 */
export const sshArguments = (options: SshTarget, workspaceId?: string, deviceId?: string): ReadonlyArray<string> => {
  if (workspaceId !== undefined && !Schema.is(WorkspaceId)(workspaceId)) throw invalid()
  if (deviceId !== undefined && (workspaceId === undefined || !Schema.is(ClientDeviceId)(deviceId))) throw invalid()
  return argumentsFor(
    options,
    workspaceId === undefined
      ? 'status --json'
      : `connect-stdio --home-id ${quote(workspaceId)} --client-api-version ${API_VERSION}${deviceId === undefined ? '' : ` --device-id ${quote(deviceId)}`}`,
  )
}

/**
 * Makes the person's window the workspace's owner, by its key and its computer's name, said as JSON (`claim-owner`): the
 * workspace's service stops while its key is enrolled, and starts again (docs/decisions/foundations.md).
 */
export const sshClaimArguments = (
  options: SshTarget,
  owner: { readonly publicKey: string; readonly name: string },
): ReadonlyArray<string> => {
  if (!Schema.is(ClientPublicKey)(owner.publicKey) || !clean(owner.name) || owner.name.length > 120) throw invalid()
  return argumentsFor(options, `claim-owner --owner-key ${quote(owner.publicKey)} --owner-name ${quote(owner.name)} --json`)
}

/**
 * The workspace's own managed update, by the launcher and profile its connection runs: it checks for a release, applies it
 * (restarting the workspace) and waits for the result, said as JSON (apps/host/README.md, Managed releases and updates).
 */
export const sshUpdateArguments = (options: SshTarget, allowIncompatible = false): ReadonlyArray<string> =>
  argumentsFor(options, `update --apply${allowIncompatible ? ' --allow-incompatible' : ''} --wait --json`)

/** What the workspace's installed release is, by the launcher and profile its connection runs: its version, API version and storage format, as JSON. */
export const sshReleaseInfoArguments = (options: SshTarget): ReadonlyArray<string> => argumentsFor(options, 'release-info --json')

const argumentsFor = (options: SshTarget, command: string): ReadonlyArray<string> => {
  if (
    !/^(?:[a-zA-Z0-9_][a-zA-Z0-9_.-]*@)?(?:[a-zA-Z0-9_][a-zA-Z0-9_.:-]*|\[[a-fA-F0-9:]+\])$/.test(options.target) ||
    options.target.length > 255
  )
    throw invalid()
  for (const path of [options.launcher, options.profile]) if (path !== undefined && (!path.startsWith('/') || !clean(path))) throw invalid()
  if (options.configFile !== undefined && (!isAbsolute(options.configFile) || !clean(options.configFile))) throw invalid()
  if (options.port !== undefined && (!Number.isSafeInteger(options.port) || options.port < 1 || options.port > 65535)) throw invalid()
  const program =
    options.launcher === undefined ? '"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher"' : quote(options.launcher)
  const script = `exec /bin/sh ${program} ${command}${options.profile === undefined ? '' : ` --profile ${quote(options.profile)}`}`
  // Expansion belongs to a known POSIX shell, not the account's possibly non-POSIX login shell.
  const remote = `exec /bin/sh -c ${quote(script)}`
  return [
    '-T',
    '-oBatchMode=yes',
    '-oStrictHostKeyChecking=yes',
    '-oForwardAgent=no',
    '-oClearAllForwardings=yes',
    '-oControlMaster=no',
    '-oControlPath=none',
    '-oControlPersist=no',
    '-oConnectTimeout=20',
    '-oServerAliveInterval=15',
    '-oServerAliveCountMax=3',
    '-oRequestTTY=no',
    ...(options.configFile === undefined ? [] : ['-F', options.configFile]),
    ...(options.port === undefined ? [] : ['-p', String(options.port)]),
    '--',
    options.target,
    remote,
  ]
}

/** Provider tokens and supervisor capabilities have no purpose in an SSH transport or its remote environment. */
export const sshEnvironment = (source: NodeJS.ProcessEnv): NodeJS.ProcessEnv => {
  const result: NodeJS.ProcessEnv = { LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' }
  for (const name of [
    'HOME',
    'USER',
    'LOGNAME',
    'PATH',
    'SSH_AUTH_SOCK',
    'SSH_ASKPASS',
    'DISPLAY',
    'WAYLAND_DISPLAY',
    'XDG_RUNTIME_DIR',
    'SystemRoot',
    'WINDIR',
    'USERPROFILE',
    'APPDATA',
    'LOCALAPPDATA',
    'TEMP',
    'TMP',
  ]) {
    if (source[name] !== undefined) result[name] = source[name]
  }
  return result
}
