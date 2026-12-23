// @vitest-environment node
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import { join } from 'node:path'
import { API_VERSION } from '@althar/contracts'
import { expect, it, vi } from 'vitest'

import type { WorkspaceSetup } from '../../../src/workspaces/workspaces'
import { authenticateRelease, findRelease, ReleaseProblem, type HostRelease } from '../../../src/main/workspaces/release'
import { workspaceSetups, loggedInWith, type Ran, type RunOptions, type SetupSystem } from '../../../src/main/workspaces/setup'

/*
 * Setting a workspace up over SSH, as main runs ssh.sh's protocol: a fake OpenSSH answers each operation as a server would,
 * and the setup is followed until the workspace answers, through its troubles.
 */

const HOME = `home_${'2'.repeat(32)}`
// Where the setup keeps itself in the profile, as the system's paths join it (backslashes on Windows).
const SAVED = join('/profile', 'home-setup.json')
const DEVICE = `dev_${'3'.repeat(32)}`
const KEY_BLOB = Buffer.from('server host key').toString('base64')
const LOGIN_BLOB = Buffer.from('login key').toString('base64')
const fingerprint = (blob: string) =>
  `SHA256:${createHash('sha256').update(Buffer.from(blob, 'base64')).digest('base64').replace(/=+$/, '')}`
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
const looked = (more: Record<string, unknown> = {}) =>
  [
    event('reach', 'started'),
    event('reach', 'done'),
    event('look', 'started'),
    event('look', 'done', {
      os: 'linux',
      arch: 'x64',
      freeKiB: 22_020_096,
      git: true,
      login: 'deploy',
      root: false,
      linger: true,
      ...more,
    }),
  ].join('\n')
const hostStatus = (state: string, events: string[]) =>
  JSON.stringify({ protocol: 1, state, events: events.map((one) => JSON.parse(one) as unknown), rawOutput: '' })
const finished = [
  event('setup', 'started'),
  event('setup', 'done', { homeId: HOME }),
  event('start', 'started'),
  event('start', 'done'),
  event('identity', 'started'),
  event('identity', 'done', { homeId: HOME, hostDeviceId: DEVICE, version: '0.14.2', apiVersion: API_VERSION }),
]

type Answer = Partial<Ran> | ((args: ReadonlyArray<string>, options: RunOptions) => Partial<Ran> | Promise<Partial<Ran>>)
/** A server, by what's asked of it: the operation ssh.sh is given (probe, status…), or another program (ssh-keyscan…). */
const server = (given: Record<string, Answer | Answer[]>) => {
  // Each server answers from its own copy: a list is used up as it's asked.
  const answers = Object.fromEntries(Object.entries(given).map(([key, value]) => [key, Array.isArray(value) ? [...value] : value]))
  const asked: Array<{ program: string; args: ReadonlyArray<string>; operation: string }> = []
  const files = new Map<string, string>()
  const scratches: Array<{ path: string; removed: boolean }> = []
  const system: SetupSystem = {
    run: async (program, args, options) => {
      const remote = args.at(-1) ?? ''
      const operation =
        program !== 'ssh' ? program : args[0] === '-G' ? 'resolve' : (/^sh -s -- '([a-z-]+)'/.exec(remote)?.[1] ?? 'unknown')
      asked.push({ program, args, operation })
      const listed = answers[operation]
      const answer = Array.isArray(listed) ? (listed.length > 1 ? listed.shift() : listed[0]) : listed
      if (answer === undefined) throw new Error(`Nothing answers ${operation}`)
      const ran = { code: 0, stdout: '', stderr: '', ...(typeof answer === 'function' ? await answer(args, options) : answer) }
      for (const line of ran.stdout.split('\n')) options.line?.(line)
      return ran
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
    scratch: async () => {
      const made = { path: `/scratch/${scratches.length}`, removed: false }
      scratches.push(made)
      return {
        path: made.path,
        remove: async () => {
          made.removed = true
        },
      }
    },
  }
  const told: Array<WorkspaceSetup | null> = []
  return { system, asked, files, told, scratches, setups: () => workspaceSetups(system, (setup) => told.push(setup)) }
}
const settled = async (setups: ReturnType<ReturnType<typeof server>['setups']>, phase: WorkspaceSetup['phase']) => {
  await vi.waitFor(async () => expect((await setups.state())?.phase).toBe(phase))
  return (await setups.state())!
}
const goesThrough = {
  probe: { stdout: looked() },
  status: [{ code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) }, { stdout: hostStatus('done', finished) }],
  install: {
    stdout: [
      looked(),
      event('get', 'started', { bytes: 0, totalBytes: release.bytes }),
      event('get', 'progress', { bytes: 20_000_000, totalBytes: release.bytes }),
      event('get', 'done', { bytes: release.bytes, totalBytes: release.bytes }),
      event('setup', 'started', { detached: true }),
    ].join('\n'),
  },
}

