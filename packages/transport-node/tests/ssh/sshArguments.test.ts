import { execFileSync } from 'node:child_process'
import { resolve } from 'node:path'

import { describe, expect, it } from 'vitest'

import { sshArguments, sshClaimArguments, sshEnvironment, sshReleaseInfoArguments, sshUpdateArguments } from '../../src/ssh/sshArguments'
import { sshProgram } from '../../src/ssh/sshProcess'

describe('SSH transport arguments', () => {
  it('uses strict host checking, existing SSH config, no forwarded agent/TTY, and a pinned workspace', () => {
    const args = sshArguments(
      {
        target: 'person@my-vps',
        port: 2222,
        configFile: resolve('fixture/config'),
        launcher: '/private/launcher',
        profile: '/private/profile',
      },
      `home_${'1'.repeat(32)}`,
    )
    expect(args).toContain('-oStrictHostKeyChecking=yes')
    expect(args).toContain('-oForwardAgent=no')
    expect(args).toContain('-oBatchMode=yes')
    expect(args.slice(-3, -1)).toEqual(['--', 'person@my-vps'])
    expect(args.at(-1)).toContain('connect-stdio --home-id')
    expect(sshArguments({ target: 'my-vps' }).at(-1)).toContain('status --json')
  })
  it("connects as the workspace's owner where given its device, and makes a window the owner by its key", () => {
    const home = `home_${'1'.repeat(32)}`
    const device = `dev_${'2'.repeat(32)}`
    expect(sshArguments({ target: 'my-vps' }, home, device).at(-1)).toContain(`--client-api-version 2 --device-id '\\''${device}'\\''`)
    expect(sshArguments({ target: 'my-vps' }, home).at(-1)).not.toContain('--device-id')
    expect(() => sshArguments({ target: 'my-vps' }, home, 'dev_short')).toThrow()
    expect(() => sshArguments({ target: 'my-vps' }, undefined, device)).toThrow()
    const key = 'A'.repeat(43)
    const claim = sshClaimArguments({ target: 'person@my-vps', profile: '/p' }, { publicKey: key, name: "Sam's Mac" })
    expect(claim).toContain('-oStrictHostKeyChecking=yes')
    expect(claim.at(-1)).toContain(`launcher" claim-owner --owner-key '\\''${key}'\\'' --owner-name `)
    expect(claim.at(-1)).toContain(' --json --profile ')
    for (const owner of [
      { publicKey: 'short', name: 'Mac' },
      { publicKey: key, name: '' },
      { publicKey: key, name: 'line\nbreak' },
      { publicKey: key, name: 'M'.repeat(121) },
    ])
      expect(() => sshClaimArguments({ target: 'my-vps' }, owner)).toThrow()
  })
  it('reaches a workspace by one ssh for every use: one given, the Flatpak’s way out, or the system’s', () => {
    expect(sshProgram('/tools/ssh', { FLATPAK_ID: 'dev.althar.Althar' }, 'linux')).toBe('/tools/ssh')
    expect(sshProgram(undefined, { FLATPAK_ID: 'dev.althar.Althar' }, 'linux')).toBe('/app/bin/althar-host-ssh')
    expect(sshProgram(undefined, {}, 'linux')).toBe('/usr/bin/ssh')
    expect(sshProgram(undefined, {}, 'darwin')).toBe('/usr/bin/ssh')
    expect(sshProgram(undefined, { SystemRoot: 'C:\\Windows' }, 'win32')).toMatch(/System32.OpenSSH.ssh\.exe$/)
  })
  it('runs the workspace’s own update by the same launcher, profile and strict options as its connection', () => {
    const args = sshUpdateArguments({ target: 'person@my-vps', port: 2222, launcher: '/private/launcher', profile: '/private/profile' })
    expect(args).toContain('-oStrictHostKeyChecking=yes')
    expect(args).toContain('-oBatchMode=yes')
    expect(args.slice(-3, -1)).toEqual(['--', 'person@my-vps'])
    expect(args.at(-1)).toMatch(/\/private\/launcher'\\'' update --apply --wait --json --profile '\\''\/private\/profile/)
    expect(sshUpdateArguments({ target: 'my-vps' }).at(-1)).toContain('althar-host-program/launcher" update --apply --wait --json')
    expect(() => sshUpdateArguments({ target: 'my-vps; rm -rf ~' })).toThrow()
    // A data change the person accepted: the updater's own approval.
    expect(sshUpdateArguments({ target: 'my-vps' }, true).at(-1)).toContain(' update --apply --allow-incompatible --wait --json')
    // What the workspace runs, asked first.
    expect(sshReleaseInfoArguments({ target: 'my-vps', profile: '/p' }).at(-1)).toContain('launcher" release-info --json --profile')
  })
  it.skipIf(process.platform === 'win32')(
    'quotes remote paths as literal arguments, including apostrophes, dollars and shell syntax',
    () => {
      const command = sshArguments({ target: 'my-vps', launcher: "/a quote's/$(must-stay-literal)", profile: '/profile; $HOME' }).at(-1)
      expect(command).toBeDefined()
      // Parse with the real POSIX shell while collecting its arguments; no
      // command named by the untrusted path is executed.
      const outer = execFileSync('/bin/sh', ['-c', `${command?.replace(/^exec /, 'set -- ')}; printf '%s\n' "$@"`], {
        encoding: 'utf8',
        env: { PATH: '/usr/bin:/bin' },
      })
      expect(outer.split('\n').slice(0, 2)).toEqual(['/bin/sh', '-c'])
      const script = outer.split('\n')[2]!
      const text = execFileSync('/bin/sh', ['-c', `${script.replace(/^exec /, 'set -- ')}; printf '%s\n' "$@"`], {
        encoding: 'utf8',
        env: { PATH: '/usr/bin:/bin' },
      })
      expect(text.split('\n')).toEqual([
        '/bin/sh',
        "/a quote's/$(must-stay-literal)",
        'status',
        '--json',
        '--profile',
        '/profile; $HOME',
        '',
      ])
    },
  )
  it.skipIf(process.platform === 'win32')(
    'expands the managed launcher inside the explicit POSIX shell and keeps the home path literal',
    () => {
      const command = sshArguments({ target: 'my-vps' }).at(-1)!
      const outer = execFileSync('/bin/sh', ['-c', `${command.replace(/^exec /, 'set -- ')}; printf '%s\n' "$@"`], {
        encoding: 'utf8',
        env: { PATH: '/usr/bin:/bin' },
      }).split('\n')
      expect(outer.slice(0, 2)).toEqual(['/bin/sh', '-c'])
      const script = outer[2]!
      for (const environment of [{ HOME: "/home/quote's $literal" }, { HOME: '/unused', XDG_DATA_HOME: "/data/quote's $literal" }]) {
        const result = execFileSync('/bin/sh', ['-c', `${script.replace(/^exec /, 'set -- ')}; printf '%s\n' "$@"`], {
          encoding: 'utf8',
          env: { PATH: '/usr/bin:/bin', ...environment },
        }).split('\n')
        expect(result).toEqual([
          '/bin/sh',
          `${'XDG_DATA_HOME' in environment ? environment.XDG_DATA_HOME : `${environment.HOME}/.local/share`}/althar-host-program/launcher`,
          'status',
          '--json',
          '',
        ])
      }
    },
  )
  it('refuses option injection, shell fragments and invalid connection fields', () => {
    for (const target of ['-oProxyCommand=bad', 'host;command', 'user@host extra', '', 'host\ncommand'])
      expect(() => sshArguments({ target })).toThrow()
    for (const change of [{ port: 0 }, { port: 65536 }, { launcher: 'relative' }, { profile: '/bad\nprofile' }, { configFile: 'relative' }])
      expect(() => sshArguments({ target: 'host', ...change })).toThrow()
    expect(() => sshArguments({ target: 'host' }, 'bad-home')).toThrow()
  })
  it('does not give SSH provider tokens, Node loader injection or host-supervisor capabilities', () => {
    expect(
      sshEnvironment({
        HOME: '/home/test',
        SSH_AUTH_SOCK: '/socket',
        PATH: '/bin',
        ANTHROPIC_API_KEY: 'secret',
        NODE_OPTIONS: '--import bad',
        CREDENTIALS_DIRECTORY: '/secret',
        NOTIFY_SOCKET: '/supervisor',
      }),
    ).toEqual({ HOME: '/home/test', SSH_AUTH_SOCK: '/socket', PATH: '/bin', LANG: 'C.UTF-8', LC_ALL: 'C.UTF-8' })
  })
})
