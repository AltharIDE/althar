import { execFileSync } from 'node:child_process'

import { API_VERSION } from '@althar/contracts'
import { describe, expect, it } from 'vitest'

import {
  isWslTarget,
  wslArguments,
  wslCommandArguments,
  wslEnvironment,
  wslProgram,
  wslReleaseInfoArguments,
  wslText,
  wslUpdateArguments,
} from '../../src/wsl/wslArguments'

const workspaceId = `home_${'1'.repeat(32)}`

describe('WSL transport arguments', () => {
  it('runs the distro’s althar-host through --exec, never a login shell, as its user where one is named', () => {
    const args = wslArguments({ distro: 'Ubuntu-24.04' }, workspaceId)
    expect(args.slice(0, 2)).toEqual(['--distribution', 'Ubuntu-24.04'])
    expect(args).not.toContain('--user')
    expect(args.slice(-4, -1)).toEqual(['--exec', '/bin/sh', '-c'])
    expect(args.at(-1)).toContain(`connect-stdio --home-id '${workspaceId}' --client-api-version ${API_VERSION}`)
    expect(args.at(-1)).toContain('althar-host-program/launcher"')
    expect(wslArguments({ distro: 'Debian', user: 'althar' })).toEqual(expect.arrayContaining(['--user', 'althar']))
    expect(wslArguments({ distro: 'Debian' }).at(-1)).toMatch(/launcher" status --json$/)
  })
  it('starts the service first, or waits for it while the distro’s user manager comes up, for a status and a connection', () => {
    for (const script of [wslArguments({ distro: 'Ubuntu' }).at(-1)!, wslArguments({ distro: 'Ubuntu' }, workspaceId).at(-1)!]) {
      expect(script).toContain('XDG_RUNTIME_DIR="/run/user/$(id -u)"')
      expect(script.indexOf('systemctl --user start althar-host.service')).toBeLessThan(script.indexOf('exec /bin/sh'))
    }
    // An update and a release's info need the service no more than they do over SSH, but an update restarts it, through
    // the user's manager where it listens, whatever WSLg set.
    const update = wslUpdateArguments({ distro: 'Ubuntu' }).at(-1)!
    expect(update).not.toContain('systemctl --user start')
    expect(update).toContain('export XDG_RUNTIME_DIR="/run/user/$(id -u)"')
    expect(update).toContain('export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"')
    expect(update).toMatch(
      /\nexec \/bin\/sh "\$\{XDG_DATA_HOME:-\$HOME\/\.local\/share\}\/althar-host-program\/launcher" update --apply --wait --json$/,
    )
    expect(wslReleaseInfoArguments({ distro: 'Ubuntu' }).at(-1)).toContain('XDG_RUNTIME_DIR="/run/user/$(id -u)"')
    expect(wslUpdateArguments({ distro: 'Ubuntu' }, true).at(-1)).toContain('update --apply --allow-incompatible --wait --json')
    expect(wslReleaseInfoArguments({ distro: 'Ubuntu' }).at(-1)).toMatch(/release-info --json$/)
  })
  it('refuses a distro, a user or a workspace a shell or wsl.exe would read as more than a name', () => {
    for (const distro of ['', '-d', 'Ubuntu Linux', 'a;b', 'Ubuntu\n', 'x'.repeat(65), '..\\C']) {
      expect(isWslTarget({ distro })).toBe(false)
      expect(() => wslArguments({ distro })).toThrow()
    }
    for (const user of ['Root', 'a b', '$(id)', '-u']) expect(() => wslArguments({ distro: 'Ubuntu', user })).toThrow()
    expect(() => wslArguments({ distro: 'Ubuntu' }, 'home_x; rm -rf ~')).toThrow()
  })
  it.skipIf(process.platform === 'win32')('gives sh a script it runs as written, the workspace quoted', () => {
    const script = wslArguments({ distro: 'Ubuntu' }, workspaceId)
      .at(-1)!
      .replace(/until systemctl[\s\S]*?done\n/, '')
      .replace(/exec \/bin\/sh "[^"]*"/, 'printf "%s|" ')
    expect(execFileSync('/bin/sh', ['-c', script], { env: { HOME: '/tmp', PATH: '/usr/bin:/bin' } }).toString()).toBe(
      `connect-stdio|--home-id|${workspaceId}|--client-api-version|${API_VERSION}|`,
    )
  })
  it('runs setup’s own commands as the distro’s user, its own user, or root', () => {
    expect(wslCommandArguments({ distro: 'Ubuntu' }, ['/bin/sh', '-s'])).toEqual([
      '--distribution',
      'Ubuntu',
      '--cd',
      '~',
      '--exec',
      '/bin/sh',
      '-s',
    ])
    expect(wslCommandArguments({ distro: 'Ubuntu', user: 'althar' }, ['id'])).toContain('althar')
    expect(wslCommandArguments({ distro: 'Ubuntu', user: 'althar' }, ['id'], true)).toEqual(expect.arrayContaining(['--user', 'root']))
  })
  it('finds wsl.exe where Windows keeps it, and shares none of this PC’s environment into the distro', () => {
    expect(wslProgram(undefined, { SystemRoot: 'D:\\Win' })).toBe('D:\\Win\\System32\\wsl.exe')
    expect(wslProgram('/fixture/wsl')).toBe('/fixture/wsl')
    const env = wslEnvironment({ PATH: 'C:\\bin', WSLENV: 'ANTHROPIC_API_KEY/u', ANTHROPIC_API_KEY: 'secret', SystemRoot: 'C:\\Windows' })
    expect(env.WSL_UTF8).toBe('1')
    expect(env.WSLENV).toBeUndefined()
    expect(env.ANTHROPIC_API_KEY).toBeUndefined()
    expect(env.SystemRoot).toBe('C:\\Windows')
  })
  it('reads what wsl.exe says in UTF-8, or in UTF-16 from a WSL before WSL_UTF8', () => {
    expect(wslText(Buffer.from('Ubuntu\r\nDebian\r\n', 'utf8'))).toBe('Ubuntu\r\nDebian\r\n')
    expect(wslText(Buffer.from('\uFEFFUbuntu\r\nDebian\r\n', 'utf16le'))).toBe('Ubuntu\r\nDebian\r\n')
    expect(wslText('as given')).toBe('as given')
  })
})
