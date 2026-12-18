// @vitest-environment node
import { join } from 'node:path'
import { API_VERSION } from '@althar/contracts'
import { expect, it, vi } from 'vitest'

import type { WorkspaceSetup } from '../../../src/workspaces/workspaces'
import type { HostRelease } from '../../../src/main/workspaces/release'
import { isFinal, workspaceSetups, type Ran, type RunOptions, type SetupSystem } from '../../../src/main/workspaces/setup'

/*
 * Setting a workspace up in a WSL distro, as main runs it through wsl.exe: a fake wsl.exe answers as a distro would, wsl.sh
 * as root (its account, systemd, lingering) and ssh.sh's protocol as the workspace's user, and the setup is followed until
 * the workspace answers, through WSL's own troubles.
 */

const HOME = `home_${'2'.repeat(32)}`
const DEVICE = `dev_${'3'.repeat(32)}`
const release: HostRelease = {
  envelope: new TextEncoder().encode('{"format":1}'),
  key: '-----BEGIN PUBLIC KEY-----\nfixture\n-----END PUBLIC KEY-----\n',
  version: '0.14.2',
  url: 'https://example.test/althar-host.tar.gz',
  sha256: 'a'.repeat(64),
  bytes: 40_000_000,
  unpackedBytes: 120_000_000,
  apiVersion: API_VERSION,
  storage: 'c'.repeat(64),
}
const event = (step: string, state: string, more: Record<string, unknown> = {}) => JSON.stringify({ protocol: 1, step, state, ...more })
const looked = [
  event('reach', 'started'),
  event('reach', 'done'),
  event('look', 'started'),
  event('look', 'done', { os: 'linux', arch: 'x64', freeKiB: 22_020_096, git: true, login: 'althar', root: false, linger: true }),
].join('\n')
const finished = [
  event('setup', 'started'),
  event('setup', 'done', { homeId: HOME }),
  event('start', 'started'),
  event('start', 'done'),
  event('identity', 'started'),
  event('identity', 'done', { homeId: HOME, hostDeviceId: DEVICE, version: '0.14.2', apiVersion: API_VERSION }),
]
const hostStatus = (state: string, events: string[]) =>
  JSON.stringify({ protocol: 1, state, events: events.map((one) => JSON.parse(one) as unknown), rawOutput: '' })
/** wsl.exe's own words, as an older WSL prints them: UTF-16, read as UTF-8, a NUL after every character. */
const utf16 = (text: string) => text.replaceAll(/[\s\S]/g, (one) => `${one}\0`)

type Answer = Partial<Ran> | ((args: ReadonlyArray<string>, options: RunOptions) => Partial<Ran> | Promise<Partial<Ran>>)

/** What wsl.exe is asked, by its arguments and what's piped to it: the login, a script's operation (as root or not), a copy, a restart. */
const operationOf = (args: ReadonlyArray<string>, input: string | undefined) => {
  if (args[0] === '--terminate') return 'terminate'
  const command = args.slice(args.indexOf('--exec') + 1)
  if (command[1] === '-c' && command[2] === 'id -un && id -u') return 'login'
  if (command[1] === '-c' && command[2]?.startsWith('cp --') === true) return 'copy'
  const operation = /^set -- '([a-z-]+)'/m.exec(input ?? '')?.[1] ?? 'unknown'
  const user = args.indexOf('--user')
  return user >= 0 && args[user + 1] === 'root' ? `root ${operation}` : operation
}

/** A PC with one distro, Ubuntu, by what wsl.exe is asked of it. */
const distro = (given: Record<string, Answer | Answer[]>) => {
  const answers = Object.fromEntries(Object.entries(given).map(([key, value]) => [key, Array.isArray(value) ? [...value] : value]))
  const asked: Array<{ args: ReadonlyArray<string>; operation: string; input?: string }> = []
  const kept: string[] = []
  const letGoes: string[] = []
  const files = new Map<string, string>()
  const system: SetupSystem = {
    run: async (program) => {
      throw new Error(`No ${program} in a setup in WSL`)
    },
    wsl: async (args, options) => {
      const operation = operationOf(args, options.input)
      asked.push({ args, operation, ...(options.input === undefined ? {} : { input: options.input }) })
      const listed = answers[operation]
      const answer = Array.isArray(listed) ? (listed.length > 1 ? listed.shift() : listed[0]) : listed
      if (answer === undefined) throw new Error(`Nothing answers ${operation}`)
      const ran = { code: 0, stdout: '', stderr: '', ...(typeof answer === 'function' ? await answer(args, options) : answer) }
      for (const line of ran.stdout.split('\n')) options.line?.(line)
      return ran
    },
    keep: (name) => kept.push(name),
    letGo: (name) => {
      letGoes.push(name)
      asked.push({ args: [], operation: 'let go' })
    },
    release: vi.fn(async () => release),
    fetchArchive: vi.fn(async (_found, _to, progress) => progress(release.bytes)),
    readFile: async (path) => files.get(path) ?? null,
    writeFile: async (path, text) => {
      if (text === null) files.delete(path)
      else files.set(path, text)
    },
    appendFile: async (path, text) => {
      files.set(path, (files.get(path) ?? '') + text)
    },
    wait: async () => {},
    home: '/profile',
    scratch: async () => ({ path: '/scratch/0', remove: async () => {} }),
  }
  const told: Array<WorkspaceSetup | null> = []
  return { system, asked, kept, letGo: letGoes, told, setups: () => workspaceSetups(system, (setup) => told.push(setup)) }
}
const settled = async (setups: ReturnType<ReturnType<typeof distro>['setups']>, phase: WorkspaceSetup['phase']) => {
  await vi.waitFor(async () => expect((await setups.state())?.phase).toBe(phase))
  return (await setups.state())!
}

