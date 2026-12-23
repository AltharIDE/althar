import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process'

import { API_VERSION, encodeWire } from '@althar/contracts'
import { Effect } from 'effect'
import { describe, expect, it } from 'vitest'

import { socketReady } from '../../src/ssh/bridgeProtocol'
import type { SshSpawn } from '../../src/ssh/sshProcess'
import { inspectWslDistro, openWslConnection, wslFailure, type WslRuntime } from '../../src/wsl/wsl'

const workspaceId = `home_${'1'.repeat(32)}`
const identity = { workspaceId, actorId: `act_${'2'.repeat(32)}`, deviceId: `dev_${'3'.repeat(32)}`, role: 'socket' as const }
const frame = (value: unknown) => {
  const body = Buffer.from(encodeWire(value))
  const header = Buffer.alloc(4)
  header.writeUInt32BE(body.length)
  return Buffer.concat([header, body]).toString('hex')
}
const fixture = (script: string) => {
  const children: ChildProcessWithoutNullStreams[] = []
  const calls: Array<{ program: string; args: ReadonlyArray<string>; env: NodeJS.ProcessEnv | undefined }> = []
  const start: SshSpawn = (program, args, options) => {
    calls.push({ program, args, env: options.env })
    const child = spawn(process.execPath, ['-e', script], { ...options, stdio: 'pipe' })
    children.push(child)
    return child
  }
  const runtime: WslRuntime = {
    spawn: start,
    executable: '/fixture/wsl.exe',
    environment: { PATH: '/usr/bin:/bin', WSLENV: 'ANTHROPIC_API_KEY/u', ANTHROPIC_API_KEY: 'must-not-cross' },
  }
  return { runtime, children, calls }
}
const ended = (children: ReadonlyArray<ChildProcessWithoutNullStreams>) =>
  children.every((child) => child.exitCode !== null || child.signalCode !== null)

describe('owned WSL API connections', () => {
  it('accepts only a pinned socket identity through wsl.exe, shares nothing of the PC’s environment and ends with the scope', async () => {
    const at = fixture(`process.stdout.write(Buffer.from(${JSON.stringify(frame(socketReady(identity)))}, 'hex'));process.stdin.resume()`)
    await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const connection = yield* openWslConnection({ distro: 'Ubuntu', workspaceId }, at.runtime)
          expect(connection.identity).toEqual(identity)
          expect(at.calls[0]?.program).toBe('/fixture/wsl.exe')
          expect(at.calls[0]?.args.slice(0, 2)).toEqual(['--distribution', 'Ubuntu'])
          expect(at.calls[0]?.env?.WSL_UTF8).toBe('1')
          expect(at.calls[0]?.env?.WSLENV).toBeUndefined()
          expect(at.calls[0]?.env?.ANTHROPIC_API_KEY).toBeUndefined()
        }),
      ),
    )
    expect(ended(at.children)).toBe(true)
  })
  it('reads the distro’s status, bounded, and refuses what isn’t one', async () => {
    const printed = { state: 'ready', homeId: workspaceId, hostDeviceId: identity.deviceId, apiVersion: API_VERSION, version: '0.4.0' }
    const at = fixture(`process.stdout.write(${JSON.stringify(JSON.stringify(printed))})`)
    expect(await Effect.runPromise(inspectWslDistro({ distro: 'Ubuntu' }, at.runtime))).toEqual({
      state: 'ready',
      workspaceId,
      hostDeviceId: identity.deviceId,
      apiVersion: API_VERSION,
      version: '0.4.0',
    })
    expect(at.calls[0]?.args.at(-1)).toContain('status --json')
    const bad = fixture('process.stdout.write("x".repeat(20000))')
    const error = await Effect.runPromise(Effect.flip(inspectWslDistro({ distro: 'Ubuntu' }, bad.runtime)))
    expect(error.reason).toBe('HostUnavailable')
    expect(ended(bad.children)).toBe(true)
  })
  it('says a distro that’s gone, and WSL that isn’t there, by wsl.exe’s codes and never its words', async () => {
    for (const [said, reason] of [
      ['There is no distribution with the supplied name.\r\nError code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND private', 'WslDistroMissing'],
      ['Error code: Wsl/WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED private', 'WslNotInstalled'],
      ['Error code: Wsl/Service/CreateInstance/E_ACCESSDENIED private', 'WslWontStart'],
    ] as const) {
      const at = fixture(`process.stderr.write(Buffer.from(${JSON.stringify(said)}, 'utf16le'));process.exit(1)`)
      const error = await Effect.runPromise(Effect.scoped(Effect.flip(openWslConnection({ distro: 'Ubuntu', workspaceId }, at.runtime))))
      expect(error.reason).toBe(reason)
      expect(JSON.stringify(error)).not.toContain('private')
    }
    expect(wslFailure('exited').reason).toBe('HostUnavailable')
  })
  it('refuses a different workspace in the distro', async () => {
    const other = { ...identity, workspaceId: `home_${'4'.repeat(32)}` }
    const at = fixture(`process.stdout.write(Buffer.from(${JSON.stringify(frame(socketReady(other)))}, 'hex'));process.stdin.resume()`)
    const error = await Effect.runPromise(Effect.scoped(Effect.flip(openWslConnection({ distro: 'Ubuntu', workspaceId }, at.runtime))))
    expect(error.reason).toBe('HomeMismatch')
    expect(ended(at.children)).toBe(true)
  })
})
