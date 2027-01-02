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

import { isoAfter, ownPort } from '@althar/testing'
import { afterAll, beforeAll, expect } from '@effect/vitest'

import { authoritySignedCertificate, newAuthority } from '../../../packages/transport-node/src'
import { program } from './compare'
import { folder } from './folders'

/*
 * The releases and the servers a workspace's updates are played on, of either program (updates.test.ts,
 * updatesCutShort.test.ts). Systemd is stood in for by commands that start and stop what the units say, and releases come
 * from a server of the test's. Where the tests run as root, the servers' own account is another's, as nobody sets one up as
 * root.
 *
 * With ALTHAR_COMPARE_SYSTEMD=1 a server asked for by its program is on this computer's own systemd instead, by units of their
 * own in its user's folder, taken away after: for a computer that is nobody's, as the workflow's is
 * (.github/workflows/host.yml).
 */
export const SYSTEMD = process.env.ALTHAR_COMPARE_SYSTEMD === '1'
const host = join(import.meta.dirname, '../../host')
export const VERSION = (JSON.parse(readFileSync(join(host, 'package.json'), 'utf8')) as { version: string }).version
const ARCH = process.arch === 'arm64' ? 'arm64' : 'x64'
const ACCOUNT = process.getuid?.() === 0 ? { uid: 65_534, gid: 65_534 } : undefined

export type Which = 'typescript' | 'rust'
const stops: Array<() => void> = []
afterAll(() => {
  for (const stop of stops) stop()
})

const script = (path: string, text: string) => {
  writeFileSync(path, `#!/bin/sh\n${text}\n`)
  chmodSync(path, 0o755)
}
export const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')
/** A version as far on from this one, which a release of either program says it is once its bytes do. */
export const after = (patches: number) => VERSION.replace(/\d+$/, (patch) => String(Number(patch) + patches))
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

/**
 * The Node a release carries: this computer's. Once installed on a server, a command of it fails, says something else or never
 * ends where the server's folder has a file that says so: `serve.fails`, `release-info.says`, `prepare-update.stalls`.
 */
const node = () => `on="\${0%%/app/*}/$2"
[ -e "$on.fails" ] && { echo made to fail >&2; exit 1; }
[ -e "$on.says" ] && { cat "$on.says"; exit; }
[ -e "$on.stalls" ] && { : > "$on.stalled"; exec sleep 600; }
exec '${process.execPath}' "$@"`

