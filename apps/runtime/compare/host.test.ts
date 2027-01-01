import { execFile, execFileSync, spawn } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, relative } from 'node:path'

import { API_VERSION } from '@althar/contracts'
import { afterAll, beforeAll, describe, expect, it } from '@effect/vitest'

import { program } from './compare'
import { folder } from './folders'

/*
 * The workspace on a server, of either program: `althar-host` (apps/host) and `althar-runtime` started with a command
 * (apps/runtime/crates/host), each asked the same on a computer of its own, which says the same, ends with the same code and
 * leaves the same files. Then one profile, which each serves after the other.
 *
 * Nothing of this computer's is reached: each has a home of its own, a PATH with only what it may start, and systemd's
 * commands there only write down what they were asked.
 */
const host = join(import.meta.dirname, '../../host')
const bundle = join(host, 'dist/althar-host.js')

type Which = 'typescript' | 'rust'
const command = (which: Which): readonly [string, ...ReadonlyArray<string>] => (which === 'rust' ? [program()] : [process.execPath, bundle])

const stops: Array<() => void> = []
afterAll(() => {
  for (const stop of stops) stop()
})

/** A server of its own, with a home, a repository in it and systemd's commands. */
const server = () => {
  const root = folder('host')
  const bin = join(root, 'bin')
  mkdirSync(bin)
  const fake = (name: string, script: string) => {
    writeFileSync(join(bin, name), `#!/bin/sh\n${script}\n`)
    chmodSync(join(bin, name), 0o755)
  }
  fake('systemctl', `echo "systemctl $*" >> ${root}/asked; [ ! -e ${root}/refuses ]`)
  fake('systemd-notify', `echo "systemd-notify $* to $NOTIFY_SOCKET" | sed 's/pid=[0-9]*/pid=PID/' >> ${root}/asked`)
  // What the account's terminal has beside what the service is given.
  fake('login-shell', `PATH=${bin}:/usr/bin:/bin:/from/the/shell; export PATH; echo said as it starts; eval "$4"`)
  const repository = join(root, 'repository')
  const git = (...args: ReadonlyArray<string>) =>
    execFileSync('git', ['-c', 'user.name=Ada', '-c', 'user.email=ada@example.test', ...args], { cwd: repository })
  mkdirSync(repository)
  git('init', '--quiet', '--initial-branch=main')
  git('commit', '--quiet', '--allow-empty', '--message', 'One')
  const env = {
    HOME: root,
    PATH: `${bin}:/usr/bin:/bin`,
    SHELL: join(bin, 'login-shell'),
    LANG: 'C.UTF-8',
    TMPDIR: root,
    XDG_CONFIG_HOME: join(root, 'config'),
  }
  const profile = join(root, 'profile')
  const at = ['--profile', profile, '--key-file', join(root, 'keys/master')]
  /** What a program said, as either may: its own ids, its process and its own log's lines left out. */
  const plain = (said: string) =>
    said
      .split('\n')
      .filter((line) => !line.startsWith('{"message"') && !line.startsWith('{"level"'))
      .join('\n')
      .replaceAll(root, '<root>')
      .replaceAll(/"[^"\n]*" "[^"\n]*althar-host\.js"|"[^"\n]*althar-runtime[^"\n]*"/g, '<program>')
      .replaceAll(/\b(home|dev|proj)_[0-9a-f]{32}\b/g, '<$1>')
      .replaceAll(/"pid":\d+/g, '"pid":0')
  const run = (which: Which, args: ReadonlyArray<string>, more: Readonly<Record<string, string>> = {}) =>
    new Promise<{ readonly code: unknown; readonly out: string; readonly err: string }>((resolve) => {
      const [file, ...first] = command(which)
      execFile(file, [...first, ...args, ...at], { env: { ...env, ...more }, timeout: 120_000 }, (error, out, err) =>
        resolve({ code: error === null ? 0 : error.code, out: plain(out), err: plain(err) }),
      )
    })
  const serve = (which: Which, more: Readonly<Record<string, string>> = {}) => {
    const [file, ...first] = command(which)
    const child = spawn(file, [...first, 'serve', ...at, '--json'], { env: { ...env, ...more }, stdio: ['ignore', 'pipe', 'pipe'] })
    stops.push(() => child.kill('SIGKILL'))
    let [out, log] = ['', '']
    child.stderr.on('data', (data: Buffer) => (log += data.toString()))
    const ended = new Promise<unknown>((resolve) => child.once('exit', (code, signal) => resolve(code ?? signal)))
    const ready = new Promise<string>((resolve, reject) => {
      child.stdout.on('data', (data: Buffer) => {
        out += data.toString()
        if (out.includes('\n')) resolve(out)
      })
      void ended.then((code) => reject(new Error(`The workspace ended with ${String(code)} before it was ready: ${log}`)))
    })
    const stop = async (signal: NodeJS.Signals = 'SIGTERM') => {
      child.kill(signal)
      return ended
    }
    return { ready, stop, log: () => log }
  }
  /** Every file of the server's, with who may read it: not what a store keeps of its own, nor what is made beside it once there is time. */
  const files = (within = root): ReadonlyArray<string> =>
    readdirSync(within, { withFileTypes: true }).flatMap((entry) => {
      const path = join(within, entry.name)
      if (path === repository || path === bin || /-wal$|-shm$|-journal$|^kept-room$|^model-facts/.test(entry.name)) return []
      const said = `${relative(root, path)} ${(statSync(path).mode & 0o777).toString(8)}`
      return entry.isDirectory() ? [said, ...files(path)] : [said]
    })
  const asked = () => (existsSync(join(root, 'asked')) ? plain(readFileSync(join(root, 'asked'), 'utf8')) : '')
  return { root, profile, repository, run, serve, files: () => [...files()].sort(), asked, plain }
}