/** Ubuntu as installed: root its default user, systemd on, a workspace made in it from a download. */
const goesThrough = {
  login: { stdout: 'root\n0\n' },
  'root prepare': {
    stdout: [event('setup', 'done', { login: 'althar' }), event('look', 'done', { login: 'althar', linger: true })].join('\n'),
  },
  probe: { stdout: looked },
  status: [{ code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) }, { stdout: hostStatus('done', finished) }],
  install: {
    stdout: [
      looked,
      event('get', 'started', { bytes: 0, totalBytes: release.bytes }),
      event('get', 'done', { bytes: release.bytes, totalBytes: release.bytes }),
      event('setup', 'started', { detached: true }),
    ].join('\n'),
  },
}

it('sets a distro up through wsl.exe, making it a user of its own where its default is root, keeping it running, until the workspace answers', async () => {
  const at = distro(goesThrough)
  const setups = at.setups()
  setups.start({ distro: 'Ubuntu' })
  // At once, before the distro says anything.
  expect(at.told[0]).toMatchObject({ phase: 'running', at: 0, target: { distro: 'Ubuntu' } })
  const done = await settled(setups, 'done')
  // The workspace runs as althar, which wsl.sh made: the target follows, so its connection logs in as it.
  expect(done).toMatchObject({
    target: { distro: 'Ubuntu', user: 'althar' },
    madeUser: true,
    at: 5,
    version: '0.14.2',
    identity: { workspaceId: HOME, hostDeviceId: DEVICE },
  })
  // Kept running while Althar is open, so WSL doesn't stop it between the steps.
  expect(at.kept).toEqual(['Ubuntu'])
  // wsl.sh as root, then ssh.sh as the user it made: never as root, and never through ssh.
  const operations = at.asked.map((one) => one.operation)
  expect(operations.slice(0, 3)).toEqual(['login', 'root prepare', 'probe'])
  expect(at.asked.find((one) => one.operation === 'root prepare')?.input).toMatch(/^set -- 'prepare' 'root'\n/)
  const probe = at.asked.find((one) => one.operation === 'probe')!
  expect(probe.args.slice(0, 4)).toEqual(['--distribution', 'Ubuntu', '--user', 'althar'])
  // The user's systemd is found where it listens, whatever WSLg set.
  expect(probe.input).toMatch(/^export XDG_RUNTIME_DIR="\/run\/user\/\$\(id -u\)"/)
  // What it ran, to show: wsl.exe's lines, not ssh's.
  expect(done.log[0]).toBe('$ wsl --distribution Ubuntu')
  expect(done.log.some((line) => line.startsWith('$ wsl --distribution Ubuntu --user althar'))).toBe(true)
  expect(done.log.some((line) => line.startsWith('$ ssh'))).toBe(false)
})