it('sets a workspace up step by step, downloading the verified release on the server, and follows it until the workspace answers', async () => {
  const at = server(goesThrough)
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test', port: 2222 })
  // At once, before the server says anything.
  expect(at.told[0]).toMatchObject({ phase: 'running', at: 0, target: { target: 'deploy@vps.test' } })
  const done = await settled(setups, 'done')
  // The workspace it made, as the server says: what the window's own check must find there.
  expect(done).toMatchObject({
    at: 5,
    version: '0.14.2',
    facts: { arch: 'x64', git: true },
    identity: { workspaceId: HOME, hostDeviceId: DEVICE },
  })
  expect(at.told.some((one) => one?.progress?.bytes === 20_000_000)).toBe(true)
  const install = at.asked.find((one) => one.operation === 'install')!
  // Strict host keys, the person's own port, and the release's digest, sizes and signed envelope, each quoted.
  expect(install.args).toEqual(expect.arrayContaining(['-oBatchMode=yes', '-oStrictHostKeyChecking=yes', '-p', '2222', 'deploy@vps.test']))
  expect(install.args.at(-1)).toBe(
    `sh -s -- 'install' 'download' '${release.sha256}' '${release.bytes}' '${release.unpackedBytes}' '${release.url}' '${Buffer.from(release.envelope).toString('base64')}' '${Buffer.from(release.key).toString('base64')}'`,
  )
  expect(at.system.release).toHaveBeenCalledWith('x64', expect.any(AbortSignal))
  expect(done.log).toContain(`althar-host status: ready, ${HOME}`)
  // Kept until it's connected or dismissed, so a restart of Althar opens on it.
  expect(JSON.parse(at.files.get(SAVED)!)).toMatchObject({ at: 5, target: { target: 'deploy@vps.test' } })
  await setups.act('dismiss')
  expect(at.told.at(-1)).toBeNull()
  await vi.waitFor(() => expect(at.files.has(SAVED)).toBe(false))
})

it('makes the window the owner of the workspace it set up, once it answers and before the window is told it’s done', async () => {
  const at = server(goesThrough)
  const phases: Array<string | undefined> = []
  const claim = vi.fn(async () => {
    phases.push(...at.told.map((one) => one?.phase))
    return true
  })
  const setups = workspaceSetups({ ...at.system, claim }, (setup) => at.told.push(setup))
  setups.start({ target: 'deploy@vps.test', port: 2222 })
  await settled(setups, 'done')
  expect(claim).toHaveBeenCalledExactlyOnceWith({ target: 'deploy@vps.test', port: 2222 }, HOME, expect.any(AbortSignal))
  expect(phases).not.toContain('done')
})

