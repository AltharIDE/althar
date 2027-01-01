import { execFile, execFileSync } from 'node:child_process'
import { createHash, createPublicKey, generateKeyPairSync, sign } from 'node:crypto'
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  readlinkSync,
  realpathSync,
  rmSync,
  statSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs'
import { createServer } from 'node:https'
import { createRequire } from 'node:module'
import { createServer as createSilent } from 'node:net'
import { join, relative } from 'node:path'

import { isoAfter, ownPort } from '@althar/testing'
import { afterAll, beforeAll, describe, expect, it } from '@effect/vitest'

import { authoritySignedCertificate, newAuthority } from '../../../packages/transport-node/src'
import { issueCertificate } from '../../../packages/transport-node/src/https/selfSigned'
import { program } from './compare'
import { folder } from './folders'

/*
 * A worker's own setup, of either program: `althar-worker.js` (apps/host/src/worker.ts) and `althar-runtime worker`
 * (apps/runtime/crates/host/src/worker), each in a release laid out as a worker's is, on a computer of its own: what each says,
 * ends with and leaves. Then an update, from the one's release to the other's, both ways.
 *
 * Nothing of this computer's is reached: each has a home of its own and a PATH with only what it may start, its agents and
 * its systemd stood in for, and its releases are published by a server of the test's.
 */
const host = join(import.meta.dirname, '../../host')
const bundle = join(host, 'dist/worker/althar-worker.js')
const launcher = join(import.meta.dirname, '../crates/host/release/althar-worker.js')
const VERSION = (JSON.parse(readFileSync(join(host, 'package.json'), 'utf8')) as { version: string }).version
const ARCH = process.arch === 'arm64' ? 'arm64' : 'x64'

type Which = 'typescript' | 'rust'
const stops: Array<() => void> = []
afterAll(() => {
  for (const stop of stops) stop()
})

const script = (path: string, text: string) => {
  writeFileSync(path, `#!/bin/sh\n${text}\n`)
  chmodSync(path, 0o755)
}

/** A release as a worker has it unpacked, whose setup `which` runs. */
const release = (which: Which, at: string, starts = true) => {
  for (const part of ['dist', 'bin', 'node/bin', 'tools/bin']) mkdirSync(join(at, part), { recursive: true, mode: 0o700 })
  writeFileSync(join(at, 'package.json'), '{"type":"module"}')
  // Its worker, which only says that it starts.
  script(join(at, 'althar-worker'), starts ? 'exit 0' : 'exit 1')
  symlinkSync(process.execPath, join(at, 'node/bin/node'))
  for (const tool of ['socat', 'rg']) script(join(at, 'tools/bin', tool), 'exit 0')
  // Bubblewrap that can't start a namespace, wherever it is tried.
  script(join(at, 'tools/bin/bwrap'), 'exit 1')
  if (which === 'typescript') copyFileSync(bundle, join(at, 'dist/althar-worker.js'))
  else {
    copyFileSync(launcher, join(at, 'dist/althar-worker.js'))
    runtimeAt(join(at, 'bin/althar-runtime'))
  }
  const packages = join(at, 'node_modules/@agentclientprotocol')
  mkdirSync(packages, { recursive: true })
  for (const adapter of ['claude-agent-acp', 'codex-acp'])
    for (const file of ['package.json', 'dist/index.js']) {
      const from = join(host, 'node_modules/@agentclientprotocol', adapter, file)
      mkdirSync(join(packages, adapter, 'dist'), { recursive: true })
      copyFileSync(from, join(packages, adapter, file))
    }
  return at
}
/** The runtime at a path of its own, which it finds itself at: as a release carries it, without what only a debugger reads. */
let stripped = ''
const runtimeAt = (path: string) => {
  if (stripped === '') {
    stripped = join(folder('runtime'), 'althar-runtime')
    execFileSync('strip', ['-o', stripped, program()])
  }
  copyFileSync(stripped, path)
}

/** An agent that speaks ACP: it starts, says a model and answers what it is asked. */
const AGENT = `
const modes = { currentModeId: 'default', availableModes: [{ id: 'default', name: 'Default' }, { id: 'plan', name: 'Plan' }] }
const configOptions = [{ type: 'select', id: 'model', name: 'Model', category: 'model', currentValue: 'one',
  options: [{ value: 'one', name: 'Model\\tOne' }, { value: 'two', name: 'Two' }] }]
require('node:readline').createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, method } = JSON.parse(line)
  if (id === undefined) return
  const result = method === 'initialize' ? { protocolVersion: 1, agentCapabilities: {}, agentInfo: { name: 'made-up', version: '1.0.0' } }
    : method === 'session/new' ? { sessionId: 'one', modes, configOptions } : {}
  process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id, result }) + '\\n')
})`

