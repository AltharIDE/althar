import { execFile, execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, relative } from 'node:path'
import { DatabaseSync } from 'node:sqlite'

import { API_VERSION } from '@althar/contracts'
import { ownPort } from '@althar/testing'
import { afterAll, beforeAll, describe, expect, it } from '@effect/vitest'

import {
  apiClient,
  authoritySignedCertificate,
  completeDevicePairing,
  createDeviceKey,
  decodePairingCode,
  newAuthority,
  openHttpsConnection,
  receiveBridgeIdentity,
  receiveOwnerIdentity,
  relayKey,
  selfSignedCertificate,
  signDeviceMessage,
  streamPort,
} from '../../../packages/transport-node/src'
import { passSigner, signedPass, testAuthority } from '../../../packages/transport-node/tests/fakeRelay'
import { program } from './compare'
import { folder } from './folders'
import { Effect } from 'effect'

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
  fake(
    'systemctl',
    `echo "systemctl $*" >> ${root}/asked
[ ! -e ${root}/refuses ] || exit 1
case "$*" in *is-active*) [ ! -e ${root}/active ] || echo active;; esac`,
  )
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
  /** What a program said, as either may: its own ids, its process, its own log's lines and what Node warns of itself left out. */
  const plain = (said: string) =>
    said
      .split('\n')
      .filter((line) => !/^\{"(message|level)"|^\(node:\d+\)|^\(Use `node /.test(line))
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
  /** The bridge a window over SSH comes in by, as its streams, and how the program ended. */
  const bridge = (which: Which, args: ReadonlyArray<string>) => {
    const [file, ...first] = command(which)
    const child = spawn(file, [...first, 'connect-stdio', ...args, '--profile', profile], { env, stdio: ['pipe', 'pipe', 'pipe'] })
    stops.push(() => child.kill('SIGKILL'))
    let err = ''
    child.stderr.on('data', (data: Buffer) => (err += data.toString()))
    const ended = new Promise<readonly [unknown, string]>((resolve) => child.once('close', (code) => resolve([code, plain(err)])))
    return { port: streamPort({ readable: child.stdout, writable: child.stdin }), ended }
  }
  /** A private file of the operator's own, beside the profile. */
  const kept = (name: string, holds: string | Buffer) => {
    const path = join(root, name)
    writeFileSync(path, holds, { mode: 0o600 })
    chmodSync(path, 0o600)
    return path
  }
  return { root, profile, repository, bridge, kept, run, serve, files: () => [...files()].sort(), asked, plain }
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

  const fixtures = join(import.meta.dirname, '../../../packages/transport-node/tests/fixtures/tls')
  /** What `configure-network` is given for a listener at this port. */
  const tls = (on: ReturnType<typeof server>, port: number) => {
    const files = ['certificate', 'key'].map((name) => on.kept(`${name}.pem`, readFileSync(join(fixtures, `${name}.pem`))))
    return [
      '--origin',
      `https://127.0.0.1:${port}`,
      '--listen-port',
      String(port),
      '--tls-certificate',
      files[0] ?? '',
      '--tls-key',
      files[1] ?? '',
    ]
  }
  const failed = <A, E extends { readonly message: string }>(effect: Effect.Effect<A, E>) =>
    Effect.runPromise(Effect.map(Effect.flip(effect), (error) => ('reason' in error ? [error.reason, error.message] : [error.message])))

  it('sets up its listener, pairs a device by it and takes its leave as the other does', async () => {
    const port = await ownPort()
    await both(async (which, on) => {
      const said: Array<unknown> = []
      const asks = async (...args: ReadonlyArray<string>) => {
        const came = await on.run(which, args)
        said.push([on.plain(args.join(' ')), came])
        return came
      }
      const named = (from: string) => from.replaceAll(/dev_[0-9a-f]{32}/g, '<dev>')
      await asks('configure-network', ...tls(on, port))
      await asks('init')
      await asks('pair')
      await asks('configure-network', '--json', ...tls(on, port))
      said.push(JSON.parse(on.plain(readFileSync(join(on.profile, 'network.json'), 'utf8'))))
      await asks('pair')
      await asks('devices')
      const serving = on.serve(which)
      await serving.ready
      said.push(Object.keys(JSON.parse(readFileSync(join(on.profile, 'api/endpoint.json'), 'utf8')) as object))
      await asks('devices', '--json')
      const pairing = on.run(which, ['pair', '--json'])
      const invitation = JSON.parse((await pairing).out) as { code: string; link: string; homeId: string; expiresAt: number }
      const code = decodePairingCode(invitation.code)
      expect(decodePairingCode(invitation.link)).toEqual(code)
      expect(code.expiresAt).toBe(invitation.expiresAt)
      const { token: _token, expiresAt: _expiresAt, workspaceId: _workspaceId, ...rest } = code
      said.push(Object.keys(invitation), rest)
      const key = await Effect.runPromise(createDeviceKey)
      const target = await Effect.runPromise(Effect.scoped(completeDevicePairing(code, key, 'Ada’s laptop')))
      const signs = (message: string) => signDeviceMessage(key.privateKey, message)
      const connects = openHttpsConnection(target, signs)
      said.push(await Effect.runPromise(Effect.scoped(Effect.map(connects, ({ identity }) => identity.role))))
      await asks('devices')
      const listed = JSON.parse((await on.run(which, ['devices', '--json'])).out) as { clients: ReadonlyArray<object>; next: unknown }
      said.push(
        listed.next,
        listed.clients.map((one) => Object.keys(one).sort()),
      )
      const after = await on.run(which, ['devices', '--json', '--after', target.deviceId])
      said.push(JSON.parse(after.out))
      const revoked = await on.run(which, ['revoke-device', '--json', '--device-id', target.deviceId])
      said.push(named(revoked.out), revoked.code)
      said.push(await failed(Effect.scoped(connects)))
      await asks('devices')
      await asks('revoke-device', '--device-id', `dev_${'0'.repeat(32)}`)
      await asks('configure-network', ...tls(on, port), '--origin', 'https://another.example')
      await asks('configure-network', ...tls(on, port).slice(2), '--origin', 'https://another.example')
      await asks('pair')
      await asks('disable-network')
      said.push(readFileSync(join(on.profile, 'network.json'), 'utf8'))
      await asks('pair', '--json')
      said.push(await serving.stop())
      return said
    })
  })

  it('refuses the same settings for its listener and the relay', async () => {
    const port = await ownPort()
    const signer = passSigner()
    const leaf = selfSignedCertificate('A leaf', ['home.test'], Date.now()).certificate
    await both(async (which, on) => {
      const said: Array<unknown> = []
      said.push((await on.run(which, ['init', '--json'])).code)
      const configure = async (...args: ReadonlyArray<string>) => {
        const came = await on.run(which, ['configure-network', '--json', ...args])
        said.push([on.plain(args.join(' ')), came])
      }
      const given = tls(on, port)
      const instead = (flag: string, value: string) => given.map((one, at) => (given[at - 1] === flag ? value : one))
      for (const origin of ['http://127.0.0.1', 'https://a.example/path', 'https://user@a.example', 'nothing', 'https://A.Example:443'])
        await configure(...instead('--origin', origin))
      await configure(...given, '--listen-address', 'localhost')
      await configure(...given, '--listen-address', '::1')
      await configure(...given, '--approval-keys', on.kept('keys.json', '{}'))
      for (const [flag, name] of [
        ['--tls-certificate', 'other-certificate.pem'],
        ['--tls-certificate', 'oversized-certificate.pem'],
        ['--tls-key', 'certificate.pem'],
      ] as const)
        await configure(...instead(flag, on.kept(`given-${name}`, readFileSync(join(fixtures, name)))))
      await configure(...instead('--tls-key', join(on.root, 'missing.pem')))
      const open = on.kept('open.pem', readFileSync(join(fixtures, 'key.pem')))
      chmodSync(open, 0o644)
      await configure(...instead('--tls-key', open))
      const inside = join(on.profile, 'worktrees/key.pem')
      copyFileSync(join(fixtures, 'key.pem'), inside)
      chmodSync(inside, 0o600)
      await configure(...instead('--tls-key', inside))

      const key = relayKey(randomBytes(32))
      const seed = randomBytes(32)
      const own = relayKey(Buffer.from(seed))
      const homeId = `home_${'4'.repeat(32)}`
      const pass = (fields: object = {}) =>
        JSON.stringify(signedPass(signer, { home: homeId, key: own.publicKey, regions: ['eu'], ...fields }))
      const files = {
        pass: on.kept('pass.json', pass()),
        key: on.kept('relay.key', seed),
        ca: on.kept('ca.pem', testAuthority().certificate),
      }
      const whole = { version: 1, ...files, domain: 'relay.test' }
      const configurations: ReadonlyArray<readonly [string, object | string, (() => void)?]> = [
        ['whole', whole],
        ['ours', { version: 1, pass: files.pass, key: files.key }],
        ['more', { ...whole, port: 443 }],
        ['another version', { ...whole, version: 2 }],
        ['no key', { version: 1, pass: files.pass }],
        ['no domain', { ...whole, domain: 'Relay Test' }],
        ['a path of its own', { ...whole, pass: 'pass.json' }],
        ['no JSON', '{'],
        ['a missing pass', { ...whole, pass: join(on.root, 'none') }],
        ['a short key', { ...whole, key: on.kept('short.key', seed.subarray(1)) }],
        ['a key in the profile', { ...whole, key: on.kept('profile/relay.key', seed) }],
        ['a file in the worktrees', { ...whole, ca: on.kept('profile/worktrees/ca.pem', testAuthority().certificate) }],
        ['no authority', { ...whole, ca: on.kept('no-ca.pem', leaf) }],
        ['no certificate', { ...whole, ca: on.kept('not.pem', 'nothing') }],
        ['no pass', { ...whole, pass: on.kept('no-pass.json', '{}') }],
        ['a pass that isn’t JSON', { ...whole, pass: on.kept('not.json', 'nothing') }],
        ['another’s pass', { ...whole, pass: on.kept('another.json', pass({ key: key.publicKey })) }],
        ['a pass that ended', { ...whole, pass: on.kept('ended.json', pass({ from: -120_000, until: -60_000 })) }],
      ]
      for (const [name, configuration] of configurations) {
        const file = on.kept('relay.json', typeof configuration === 'string' ? configuration : JSON.stringify(configuration))
        said.push(name)
        await configure(...given, '--relay', file)
      }
      chmodSync(on.kept('relay.json', JSON.stringify(whole)), 0o640)
      await configure(...given, '--relay', join(on.root, 'relay.json'))
      // A pass for another workspace is told from its own only as the workspace starts.
      const file = on.kept('relay.json', JSON.stringify(whole))
      await configure(...given, '--relay', file)
      said.push(await on.run(which, ['serve']))
      writeFileSync(join(on.profile, 'network.json'), '{damaged')
      said.push(await on.run(which, ['serve']), await on.run(which, ['pair']))
      return said
    })
  })

  it('is reached through the relay its operator names, and says so as it pairs', async () => {
    const port = await ownPort()
    await both(async (which, on) => {
      const said: Array<unknown> = [(await on.run(which, ['init', '--json'])).code]
      const seed = randomBytes(32)
      const serving = on.serve(which)
      const home = (JSON.parse(await serving.ready) as { homeId: string }).homeId
      await serving.stop()
      const pass = signedPass(passSigner(), { home, key: relayKey(Buffer.from(seed)).publicKey, regions: ['eu', 'us'] })
      const relay = {
        version: 1,
        pass: on.kept('pass.json', JSON.stringify(pass)),
        key: on.kept('relay.key', seed),
        domain: 'relay.test',
        ca: on.kept('ca.pem', testAuthority().certificate),
      }
      said.push(await on.run(which, ['configure-network', ...tls(on, port), '--relay', on.kept('relay.json', JSON.stringify(relay))]))
      const again = on.serve(which)
      await again.ready
      const { code } = JSON.parse((await on.run(which, ['pair', '--json'])).out) as { code: string }
      said.push(decodePairingCode(code).relays?.map((name) => name.replace(home.slice('home_'.length), '<home>')))
      said.push(await again.stop())
      return said
    })
  })

  it('makes a window its owner once, its service stopped meanwhile', async () => {
    const keys = [await Effect.runPromise(createDeviceKey), await Effect.runPromise(createDeviceKey)].map((key) => key.publicKey)
    await both(async (which, on) => {
      const said: Array<unknown> = []
      const claims = async (key: string | undefined, name = 'Ada’s laptop') => {
        const came = await on.run(which, ['claim-owner', '--json', '--owner-key', key ?? '', '--owner-name', name])
        said.push(came, on.asked())
      }
      await claims(keys[0])
      await on.run(which, ['init'])
      // Started by hand: nothing systemd may stop has the store.
      const byHand = on.serve(which)
      await byHand.ready
      await claims(keys[0])
      await byHand.stop()
      writeFileSync(join(on.root, 'active'), '')
      // Its last letter says more than a key's bytes do.
      await claims(`${'A'.repeat(42)}B`, 'x')
      await claims(keys[0])
      await claims(keys[0])
      await claims(keys[1])
      const serving = on.serve(which)
      await serving.ready
      await claims(keys[0])
      await claims(keys[1])
      said.push((await on.run(which, ['claim-owner', '--owner-key', keys[0] ?? '', '--owner-name', 'Ada'])).out)
      await serving.stop()
      writeFileSync(join(on.root, 'refuses'), '')
      await claims(keys[1])
      writeFileSync(join(on.profile, 'althar.sqlite.maintenance'), 'held')
      await claims(keys[1])
      return said
    })
  })

  it('carries a window over SSH to the workspace as the other does', async () => {
    const owner = await Effect.runPromise(createDeviceKey)
    await both(async (which, on) => {
      const said: Array<unknown> = []
      await on.run(which, ['init'])
      const claimed = await on.run(which, ['claim-owner', '--json', '--owner-key', owner.publicKey, '--owner-name', 'Ada'])
      said.push(claimed)
      const identify = ['--home-id', `home_${'1'.repeat(32)}`, '--client-api-version']
      const refused = async (...args: ReadonlyArray<string>) => {
        const bridged = on.bridge(which, args)
        const hears = new Promise((resolve) => bridged.port.listen(resolve))
        said.push(await hears, await bridged.ended)
      }
      // Nothing is up.
      await refused(...identify, String(API_VERSION))
      const serving = on.serve(which)
      const { homeId } = JSON.parse(await serving.ready) as { homeId: string }
      await refused(...identify, String(API_VERSION))
      await refused(...identify, String(API_VERSION + 1))
      const bridged = on.bridge(which, ['--home-id', homeId, '--client-api-version', String(API_VERSION)])
      const calls = Effect.gen(function* () {
        const identity = yield* receiveBridgeIdentity(bridged.port, homeId)
        const { api, info } = yield* apiClient({ port: bridged.port, identity })
        const refused = yield* Effect.flip(api.Answer({ commandId: `cmd_${'1'.repeat(32)}`, attentionId: 'untrusted', decision: 'allow' }))
        const { clients } = yield* api.ListClientDevices({ limit: 100 })
        return [clients[0]?.deviceId ?? '', [info.identity.role, (yield* api.ListProjects()).projects, refused.reason]] as const
      })
      const [ownerId, heard] = await Effect.runPromise(Effect.scoped(calls))
      said.push(heard)
      bridged.port.close()
      said.push(await bridged.ended)
      // The owner's window signs in through it itself: until it has, nothing of its but a small frame passes.
      const device = `dev_${'2'.repeat(32)}`
      const signing = ['--home-id', homeId, '--client-api-version', String(API_VERSION), '--device-id', device]
      const opened = on.bridge(which, signing)
      said.push(await new Promise((resolve) => opened.port.listen(resolve)))
      opened.port.post({ type: 'Hello', large: 'x'.repeat(20_000) })
      said.push(await opened.ended)
      const owned = on.bridge(which, ['--home-id', homeId, '--client-api-version', String(API_VERSION), '--device-id', ownerId])
      const asOwner = Effect.gen(function* () {
        const sign = (message: string) => signDeviceMessage(owner.privateKey, message)
        const identity = yield* receiveOwnerIdentity(owned.port, homeId, { deviceId: ownerId, sign })
        const { api, info } = yield* apiClient({ port: owned.port, identity })
        // Longer than a handshake's frames may be, both ways.
        const refused = yield* Effect.flip(
          api.Answer({ commandId: `cmd_${'1'.repeat(32)}`, attentionId: 'x'.repeat(20_000), decision: 'allow' }),
        )
        return [info.identity.role, info.calls === undefined ? null : [...info.calls].sort(), refused.reason]
      })
      said.push(await Effect.runPromise(Effect.scoped(asOwner)))
      owned.port.close()
      said.push(await owned.ended)
      said.push((await on.run(which, ['status'])).code, await serving.stop())
      return said
    })
  })

  it('takes its operator’s own workers, and runs on them what is asked from a terminal, as the other does', async () => {
    const authority = newAuthority('Workers', Date.now())
    const serves = authoritySignedCertificate('The workspace', ['home.test'], Date.now(), authority)
    const worker = selfSignedCertificate('A worker', ['worker.test'], Date.now()).certificate
    await both(async (which, on) => {
      const said: Array<unknown> = []
      const plain = (from: string) => on.plain(from).replaceAll(/\b(wrk|watt|wpr)_[0-9a-f]{32}\b/g, '<$1>')
      const asks = async (...args: ReadonlyArray<string>) => {
        const came = await on.run(which, args)
        said.push([plain(args.join(' ')), { ...came, out: plain(came.out), err: plain(came.err) }])
        return came.out
      }
      const files = [
        '--worker-ca',
        on.kept('workers-ca.pem', authority.certificate),
        '--tls-certificate',
        on.kept('workers.pem', serves.certificate),
        '--tls-key',
        on.kept('workers-key.pem', serves.key),
      ]
      await asks('enroll-worker', '--worker-certificate', on.kept('worker.pem', worker))
      await asks('init')
      await asks('configure-workers', '--json', ...files.slice(0, 4), '--tls-key', on.kept('other.pem', authority.key))
      await asks('configure-workers', ...files, '--worker-relay', on.kept('link.json', '{}'))
      await asks('configure-workers', ...files, '--listen-address', '127.0.0.1', '--listen-port', '0')
      said.push(on.plain(readFileSync(join(on.profile, 'workers.json'), 'utf8')))
      await asks('enroll-worker', '--worker-certificate', on.kept('authority.pem', authority.certificate))
      await asks('enroll-worker', '--worker-certificate', join(on.root, 'none.pem'))
      const { workerId } = JSON.parse(await asks('enroll-worker', '--json', '--worker-certificate', join(on.root, 'worker.pem'))) as {
        workerId: string
      }
      await asks('enroll-worker', '--worker-certificate', join(on.root, 'worker.pem'))
      await asks('worker-run', '--worker-id', `wrk_${'0'.repeat(32)}`)
      const { attemptId } = JSON.parse(await asks('worker-run', '--json', '--worker-id', workerId)) as { attemptId: string }
      await asks('worker-run', '--worker-id', workerId)
      await asks('worker-result', '--attempt-id', attemptId)
      await asks('worker-result', '--json', '--attempt-id', attemptId)
      const ledger = new DatabaseSync(join(on.profile, 'workers/ledger.sqlite'))
      const printed = Buffer.from('one\u001b[31m\u202e “two”\n\u0085')
      ledger.prepare("UPDATE diagnostic SET state = 'succeeded', output = ?").run(printed)
      ledger.exec('INSERT INTO diagnostic_log SELECT id, output FROM diagnostic')
      ledger.close()
      await asks('worker-result', '--attempt-id', attemptId)
      await asks('worker-log', '--attempt-id', attemptId)
      await asks('worker-log', '--json', '--attempt-id', attemptId, '--offset', '2')
      await asks('worker-log', '--attempt-id', attemptId, '--offset', '500')
      await asks('worker-cancel', '--attempt-id', `wpr_${'0'.repeat(32)}`)
      const project = `proj_${'1'.repeat(32)}`
      const command = ['worker-project-run', '--worker-id', workerId, '--command-name', 'check', '--project-id']
      await asks(...command, project)
      const serving = on.serve(which)
      const ready = JSON.parse(await serving.ready) as { workerPort: number }
      said.push(ready.workerPort > 0)
      // Up, it says itself which projects it has.
      await asks(...command, project)
      await asks('enroll-worker', '--worker-certificate', join(on.root, 'worker.pem'), '--project-id', project)
      await asks('revoke-worker', '--worker-id', workerId, '--project-id', project)
      await asks('revoke-worker', '--worker-id', workerId)
      await asks('enroll-worker', '--worker-certificate', join(on.root, 'worker.pem'))
      said.push(await serving.stop())
      // What its operator set up stops the workspace where it can't be.
      chmodSync(join(on.root, 'workers-key.pem'), 0o644)
      await asks('serve')
      await asks('disable-workers', '--json')
      said.push(readFileSync(join(on.profile, 'workers.json'), 'utf8'))
      const without = on.serve(which)
      said.push(Object.keys(JSON.parse(await without.ready) as object), await without.stop())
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
