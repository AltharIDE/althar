// @vitest-environment node
import { expect, it, vi } from 'vitest'

import { distrosIn, isToolDistro, lookAtWsl, LXSS, runningIn, type RunWindows } from '../../../src/main/workspaces/wsl/distros'
import { wslKeepers, type Kept } from '../../../src/main/workspaces/wsl/keeper'
import { whereInDistro, wslFolders, wslPathOf } from '../../../src/main/workspaces/wsl/paths'
import { withSystemd, wslTroubleOf } from '../../../src/main/workspaces/wsl/wslSetup'

/*
 * WSL's parts in main: its distros read from the registry and wsl.exe, a Windows path named as a folder in a distro, the
 * keeper that holds a distro running while Althar is open, and the setup's pieces that touch the distro's own files.
 */

/** `reg query <Lxss> /s`, as reg.exe prints it: Ubuntu the default on WSL 2, Debian stopped, an old Ubuntu on WSL 1, Docker's own, and one being installed. */
const REG = [
  '',
  LXSS.replace('HKCU', 'HKEY_CURRENT_USER'),
  '    DefaultDistribution    REG_SZ    {7a1b2c3d-0000-4000-8000-000000000001}',
  '    DefaultVersion    REG_DWORD    0x2',
  '',
  `${LXSS.replace('HKCU', 'HKEY_CURRENT_USER')}\\{3f9e0000-0000-4000-8000-000000000002}`,
  '    State    REG_DWORD    0x1',
  '    DistributionName    REG_SZ    Debian',
  '    Version    REG_DWORD    0x2',
  '    BasePath    REG_SZ    C:\\Users\\maya\\AppData\\Local\\Packages\\Debian\\LocalState',
  '',
  `${LXSS.replace('HKCU', 'HKEY_CURRENT_USER')}\\{7A1B2C3D-0000-4000-8000-000000000001}`,
  '    State    REG_DWORD    0x1',
  '    DistributionName    REG_SZ    Ubuntu',
  '    Version    REG_DWORD    0x2',
  '',
  `${LXSS.replace('HKCU', 'HKEY_CURRENT_USER')}\\{11110000-0000-4000-8000-000000000003}`,
  '    State    REG_DWORD    0x1',
  '    DistributionName    REG_SZ    Ubuntu-20.04',
  '    Version    REG_DWORD    0x1',
  '',
  `${LXSS.replace('HKCU', 'HKEY_CURRENT_USER')}\\{22220000-0000-4000-8000-000000000004}`,
  '    State    REG_DWORD    0x1',
  '    DistributionName    REG_SZ    docker-desktop',
  '    Version    REG_DWORD    0x2',
  '',
  `${LXSS.replace('HKCU', 'HKEY_CURRENT_USER')}\\{33330000-0000-4000-8000-000000000005}`,
  '    State    REG_DWORD    0x3',
  '    DistributionName    REG_SZ    kali-linux',
  '',
].join('\r\n')

it("reads WSL's distros from the registry: installed ones, the default first, each by its own WSL version, tools' own left out", () => {
  expect(distrosIn(REG)).toEqual([
    { name: 'Ubuntu', version: 2, default: true },
    { name: 'Debian', version: 2, default: false },
    { name: 'Ubuntu-20.04', version: 1, default: false },
  ])
  expect(isToolDistro('docker-desktop-data')).toBe(true)
  expect(isToolDistro('rancher-desktop')).toBe(true)
  expect(isToolDistro('Ubuntu')).toBe(false)
  // A distro without its own version is on WSL's default: 1, where the PC was set to it.
  const old = REG.replace('DefaultVersion    REG_DWORD    0x2', 'DefaultVersion    REG_DWORD    0x1').replace(
    '    DistributionName    REG_SZ    Debian\r\n    Version    REG_DWORD    0x2',
    '    DistributionName    REG_SZ    Debian',
  )
  expect(distrosIn(old).find((one) => one.name === 'Debian')?.version).toBe(1)
  // Nothing under the key: WSL with no distro yet.
  expect(distrosIn(`\r\n${LXSS.replace('HKCU', 'HKEY_CURRENT_USER')}\r\n`)).toEqual([])
})