/** Made before a file's tests, which ask for it as they are described. */
export const updateServers = () => {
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
    for (const which of ['typescript', 'rust']) script(join(made, which, 'node/bin/node'), node())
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
    if (refuses !== undefined) script(join(at, 'node/bin/node'), `[ "$2" = '${refuses}' ] && { echo made to fail >&2; exit 1; }\n${node()}`)
    return at
  }
  /** How much a release unpacked at `tree` holds. */
  const sized = (tree: string) => {
    const all = readdirSync(tree, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile())
    return { files: all.length, unpackedBytes: all.reduce((sum, entry) => sum + statSync(join(entry.parentPath, entry.name)).size, 0) }
  }
  const signed = (
    version: string,
    sequence: number,
    size: ReturnType<typeof sized>,
    archive: { readonly url: string; readonly sha256: string; readonly bytes: number },
    more: { readonly storage?: string } = {},
  ) => {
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
        ...more,
        archive,
        ...size,
      }),
    )
    return JSON.stringify({
      format: 1,
      keyId,
      payload: payload.toString('base64url'),
      signature: sign(null, payload, pair.privateKey).toString('base64url'),
    })
  }
  const pack = (file: string, which: Which, version: string, refuses?: string) => {
    const tree = release(which, join(folder('tree'), 'release'), version, refuses)
    execFileSync('sh', ['-c', `tar -cf - --owner=0 --group=0 -C '${tree}' $(ls '${tree}') | gzip -1 > '${join(store, file)}'`])
    const size = sized(tree)
    rmSync(tree, { recursive: true })
    const bytes = readFileSync(join(store, file))
    return { size, archive: { sha256: sha256(bytes), bytes: bytes.length } }
  }
  const archives = new Map<string, ReturnType<typeof pack>>()
  /** Publishes one, as the newest: what the installation knows it by. */
  const publish = (name: string, which: Which, patches: number, refuses?: string, more?: { readonly storage?: string }) => {
    const version = after(patches)
    const file = `${which}-${patches}-${refuses ?? 'whole'}.tar.gz`
    // Packed once, and its tree let go of: each is hundreds of megabytes.
    const packed = archives.get(file) ?? pack(file, which, version, refuses)
    archives.set(file, packed)
    const envelope = signed(version, patches, packed.size, { url: `${feed}/${file}`, ...packed.archive }, more)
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
# One that ended and nobody has asked the end of yet doesn't run.
runs() { [ -e "${state}/$1" ] && grep -q '^State:[^Z]*$' "/proc/$(cat "${state}/$1")/status" 2>/dev/null; }
go() {
  case "$1" in
  *-update.service)
    setsid sh -c "$(sed -n 's/^ExecStart=://p' "${units}/$1" | sed 's/%%/%/g')" >> ${root}/log 2>&1 < /dev/null & ;;
  *.service)
    runs "$1" && return 0
    [ -e ${root}/service.fails ] && { echo The service did not start. >&2; return 1; }
    rm -f ${state}/ready
    line=$(sed -n 's/^ExecStart=://p' "${units}/$1" | sed 's|%d/master-key|${root}/keys/master|; s/%%/%/g')
    NOTIFY_SOCKET=${state}/notify setsid sh -c "exec $line" >> ${root}/log 2>&1 < /dev/null &
    echo $! > "${state}/$1"
    while [ ! -e ${state}/ready ]; do runs "$1" || return 1; sleep 0.1; done ;;
  esac
}
case "$verb" in
show-environment) [ ! -e ${root}/manager.gone ] ;;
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
[ -e ${root}/launch.fails ] && exit 1
[ -e ${root}/manifest.swapped ] && cat ${root}/manifest.swapped > ${root}/manifest.json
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
    /** Everything of the server's that runs: its account's, by the home it has. */
    const running = () =>
      readdirSync('/proc')
        .filter((pid) => /^\d+$/.test(pid))
        .flatMap((pid) => {
          try {
            const its = readFileSync(join('/proc', pid, 'environ'), 'utf8')
              .split('\0')
              .includes(`HOME=${root}`)
            return its ? [{ pid: Number(pid), line: readFileSync(join('/proc', pid, 'cmdline'), 'utf8').replaceAll('\0', ' ') }] : []
          } catch {
            return []
          }
        })
    /** What runs ends at once, as where the power goes; only the updater, where the rest goes on. */
    const lose = async (what: 'all' | 'updater' = 'all') => {
      const ended: Array<number> = []
      const service = existsSync(join(state, 'althar-host.service')) ? Number(readFileSync(join(state, 'althar-host.service'), 'utf8')) : 0
      for (const { pid } of running())
        if (what === 'all' || pid !== service)
          try {
            process.kill(pid, 'SIGKILL')
            ended.push(pid)
          } catch {
            // Gone with what it ran under.
          }
      // One nobody has asked the end of yet is there still, as an updater looks for another.
      await expect.poll(() => ended.filter((pid) => existsSync(join('/proc', String(pid)))), { timeout: 60_000 }).toEqual([])
    }
    /** Waits until nothing of it runs with this in its line: looked at a few times, as one that becomes another is neither for a moment. */
    const over = async (said: string) => {
      const until = Date.now() + 120_000
      for (let quiet = 0; quiet < 4; quiet++) {
        if (running().some(({ line }) => line.includes(said))) quiet = -1
        expect(Date.now(), `${said} is over`).toBeLessThan(until)
        await new Promise((resolve) => setTimeout(resolve, 150))
      }
    }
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
    /** The same, and how it went. */
    const manages = (...args: ReadonlyArray<string>) => {
      try {
        systemctl(...args)
        return 'done'
      } catch {
        return 'failed'
      }
    }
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
      over,
      lose,
      service,
      systemctl,
      manages,
      unitFiles,
      asked: () => (real ? '' : read(join(root, 'asked'))),
    }
  }

  /** What names a release by its digest, which differs by the program it carries, by what it is instead. */
  const known = (value: unknown, sums: ReadonlyArray<string>) =>
    JSON.parse(sums.reduce((text, sum, at) => text.replaceAll(sum, `<release ${at}>`), JSON.stringify(value))) as unknown

  return { publish, release, server, sized, signed, known, feed: () => feed, kept: (name: string) => join(store, name) }
}