it('stops on systemd off, with no Try again, and turns it on in wsl.conf and restarts the distro when the person asks', async () => {
  const at = distro({
    ...goesThrough,
    'root prepare': [{ code: 1, stdout: event('look', 'failed', { code: 'NoSystemd' }) }, goesThrough['root prepare']],
    'root wsl-conf': { stdout: '[network]\nhostname=box\n[boot]\nsystemd=false\ncommand=echo hi\n' },
    'root systemd': { stdout: event('setup', 'done', { systemd: true }) },
    terminate: {},
  })
  const setups = at.setups()
  setups.start({ distro: 'Ubuntu' })
  const failed = await settled(setups, 'failed')
  expect(failed).toMatchObject({ problem: 'NoSystemd', at: 1 })
  // Try again can't help: the distro must be started again with systemd on, which is the person's to say.
  expect(isFinal(failed.target, failed.problem)).toBe(true)
  await setups.act('systemd')
  const done = await settled(setups, 'done')
  expect(done.systemd).toBe(true)
  // wsl.conf kept line for line, systemd turned on in [boot] in place of what it said.
  const written = at.asked.find((one) => one.operation === 'root systemd')!
  const conf = Buffer.from(/^set -- 'systemd' '([^']+)'/.exec(written.input ?? '')![1]!, 'base64').toString()
  expect(conf).toBe('[network]\nhostname=box\n[boot]\nsystemd=true\ncommand=echo hi\n')
  // Restarted after it's written, before it's made ready again.
  const operations = at.asked.map((one) => one.operation)
  expect(operations.indexOf('terminate')).toBeGreaterThan(operations.indexOf('root systemd'))
  expect(operations.lastIndexOf('root prepare')).toBeGreaterThan(operations.indexOf('terminate'))
  expect(at.asked.find((one) => one.operation === 'terminate')?.args).toEqual(['--terminate', 'Ubuntu'])
  // Its keeper let go before the distro stops, so the one kept as it starts again is new rather than the one going.
  expect(at.letGo).toEqual(['Ubuntu'])
  expect(operations.indexOf('let go')).toBeLessThan(operations.indexOf('terminate'))
  expect(at.kept.at(-1)).toBe('Ubuntu')
})

it("says WSL's own troubles by WSL's codes, read from its UTF-16 words, with Try again only where it can help", async () => {
  const gone = distro({
    login: {
      code: 1,
      stderr: utf16('There is no distribution with the supplied name.\r\nError code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND\r\n'),
    },
  })
  const missing = gone.setups()
  missing.start({ distro: 'Ubuntu' })
  expect(await settled(missing, 'failed')).toMatchObject({ problem: 'WslDistroMissing', at: 0 })

  const off = distro({
    login: {
      code: 1,
      stderr: utf16(
        'WSL2 requires an update to its kernel component.\r\nError code: Wsl/Service/CreateInstance/HCS_E_HYPERV_NOT_INSTALLED\r\n',
      ),
    },
  })
  const notInstalled = off.setups()
  notInstalled.start({ distro: 'Ubuntu' })
  const failed = await settled(notInstalled, 'failed')
  expect(failed.problem).toBe('WslNotInstalled')
  expect(isFinal(failed.target, failed.problem)).toBe(true)

  // A distro that won't start: Try again, once WSL is restarted, may well help.
  const stuck = distro({ login: { code: 1, stderr: utf16('Error code: Wsl/Service/E_UNEXPECTED\r\n') } })
  const wontStart = stuck.setups()
  wontStart.start({ distro: 'Ubuntu' })
  const stopped = await settled(wontStart, 'failed')
  expect(stopped.problem).toBe('WslWontStart')
  expect(isFinal(stopped.target, stopped.problem)).toBe(false)
})

it('copies althar-host in from this PC by itself where the distro can’t download it, checked the same', async () => {
  // The distro has no setup until althar-host is copied in and installed from there.
  let uploaded = false
  const at = distro({
    ...goesThrough,
    status: () =>
      uploaded ? { stdout: hostStatus('done', finished) } : { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
    install: (_args, options) => {
      if (options.input?.includes("'install' 'upload'") !== true)
        return {
          code: 1,
          stdout: [looked, event('get', 'started', { bytes: 0, totalBytes: 1 }), event('get', 'failed', { code: 'CannotDownload' })].join(
            '\n',
          ),
        }
      uploaded = true
      return { stdout: [looked, event('setup', 'started', { detached: true })].join('\n') }
    },
    'prepare-upload': {
      stdout: [looked, event('get', 'started', { uploadId: 'Ab12Cd34', uploadPath: '/home/althar/up/archive.partial' })].join('\n'),
    },
    copy: {},
  })
  const setups = at.setups()
  setups.start({ distro: 'Ubuntu' })
  const done = await settled(setups, 'done')
  // No one asked: in a distro, a download that can't be had is copied from this PC at once.
  expect(done.upload).toBe(true)
  const copy = at.asked.find((one) => one.operation === 'copy')!
  expect(copy.args.slice(-2)).toEqual([join('/scratch/0', 'althar-host.tar.gz'), '/home/althar/up/archive.partial'])
  expect(at.asked.filter((one) => one.operation === 'install').at(-1)?.input).toContain(`'install' 'upload' '${release.sha256}'`)
})

it('refuses a distro by a name WSL could never have, and a setup in WSL off Windows', async () => {
  const at = distro(goesThrough)
  expect(() => at.setups().start({ distro: '../etc' })).toThrow()
  const { wsl: _wsl, ...offWindows } = at.system
  expect(() => workspaceSetups(offWindows, () => {}).start({ distro: 'Ubuntu' })).toThrow()
})
