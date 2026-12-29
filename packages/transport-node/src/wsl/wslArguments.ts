import { win32 } from 'node:path'

import { API_VERSION, WorkspaceId } from '@althar/contracts'
import { Schema } from 'effect'

import { transportError } from '../stream/errors'
import { sshEnvironment } from '../ssh/sshArguments'

/**
 * A workspace in a WSL distro on this PC: the distro, by its name, and the Linux user it runs as, where that isn't the
 * distro's default (`althar`, which setup makes where the default is root).
 */
export interface WslTarget {
  readonly distro: string
  readonly user?: string
}
export interface WslConnectionOptions extends WslTarget {
  readonly workspaceId: string
}

/** A distro's name, as WSL takes one: letters, digits, dots, dashes and underscores. */
export const WSL_DISTRO = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/
/** A Linux login, as useradd makes one. */
export const WSL_USER = /^[a-z_][a-z0-9_-]{0,31}$/

const invalid = () => transportError('InvalidConnection', 'Use a WSL distro by its name, and a Linux user by theirs.')
const quote = (value: string) => `'${value.replaceAll("'", "'\\''")}'`

/** Whether a target names a distro and a user WSL would take as they are: nothing is passed on that a shell would read. */
export const isWslTarget = (target: WslTarget) =>
  WSL_DISTRO.test(target.distro) && (target.user === undefined || WSL_USER.test(target.user))

/**
 * Where the distro user's systemd manager listens, for every command run there: WSLg points XDG_RUNTIME_DIR at a folder
 * of its own, where `systemctl --user` (the launcher's, an update's restart) finds nothing.
 */
const MANAGER = ['export XDG_RUNTIME_DIR="/run/user/$(id -u)"', 'export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"'].join(
  '\n',
)
/**
 * Before the workspace is asked anything, its service is started, or waited for while the distro's user manager comes up
 * after the distro was started by this very call: `systemctl --user start` returns once a `Type=notify` service is ready,
 * and at once where it runs already. A user manager that never answers leaves it to the launcher, which says so.
 */
const STARTED = [
  'tries=0',
  'until systemctl --user start althar-host.service >/dev/null 2>&1; do',
  '  tries=$((tries + 1)); [ "$tries" -lt 40 ] || break; sleep 0.5',
  'done',
].join('\n')
const LAUNCHER = '"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher"'

/**
 * wsl.exe's literal arguments: the distro and user, then `--exec`, so no login shell of the distro's reads the command, and
 * a known POSIX shell runs it there. Never a Windows path, and nothing of Windows' environment crosses (`wslEnvironment`).
 */
const argumentsFor = (target: WslTarget, command: string, start: boolean): ReadonlyArray<string> => {
  if (!isWslTarget(target)) throw invalid()
  const script = `${MANAGER}\n${start ? `${STARTED}\n` : ''}exec /bin/sh ${LAUNCHER} ${command}`
  return [
    '--distribution',
    target.distro,
    ...(target.user === undefined ? [] : ['--user', target.user]),
    '--cd',
    '~',
    '--exec',
    '/bin/sh',
    '-c',
    script,
  ]
}

/** Its status, read-only, or its stdio bridge to the workspace given: the service started first either way. */
export const wslArguments = (target: WslTarget, workspaceId?: string): ReadonlyArray<string> => {
  if (workspaceId !== undefined && !Schema.is(WorkspaceId)(workspaceId)) throw invalid()
  return argumentsFor(
    target,
    workspaceId === undefined ? 'status --json' : `connect-stdio --home-id ${quote(workspaceId)} --client-api-version ${API_VERSION}`,
    true,
  )
}

/** The workspace's own managed update, as `sshUpdateArguments` runs it over SSH. */
export const wslUpdateArguments = (target: WslTarget, allowIncompatible = false): ReadonlyArray<string> =>
  argumentsFor(target, `update --apply${allowIncompatible ? ' --allow-incompatible' : ''} --wait --json`, false)

/** What the workspace's installed release is, as `sshReleaseInfoArguments` asks it over SSH. */
export const wslReleaseInfoArguments = (target: WslTarget): ReadonlyArray<string> => argumentsFor(target, 'release-info --json', false)

/** A command run in the distro as given, by its user or root: setup's own, with its script on stdin. */
export const wslCommandArguments = (target: WslTarget, command: ReadonlyArray<string>, asRoot = false): ReadonlyArray<string> => {
  if (!isWslTarget(target)) throw invalid()
  return [
    '--distribution',
    target.distro,
    ...(asRoot ? ['--user', 'root'] : target.user === undefined ? [] : ['--user', target.user]),
    '--cd',
    '~',
    '--exec',
    ...command,
  ]
}

/** WSL's own program, where Windows keeps it: one given only in a test. */
export const wslProgram = (executable?: string, env: NodeJS.ProcessEnv = process.env) =>
  executable ?? win32.join(env.SystemRoot ?? 'C:\\Windows', 'System32', 'wsl.exe')

/**
 * The SSH transport's environment, with wsl.exe told to speak UTF-8 rather than UTF-16, and no WSLENV: nothing of this
 * PC's environment is shared into the distro.
 */
export const wslEnvironment = (source: NodeJS.ProcessEnv): NodeJS.ProcessEnv => ({ ...sshEnvironment(source), WSL_UTF8: '1' })

/**
 * What wsl.exe said, as text: UTF-8 where WSL_UTF8 is honoured, and UTF-16 by a WSL from before it, which every other
 * byte of plain text then shows as nothing.
 */
export const wslText = (output: Buffer | string): string => {
  if (typeof output === 'string') return output
  const zeros = output.subarray(0, 512).filter((byte, index) => index % 2 === 1 && byte === 0).length
  const text = zeros > Math.min(output.length, 512) / 4 ? output.toString('utf16le') : output.toString('utf8')
  return text.replace(/^\uFEFF/, '').replaceAll('\0', '')
}
