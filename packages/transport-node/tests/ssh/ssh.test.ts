import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'

import { API_VERSION, encodeWire } from '@althar/contracts'
import { until } from '@althar/testing/effect'
import { Effect, Fiber } from 'effect'
import { describe, expect, it } from 'vitest'

import { inspectSshHost, openSshConnection } from '../../src/ssh/ssh'
import { socketReady } from '../../src/ssh/bridgeProtocol'
import { sshProgram, type SshRuntime, type SshSpawn } from '../../src/ssh/sshProcess'

const workspaceId = `home_${'1'.repeat(32)}`
const identity = { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' as const }
const frame = (value: unknown) => {
  const body = Buffer.from(encodeWire(value))
  const header = Buffer.alloc(4)
  header.writeUInt32BE(body.length)
  return Buffer.concat([header, body]).toString('hex')
}
/** A workspace's end of each SSH child, by its script: the owner's bridge (`--device-id`) by its own, where given one. */
const fixture = (script: string, owners = script) => {
  const children: ChildProcessWithoutNullStreams[] = []
  const calls: Array<{ program: string; args: ReadonlyArray<string>; env: NodeJS.ProcessEnv | undefined }> = []
  const start: SshSpawn = (program, args, options) => {
    calls.push({ program, args, env: options.env })
    const child = spawn(process.execPath, ['-e', (args.at(-1) ?? '').includes('--device-id') ? owners : script], {
      ...options,
      stdio: 'pipe',
    })
    children.push(child)
    return child
  }
  const runtime: SshRuntime = {
    spawn: start,
    environment: { PATH: '/usr/bin:/bin', ANTHROPIC_API_KEY: 'must-not-inherit', NODE_OPTIONS: '--invalid-node-option' },
  }
  return { runtime, children, calls }
}
describe('owned SSH API connections', () => {
  it('accepts only a pinned socket identity, sanitizes inheritance and releases its child with the scope', async () => {
    const at = fixture(`process.stdout.write(Buffer.from(${JSON.stringify(frame(socketReady(identity)))}, 'hex'));process.stdin.resume()`)
    await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const connection = yield* openSshConnection({ target: 'fixture-host', workspaceId }, at.runtime)
          expect(connection.identity).toEqual(identity)
          expect(at.calls[0]?.args).toContain('-oStrictHostKeyChecking=yes')
          expect(at.calls[0]?.env?.ANTHROPIC_API_KEY).toBeUndefined()
          expect(at.calls[0]?.env?.NODE_OPTIONS).toBeUndefined()
        }),
      ),
    )
    expect(at.children.every((child) => child.exitCode !== null || child.signalCode !== null)).toBe(true)
  })
  it('does read-only bounded status discovery and refuses malformed or excessive output', async () => {
    const status = { state: 'ready', workspaceId, hostDeviceId: identity.deviceId, apiVersion: API_VERSION, version: '0.1.0' }
    // As every host release prints it: the workspace's id under its key from before, `homeId`.
    const printed = { state: 'ready', homeId: workspaceId, hostDeviceId: identity.deviceId, apiVersion: API_VERSION, version: '0.1.0' }
    const at = fixture(`process.stdout.write(${JSON.stringify(JSON.stringify(printed))})`)
    expect(await Effect.runPromise(inspectSshHost({ target: 'fixture-host' }, at.runtime))).toEqual(status)
    expect(at.calls[0]?.args.at(-1)).toContain('status --json')
    for (const script of ['process.stdout.write("invalid private content")', 'process.stdout.write("x".repeat(20000))']) {
      const bad = fixture(script)
      const error = await Effect.runPromise(Effect.flip(inspectSshHost({ target: 'fixture-host' }, bad.runtime)))
      expect(JSON.stringify(error)).not.toContain('private content')
      expect(bad.children.every((child) => child.exitCode !== null || child.signalCode !== null)).toBe(true)
    }
  })
  it('classifies SSH authentication and host-key refusal without exposing stderr contents', async () => {
    for (const [diagnostic, reason] of [
      ['Permission denied (publickey). private token', 'SshAuthenticationFailed'],
      ['Host key verification failed. private token', 'SshHostKeyRejected'],
    ] as const) {
      const at = fixture(`process.stderr.write(${JSON.stringify(diagnostic)});process.exit(255)`)
      const error = await Effect.runPromise(
        Effect.scoped(Effect.flip(openSshConnection({ target: 'fixture-host', workspaceId }, at.runtime))),
      )
      expect(error.reason).toBe(reason)
      expect(JSON.stringify(error)).not.toContain('private token')
    }
  })
  it('is the SSH account’s socket where the workspace doesn’t take its owner, with no child of the attempt left running', async () => {
    const owner = { deviceId: identity.deviceId, sign: () => Effect.succeed('signed') }
    const ready = `process.stdout.write(Buffer.from(${JSON.stringify(frame(socketReady(identity)))}, 'hex'));process.stdin.resume()`
    // A release from before owners: `--device-id` is only revoke-device's, and it says so; asked plainly, it bridges.
    const older = fixture(ready, `process.stderr.write("--device-id requires revoke-device.\\n");process.exit(2)`)
    // One that answers the owner's bridge as a socket's isn't the owner's either.
    const socket = fixture(ready)
    for (const at of [older, socket])
      await Effect.runPromise(
        Effect.scoped(
          Effect.gen(function* () {
            const connection = yield* openSshConnection({ target: 'fixture-host', workspaceId }, at.runtime, owner)
            expect(connection.identity).toEqual(identity)
            expect(at.calls.map((call) => /--device-id \S*dev_/.test(call.args.at(-1) ?? ''))).toEqual([true, false])
            expect(at.children[0]?.exitCode !== null || at.children[0]?.signalCode !== null).toBe(true)
          }),
        ),
      )
    // SSH's own failure isn't the workspace refusing the owner: it isn't tried again.
    const unreachable = fixture('process.stderr.write("ssh: connect to host fixture-host port 22: Connection refused");process.exit(255)')
    const error = await Effect.runPromise(
      Effect.scoped(Effect.flip(openSshConnection({ target: 'fixture-host', workspaceId }, unreachable.runtime, owner))),
    )
    expect(error.reason).toBe('SshUnavailable')
    expect(unreachable.calls).toHaveLength(1)
  })
  it('refuses a different workspace and stops an unresponsive handshake when cancelled', async () => {
    const wrong = fixture(
      `process.stdout.write(Buffer.from(${JSON.stringify(frame(socketReady({ ...identity, workspaceId: `home_${'4'.repeat(32)}` })))}, 'hex'));process.stdin.resume()`,
    )
    expect(
      await Effect.runPromise(Effect.scoped(Effect.flip(openSshConnection({ target: 'fixture-host', workspaceId }, wrong.runtime)))),
    ).toMatchObject({ reason: 'HomeMismatch' })
    const held = fixture('process.stdin.resume()')
    await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const connecting = yield* Effect.forkScoped(
            Effect.scoped(openSshConnection({ target: 'fixture-host', workspaceId }, held.runtime)),
          )
          yield* until(
            Effect.sync(() => held.children.length),
            (count) => count === 1,
          )
          yield* Fiber.interrupt(connecting)
          expect(held.children[0]?.exitCode !== null || held.children[0]?.signalCode !== null).toBe(true)
        }),
      ),
    )
  })
  it('reports unavailable executables and invalid arguments without starting a process', async () => {
    const at = fixture('process.exit(1)')
    const error = await Effect.runPromise(Effect.scoped(Effect.flip(openSshConnection({ target: '-bad', workspaceId }, at.runtime))))
    expect(error).toMatchObject({ reason: 'InvalidConnection' })
    expect(at.children).toHaveLength(0)
    expect(
      await Effect.runPromise(Effect.scoped(Effect.flip(openSshConnection({ target: 'host', workspaceId }, { executable: 'relative' })))),
    ).toMatchObject({ reason: 'SshUnavailable' })
  })

  it('uses an explicitly selected executable before the Flatpak and system defaults', () => {
    expect(sshProgram('/tools/ssh', { FLATPAK_ID: 'app.althar.althar' }, 'linux')).toBe('/tools/ssh')
    expect(sshProgram(undefined, { FLATPAK_ID: 'app.althar.althar' }, 'linux')).toBe('/app/bin/althar-host-ssh')
    expect(sshProgram(undefined, {}, 'linux')).toBe('/usr/bin/ssh')
    expect(sshProgram(undefined, { SystemRoot: 'D:/System' }, 'win32')).toMatch(/^D:[/\\]System[/\\]System32[/\\]OpenSSH[/\\]ssh\.exe$/)
    expect(sshProgram(undefined, {}, 'win32')).toMatch(/^C:\\Windows[/\\]System32[/\\]OpenSSH[/\\]ssh\.exe$/)
  })

  it('distinguishes SSH failure from a successful command with status for a different service', async () => {
    const unavailable = fixture('process.stderr.write("private diagnostic");process.exit(255)')
    const unexpectedStatus = fixture('process.stdout.write(JSON.stringify({state:"starting"}))')
    const failure = (at: ReturnType<typeof fixture>) =>
      Effect.runPromise(Effect.flip(inspectSshHost({ target: 'fixture-host' }, at.runtime)))

    const error = await failure(unavailable)
    expect(error.reason).toBe('SshUnavailable')
    expect(error.message).not.toContain('private diagnostic')
    expect(await failure(unexpectedStatus)).toMatchObject({ reason: 'HostUnavailable' })
  })
})
