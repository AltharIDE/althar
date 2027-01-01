import { execFile, execFileSync } from 'node:child_process'
import { createHash, generateKeyPairSync, sign } from 'node:crypto'
import {
  chmodSync,
  chownSync,
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:https'
import { createRequire } from 'node:module'
import { homedir } from 'node:os'
import { join, relative } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'

import { isoAfter, ownPort } from '@althar/testing'
import { afterAll, beforeAll, describe, expect, it } from '@effect/vitest'

import { authoritySignedCertificate, newAuthority } from '../../../packages/transport-node/src'
import { program } from './compare'
import { folder } from './folders'

/*
 * A workspace on a server whose releases are applied to it, of either program: one made by each, then moved to the other's
 * release and back by the updater each release carries, with releases that fail on the way; and one set up as a window does
 * over SSH. What each says, ends with and leaves is the other's.
 *
 * Systemd is stood in for by commands that start and stop what the units say, and releases come from a server of the
 * test's. Where the tests run as root, the servers' own account is another's, as nobody sets one up as root.
 *
 * With ALTHAR_COMPARE_SYSTEMD=1 the moves are made on this computer's own systemd instead, by units of their own in its
 * user's folder, taken away after: for a computer that is nobody's, as the workflow's is (.github/workflows/host.yml).
 */
const SYSTEMD = process.env.ALTHAR_COMPARE_SYSTEMD === '1'
const host = join(import.meta.dirname, '../../host')
const VERSION = (JSON.parse(readFileSync(join(host, 'package.json'), 'utf8')) as { version: string }).version
const ARCH = process.arch === 'arm64' ? 'arm64' : 'x64'
const ACCOUNT = process.getuid?.() === 0 ? { uid: 65_534, gid: 65_534 } : undefined

type Which = 'typescript' | 'rust'
const stops: Array<() => void> = []
afterAll(() => {
  for (const stop of stops) stop()
})

const script = (path: string, text: string) => {
  writeFileSync(path, `#!/bin/sh\n${text}\n`)
  chmodSync(path, 0o755)
}
const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')
/** A version as far on from this one, which a release of either program says it is once its bytes do. */
const after = (patches: number) => VERSION.replace(/\d+$/, (patch) => String(Number(patch) + patches))
const versioned = (bytes: Buffer, version: string) => {
  expect(version.length).toBe(VERSION.length)
  // Each time it is written down: in the Rust one's own copy of the package, and where the build of the other put it.
  const said = (of: string) => ['version": "', 'version: "'].map((before) => `${before}${of}"`)
  const [from, to] = [said(VERSION), said(version)]
  return Buffer.from(
    from.reduce((text, one, at) => text.replaceAll(one, to[at] ?? one), bytes.toString('latin1')),
    'latin1',
  )
}

describe.skipIf(process.platform !== 'linux')('a workspace’s updates, in either program', () => {
  const pair = generateKeyPairSync('ed25519')
  const pem = pair.publicKey.export({ format: 'pem', type: 'spki' }).toString()
  const keyId = sha256(pair.publicKey.export({ format: 'der', type: 'spki' }))
  const authority = newAuthority('Made for a test', Date.now())
  const served = authoritySignedCertificate('Releases', ['localhost'], Date.now(), authority)
  let [made, store, feed] = ['', '', '']
  let storage: { readonly storage: string; readonly apiVersion: number }

  /** What each of these releases is made of: the TypeScript host as its workflow assembles it, and the Rust one in its place. */
  beforeAll(async () => {
    const vite = createRequire(join(host, 'package.json')).resolve('vite-plus/package.json')
    execFileSync(process.execPath, [join(vite, '../bin/vp'), 'build'], { cwd: host, stdio: 'ignore' })
    made = folder('made')
    store = folder('releases')
    for (const path of [made, store]) chmodSync(path, 0o755)
    const { assembleBundle } = await import('../../host/src/updates/bundle')
    const license = join(made, 'LICENSE')
    writeFileSync(license, 'As Node has it.')
    await assembleBundle(
      { entry: join(host, 'dist/althar-host.js'), node: process.execPath, version: VERSION, license },
      join(made, 'typescript'),
    )
    // The Rust one, by the same assembly, of a folder as its workflow makes it.
    const runtime = join(made, 'runtime')
    execFileSync(process.execPath, [join(host, 'scripts/runtimeRelease.ts'), program(), runtime], { stdio: 'ignore' })
    execFileSync('strip', [join(runtime, 'althar-runtime')])
    const entry = join(host, 'dist/althar-host.js')
    await assembleBundle({ entry, node: process.execPath, version: VERSION, license, runtime }, join(made, 'rust'))
    // The Node a release carries is this computer's.
    for (const which of ['typescript', 'rust']) script(join(made, which, 'node/bin/node'), `exec '${process.execPath}' "$@"`)
    storage = JSON.parse(execFileSync(join(made, 'rust/bin/althar-runtime'), ['release-info', '--json']).toString()) as typeof storage
    const port = await ownPort()
    feed = `https://localhost:${port}`
    const server = createServer({ key: served.key, cert: served.certificate }, (request, response) => {
      const path = join(store, request.url ?? '')
      if (!existsSync(path)) return response.writeHead(404).end()
      const bytes = readFileSync(path)
      return response.writeHead(200, { 'content-length': bytes.length }).end(bytes)
    })
    await new Promise<void>((resolve) => server.listen(port, '127.0.0.1', resolve))
    stops.push(() => server.close())
    writeFileSync(join(store, 'authority.pem'), authority.certificate)
    writeFileSync(join(store, 'key.pem'), pem)
  })

  /** A release of `which` unpacked at `at`, that says it is `version`; `refuses` a command, where it is to fail there. */
  const release = (which: Which, at: string, version: string, refuses?: string) => {
    cpSync(join(made, which), at, { recursive: true })
    // As an installation keeps one.
    execFileSync('chmod', ['-R', 'go-rwx', at])
    const own = join(at, which === 'rust' ? 'bin/althar-runtime' : 'dist/althar-host.js')
    writeFileSync(own, versioned(readFileSync(own), version))
    if (refuses !== undefined)
      script(join(at, 'node/bin/node'), `[ "$2" = '${refuses}' ] && { echo made to fail >&2; exit 1; }\nexec '${process.execPath}' "$@"`)
    return at
  }
  const signed = (
    version: string,
    sequence: number,
    tree: string,
    archive: { readonly url: string; readonly sha256: string; readonly bytes: number },
  ) => {
    const all = readdirSync(tree, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile())
    const payload = Buffer.from(
      JSON.stringify({
        format: 1,
        version,
        sequence,
        publishedAt: isoAfter(-60_000),
        expiresAt: isoAfter(86_400_000),
        platform: 'linux',
        arch: ARCH,
        updaterProtocol: 1,
        apiVersion: storage.apiVersion,
        storage: storage.storage,
        archive,
        files: all.length,
        unpackedBytes: all.reduce((sum, entry) => sum + statSync(join(entry.parentPath, entry.name)).size, 0),
      }),
    )
    return JSON.stringify({
      format: 1,
      keyId,
      payload: payload.toString('base64url'),
      signature: sign(null, payload, pair.privateKey).toString('base64url'),
    })
  }
  /** Publishes one, as the newest: what the installation knows it by. */
  const publish = (name: string, which: Which, patches: number, refuses?: string) => {
    const version = after(patches)
    const tree = release(which, join(folder('tree'), 'release'), version, refuses)
    const file = `${name}-${patches}.tar.gz`
    execFileSync('sh', ['-c', `tar -cf - --owner=0 --group=0 -C '${tree}' $(ls '${tree}') | gzip -1 > '${join(store, file)}'`])
    const bytes = readFileSync(join(store, file))
    const envelope = signed(version, patches, tree, { url: `${feed}/${file}`, sha256: sha256(bytes), bytes: bytes.length })
    writeFileSync(join(store, `${name}.json`), envelope)
    return sha256(Buffer.from(envelope))
  }

  /** A server of its own, whose systemd starts what the units say and waits until it is ready. */
  const server = (which?: Which) => {
    const real = SYSTEMD && which !== undefined
    const service = real ? `althar-compare-${which}` : 'althar-host'
    const root = folder('server')
    const bin = join(root, 'bin')
    mkdirSync(bin)
    const config = real ? join(homedir(), '.config') : join(root, 'config')
    const [units, state] = [join(config, 'systemd/user'), join(root, 'state')]
    mkdirSync(state)
    if (!real)
      script(
        join(bin, 'systemctl'),
        `echo "systemctl $*" >> ${root}/asked
shift
verb=$1; shift
runs() { [ -e "${state}/$1" ] && kill -0 "$(cat "${state}/$1")" 2>/dev/null; }
go() {
  case "$1" in
  *-update.service)
    setsid sh -c "$(sed -n 's/^ExecStart=://p' "${units}/$1" | sed 's/%%/%/g')" >> ${root}/log 2>&1 < /dev/null & ;;
  *.service)
    runs "$1" && return 0
    rm -f ${state}/ready
    line=$(sed -n 's/^ExecStart=://p' "${units}/$1" | sed 's|%d/master-key|${root}/keys/master|; s/%%/%/g')
    NOTIFY_SOCKET=${state}/notify setsid sh -c "exec $line" >> ${root}/log 2>&1 < /dev/null &
    echo $! > "${state}/$1"
    while [ ! -e ${state}/ready ]; do runs "$1" || return 1; sleep 0.1; done ;;
  esac
}
case "$verb" in
is-active) [ "$1" = --quiet ] && shift; if runs "$1"; then echo active; else echo inactive; exit 3; fi ;;
start) [ "$1" = --no-block ] && shift; go "$1" ;;
enable) for unit in "$@"; do case "$unit" in *-update.*|--now) ;; *) go "$unit" || exit 1;; esac; done ;;
stop) runs "$1" && { kill "$(cat "${state}/$1")"; while runs "$1"; do sleep 0.1; done; }; rm -f "${state}/$1" ;;
esac`,
      )
    if (!real) script(join(bin, 'systemd-notify'), `touch ${state}/ready`)
    // A service for the time it takes: what comes before \`--\` is asked of systemd, and its variables of the process.
    script(
      join(bin, 'systemd-run'),
      `echo "systemd-run $*" >> ${root}/asked
for word in "$@"; do case "$word" in --setenv=*) export "\${word#--setenv=}";; --) break;; esac; done
while [ "$1" != -- ]; do shift; done; shift
INVOCATION_ID=made-up setsid "$@" >> ${root}/log 2>&1 < /dev/null &
echo $! > ${state}/althar-host-setup.service`,
    )
    script(join(bin, 'login-shell'), `PATH=${bin}:/usr/bin:/bin; export PATH; eval "$4"`)
    const env = {
      HOME: root,
      PATH: `${bin}:/usr/bin:/bin`,
      SHELL: join(bin, 'login-shell'),
      LANG: 'C.UTF-8',
      TMPDIR: root,
      XDG_CONFIG_HOME: config,
      ...(real ? { XDG_RUNTIME_DIR: process.env.XDG_RUNTIME_DIR ?? `/run/user/${process.getuid?.()}` } : {}),
      NODE_EXTRA_CA_CERTS: join(store, 'authority.pem'),
      SSL_CERT_FILE: join(store, 'authority.pem'),
    }
    /** Everything here the account's own, as what the test wrote is root's. */
    const own = (within = root) => {
      if (ACCOUNT === undefined) return
      execFileSync('chown', ['-R', `${ACCOUNT.uid}:${ACCOUNT.gid}`, within])
      chownSync(within, ACCOUNT.uid, ACCOUNT.gid)
    }
    const app = join(root, 'app')
    const at = ['--profile', join(root, 'profile'), '--key-file', join(root, 'keys/master')]
    const named = real ? ['--service-name', service] : []
    const versions = Array.from({ length: 9 }, (_, patches) => [after(patches), `<version ${patches}>`] as const)
    const plain = (said: string) =>
      versions
        .reduce((text, [version, name]) => text.replaceAll(version, name), said)
        .split('\n')
        .filter((line) => !/^\{"(message|level)"|^\(node:\d+\)|^\(Use `node /.test(line))
        .join('\n')
        .replaceAll(root, '<root>')
        .replaceAll(service, 'althar-host')
        .replaceAll(/\b(home|dev)_[0-9a-f]{32}\b/g, '<$1>')
        .replaceAll(/\b[0-9a-f]{32}\b/g, '<id>')
        .replaceAll(/"(pid)":\d+/g, '"$1":0')
        .replaceAll(/"\d{4}-\d\d-\d\dT[^"]+Z"/g, '"<time>"')
    const run = (from: string, args: ReadonlyArray<string>) =>
      new Promise<{ readonly code: unknown; readonly out: unknown; readonly err: string }>((resolve) => {
        const read = (out: string): unknown => {
          const lines = out.split('\n').filter((line) => line !== '')
          return lines.map((line): unknown => (line.startsWith('{') ? JSON.parse(line) : line))
        }
        execFile(
          join(from, 'node/bin/node'),
          [join(from, 'dist/althar-host.js'), ...args],
          { env, cwd: root, timeout: 120_000, ...ACCOUNT },
          (error, out, err) => resolve({ code: error === null ? 0 : error.code, out: read(plain(out)), err: plain(err) }),
        )
      })
    /** Each of the installation's own files and links, with who may read it: not what a store or a release holds. */
    const files = (within: string): ReadonlyArray<string> =>
      readdirSync(within, { withFileTypes: true }).flatMap((entry) => {
        const path = join(within, entry.name)
        const name = relative(root, path)
        if (entry.isSymbolicLink()) return [`${name} -> ${readlinkSync(path)}`]
        const said = `${name} ${(statSync(path).mode & 0o777).toString(8)}`
        return entry.isDirectory() && !within.endsWith('releases') ? [said, ...files(path)] : [said]
      })
    const read = (path: string) => plain(readFileSync(path, 'utf8'))
    const log = () => (existsSync(join(root, 'log')) ? readFileSync(join(root, 'log'), 'utf8') : '')
    const systemctl = (...args: ReadonlyArray<string>) =>
      execFileSync(real ? 'systemctl' : join(bin, 'systemctl'), ['--user', ...args], {
        env,
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'ignore'],
        ...ACCOUNT,
      })
    // What the units' own programs trust the test's releases by.
    if (real) systemctl('set-environment', `NODE_EXTRA_CA_CERTS=${env.NODE_EXTRA_CA_CERTS}`, `SSL_CERT_FILE=${env.SSL_CERT_FILE}`)
    const unitFiles = () => (existsSync(units) ? readdirSync(units).filter((unit) => unit.startsWith(service) && unit.includes('.')) : [])
    const stop = () => {
      if (real) {
        const left = unitFiles()
        for (const unit of left)
          try {
            systemctl('disable', '--now', unit)
          } catch {
            // One that never ran.
          }
        for (const unit of left) rmSync(join(units, unit), { force: true })
        systemctl('daemon-reload')
        systemctl('unset-environment', 'NODE_EXTRA_CA_CERTS', 'SSL_CERT_FILE')
        return
      }
      for (const unit of existsSync(state) ? readdirSync(state).filter((name) => name.endsWith('.service')) : [])
        try {
          process.kill(Number(readFileSync(join(state, unit), 'utf8')), 'SIGKILL')
        } catch {
          // Gone already, or no process's.
        }
    }
    stops.push(stop)
    own()
    return {
      root,
      app,
      at,
      named,
      units,
      own,
      run,
      files: () => files(app).map(plain).toSorted(),
      read,
      log,
      stop,
      asked: () => (real ? '' : read(join(root, 'asked'))),
      service,
      systemctl,
      unitFiles,
    }
  }

  /** What names a release by its digest, which differs by the program it carries, by what it is instead. */
  const known = (value: unknown, sums: ReadonlyArray<string>) =>
    JSON.parse(sums.reduce((text, sum, at) => text.replaceAll(sum, `<release ${at}>`), JSON.stringify(value))) as unknown

  const moves = async (which: Which) => {
    const other = which === 'rust' ? 'typescript' : 'rust'
    const on = server(which)
    const first = release(which, join(on.root, 'first'), VERSION)
    on.own(first)
    const said: Array<unknown> = []
    const sums: Array<string> = []
    const managed = ['--installation', on.app]
    const ask = async (...args: ReadonlyArray<string>) => {
      // More is asked of the updater in a minute than systemd starts a unit in one.
      if (SYSTEMD) on.systemctl('reset-failed')
      said.push([
        args.map((arg) => arg.replace(on.root, '<root>').replace(`feed-${which}`, 'feed').replace(on.service, 'althar-host')),
        await on.run(first, args),
      ])
    }
    // Systemd has the updater look again by itself, as its timer is turned on and after each request, which the stand-in leaves
    // out. What it found is read once it rests: nothing of it runs, and nothing starts it again for a second.
    const settled = async () => {
      if (!SYSTEMD) return
      const state = (unit: string) => on.systemctl('show', '--value', '--property=SubState', `${on.service}-update.${unit}`).trim()
      for (let rested = 0; rested < 5; await sleep(200))
        rested = state('service') === 'dead' && state('path') === 'waiting' ? rested + 1 : 0
    }
    const status = async () => {
      await settled()
      await ask('update-status', ...managed, '--json')
    }
    const serving = () => ask('status', '--profile', join(on.root, 'profile'), '--json')
    // Each asks its own feed, as what the other publishes isn't its.
    const name = `feed-${which}`
    await ask('update-status', ...managed)
    await ask('update', ...managed)
    await ask('release-info', '--json')
    await ask('verify-release', '--json')
    await ask('configure-updates', ...managed, ...on.at, ...on.named, '--release-key', join(store, 'key.pem'))
    await ask('init', ...on.at)
    await ask('configure-updates', ...managed, ...on.at)
    await ask(
      'configure-updates',
      '--installation',
      join(on.root, 'profile/app'),
      ...on.at,
      ...on.named,
      '--release-key',
      join(store, 'key.pem'),
    )
    await ask('configure-updates', ...managed, ...on.at, ...on.named, '--release-key', join(store, 'authority.pem'))
    await ask(
      'configure-updates',
      ...managed,
      ...on.at,
      ...on.named,
      '--release-key',
      join(store, 'key.pem'),
      '--update-feed',
      `${feed}/${name}.json`,
      '--json',
    )
    await settled()
    sums.push(readlinkSync(join(on.app, 'current')).slice('releases/'.length))
    said.push(
      on
        .unitFiles()
        .toSorted()
        .map((unit) => [unit.replace(on.service, 'althar-host'), on.read(join(on.units, unit))]),
      on.read(join(on.app, 'launcher')),
      on.files(),
    )
    await status()
    await ask('update-worker', ...managed)
    await ask('serve', ...on.at, ...managed, '--json', '--service-name', 'not at all')
    // None published, then one that is got ready and not applied.
    await ask('update', ...managed, '--wait', '--json')
    await ask('install-service', ...on.at, ...on.named, ...managed, '--start')
    await serving()
    sums.push(publish(name, other, 1))
    await ask('update', ...managed, '--wait', '--json')
    await status()
    await serving()
    // To the other program's release, then back, by the updater of the one it is on.
    await ask('update', '--apply', ...managed, '--wait', '--json')
    await status()
    await serving()
    sums.push(publish(name, which, 2))
    await ask('update', '--apply', ...managed, '--wait')
    await serving()
    // One that can't migrate the workspace, and one that doesn't start: back to the one it was on, its data as it was.
    for (const [patches, refuses] of [
      [3, 'prepare-update'],
      [4, 'serve'],
    ] as const) {
      sums.push(publish(name, other, patches, refuses))
      await ask('update', '--apply', ...managed, '--wait', '--json')
      await status()
      await serving()
    }
    // Taken up by itself as the service next starts, where its operator has it so.
    await ask('configure-updates', ...managed, ...on.at, ...on.named, '--automatic-updates', '--json')
    sums.push(publish(name, other, 5))
    await ask('update', ...managed, '--wait', '--json')
    for (const verb of ['stop', 'start']) on.systemctl(verb, `${on.service}.service`)
    await serving()
    await status()
    said.push((known(on.files(), sums) as ReadonlyArray<string>).toSorted(), on.asked())
    on.stop()
    return known(said, sums)
  }

  it(
    'moves from one program’s release to the other’s and back, and goes back from one that fails',
    async () => {
      expect(await moves('rust')).toEqual(await moves('typescript'))
    },
    15 * 60_000,
  )

  const setsUp = async (which: Which) => {
    const on = server()
    const first = release(which, join(on.root, 'first'), VERSION)
    const manifest = join(on.root, 'manifest.json')
    const envelope = signed(VERSION, 7, first, { url: `${feed}/none`, sha256: 'b'.repeat(64), bytes: 1 })
    writeFileSync(manifest, envelope, { mode: 0o600 })
    on.own()
    const said: Array<unknown> = []
    const managed = ['--installation', on.app, ...on.at]
    const ask = async (...args: ReadonlyArray<string>) =>
      said.push([args.map((arg) => arg.replace(on.root, '<root>').replace(`feed-${which}`, 'feed')), await on.run(first, args)])
    const given = ['--manifest', manifest, '--release-key', join(store, 'key.pem')]
    await ask('setup-status', ...managed, '--json')
    await ask('setup', '--resume', ...managed, '--json')
    await ask('setup', ...managed, '--manifest', manifest, '--release-key', join(store, 'authority.pem'), '--json')
    await ask('setup', ...managed, '--manifest', join(on.root, 'none.json'), '--release-key', join(store, 'key.pem'), '--json')
    await ask('setup', '--run-setup', ...managed, ...given, '--json')
    await ask('setup', ...managed, ...given, '--json')
    for (let waited = 0; waited < 400; waited++) {
      const { out } = await on.run(first, ['setup-status', ...managed, '--json'])
      const { state } = (out as ReadonlyArray<{ readonly state: string }>)[0] ?? { state: 'unsaid' }
      if (!['queued', 'running'].includes(state)) break
      await new Promise((resolve) => setTimeout(resolve, 250))
    }
    await ask('setup-status', ...managed, '--json')
    await ask('setup', '--resume', ...managed, '--json')
    await ask('status', '--profile', join(on.root, 'profile'), '--json')
    await ask('update-status', '--installation', on.app)
    said.push(
      on.files(),
      on
        .asked()
        .replaceAll(/--setenv=PATH=\S+/g, '--setenv=PATH')
        // The Node a release carries is this computer's here, which knows itself by its own path.
        .replaceAll(process.execPath, '<root>/first/node/bin/node')
        // As often as it was asked whether it is over.
        .replaceAll(/systemctl --user is-active --quiet .*\n/g, ''),
    )
    on.stop()
    return known(said, [sha256(Buffer.from(envelope))])
  }

  it('is set up over SSH, a step at a time', async () => {
    expect(await setsUp('rust')).toEqual(await setsUp('typescript'))
  })
})