it('reads which distros run from wsl.exe in either of its encodings, and nothing from what it says where none do', () => {
  const known = ['Ubuntu', 'Debian']
  expect([...runningIn('Ubuntu\r\n', known)]).toEqual(['Ubuntu'])
  // An older WSL prints UTF-16, with a byte-order mark.
  expect([...runningIn(Buffer.from('\uFEFFUbuntu\r\nDebian\r\n', 'utf16le'), known)]).toEqual(['Ubuntu', 'Debian'])
  expect([...runningIn('There are no running distributions.\r\n', known)]).toEqual([])
})

it('looks at WSL only on Windows, through reg.exe and wsl.exe, and takes a read that fails as WSL not there', async () => {
  const signal = new AbortController().signal
  const env = { SystemRoot: 'C:\\Windows' }
  const run = vi.fn<RunWindows>(async (program) =>
    program.endsWith('reg.exe') ? { code: 0, stdout: REG, stderr: '' } : { code: 0, stdout: 'Ubuntu\r\n', stderr: '' },
  )
  expect(await lookAtWsl(run, signal, env, 'linux')).toEqual({ installed: false, distros: [] })
  expect(run).not.toHaveBeenCalled()

  const look = await lookAtWsl(run, signal, env, 'win32')
  expect(look).toEqual({
    installed: true,
    distros: [
      { name: 'Ubuntu', version: 2, default: true, running: true },
      { name: 'Debian', version: 2, default: false, running: false },
      { name: 'Ubuntu-20.04', version: 1, default: false, running: false },
    ],
  })
  expect(run.mock.calls[0]?.[0]).toBe('C:\\Windows\\System32\\reg.exe')
  expect(run.mock.calls[0]?.[1]).toEqual(['query', LXSS, '/s'])
  // wsl.exe asked only which run, told to speak UTF-8: never for its list, which would offer to install WSL.
  expect(run.mock.calls[1]?.[0]).toBe('C:\\Windows\\System32\\wsl.exe')
  expect(run.mock.calls[1]?.[1]).toEqual(['--list', '--running', '--quiet'])
  expect(run.mock.calls[1]?.[2].environment?.WSL_UTF8).toBe('1')

  const none = vi.fn<RunWindows>(async () => ({
    code: 1,
    stdout: '',
    stderr: 'ERROR: The system was unable to find the specified registry key or value.',
  }))
  expect(await lookAtWsl(none, signal, env, 'win32')).toEqual({ installed: false, distros: [] })
  // A distro list, and wsl.exe failing to say which run: they're all said as stopped, not as missing.
  const quiet = vi.fn<RunWindows>(async (program) =>
    program.endsWith('reg.exe') ? { code: 0, stdout: REG, stderr: '' } : { code: 1, stdout: '', stderr: 'Wsl/E_UNEXPECTED' },
  )
  expect((await lookAtWsl(quiet, signal, env, 'win32')).distros.every((one) => !one.running)).toBe(true)
})

it('names a folder in a distro from the Windows path it was picked by, either way WSL spells it, and refuses one that climbs out', () => {
  expect(wslPathOf('\\\\wsl.localhost\\Ubuntu\\home\\maya\\code\\api')).toEqual({ distro: 'Ubuntu', path: '/home/maya/code/api' })
  expect(wslPathOf('\\\\wsl$\\Debian\\srv\\site\\')).toEqual({ distro: 'Debian', path: '/srv/site' })
  expect(wslPathOf('//wsl.localhost/Ubuntu-24.04/root')).toEqual({ distro: 'Ubuntu-24.04', path: '/root' })
  expect(wslPathOf('\\\\WSL.LOCALHOST\\Ubuntu')).toEqual({ distro: 'Ubuntu', path: '/' })
  expect(wslPathOf('\\\\wsl.localhost\\Ubuntu\\home\\..\\etc')).toBeNull()
  expect(wslPathOf('\\\\wsl.localhost\\..\\x')).toBeNull()
  expect(wslPathOf('C:\\Users\\maya\\code')).toBeNull()
  expect(wslPathOf('\\\\server\\share\\code')).toBeNull()
  expect(whereInDistro('/home/maya/code/api')).toBe('~/code/api')
  expect(whereInDistro('/root')).toBe('~')
  expect(whereInDistro('/srv/site')).toBe('/srv/site')
})

