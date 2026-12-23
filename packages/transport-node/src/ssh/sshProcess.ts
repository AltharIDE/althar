import { execFile, spawn, type ChildProcessWithoutNullStreams, type SpawnOptionsWithoutStdio } from 'node:child_process'
import { isAbsolute, join } from 'node:path'
import { promisify } from 'node:util'

import { Effect, Option } from 'effect'

import { TransportError, transportError } from '../stream/errors'
import { ownerRefused } from './bridgeProtocol'
import { sshArguments, sshEnvironment, type SshTarget } from './sshArguments'

export type SshSpawn = (program: string, args: ReadonlyArray<string>, options: SpawnOptionsWithoutStdio) => ChildProcessWithoutNullStreams
export interface SshRuntime {
  readonly spawn?: SshSpawn
  readonly executable?: string
  readonly environment?: NodeJS.ProcessEnv
}
const nativeSpawn: SshSpawn = (program, args, options) => spawn(program, [...args], { ...options, stdio: 'pipe' })
const unavailable = () =>
  transportError(
    'SshUnavailable',
    'Althar could not run OpenSSH. Check that it is installed and the host can be reached with your SSH configuration.',
  )
export const sshFailure = (output: Buffer | string) => {
  const diagnostics = typeof output === 'string' ? output : output.toString('utf8')
  if (/HOST IDENTIFICATION HAS CHANGED|Host key verification failed|No .*host key is known/i.test(diagnostics))
    return transportError(
      'SshHostKeyRejected',
      'SSH refused this server’s host key. Verify it independently and update your known hosts before reconnecting.',
    )
  if (/Permission denied|Authentication failed|no supported authentication methods/i.test(diagnostics))
    return transportError(
      'SshAuthenticationFailed',
      'SSH could not authenticate. Check your configured key or agent in a terminal, then reconnect.',
    )
  return unavailable()
}

export interface SshProcess {
  readonly child: ChildProcessWithoutNullStreams
  readonly closed: Promise<void>
  readonly ended: () => boolean
  readonly failure: () => TransportError
}
export const stopSsh = (resource: SshProcess) =>
  Effect.gen(function* () {
    if (resource.ended() || resource.child.pid === undefined) return
    const pid = resource.child.pid
    if (process.platform === 'win32') {
      yield* Effect.tryPromise({
        try: async () => {
          await promisify(execFile)(
            join(process.env.SystemRoot ?? 'C:\\Windows', 'System32/taskkill.exe'),
            ['/PID', String(pid), '/T', '/F'],
            { timeout: 5000, windowsHide: true },
          )
        },
        catch: unavailable,
      }).pipe(Effect.ignore)
      resource.child.kill()
    } else {
      yield* Effect.sync(() => {
        try {
          process.kill(-pid, 'SIGTERM')
        } catch {
          resource.child.kill()
        }
      })
    }
    const stopped = yield* Effect.promise(() => resource.closed).pipe(Effect.timeoutOption('5 seconds'))
    if (Option.isNone(stopped)) {
      yield* Effect.sync(() => {
        try {
          if (process.platform === 'win32') resource.child.kill('SIGKILL')
          else process.kill(-pid, 'SIGKILL')
        } catch {
          /* Already reaped. */
        }
      })
      yield* Effect.promise(() => resource.closed).pipe(Effect.timeoutOption('5 seconds'), Effect.asVoid)
    }
  })

/**
 * The ssh a workspace is reached by: one given (a build from source's own tools), the Flatpak's way out to the device's own
 * ssh, with its config, agent and known hosts, or the system's. Anything else that runs ssh against a workspace the window
 * reaches, such as its update, runs this same one.
 */
export const sshProgram = (executable?: string, env: NodeJS.ProcessEnv = process.env, platform: NodeJS.Platform = process.platform) =>
  executable ??
  (env.FLATPAK_ID !== undefined
    ? '/app/bin/althar-host-ssh'
    : platform === 'win32'
      ? join(env.SystemRoot ?? 'C:\\Windows', 'System32/OpenSSH/ssh.exe')
      : '/usr/bin/ssh')

/**
 * Own the dedicated SSH child and bounded diagnostics; none of its output becomes an exception message. Given the owner's
 * device, a workspace of a release from before owners refuses it as an option it doesn't know: the window isn't its owner.
 */
export const startSsh = (target: SshTarget, workspaceId: string | undefined, runtime: SshRuntime = {}, deviceId?: string) =>
  startProgram(
    () => ({ program: sshProgram(runtime.executable), args: sshArguments(target, workspaceId, deviceId) }),
    deviceId === undefined
      ? sshFailure
      : (diagnostics) =>
          /--device-id requires revoke-device/.test(diagnostics.toString('utf8')) ? ownerRefused() : sshFailure(diagnostics),
    unavailable,
    runtime,
  )

/**
 * A program a workspace is reached through (OpenSSH, or WSL's wsl.exe), as its own child: given the SSH transport's
 * environment, its stderr kept bounded for `failure` to read, and stopped with the scope, its process tree with it.
 */
export const startProgram = (
  command: () => { readonly program: string; readonly args: ReadonlyArray<string>; readonly environment?: NodeJS.ProcessEnv },
  failure: (diagnostics: Buffer) => TransportError,
  unreachable: () => TransportError,
  runtime: SshRuntime = {},
) =>
  Effect.acquireRelease(
    Effect.try({
      try: (): SshProcess => {
        const { program, args, environment: given } = command()
        const environment = given ?? sshEnvironment(runtime.environment ?? process.env)
        if (!isAbsolute(program)) throw unreachable()
        const child = (runtime.spawn ?? nativeSpawn)(program, args, {
          env: environment,
          windowsHide: true,
          detached: process.platform !== 'win32',
        })
        let diagnostics = Buffer.alloc(0)
        let ended = false
        const closed = new Promise<void>((resolve) => {
          const end = () => {
            ended = true
            resolve()
          }
          child.once('error', end)
          child.once('close', end)
        })
        child.stderr.on('data', (data: Buffer) => {
          const joined = Buffer.concat([diagnostics, data.subarray(-65_536)])
          diagnostics = joined.length > 65_536 ? Buffer.from(joined.subarray(-65_536)) : joined
        })
        child.stdin.on('error', () => undefined)
        child.stdout.on('error', () => undefined)
        child.stderr.on('error', () => undefined)
        return { child, closed, ended: () => ended, failure: () => failure(diagnostics) }
      },
      catch: (error) => (error instanceof TransportError ? error : unreachable()),
    }),
    stopSsh,
  )