/** A computer of its own, which becomes a worker. */
const computer = () => {
  const root = folder('worker')
  const bin = join(root, 'bin')
  const own = join(root, '.local/bin')
  for (const path of [bin, own]) mkdirSync(path, { recursive: true })
  script(
    join(bin, 'systemctl'),
    `echo "systemctl $*" >> ${root}/asked
[ ! -e ${root}/refuses ] || { echo "no user manager" >&2; exit 1; }
case "$*" in
*list-units*) cat ${root}/units 2>/dev/null;;
*ActiveState*) cat ${root}/state 2>/dev/null || printf 'ActiveState=active\\nNRestarts=0\\n';;
esac
exit 0`,
  )
  script(join(bin, 'sudo'), `echo "sudo $*" >> ${root}/asked; exit 1`)
  // One that starts and one that doesn't, neither saying whether it is signed in; one that says it is not.
  writeFileSync(join(own, 'agent.cjs'), AGENT)
  script(join(own, 'junie'), `exec '${process.execPath}' '${join(own, 'agent.cjs')}'`)
  script(join(own, 'qwen'), 'echo "It has no home here." >&2; exit 3')
  script(join(own, 'copilot'), 'exit 4')
  script(join(own, 'grok'), 'echo "You are not authenticated."; exit 1')
  script(join(own, 'git'), 'echo "git version 9.9.9"')
  script(join(own, 'go'), '[ "$1" = version ] && echo "go version go1.99.1 linux"')
  // The computer's own may take longer to start, the first time, than a tool is waited for.
  script(join(own, 'java'), '[ "$1" = -version ] && echo "openjdk version 17.99.1" >&2')
  const env = {
    HOME: root,
    PATH: `${bin}:/usr/bin:/bin`,
    LANG: 'C.UTF-8',
    TMPDIR: root,
    XDG_DATA_HOME: join(root, 'data'),
    XDG_CONFIG_HOME: join(root, 'config'),
  }
  const [worker, releases] = [join(root, 'data/althar-worker'), join(root, 'data/althar-worker-program')]
  mkdirSync(releases, { recursive: true, mode: 0o700 })
  const plain = (said: string) =>
    said
      .split('\n')
      .filter((line) => !/^\(node:\d+\)|^\(Use `node /.test(line))
      .join('\n')
      .replaceAll(realpathSync(root), '<root>')
      .replaceAll(root, '<root>')
      .replaceAll(/observed\t\d+/g, 'observed\t<now>')
  /** One of a release's commands: what it ended with, and each line it said. */
  const run = (at: string, args: ReadonlyArray<string>, more: Readonly<Record<string, string>> = {}, input?: string) =>
    new Promise<{ readonly code: unknown; readonly said: ReadonlyArray<unknown>; readonly err: string }>((resolve) => {
      const child = execFile(
        join(at, 'node/bin/node'),
        [join(at, 'dist/althar-worker.js'), ...args],
        { env: { ...env, ...more }, timeout: 200_000 },
        (error, out, err) => {
          const lines = plain(out)
            .split('\n')
            .filter((line) => line !== '')
          // What the system said of a file is in each program's own words.
          const system = (value: { readonly code?: unknown }) => (value.code === 'ENOENT' ? { ...value, message: '' } : value)
          const read = (line: string): unknown => (line.startsWith('{') ? system(JSON.parse(line) as object) : line)
          resolve({ code: error === null ? 0 : error.code, said: lines.map(read), err: plain(err) })
        },
      )
      // A sign-in hears what the window writes until it is over.
      if (input === undefined) child.stdin?.end()
      else child.stdin?.write(input)
    })
  const read = (path: string) => plain(readFileSync(path, 'utf8'))
  /** Every file of the worker's, with who may read it, and what each of its own says. */
  const files = (within: string): ReadonlyArray<string> =>
    readdirSync(within, { withFileTypes: true }).flatMap((entry) => {
      const path = join(within, entry.name)
      const name = relative(root, path)
      if (entry.isSymbolicLink()) return [`${name} -> ${plain(readlinkSync(path))}`]
      const said = `${name} ${(statSync(path).mode & 0o777).toString(8)}`
      if (entry.isDirectory()) return [said, ...files(path)]
      const secret = /\.pem$|worker\.key$/.test(name)
      // A launch's variables in the order of their names, which no shell minds.
      const text = read(path).split('\n')
      const sorted = [
        ...text.filter((line) => line.startsWith('export ') && line.includes('=')).toSorted(),
        ...text.filter((line) => !line.startsWith('export ') || !line.includes('=')),
      ]
      return [secret ? said : `${said}\n${sorted.join('\n')}`]
    })
  const left = () => [...files(worker), ...(existsSync(join(root, 'config')) ? files(join(root, 'config')) : [])]
  const asked = () => (existsSync(join(root, 'asked')) ? read(join(root, 'asked')) : '')
  return { root, env, worker, releases, run, left, asked }
}

const WORKSPACE = `home_${'1'.repeat(32)}`
const WORKER = `wrk_${'2'.repeat(32)}`
const base64 = (value: string) => Buffer.from(value).toString('base64url')

describe.skipIf(process.platform !== 'linux')('a worker’s own setup, in either program', () => {
  const authority = newAuthority('Made for a test', Date.now())
  const served = authoritySignedCertificate('Althar', ['home.althar.invalid', 'localhost'], Date.now(), authority)
  /** What a workspace gives a worker whose key this is. */
  const grantFor = (publicKey: string, port: number, more: Readonly<Record<string, unknown>> = {}) => ({
    homeId: WORKSPACE,
    workerId: WORKER,
    authority: authority.certificate,
    certificate: issueCertificate({
      name: WORKER,
      publicKey: Buffer.from(publicKey, 'base64url'),
      use: { kind: 'client' },
      issuer: authority,
      now: Date.now(),
    }),
    serverName: 'home.althar.invalid',
    port,
    addresses: [`127.0.0.1:${port}`],
    ...more,
  })
  /** The public key a worker was installed with, as it says it. */
  const keyOf = (said: ReadonlyArray<unknown>) => (said[0] as { readonly publicKey: string }).publicKey

  beforeAll(() => {
    const vite = createRequire(join(host, 'package.json')).resolve('vite-plus/package.json')
    execFileSync(process.execPath, [join(vite, '../bin/vp'), 'build', '--config', 'vite.worker.config.ts'], { cwd: host, stdio: 'ignore' })
    program()
  })

  const both = async (play: (which: Which, on: ReturnType<typeof computer>) => Promise<unknown>) => {
    const [typescript, rust] = [await play('typescript', computer()), await play('rust', computer())]
    expect(rust).toEqual(typescript)
    return typescript
  }

  it('installs, enrolls, checks and lists its agents, and leaves the same', async () => {
    await both(async (which, on) => {
      const at = release(which, join(on.releases, 'bundle-one'))
      const said: Array<unknown> = []
      const run = async (...args: ReadonlyArray<string>) =>
        said.push([args.map((arg) => arg.replace(on.root, '<root>')), await on.run(at, args)])
      await run('version')
      await run()
      await run('nothing')
      await run('agents')
      await run('join', '--code', 'not a code')
      await run(
        'join',
        '--code',
        `althar-worker1.${base64(JSON.stringify({ homeId: WORKSPACE, addresses: [], port: 1, authority: 'AA', token: 'made-up', expiresAt: 1 }))}`,
      )
      await run('enroll', '--grant', base64('{}'))
      await run('install', '--program', join(on.root, 'bundle-one'))
      await run('install', '--program', join(on.releases, 'other'))
      await run('install', '--program', join(on.releases, 'bundle-none'))
      const installed = await on.run(at, ['install', '--program', at])
      const key = keyOf(installed.said)
      expect(createPublicKey({ key: Buffer.from(key, 'base64url'), format: 'der', type: 'spki' }).asymmetricKeyDetails?.namedCurve).toBe(
        'prime256v1',
      )
      const again = await on.run(at, ['install', '--program', at])
      expect(keyOf(again.said)).toBe(key)
      said.push(installed.code, { ...(installed.said[0] as object), publicKey: '' })
      const port = await ownPort()
      const other = generateKeyPairSync('ec', { namedCurve: 'P-256' })
        .publicKey.export({ type: 'spki', format: 'der' })
        .toString('base64url')
      const grants = [
        grantFor(other, port),
        grantFor(key, port, { relays: ['w-nothing'] }),
        grantFor(key, port, { addresses: ['a b:1'] }),
        grantFor(key, port, { addresses: [] }),
        grantFor(key, port, { workerId: 'wrk_1' }),
        grantFor(key, port, { relays: [`w-${'1'.repeat(32)}.eu.althar-relay.net`], addresses: ['127.0.0.1:1', '[::1]:2'] }),
      ]
      for (const grant of grants) {
        const { code, said: lines, err } = await on.run(at, ['enroll', '--grant', base64(JSON.stringify(grant)), '--first', '::1'])
        said.push(code, lines, err)
      }
      said.push(on.asked().replaceAll(String(port), '<port>'))
      await run('agents')
      await run('check')
      await run('check', '--agents', 'junie', 'nobody')
      await run('check', '--agents', 'Not one')
      await run('sandbox')
      await run('programs', 'git', 'nowhere', join(on.root, '.local/bin/git'), '/nowhere/git')
      await run('programs', 'not one')
      await run('tools', 'nothing@1')
      await run('tools', 'node@')
      mkdirSync(join(on.worker, 'tools/node/24.1.0/bin'), { recursive: true })
      mkdirSync(join(on.worker, 'tools/node/24.10.0/bin'), { recursive: true })
      await run('tools', 'node@24', 'node@24.1')
      await run('sign-in', '--agent', 'nobody')
      await run('sign-in', '--agent', 'junie')
      await run('sign-in', '--agent', 'copilot')
      // Claude Code, as Althar keeps it: signed in by a code its page shows, the second of them.
      const launch = readFileSync(join(on.worker, 'agents/claude-code'), 'utf8')
      const claude = /CLAUDE_CODE_EXECUTABLE='([^']+)'/.exec(launch)?.[1] ?? ''
      mkdirSync(join(claude, '..'), { recursive: true })
      script(
        claude,
        `case "$*" in
'auth status') [ -e ${on.root}/signed ] && echo '{"loggedIn":true,"email":"ada@example.test","subscriptionType":"max"}' || { echo '{"loggedIn":false}'; exit 1; };;
'auth login --claudeai') echo "If it didn't open, visit: https://claude.example/made-up"
  while read -r code; do [ "$code" = two ] && { touch ${on.root}/signed; exit 0; }; echo "Invalid code" >&2; done; exit 1;;
*) exit 5;;
esac`,
      )
      const pasted = ['{"paste":"one"}', 'nothing', '{"paste":" two "}'].map((line) => `${line}\n`).join('')
      said.push(await on.run(at, ['sign-in', '--agent', 'claude-code'], {}, pasted))
      said.push(await on.run(at, ['sign-in', '--agent', 'claude-code', '--way', 'device'], {}, '{"cancel":true}\n'))
      // A timer from before, gone with its check.
      writeFileSync(join(on.root, 'config/systemd/user/althar-worker-update.timer'), '')
      await run('check')
      said.push(
        on.left().map((file) => file.replaceAll(String(port), '<port>')),
        on.asked().replaceAll(String(port), '<port>'),
      )
      return JSON.parse(JSON.stringify(said).replaceAll(String(port), '<port>')) as unknown
    })
  })

  /** A workspace's port that takes a worker's certificate, and speaks HTTP/2 once it has. */
  const workspacePort = async (answers: 'settings' | 'nothing', ca = authority.certificate, serves = served) => {
    const { createServer: createTls } = await import('node:tls')
    const server = createTls(
      { key: serves.key, cert: serves.certificate, ca, requestCert: true, rejectUnauthorized: true, ALPNProtocols: ['h2'] },
      (socket) => {
        socket.on('error', () => undefined)
        if (answers === 'settings') socket.write(Buffer.from([0, 0, 0, 4, 0, 0, 0, 0, 0]))
        else socket.end()
      },
    )
    server.on('tlsClientError', () => undefined)
    const port = await ownPort()
    await new Promise<void>((resolve) => server.listen(port, '127.0.0.1', resolve))
    stops.push(() => server.close())
    return port
  }

  it('says which addresses reach its workspace, and joins by a code', async () => {
    const taken = await workspacePort('settings')
    const ended = await workspacePort('nothing')
    const refused = await workspacePort('settings', newAuthority('Another', Date.now()).certificate)
    const elsewhere = authoritySignedCertificate('Another', ['elsewhere.test'], Date.now(), newAuthority('Another', Date.now()))
    const other = createServer({ key: elsewhere.key, cert: elsewhere.certificate })
    const strange = await ownPort()
    await new Promise<void>((resolve) => other.listen(strange, '127.0.0.1', resolve))
    stops.push(() => other.close())
    const another = newAuthority('Another', Date.now())
    const imposter = await workspacePort(
      'settings',
      authority.certificate,
      authoritySignedCertificate('Another', ['home.althar.invalid'], Date.now(), another),
    )
    const misnamed = await workspacePort(
      'settings',
      authority.certificate,
      authoritySignedCertificate('Another', ['elsewhere.test'], Date.now(), authority),
    )
    const silent = createSilent((socket) => socket.on('error', () => undefined))
    const plain = createSilent((socket) => socket.on('error', () => undefined).end('HTTP/1.1 400 Bad Request\r\n\r\n'))
    const listening = async (server: typeof silent) => {
      const port = await ownPort()
      await new Promise<void>((resolve) => server.listen(port, '127.0.0.1', resolve))
      stops.push(() => server.close())
      return port
    }
    const [mute, http] = [await listening(silent), await listening(plain)]
    const closed = await ownPort()
    const names = new Map([
      [taken, 'taken'],
      [ended, 'ended'],
      [refused, 'refused'],
      [strange, 'strange'],
      [closed, 'closed'],
      [imposter, 'imposter'],
      [misnamed, 'misnamed'],
      [mute, 'mute'],
      [http, 'http'],
    ])
    const named = (value: unknown) =>
      JSON.parse(
        [...names].reduce(
          (text, [port, name]) => text.replaceAll(`:${port}`, `:<${name}>`).replaceAll(`port ${port}`, `port <${name}>`),
          JSON.stringify(value),
        ),
      ) as unknown
    await both(async (which, on) => {
      const at = release(which, join(on.releases, 'bundle-one'))
      const said: Array<unknown> = []
      const run = async (...args: ReadonlyArray<string>) => said.push(await on.run(at, args))
      await run('reach')
      await run('reach', '--worker', 'nobody')
      const key = keyOf((await on.run(at, ['install', '--program', at])).said)
      const enrolled = createServer({ key: served.key, cert: served.certificate }, (request, response) => {
        let body = ''
        request.on('data', (data: Buffer) => (body += data.toString()))
        request.on('end', () => {
          const { token, publicKey, name } = JSON.parse(body) as Record<string, string>
          said.push({
            method: request.method,
            url: request.url,
            type: request.headers['content-type'],
            token,
            name,
            its: publicKey === key,
          })
          const [status, answer] =
            token === 'made-up-used'
              ? [403, { message: 'That code was used.' }]
              : token === 'made-up-wrong'
                ? [200, { nothing: true }]
                : [200, grantFor(key, token === 'made-up-shut' ? closed : taken, { addresses: [`127.0.0.1:${taken}`] })]
          response
            .writeHead(status, { 'content-type': 'application/json' })
            .end(JSON.stringify(token === 'made-up-shut' ? { ...answer, addresses: [`127.0.0.1:${closed}`] } : answer))
        })
      })
      const port = await ownPort()
      await new Promise<void>((resolve) => enrolled.listen(port, '127.0.0.1', resolve))
      const der = Buffer.from(authority.certificate.replaceAll(/-----[^-]+-----|\s/g, ''), 'base64').toString('base64url')
      const code = (token: string, addresses = [`127.0.0.1:${port}`]) =>
        `althar-worker1.${base64(JSON.stringify({ homeId: WORKSPACE, addresses, port, authority: der, token, expiresAt: Date.now() + 60_000 }))}`
      await run(
        'join',
        '--code',
        code(
          'made-up',
          [closed, strange, imposter, misnamed, mute, http].map((port) => `127.0.0.1:${port}`).concat('nowhere.althar.invalid:1'),
        ),
        '--name',
        'Studio',
      )
      await run('join', '--code', code('made-up-used'), '--name', 'Studio')
      await run('join', '--code', code('made-up-wrong'), '--name', 'Studio')
      await run('join', '--code', code('made-up-shut'), '--name', 'Studio')
      await run('join', '--code', ` ${code('made-up')}\n`, '--name', 'Studio')
      enrolled.close()
      await run('reach')
      await run('reach', '--worker', WORKER)
      await run('reach', '--worker', `wrk_${'3'.repeat(32)}`)
      await run(
        'reach',
        '--add',
        `127.0.0.1:${closed}`,
        `127.0.0.1:${strange}`,
        `127.0.0.1:${refused}`,
        `127.0.0.1:${ended}`,
        ...[imposter, misnamed, mute, http].map((port) => `127.0.0.1:${port}`),
        'not an address',
        '127.0.0.1',
        'nowhere.althar.invalid:1',
      )
      said.push(readFileSync(join(on.worker, 'enrollment'), 'utf8'), on.asked())
      return named(JSON.parse(JSON.stringify(said).replaceAll(`:${port}`, ':<enrolls>')) as unknown)
    })
  })

  it('moves to the release its workspace names, from either program’s to either’s', async () => {
    const pair = generateKeyPairSync('ed25519')
    const pem = pair.publicKey.export({ format: 'pem', type: 'spki' }).toString().trim()
    const keyId = createHash('sha256')
      .update(pair.publicKey.export({ format: 'der', type: 'spki' }))
      .digest('hex')
    const signed = (manifest: unknown) => {
      const payload = Buffer.from(JSON.stringify(manifest))
      return JSON.stringify({
        format: 1,
        keyId,
        payload: payload.toString('base64url'),
        signature: sign(null, payload, pair.privateKey).toString('base64url'),
      })
    }
    const store = folder('releases')
    const port = await ownPort()
    const feed = `https://localhost:${port}`
    const server = createServer({ key: served.key, cert: served.certificate }, (request, response) => {
      const path = join(store, (request.url ?? '').replaceAll('/', '_'))
      if (!existsSync(path)) return response.writeHead(404).end()
      const bytes = readFileSync(path)
      return response.writeHead(200, { 'content-length': bytes.length }).end(bytes)
    })
    await new Promise<void>((resolve) => server.listen(port, '127.0.0.1', resolve))
    stops.push(() => server.close())
    const trusted = join(store, 'authority.pem')
    writeFileSync(trusted, authority.certificate)
    const manifestOf = (version: string, more: Readonly<Record<string, unknown>>) => ({
      format: 1,
      version,
      sequence: 1,
      publishedAt: isoAfter(-60_000),
      expiresAt: isoAfter(86_400_000),
      platform: 'linux',
      arch: ARCH,
      updaterProtocol: 1,
      apiVersion: 1,
      storage: 'a'.repeat(64),
      product: 'worker',
      archive: { url: `${feed}/none`, sha256: 'b'.repeat(64), bytes: 1 },
      files: 1,
      unpackedBytes: 1,
      ...more,
    })
    /** Publishes a release of `which`, under its tag, as its base. */
    const publish = (which: Which, version: string, starts = true) => {
      const tree = release(which, join(folder('tree'), 'release'), starts)
      // What an archive carries is files: the Node it would bring is this computer's.
      rmSync(join(tree, 'node/bin/node'))
      script(join(tree, 'node/bin/node'), `exec '${process.execPath}' "$@"`)
      const name = `_${version}.tar.gz`
      execFileSync('tar', [
        '-czf',
        join(store, name),
        '--format=ustar',
        '--owner=0',
        '--group=0',
        '-C',
        tree,
        'dist',
        'althar-worker',
        'package.json',
        'node',
        'tools',
        'bin',
        'node_modules',
      ])
      const bytes = readFileSync(join(store, name))
      const all = readdirSync(tree, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile())
      const base = {
        url: `${feed}/${name.slice(1)}`,
        sha256: createHash('sha256').update(bytes).digest('hex'),
        bytes: bytes.length,
        files: all.length,
        unpackedBytes: all.reduce((sum, entry) => sum + statSync(join(entry.parentPath, entry.name)).size, 0),
      }
      writeFileSync(join(store, `_host-v${version}_althar-worker-linux-${ARCH}.json`), signed(manifestOf(version, { base })))
      return base.sha256
    }
    const installed = (version: string, product?: string) => signed(manifestOf(version, product === undefined ? {} : { product }))
    await both(async (which, on) => {
      const at = release(which, join(on.releases, 'bundle-one'))
      writeFileSync(join(at, '.release-key'), `${pem}\n`)
      writeFileSync(join(at, '.manifest'), installed(VERSION))
      const said: Array<unknown> = []
      const more = { NODE_EXTRA_CA_CERTS: trusted, SSL_CERT_FILE: trusted }
      const update = async () => said.push(await on.run(at, ['update'], more))
      const key = keyOf((await on.run(at, ['install', '--program', at])).said)
      await on.run(at, ['enroll', '--grant', base64(JSON.stringify(grantFor(key, 1)))])
      const ask = (text: string) => writeFileSync(join(on.worker, 'update-to'), text, { mode: 0o600 })
      writeFileSync(join(on.worker, 'release-base'), `${feed}/\n`, { mode: 0o600 })
      // None asked for, the one it runs, and none published.
      await update()
      ask(`${VERSION}\n`)
      await update()
      ask('9.0.0\nanyway\n')
      await update()
      said.push(readFileSync(join(on.worker, 'update-to'), 'utf8'))
      // Another's, signed.
      writeFileSync(join(store, `_host-v9.0.1_althar-worker-linux-${ARCH}.json`), installed('9.0.0'))
      ask('9.0.1\n')
      await update()
      writeFileSync(join(store, `_host-v9.0.2_althar-worker-linux-${ARCH}.json`), installed('9.0.2', 'host'))
      ask('9.0.2\n')
      await update()
      return said
    })

    const from = (which: Which) => {
      const on = computer()
      const at = release(which, join(on.releases, 'bundle-one'))
      writeFileSync(join(at, '.release-key'), `${pem}\n`)
      writeFileSync(join(at, '.manifest'), installed(VERSION))
      const more = { NODE_EXTRA_CA_CERTS: trusted, SSL_CERT_FILE: trusted }
      const ask = (text: string) => writeFileSync(join(on.worker, 'update-to'), text, { mode: 0o600 })
      const enroll = async () => {
        const key = keyOf((await on.run(at, ['install', '--program', at])).said)
        await on.run(at, ['enroll', '--grant', base64(JSON.stringify(grantFor(key, 1)))])
        writeFileSync(join(on.worker, 'release-base'), feed, { mode: 0o600 })
      }
      return { on, at, ask, enroll, update: () => on.run(at, ['update'], more), current: join(on.releases, 'current') }
    }
    // Every release of these is known by its own digest, which differs by the program it carries.
    const known = (value: unknown, ...sums: ReadonlyArray<string>) =>
      JSON.parse(sums.reduce((text, sum, at) => text.replaceAll(sum, `<release ${at}>`), JSON.stringify(value))) as unknown
    const shut = publish('typescript', '9.1.0', false)
    const stayed = publish('typescript', '9.1.1')
    const turned = { typescript: publish('typescript', '9.2.0'), rust: publish('rust', '9.2.1') }
    const play = async (which: Which) => {
      const { on, at, ask, enroll, update, current } = from(which)
      await enroll()
      const said: Array<unknown> = []
      // One that can't start here, which isn't tried again.
      ask('9.1.0\n')
      said.push(await update(), readdirSync(on.releases).toSorted(), await update())
      // A task at work, and one whose folder only its guardian holds.
      writeFileSync(join(on.root, 'units'), 'althar-managed-war_1-cmd_1.service loaded active running\n')
      ask('9.1.1\n')
      said.push(await update())
      writeFileSync(join(on.root, 'units'), 'althar-agent-war_1.service loaded active running\n')
      // One that doesn't stay up: back to the one before.
      writeFileSync(join(on.root, 'state'), 'ActiveState=failed\nNRestarts=3\n')
      said.push(await update(), readlinkSync(current) === at, readdirSync(on.releases).toSorted())
      said.push(on.asked(), readdirSync(on.worker).toSorted())
      return known(said, shut, stayed)
    }
    expect(await play('rust')).toEqual(await play('typescript'))

    /** From one program's release to the other's, which then checks itself by its own commands. */
    const turn = async (which: Which, to: Which) => {
      const { on, ask, enroll, update, current } = from(which)
      await enroll()
      const version = to === 'rust' ? '9.2.1' : '9.2.0'
      ask(`${version}\n`)
      const said = [await update(), readlinkSync(current), await on.run(current, ['check']), on.left(), on.asked()]
      return JSON.parse(JSON.stringify(known(said, turned[to])).replaceAll(version, '<version>').replaceAll(on.root, '<root>')) as unknown
    }
    expect(await turn('rust', 'typescript')).toEqual(await turn('typescript', 'rust'))
  })
})