it('holds a folder picked in a distro by an id the window is given, never its path, and knows only the ids it gave', () => {
  const folders = wslFolders()
  const held = folders.hold('Ubuntu', '/home/maya/code/api')
  expect(held).toEqual({ id: expect.stringMatching(/^wslfolder_[0-9a-f]{32}$/), distro: 'Ubuntu', name: 'api', where: '~/code/api' })
  // The same folder twice: the same id.
  expect(folders.hold('Ubuntu', '/home/maya/code/api').id).toBe(held.id)
  expect(folders.of(held.id)).toEqual({ distro: 'Ubuntu', path: '/home/maya/code/api' })
  expect(folders.of('wslfolder_made_up')).toBeNull()
  expect(folders.of({ id: held.id })).toBeNull()
  // A distro's root is named after the distro.
  expect(folders.hold('Debian', '/').name).toBe('Debian')
})

it('keeps one keeper a distro, starts another where its distro stopped under it, and stops them all as Althar quits', () => {
  const started: Array<{ distro: string; alive: boolean; stopped: boolean; end: () => void }> = []
  const keepers = wslKeepers((distro): Kept => {
    const listeners: Array<() => void> = []
    const one = {
      distro,
      alive: true,
      stopped: false,
      end: () => {
        one.alive = false
        for (const listener of listeners) listener()
      },
    }
    started.push(one)
    return {
      alive: () => one.alive,
      stop: () => {
        one.stopped = true
        one.alive = false
      },
      ended: (listener) => listeners.push(listener),
    }
  })
  keepers.keep('Ubuntu')
  keepers.keep('Ubuntu')
  expect(started.map((one) => one.distro)).toEqual(['Ubuntu'])
  expect(keepers.keeps('Ubuntu')).toBe(true)
  // `wsl --terminate` ends it: the next keep starts another.
  started[0]!.end()
  expect(keepers.keeps('Ubuntu')).toBe(false)
  keepers.keep('Ubuntu')
  keepers.keep('Debian')
  expect(started.map((one) => one.distro)).toEqual(['Ubuntu', 'Ubuntu', 'Debian'])
  // Forgotten: its keeper goes, the other stays.
  keepers.release('Debian')
  expect(started[2]!.stopped).toBe(true)
  expect(keepers.keeps('Ubuntu')).toBe(true)
  keepers.stop()
  expect(started[1]!.stopped).toBe(true)
  // Quitting: nothing new is kept.
  keepers.keep('Ubuntu')
  expect(started).toHaveLength(3)
})

it("turns systemd on in a distro's wsl.conf, keeping the rest of it line for line", () => {
  expect(withSystemd('')).toBe('[boot]\nsystemd=true\n')
  expect(withSystemd('[network]\nhostname=box\n')).toBe('[network]\nhostname=box\n\n[boot]\nsystemd=true\n')
  expect(withSystemd('[boot]\ncommand=echo hi\n[user]\ndefault=maya\n')).toBe(
    '[boot]\ncommand=echo hi\nsystemd=true\n[user]\ndefault=maya\n',
  )
  expect(withSystemd('[Boot]\r\nsystemd = false\r\n')).toBe('[Boot]\nsystemd=true\n')
  expect(withSystemd('[boot]\nsystemd=true\nsystemd=false\n')).toBe('[boot]\nsystemd=true\n')
})

it("knows WSL's own troubles by their codes, whichever stream says them, and nothing else as one", () => {
  expect(wslTroubleOf('Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND', '')).toBe('WslDistroMissing')
  expect(
    wslTroubleOf(
      '',
      'E\0r\0r\0o\0r\0 \0c\0o\0d\0e\0:\0 \0W\0s\0l\0/\0W\0S\0L\0_\0E\0_\0W\0S\0L\0_\0O\0P\0T\0I\0O\0N\0A\0L\0_\0C\0O\0M\0P\0O\0N\0E\0N\0T\0_\0R\0E\0Q\0U\0I\0R\0E\0D\0',
    ),
  ).toBe('WslNotInstalled')
  expect(wslTroubleOf('Error code: Wsl/Service/CreateInstance/E_ACCESSDENIED', '')).toBe('WslWontStart')
  expect(wslTroubleOf('sh: 1: althar-host: not found', '')).toBeUndefined()
})