it('asks the person to trust a server’s key seen the first time, keeps it in known_hosts, and goes on', async () => {
  const at = server({
    ...goesThrough,
    probe: [
      {
        code: 255,
        stderr: 'No ED25519 host key is known for vps.test and you have requested strict checking.\nHost key verification failed.',
      },
      { stdout: looked() },
    ],
    resolve: { stdout: 'hostname vps.test\nport 22\nuserknownhostsfile /home/me/.ssh/known_hosts /home/me/.ssh/known_hosts2\n' },
    'ssh-keyscan': { stdout: `vps.test ssh-rsa ${LOGIN_BLOB}\nvps.test ssh-ed25519 ${KEY_BLOB}\n` },
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  const asking = await settled(setups, 'trust')
  expect(asking.hostKey).toEqual({ host: 'vps.test', type: 'ED25519', fingerprint: fingerprint(KEY_BLOB) })
  expect(at.files.has('/home/me/.ssh/known_hosts')).toBe(false)
  await setups.act('trust')
  expect(at.files.get('/home/me/.ssh/known_hosts')).toBe(`vps.test ssh-ed25519 ${KEY_BLOB}\n`)
  await settled(setups, 'done')
})

const firstTime = {
  ...goesThrough,
  probe: [
    {
      code: 255,
      stderr: 'No ED25519 host key is known for vps.test and you have requested strict checking.\nHost key verification failed.',
    },
    { stdout: looked() },
  ],
  resolve: { stdout: 'hostname vps.test\nport 22\nuserknownhostsfile /home/me/.ssh/known_hosts\n' },
  'ssh-keyscan': { stdout: `vps.test ssh-ed25519 ${KEY_BLOB}\n` },
}

it('stops on a trouble it can be tried again from where the key can’t be kept', async () => {
  const at = server(firstTime)
  const setups = workspaceSetups({ ...at.system, appendFile: () => Promise.reject(new Error('EACCES: permission denied')) }, (one) =>
    at.told.push(one),
  )
  setups.start({ target: 'deploy@vps.test' })
  await settled(setups, 'trust')
  await setups.act('trust')
  const failed = (await setups.state())!
  expect(failed).toMatchObject({ phase: 'failed', problem: 'KnownHostsUnwritable' })
  expect(failed.log.at(-1)).toContain('EACCES')
})

it('leaves a setup stopped while its key was being kept stopped, rather than going on with it', async () => {
  const at = server(firstTime)
  let kept: (() => void) | undefined
  const setups = workspaceSetups({ ...at.system, appendFile: () => new Promise<void>((resolve) => (kept = resolve)) }, (one) =>
    at.told.push(one),
  )
  setups.start({ target: 'deploy@vps.test' })
  await settled(setups, 'trust')
  const trusting = setups.act('trust')
  await vi.waitFor(() => expect(kept).toBeDefined())
  await setups.act('stop')
  kept!()
  await trusting
  expect((await setups.state())?.phase).toBe('stopped')
  expect(at.asked.filter((one) => one.operation === 'probe')).toHaveLength(1)
})

it('stops on keys the server turns down, and Try again picks up from there', async () => {
  const at = server({
    ...goesThrough,
    probe: [{ code: 255, stderr: 'deploy@vps.test: Permission denied (publickey).' }, { stdout: looked() }],
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  const failed = await settled(setups, 'failed')
  expect(failed).toMatchObject({ problem: 'AuthFailed', at: 0 })
  expect(failed.log).toContain('deploy@vps.test: Permission denied (publickey).')
  await setups.act('resume')
  await settled(setups, 'done')
})

it('makes the workspace a user of its own as root, with the key that logged in, and reaches it as althar from then on', async () => {
  const at = server({
    ...goesThrough,
    probe: [
      {
        stdout: looked({ root: true, login: 'root' }),
        // Another key accepted first, whose signing failed: the one that logged in came after it.
        stderr: [
          `debug1: Offering public key: me@old RSA ${fingerprint(KEY_BLOB)} agent`,
          `debug1: Server accepts key: me@old RSA ${fingerprint(KEY_BLOB)} agent`,
          'sign_and_send_pubkey: signing failed for RSA "me@old" from agent: agent refused operation',
          `debug1: Offering public key: me@laptop ED25519 ${fingerprint(LOGIN_BLOB)} agent`,
          `debug1: Server accepts key: me@laptop ED25519 ${fingerprint(LOGIN_BLOB)} agent`,
          'Authenticated to vps.test ([203.0.113.4]:22) using "publickey".',
        ].join('\n'),
      },
      { stdout: looked() },
    ],
    resolve: { stdout: 'hostname vps.test\nidentityfile ~/.ssh/id_ed25519\n' },
    'ssh-add': { stdout: `ssh-rsa ${KEY_BLOB} other\nssh-ed25519 ${LOGIN_BLOB} me@laptop\n` },
    'root-login': {
      stdout: [looked({ root: true }), event('setup', 'started'), event('setup', 'done', { login: 'althar', linger: true })].join('\n'),
    },
  })
  const setups = at.setups()
  setups.start({ target: 'root@vps.test' })
  const done = await settled(setups, 'done')
  expect(done).toMatchObject({ madeUser: true, target: { target: 'althar@vps.test' } })
  expect(at.asked.find((one) => one.operation === 'root-login')!.args.at(-1)).toBe(`sh -s -- 'root-login' 'ssh-ed25519 ${LOGIN_BLOB}'`)
  expect(at.asked.find((one) => one.operation === 'install')!.args).toContain('althar@vps.test')
})

it('gives althar only the key that logged in, and stops where it can’t tell which that was', async () => {
  const at = server({
    ...goesThrough,
    // Logged in with a key whose .pub isn't there, while the agent holds another.
    probe: {
      stdout: looked({ root: true, login: 'root' }),
      stderr: [
        `debug1: Server accepts key: /home/me/.ssh/deploy ED25519 ${fingerprint(LOGIN_BLOB)} explicit`,
        'debug1: Authentication succeeded (publickey).',
      ].join('\n'),
    },
    resolve: { stdout: 'hostname vps.test\nidentityfile ~/.ssh/deploy\n' },
    'ssh-add': { stdout: `ssh-ed25519 ${KEY_BLOB} other\n` },
  })
  const setups = at.setups()
  setups.start({ target: 'root@vps.test' })
  expect(await settled(setups, 'failed')).toMatchObject({ problem: 'NoPublicKey', at: 1, madeUser: false })
  expect(at.asked.some((one) => one.operation === 'root-login')).toBe(false)
})

it('reads the key a login finished with only where OpenSSH’s log says so for sure', () => {
  const accepts = (blob: string) => `debug1: Server accepts key: me ED25519 ${fingerprint(blob)} agent`
  const done = 'Authenticated to vps.test ([203.0.113.4]:22) using "publickey".'
  expect(loggedInWith([accepts(KEY_BLOB), accepts(LOGIN_BLOB), done].join('\n'))).toBe(fingerprint(LOGIN_BLOB))
  expect(loggedInWith([accepts(LOGIN_BLOB), 'debug1: Authentication succeeded (publickey).'].join('\n'))).toBe(fingerprint(LOGIN_BLOB))
  // Accepted, but never logged in with it.
  expect(loggedInWith(accepts(LOGIN_BLOB))).toBeUndefined()
  // Its signing failed, and the login finished some other way.
  expect(
    loggedInWith([accepts(LOGIN_BLOB), 'sign_and_send_pubkey: signing failed for ED25519 "me" from agent', done].join('\n')),
  ).toBeUndefined()
  // Two keys needed: neither alone logs in.
  expect(
    loggedInWith([accepts(KEY_BLOB), 'Authenticated using "publickey" with partial success.', accepts(LOGIN_BLOB), done].join('\n')),
  ).toBeUndefined()
  expect(
    loggedInWith([accepts(LOGIN_BLOB), 'Authenticated to vps.test ([203.0.113.4]:22) using "keyboard-interactive".'].join('\n')),
  ).toBeUndefined()
})

it('finds the release before it makes a root login’s user, so a server it can’t finish is left as it was', async () => {
  const at = server({ ...goesThrough, probe: { stdout: looked({ root: true, login: 'root' }) } })
  vi.mocked(at.system.release).mockRejectedValue(new ReleaseProblem('NoRelease'))
  const setups = at.setups()
  setups.start({ target: 'root@vps.test' })
  expect(await settled(setups, 'failed')).toMatchObject({ problem: 'NoRelease', at: 2, madeUser: false })
  expect(at.asked.map((one) => one.operation)).toEqual(['probe'])
})

it('sends althar-host from this computer where the server can’t download it', async () => {
  const at = server({
    ...goesThrough,
    install: [
      {
        code: 1,
        stdout: [looked(), event('get', 'started', { bytes: 0, totalBytes: 1 }), event('get', 'failed', { code: 'CannotDownload' })].join(
          '\n',
        ),
      },
      { stdout: [looked(), event('get', 'done'), event('setup', 'started', { detached: true })].join('\n') },
    ],
    status: [
      { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
      { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
      { stdout: hostStatus('done', finished) },
    ],
    'prepare-upload': {
      stdout: [looked(), event('get', 'started', { uploadId: 'Ab12Cd34', uploadPath: '/home/deploy/up/archive.partial' })].join('\n'),
    },
    sftp: { code: 0 },
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  expect(await settled(setups, 'failed')).toMatchObject({ problem: 'CannotDownload', at: 2 })
  await setups.act('upload')
  const done = await settled(setups, 'done')
  expect(done.upload).toBe(true)
  const sftp = at.asked.find((one) => one.program === 'sftp')!
  expect(sftp.args).toEqual(expect.arrayContaining(['-b', '-', '-oStrictHostKeyChecking=yes', 'deploy@vps.test']))
  expect(
    at.asked
      .filter((one) => one.operation === 'install')
      .at(-1)!
      .args.at(-1),
  ).toContain(`'install' 'upload' '${release.sha256}'`)
  // Fetched into a folder of its own, sent from there, and the folder gone after.
  expect(at.system.fetchArchive).toHaveBeenCalledWith(
    release,
    join('/scratch/0', 'althar-host.tar.gz'),
    expect.any(Function),
    expect.any(AbortSignal),
  )
  expect(at.scratches).toEqual([{ path: '/scratch/0', removed: true }])
})

it('takes the folder away when sending stops partway', async () => {
  const at = server({
    ...goesThrough,
    status: { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
    install: {
      code: 1,
      stdout: [looked(), event('get', 'started', { bytes: 0, totalBytes: 1 }), event('get', 'failed', { code: 'CannotDownload' })].join(
        '\n',
      ),
    },
    'prepare-upload': {
      stdout: [looked(), event('get', 'started', { uploadId: 'Ab12Cd34', uploadPath: '/home/deploy/up/archive.partial' })].join('\n'),
    },
  })
  vi.mocked(at.system.fetchArchive).mockRejectedValue(new Error('The release did not match its signed digest.'))
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  await settled(setups, 'failed')
  await setups.act('upload')
  await vi.waitFor(async () => expect((await setups.state())?.problem).toBe('UploadFailed'))
  expect(at.scratches).toEqual([{ path: '/scratch/0', removed: true }])
})

it('follows a transfer the server is still running after the connection drops, rather than starting it again', async () => {
  const transferring = (bytes: number) =>
    [event('get', 'started', { bytes: 0, totalBytes: release.bytes }), event('get', 'progress', { bytes, totalBytes: release.bytes })].join(
      '\n',
    )
  const at = server({
    ...goesThrough,
    install: [
      // Dropped partway through the download, which goes on there and holds the server's lock.
      { code: 255, stdout: [looked(), transferring(10_000_000)].join('\n'), stderr: 'Connection to vps.test closed by remote host.' },
      { code: 1, stdout: [looked(), event('get', 'failed', { code: 'LockHeld' })].join('\n') },
    ],
    status: [
      { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
      { stdout: transferring(10_000_000) },
      { stdout: transferring(30_000_000) },
      { stdout: hostStatus('running', finished.slice(0, 2)) },
      { stdout: hostStatus('done', finished) },
    ],
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  await settled(setups, 'done')
  expect(at.told.some((one) => one?.progress?.bytes === 30_000_000)).toBe(true)
  expect(at.told.some((one) => one?.problem === 'LockHeld')).toBe(false)
  expect(at.asked.filter((one) => one.operation === 'install')).toHaveLength(2)
})

it('stops on the trouble a transfer it follows ends with, rather than starting another', async () => {
  const transferring = [
    event('get', 'started', { bytes: 0, totalBytes: release.bytes }),
    event('get', 'progress', { bytes: 10, totalBytes: release.bytes }),
  ]
  const at = server({
    ...goesThrough,
    install: [
      { code: 255, stdout: [looked(), ...transferring].join('\n'), stderr: 'Connection to vps.test closed by remote host.' },
      { code: 1, stdout: [looked(), event('get', 'failed', { code: 'LockHeld' })].join('\n') },
    ],
    status: [
      { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
      { stdout: transferring.join('\n') },
      // The server couldn't fetch it after all: the way out is sending it from here.
      { code: 1, stdout: [...transferring, event('get', 'failed', { code: 'CannotDownload' })].join('\n') },
    ],
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  expect(await settled(setups, 'failed')).toMatchObject({ problem: 'CannotDownload', at: 2 })
  expect(at.asked.filter((one) => one.operation === 'install')).toHaveLength(2)
})

it('stops where a finished setup doesn’t say which workspace it made', async () => {
  const at = server({
    ...goesThrough,
    status: [
      { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
      { stdout: hostStatus('done', [...finished.slice(0, -1), event('identity', 'done', { homeId: HOME })]) },
    ],
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  expect(await settled(setups, 'failed')).toMatchObject({ problem: 'IdentityMismatch', at: 5 })
})

it('reconnects when the connection drops while it follows the setup, which goes on there', async () => {
  const at = server({
    ...goesThrough,
    status: [
      { code: 1, stdout: event('setup', 'failed', { code: 'SetupNotFound' }) },
      { code: 255, stderr: 'Connection to vps.test closed by remote host.' },
      { stdout: hostStatus('running', finished.slice(0, 2)) },
      { stdout: hostStatus('done', finished) },
    ],
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  await settled(setups, 'done')
  expect(at.told.some((one) => one?.phase === 'reconnecting')).toBe(true)
})

it('stops where a server can’t keep a workspace, with nothing to try again', async () => {
  const at = server({
    probe: {
      code: 1,
      stdout: [event('reach', 'done'), event('look', 'started'), event('look', 'failed', { code: 'NoSystemd' })].join('\n'),
    },
  })
  const setups = at.setups()
  setups.start({ target: 'deploy@box.test' })
  expect(await settled(setups, 'failed')).toMatchObject({ problem: 'NoSystemd', at: 1 })
  await setups.act('resume')
  expect((await setups.state())?.phase).toBe('failed')
})

it('opens on a setup Althar quit partway through, and resumes it from what the server has', async () => {
  // The server finishes once it's resumed there.
  let resumed = false
  const at = server({
    ...goesThrough,
    status: () => ({ stdout: resumed ? hostStatus('done', finished) : hostStatus('interrupted', finished.slice(0, 2)) }),
    resume: () => {
      resumed = true
      return { stdout: '' }
    },
  })
  at.files.set(SAVED, JSON.stringify({ target: { target: 'deploy@vps.test' }, at: 3, madeUser: false, upload: false }))
  const setups = at.setups()
  expect(await setups.state()).toMatchObject({ phase: 'stopped', at: 3 })
  await setups.act('resume')
  await settled(setups, 'done')
  expect(resumed).toBe(true)
  expect(at.asked.some((one) => one.operation === 'install')).toBe(false)
})

it('stops at once, keeping what it did, and a stopped setup resumes', async () => {
  // The server takes its time to answer, until it's stopped.
  const slow = (_args: ReadonlyArray<string>, options: RunOptions) =>
    new Promise<Partial<Ran>>((resolve) => options.signal.addEventListener('abort', () => resolve({ code: 255 }), { once: true }))
  const at = server({ ...goesThrough, probe: [slow, { stdout: looked() }] })
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test' })
  await setups.act('stop')
  expect(at.told.at(-1)?.phase).toBe('stopped')
  await setups.act('resume')
  await settled(setups, 'done')
})

it('sets up where althar-host always goes, not at a launcher or profile given for connecting', async () => {
  const at = server(goesThrough)
  const setups = at.setups()
  setups.start({ target: 'deploy@vps.test', launcher: '/opt/other/launcher', profile: '/srv/other', port: 2222 })
  expect((await settled(setups, 'done')).target).toEqual({ target: 'deploy@vps.test', port: 2222 })
})

it('refuses a target that isn’t an SSH host', () => {
  const at = server({})
  expect(() => at.setups().start({ target: 'host; rm -rf ~' })).toThrow()
})

const signed = (manifest: Record<string, unknown>) => {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519')
  const pem = publicKey.export({ type: 'spki', format: 'pem' }).toString()
  const payload = Buffer.from(JSON.stringify(manifest))
  const keyId = createHash('sha256')
    .update(publicKey.export({ type: 'spki', format: 'der' }))
    .digest('hex')
  const envelope = Buffer.from(
    JSON.stringify({
      format: 1,
      keyId,
      payload: payload.toString('base64url'),
      signature: sign(null, payload, privateKey).toString('base64url'),
    }),
  )
  return { pem, envelope }
}
const manifest = {
  format: 1,
  version: '0.14.2',
  sequence: 3,
  publishedAt: '2025-11-01T00:00:00.000Z',
  expiresAt: '2026-05-01T00:00:00.000Z',
  platform: 'linux',
  apiVersion: API_VERSION,
  storage: 'c'.repeat(64),
  arch: 'x64',
  archive: { url: 'https://example.test/a.tar.gz', sha256: 'b'.repeat(64), bytes: 40_000_000 },
  unpackedBytes: 120_000_000,
}
const now = Date.parse('2026-01-20T00:00:00.000Z')

it('authenticates a release only under a pinned key, for the server’s architecture, while it’s fresh', () => {
  const { pem, envelope } = signed(manifest)
  expect(authenticateRelease(envelope, [pem], 'x64', now)).toMatchObject({ version: '0.14.2', sha256: 'b'.repeat(64), bytes: 40_000_000 })
  const other = signed(manifest)
  expect(() => authenticateRelease(envelope, [other.pem], 'x64', now)).toThrow(/failed its check/)
  expect(() => authenticateRelease(envelope, [pem], 'arm64', now)).toThrow(/failed its check/)
  expect(() => authenticateRelease(envelope, [pem], 'x64', Date.parse('2026-06-01T00:00:00.000Z'))).toThrow(/failed its check/)
  const tampered = Buffer.from(
    envelope
      .toString()
      .replace(/"payload":"[^"]+"/, `"payload":"${Buffer.from(JSON.stringify({ ...manifest, version: '9.9.9' })).toString('base64url')}"`),
  )
  expect(() => authenticateRelease(tampered, [pem], 'x64', now)).toThrow(/failed its check/)
  const plain = signed({ ...manifest, archive: { ...manifest.archive, url: 'http://example.test/a.tar.gz' } })
  expect(() => authenticateRelease(plain.envelope, [plain.pem], 'x64', now)).toThrow(/failed its check/)
})

it('finds the newest host release on GitHub, and says there’s none where no key is pinned or none is published', async () => {
  const { pem, envelope } = signed(manifest)
  const fetcher = vi.fn(async (url: string) =>
    new URL(url).host === 'api.github.com'
      ? Response.json([
          {
            tag_name: 'v0.9.0',
            draft: false,
            prerelease: false,
            assets: [{ name: 'althar-host-linux-x64.json', browser_download_url: 'https://x.test/desktop' }],
          },
          {
            tag_name: 'host-v0.14.3',
            draft: true,
            prerelease: false,
            assets: [{ name: 'althar-host-linux-x64.json', browser_download_url: 'https://x.test/draft' }],
          },
          {
            tag_name: 'host-v0.14.2',
            draft: false,
            prerelease: false,
            assets: [{ name: 'althar-host-linux-x64.json', browser_download_url: 'https://x.test/ok' }],
          },
        ])
      : new Response(url === 'https://x.test/ok' ? envelope : 'no'),
  )
  const signal = new AbortController().signal
  expect(await findRelease('x64', { keys: [pem], fetch: fetcher, now: () => now }, signal)).toMatchObject({ version: '0.14.2' })
  expect(fetcher).toHaveBeenLastCalledWith('https://x.test/ok', expect.anything())
  await expect(findRelease('x64', { keys: [], fetch: fetcher, now: () => now }, signal)).rejects.toMatchObject({ code: 'NoRelease' })
  await expect(findRelease('arm64', { keys: [pem], fetch: fetcher, now: () => now }, signal)).rejects.toMatchObject({ code: 'NoRelease' })
})

it('sets a workspace up from the newest release this app speaks to, and says when only newer ones are published', async () => {
  const keys = generateKeyPairSync('ed25519')
  const pem = keys.publicKey.export({ type: 'spki', format: 'pem' }).toString()
  const envelopeOf = (body: typeof manifest) => {
    const payload = Buffer.from(JSON.stringify(body))
    const signature = sign(null, payload, keys.privateKey)
    return Buffer.from(
      JSON.stringify({
        format: 1,
        keyId: createHash('sha256')
          .update(keys.publicKey.export({ type: 'spki', format: 'der' }))
          .digest('hex'),
        payload: payload.toString('base64url'),
        signature: signature.toString('base64url'),
      }),
    )
  }
  const envelopes: Record<string, Buffer> = {
    'https://x.test/next': envelopeOf({ ...manifest, version: '0.15.0', apiVersion: API_VERSION + 1 }),
    'https://x.test/ok': envelopeOf(manifest),
  }
  const listing = (urls: ReadonlyArray<string>) =>
    urls.map((url, index) => ({
      tag_name: `host-v0.${15 - index}.0`,
      draft: false,
      prerelease: false,
      assets: [{ name: 'althar-host-linux-x64.json', browser_download_url: url }],
    }))
  const source = (urls: ReadonlyArray<string>) => ({
    keys: [pem],
    now: () => now,
    fetch: async (url: string) =>
      new URL(url).host === 'api.github.com'
        ? Response.json(listing(urls))
        : new Response(new Uint8Array(envelopes[url] ?? Buffer.from('no'))),
  })
  const signal = new AbortController().signal
  expect(await findRelease('x64', source(['https://x.test/next', 'https://x.test/ok']), signal, API_VERSION)).toMatchObject({
    version: '0.14.2',
  })
  // An update asks for the newest whatever it serves, so the window can say it needs a newer app.
  expect(await findRelease('x64', source(['https://x.test/next', 'https://x.test/ok']), signal)).toMatchObject({ version: '0.15.0' })
  await expect(findRelease('x64', source(['https://x.test/next']), signal, API_VERSION)).rejects.toMatchObject({ code: 'NeedsNewerApp' })
})