describe.skipIf(process.platform !== 'linux')('the workspace on a server', () => {
  beforeAll(() => {
    const vite = createRequire(join(host, 'package.json')).resolve('vite-plus/package.json')
    execFileSync(process.execPath, [join(vite, '../bin/vp'), 'build'], { cwd: host, stdio: 'ignore' })
    program()
  })

  /** One thing after another asked of a program on a server of its own, and what came of each. */
  const both = async (play: (which: Which, on: ReturnType<typeof server>) => Promise<unknown>) => {
    const [typescript, rust] = [await play('typescript', server()), await play('rust', server())]
    expect(rust).toEqual(typescript)
    return typescript
  }

  it('says, does and leaves the same as it is set up, served and stopped', async () => {
    await both(async (which, on) => {
      const said: Array<unknown> = []
      const asks = async (...args: ReadonlyArray<string>) => said.push([on.plain(args.join(' ')), await on.run(which, args)])
      await asks('status', '--json')
      await asks('serve')
      await asks('install-service')
      said.push(on.files())
      await asks('init', '--json', '--project', on.repository)
      await asks('init')
      await asks('init', '--project', join(on.root, 'nowhere'))
      said.push(on.files())
      const serving = on.serve(which, { NOTIFY_SOCKET: '/run/made-up/notify' })
      said.push(on.plain(await serving.ready), on.asked())
      // A service that is up holds its profile; its operator sees it, whoever has its key.
      await asks('status', '--json')
      await asks('status', '--wait')
      await asks('serve')
      await asks('init')
      const endpoint = JSON.parse(readFileSync(join(on.profile, 'api/endpoint.json'), 'utf8')) as Record<string, unknown>
      said.push(
        Object.keys(endpoint),
        on.files().filter((file) => !file.startsWith('althar-api-')),
      )
      said.push(await serving.stop())
      said.push(on.files())
      await asks('status')
      const again = on.serve(which)
      await again.ready
      said.push(await again.stop('SIGINT'), on.asked())
      return said
    })
  })

  it('installs its service as the other does, and never over another’s', async () => {
    await both(async (which, on) => {
      const said: Array<unknown> = []
      const unit = join(on.root, 'config/systemd/user/althar-host.service')
      const asks = async (...args: ReadonlyArray<string>) => {
        said.push([on.plain(args.join(' ')), await on.run(which, args), existsSync(unit) ? on.plain(readFileSync(unit, 'utf8')) : null])
      }
      await asks('init')
      await asks('install-service', '--json')
      await asks('install-service', '--start')
      await asks('install-service', '--service-name', 'another')
      await asks('install-service', '--encrypted-credential', join(on.root, 'keys/sealed'))
      writeFileSync(join(on.root, 'keys/sealed'), 'sealed by the system', { mode: 0o600 })
      await asks('install-service', '--encrypted-credential', join(on.root, 'keys/sealed'))
      await asks('install-service', '--encrypted-credential', join(on.root, 'keys/100% sealed\\'))
      writeFileSync(join(on.root, 'refuses'), '')
      await asks('install-service')
      writeFileSync(unit, '[Service]\nExecStart=/unrelated\n')
      await asks('install-service')
      said.push(on.asked(), on.files())
      return said
    })
  })

  it('refuses the same of a profile that isn’t as it was left', async () => {
    await both(async (which, on) => {
      const said: Array<unknown> = []
      const asks = async (...args: ReadonlyArray<string>) => said.push([on.plain(args.join(' ')), await on.run(which, args)])
      await asks('init')
      const key = join(on.root, 'keys/master')
      const kept = readFileSync(key)
      for (const [spoilt, mend] of [
        [() => chmodSync(on.profile, 0o755), () => chmodSync(on.profile, 0o700)],
        [() => chmodSync(key, 0o640), () => chmodSync(key, 0o600)],
        [() => writeFileSync(key, Buffer.alloc(32, 7)), () => writeFileSync(key, kept)],
        [() => writeFileSync(key, kept.subarray(1)), () => writeFileSync(key, kept)],
        [() => writeFileSync(join(on.profile, 'althar.sqlite.maintenance'), 'held'), () => undefined],
      ] as const) {
        spoilt()
        await asks('serve')
        await asks('init')
        await asks('install-service')
        mend()
      }
      const folder = join(on.profile, 'api')
      mkdirSync(folder, { recursive: true, mode: 0o700 })
      const endpoint = {
        protocol: 1,
        homeId: `home_${'1'.repeat(32)}`,
        address: join(on.root, 'unbound.sock'),
        apiVersion: API_VERSION,
        secret: 'a'.repeat(64),
      }
      for (const kept of [
        'malformed',
        JSON.stringify({ ...endpoint, address: 'relative.sock' }),
        JSON.stringify({ ...endpoint, apiVersion: API_VERSION + 1 }),
        JSON.stringify(endpoint),
      ]) {
        writeFileSync(join(folder, 'endpoint.json'), kept, { mode: 0o600 })
        await asks('status', '--json')
      }
      chmodSync(folder, 0o755)
      await asks('status', '--wait')
      const elsewhere = join(on.root, 'elsewhere')
      symlinkSync(on.profile, elsewhere)
      said.push(await on.run(which, ['serve', '--worktrees', elsewhere]))
      return said
    })
  })

  it('serves a workspace the other made and served, and is seen by the other meanwhile', async () => {
    const on = server()
    const made = JSON.parse((await on.run('typescript', ['init', '--json', '--project', on.repository])).out) as { projects: unknown }
    const ids: Array<unknown> = []
    for (const [which, other] of [
      ['rust', 'typescript'],
      ['typescript', 'rust'],
      ['rust', 'typescript'],
    ] as const) {
      const serving = on.serve(which)
      const { homeId, hostDeviceId } = JSON.parse(await serving.ready) as Record<string, unknown>
      ids.push([homeId, hostDeviceId])
      expect(await on.run(other, ['status', '--json'])).toEqual(await on.run(which, ['status', '--json']))
      expect((await on.run(other, ['serve'])).code).toBe(75)
      // The account's terminal is what its agents run with.
      expect(serving.log()).toContain('login shell’s environment')
      expect(await serving.stop()).toBe(0)
      const again = JSON.parse((await on.run(other, ['init', '--json', '--project', on.repository])).out) as { projects: unknown }
      expect(again.projects).toEqual(made.projects)
    }
    expect(new Set(ids.map((one) => JSON.stringify(one))).size).toBe(1)
  })
})
