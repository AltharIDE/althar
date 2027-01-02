import { createHash } from 'node:crypto'
import { chmodSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { crc32 } from 'node:zlib'

import { type AgentDefinition, agents } from '@althar/provider-adapters'
import { removeTreeSync } from '@althar/testing'
import { vectors } from '@althar/testing/vectors'
import { Effect } from 'effect'
import { zipSync } from 'fflate'
import { afterAll, describe, it } from 'vitest'

import { Installs } from '../../../src/agents/installs/installs'

/*
 * An agent downloaded, checked, kept and found, for the Rust to do the same (apps/runtime/crates/place/tests/agents/
 * installs.rs): each case is a new folder and what is done in it, step by step, over a network the case says all of; each
 * step gives what it answered, what was asked of the network and what is kept afterwards. The archives are packed here, byte
 * by byte, so a computer's own tar and gzip decide nothing of them.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/installs.json', import.meta.url))

type Cli = NonNullable<AgentDefinition['cli']>

interface Answer {
  /** What the address asked starts with. */
  readonly at: string
  readonly status?: number
  readonly json?: unknown
  readonly text?: string
  /** Bytes, in base64. */
  readonly bytes?: string
  /** The network fails before it answers, or part-way through the body. */
  readonly fails?: 'at once' | 'part-way'
  /** It says how long it is. */
  readonly length?: boolean
}

interface Step {
  readonly do: 'install' | 'adopt' | 'state' | 'keptAt'
  readonly agent: 'opencode' | 'antigravity' | 'codex'
  readonly cli: Omit<Cli, 'bundled' | 'fits'> | null
  readonly network?: ReadonlyArray<Answer>
}

interface Case {
  readonly platform?: string
  readonly arch?: string
  readonly musl?: boolean
  readonly noRoot?: boolean
  /** Files by path in the folder, one that can be run; `-> path` for a link. */
  readonly files?: Readonly<Record<string, string>>
  readonly steps: ReadonlyArray<Step>
}

/** A tar of these files by path, in the order given: `-> path` for a link; each can be run. */
const tar = (files: Readonly<Record<string, string>>) => {
  const blocks: Buffer[] = []
  for (const [path, held] of Object.entries(files)) {
    const target = held.startsWith('-> ') ? held.slice(3) : undefined
    const body = Buffer.from(target === undefined ? held : '')
    const head = Buffer.alloc(512)
    const octal = (value: number, at: number, length: number) => head.write(`${value.toString(8).padStart(length - 1, '0')}\0`, at)
    head.write(path, 0)
    octal(0o755, 100, 8)
    octal(0, 108, 8)
    octal(0, 116, 8)
    octal(body.length, 124, 12)
    octal(1_700_000_000, 136, 12)
    head.write('        ', 148)
    head.write(target === undefined ? '0' : '2', 156)
    head.write(target ?? '', 157)
    head.write('ustar\0', 257)
    head.write('00', 263)
    octal(
      head.reduce((sum, byte) => sum + byte, 0),
      148,
      7,
    )
    head.write(' ', 155)
    blocks.push(head, body, Buffer.alloc((512 - (body.length % 512)) % 512))
  }
  return Buffer.concat([...blocks, Buffer.alloc(1024)])
}

/** Bytes as gzip, nothing in them made smaller. */
const gzip = (bytes: Buffer) => {
  if (bytes.length > 0xffff) throw new Error('One block holds no more')
  const ends = Buffer.alloc(8)
  ends.writeUInt32LE(crc32(bytes), 0)
  ends.writeUInt32LE(bytes.length, 4)
  const block = Buffer.from([1, 0, 0, 0, 0])
  block.writeUInt16LE(bytes.length, 1)
  block.writeUInt16LE(~bytes.length & 0xffff, 3)
  return Buffer.concat([Buffer.from([0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 255]), block, bytes, ends])
}

const zip = (files: Readonly<Record<string, string>>) =>
  Buffer.from(
    zipSync(Object.fromEntries(Object.entries(files).map(([name, held]) => [name, new TextEncoder().encode(held)])), {
      mtime: new Date(2026, 0, 2),
    }),
  )

const sha256 = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('hex')
const integrity = (bytes: Buffer) => `sha512-${createHash('sha512').update(bytes).digest('base64')}`
const says = (words: string) => `#!/bin/sh\necho "${words}"\n`

/* OpenCode, from its releases on GitHub. */

const FILE = 'opencode-linux-x64.tar.gz'
const RELEASES = 'https://api.github.com/repos/anomalyco/opencode/releases'
const DOWNLOAD = 'https://github.example/download'

const released = (line?: string): Cli => ({
  name: 'opencode',
  guide: 'https://opencode.example/install',
  download: {
    repository: 'anomalyco/opencode',
    ...(line === undefined ? {} : { line }),
    assets: { 'linux-x64': FILE, 'linux-x64-musl': 'opencode-linux-x64-musl.tar.gz', 'darwin-x64': 'opencode-darwin-x64.zip' },
    size: '45 MB',
  },
})

const release = (tag: unknown, bytes: Buffer, more: object = {}, file: object = {}) => ({
  tag_name: tag,
  assets: [
    { name: 'checksums.txt', browser_download_url: 'https://github.example/sums' },
    { name: FILE, browser_download_url: DOWNLOAD, digest: `sha256:${sha256(bytes)}`, ...file },
  ],
  ...more,
})

const github = (answer: unknown, bytes: Buffer, more: Partial<Answer> = {}): ReadonlyArray<Answer> => [
  { at: RELEASES, json: answer },
  { at: DOWNLOAD, bytes: bytes.toString('base64'), length: true, ...more },
]

const opencode = (network: ReadonlyArray<Answer>, line?: string): Step => ({
  do: 'install',
  agent: 'opencode',
  cli: released(line),
  network,
})
const packed = (version: string) => gzip(tar({ README: 'OpenCode', opencode: says(version) }))
const state = (step: Pick<Step, 'agent' | 'cli'>): Step => ({ do: 'state', agent: step.agent, cli: step.cli })

/* Antigravity, pinned to a zip. */

const ZIP = 'https://dl.google.example/agy.zip'
const SERVER = { 'agy_acp_server.par': says('server'), localharness_external: says('harness') }

const pinned = (held: Readonly<Record<string, string>> | Buffer, pins: { zip?: string; files?: object; version?: string } = {}): Step => {
  const bytes = Buffer.isBuffer(held) ? held : zip(held)
  return {
    do: 'install',
    agent: 'antigravity',
    cli: {
      name: 'agy_acp_server.par',
      download: {
        version: pins.version ?? '1.3.0',
        size: '300 MB',
        assets: {
          'linux-x64': {
            url: ZIP,
            sha256: pins.zip ?? sha256(bytes),
            files: (pins.files ?? Object.fromEntries(Object.entries(SERVER).map(([name, words]) => [name, sha256(words)]))) as Record<
              string,
              string
            >,
          },
          'win32-x64': {
            url: ZIP,
            sha256: sha256(bytes),
            files: { 'agy_acp_server.par.exe': sha256('server'), localharness_external: sha256('harness') },
          },
        },
      },
    },
    network: [{ at: ZIP, bytes: bytes.toString('base64'), length: true }],
  }
}

/* Codex's program, from npm. */

const TARBALL = 'https://registry.example/codex-linux-x64.tgz'
const PACKAGE = {
  'package/package.json': '{"name":"@openai/codex","version":"0.99.0-linux-x64"}',
  'package/vendor/bin/codex': says('codex 0.99.0'),
  'package/vendor/voice/lib.so': 'never runs',
}

const npm = (
  held: Readonly<Record<string, string>> | Buffer,
  pins: { integrity?: string; version?: string; bytes?: number } = {},
  answer: Partial<Answer> = {},
): Step => {
  const bytes = Buffer.isBuffer(held) ? held : gzip(tar(held))
  return {
    do: 'install',
    agent: 'codex',
    cli: {
      name: 'codex',
      download: {
        npm: true,
        version: '0.99.0',
        assets: {
          'linux-x64': {
            name: '@openai/codex',
            version: pins.version ?? '0.99.0-linux-x64',
            tarball: TARBALL,
            integrity: pins.integrity ?? integrity(bytes),
            program: 'vendor/bin/codex',
            prune: ['vendor/voice', 'vendor/nothing'],
            bytes: pins.bytes ?? 1_234_567,
          },
        },
      },
    },
    network: [{ at: TARBALL, bytes: bytes.toString('base64'), ...answer }],
  }
}
const adopts = { ...npm(PACKAGE), do: 'adopt' as const, network: [] }
const BUNDLED = Object.fromEntries(Object.entries(PACKAGE).map(([path, held]) => [path.replace('package/', 'bundled/'), held]))

const good = packed('9.9.9')
const line = [
  release('v1.99.0', good),
  release('v2.99.0-beta.1', good, { prerelease: true }),
  release('v2.99.0', good, { draft: true }),
  release('process-daemon-v0.4.0', good),
  release('v2.2.5', good),
  release('v2.2.4', good),
]

const CASES: Readonly<Record<string, Case>> = {
  'the newest release on its line, then the one after it': {
    steps: [
      state(opencode([], 'v2.')),
      opencode(github(line, good), 'v2.'),
      state(opencode([], 'v2.')),
      { ...state(opencode([], 'v2.')), do: 'keptAt' },
      opencode(github([release('v2.3.0', packed('2.3.0'))], packed('2.3.0')), 'v2.'),
      opencode([{ at: RELEASES, fails: 'at once' }], 'v2.'),
    ],
  },
  'the latest release, its program a level or two down': {
    steps: [
      opencode(
        github(
          release('v3', gzip(tar({ 'a/README': 'x', 'a/bin/opencode': says('3') }))),
          gzip(tar({ 'a/README': 'x', 'a/bin/opencode': says('3') })),
        ),
      ),
    ],
  },
  'what GitHub answers that nothing is taken from': {
    steps: [
      opencode([{ at: RELEASES, status: 403 }]),
      opencode([{ at: RELEASES, text: 'not json' }]),
      opencode([{ at: RELEASES, json: {} }]),
      opencode([{ at: RELEASES, json: {} }], 'v2.'),
      opencode([{ at: RELEASES, json: [] }], 'v2.'),
      opencode(github(release('v2/../../x', good), good)),
      opencode(github(release('v'.repeat(41), good), good)),
      opencode(github(release(7, good), good)),
      opencode(github(release('v2', good, { assets: [] }), good)),
      opencode(github(release('v2', good, {}, { digest: null }), good)),
      opencode(github(release('v2', good, {}, { digest: `sha256:${'0'.repeat(63)}` }), good)),
      opencode(github(release('v2', good, {}, { browser_download_url: null }), good)),
      opencode(github(release('v2', good, {}, { digest: `sha256:${'0'.repeat(64)}` }), good)),
      opencode(github(release('v2', good), good, { status: 404 })),
      opencode(github(release('v2', good), good, { fails: 'at once' })),
      opencode(github(release('v2', good), good, { fails: 'part-way' })),
    ],
  },
  'an archive that holds nothing to run': {
    steps: [
      gzip(tar({ README: 'nothing' })),
      gzip(tar({ payload: says('outside'), opencode: '-> payload' })),
      gzip(tar({ 'a/b/c/d/opencode': says('too far down') })),
      gzip(tar({ opencode: '#!/bin/sh\nexit 3\n' })),
      Buffer.from('not an archive'),
    ].map((bytes) => opencode(github(release('v2', bytes), bytes))),
  },
  'nothing for this computer, and nowhere to keep it': {
    arch: 'riscv64',
    steps: [state(pinned(SERVER)), pinned(SERVER), state(opencode([])), opencode([]), npm(PACKAGE), state(npm(PACKAGE))],
  },
  'nowhere to keep one': { noRoot: true, steps: [state(opencode([])), opencode([]), { ...state(npm(PACKAGE)), do: 'keptAt' }, adopts] },
  'an agent with nothing to download': {
    steps: [
      { ...state(opencode([])), cli: null },
      { do: 'install', agent: 'opencode', cli: { name: 'opencode', guide: 'x' }, network: [] },
    ],
  },
  'musl’s build on a musl Linux': {
    musl: true,
    steps: [
      opencode(github(release('v2', good, {}, { name: 'opencode-linux-x64-musl.tar.gz' }), good)),
      // One with none of its own takes the other.
      pinned(SERVER),
    ],
  },
  'a pinned version, whole, then the next': {
    steps: [
      state(pinned(SERVER)),
      pinned(SERVER),
      state(pinned(SERVER)),
      state(pinned(SERVER, { version: '1.4.0' })),
      pinned(SERVER, { version: '1.4.0' }),
      // The same again, over itself.
      pinned(SERVER, { version: '1.4.0' }),
    ],
  },
  'a pinned zip that isn’t what it was pinned with': {
    steps: [
      pinned(SERVER, { zip: '0'.repeat(64) }),
      pinned(SERVER, { files: { ...pins(SERVER), localharness_external: '0'.repeat(64) } }),
      pinned({ ...SERVER, 'extra.sh': 'planted' }),
      pinned({ ...SERVER, '../escaped': 'planted' }),
      pinned({ 'agy_acp_server.par': SERVER['agy_acp_server.par'] }),
      pinned({ localharness_external: 'x' }, { files: pins({ localharness_external: 'x' }) }),
      pinned(Buffer.from('not a zip at all, though it is what was pinned'.repeat(20))),
    ],
  },
  'Windows’, behind a junction': {
    platform: 'win32',
    // Found nowhere here, as its paths are Windows'.
    steps: ['1.3.0', '1.4.0'].map((version) =>
      pinned({ 'agy_acp_server.par.exe': 'server', localharness_external: 'harness' }, { version }),
    ),
  },
  'a package npm has, whole, then the next': {
    steps: [
      state(npm(PACKAGE)),
      npm(PACKAGE, {}, { length: true }),
      state(npm(PACKAGE)),
      state(npm(PACKAGE, { version: '1.0.0-linux-x64' })),
      { ...npm(PACKAGE, { version: '1.0.0-linux-x64' }), do: 'keptAt' },
      npm(PACKAGE, { version: '1.0.0-linux-x64' }),
    ],
  },
  'a package that isn’t the one pinned, or doesn’t run': {
    steps: [
      npm(PACKAGE, { integrity: integrity(Buffer.from('another')) }),
      npm({ 'package/README.md': 'no program' }),
      npm({ 'package/README.md': 'x', 'package/vendor/bin/codex': '-> ../../README.md' }),
      npm({ 'package/vendor/bin/codex': '#!/bin/sh\nexit 3\n' }),
      npm(Buffer.from('not a package')),
      npm(PACKAGE, {}, { status: 500 }),
      npm(PACKAGE, {}, { fails: 'at once' }),
      npm(PACKAGE, {}, { fails: 'part-way' }),
      npm(PACKAGE, { bytes: 1e15 }),
    ],
  },
  'a package already here, adopted': {
    files: BUNDLED,
    steps: [adopts, state(npm(PACKAGE)), { ...pinned(SERVER), do: 'adopt', network: [] }],
  },
  'a package here that isn’t the one pinned': {
    files: { ...BUNDLED, 'bundled/package.json': '{"name":"@openai/codex","version":"0.98.0"}' },
    steps: [adopts],
  },
  'a package here with a link for its program': {
    files: { ...BUNDLED, 'bundled/vendor/bin/codex': '-> ../../package.json' },
    steps: [adopts],
  },
}

function pins(files: Readonly<Record<string, string>>) {
  return Object.fromEntries(Object.entries(files).map(([name, held]) => [name, sha256(held)]))
}

const put = (folder: string, files: Readonly<Record<string, string>>) => {
  for (const [path, held] of Object.entries(files)) {
    const at = join(folder, path)
    mkdirSync(dirname(at), { recursive: true })
    if (held.startsWith('-> ')) symlinkSync(held.slice(3), at)
    else {
      writeFileSync(at, held)
      chmodSync(at, 0o755)
    }
  }
}

/** What is kept, by path: what a link points at, what a file holds and whether it can be run. */
const heldIn = (root: string, folder: string, at = ''): Record<string, string> => {
  const all: Record<string, string> = {}
  for (const name of readdirSync(join(root, at)).toSorted()) {
    const path = at === '' ? name : `${at}/${name}`
    const found = lstatSync(join(root, path))
    if (found.isSymbolicLink()) all[path] = `-> ${readlinkSync(join(root, path)).replace(folder, '$FOLDER')}`
    else if (found.isDirectory()) Object.assign(all, { [path]: '/' }, heldIn(root, folder, path))
    else all[path] = `${(found.mode & 0o111) === 0 ? '' : 'x '}${readFileSync(join(root, path), 'utf8')}`
  }
  return all
}

const network = (answers: ReadonlyArray<Answer>, asked: Array<string>) =>
  (async (url: string) => {
    asked.push(url)
    const answer = answers.find((each) => url.startsWith(each.at))
    if (answer === undefined || answer.fails === 'at once') throw new Error('offline')
    const bytes =
      answer.bytes === undefined ? Buffer.from(answer.text ?? JSON.stringify(answer.json ?? null)) : Buffer.from(answer.bytes, 'base64')
    const body = new ReadableStream<Uint8Array>({
      start: (out) => {
        out.enqueue(new Uint8Array(bytes.subarray(0, 100)))
        if (answer.fails === 'part-way') return out.error(new Error('reset'))
        if (bytes.length > 100) out.enqueue(new Uint8Array(bytes.subarray(100)))
        out.close()
      },
    })
    return new Response(body, {
      status: answer.status ?? 200,
      headers: answer.length === true ? { 'content-length': String(bytes.length) } : {},
    })
  }) as unknown as typeof fetch

// The programs it downloads are shell scripts, which Windows can't run.
describe.skipIf(process.platform === 'win32')('installs, as vectors', () => {
  afterAll(kept)

  it.each(Object.entries(CASES))('%s', async (name, all) => {
    const folder = mkdtempSync(join(tmpdir(), 'althar-install-vectors-'))
    const root = join(folder, 'agents')
    mkdirSync(root)
    put(folder, all.files ?? {})
    const gave: unknown[] = []
    for (const step of all.steps) {
      const asked: string[] = []
      const heard: Array<[number, number | null]> = []
      const { cli: _, ...bare } = agents[step.agent]
      const agent: AgentDefinition = step.cli === null ? bare : { ...bare, cli: step.cli }
      const work = Effect.gen(function* () {
        const installs = yield* Installs
        if (step.do === 'state') return { ...(yield* installs.state(agent)), outgrown: installs.outgrown(agent) }
        if (step.do === 'keptAt') return installs.keptAt(agent)
        const done =
          step.do === 'adopt'
            ? installs.adopt(agent, join(folder, 'bundled'))
            : Effect.as(
                installs.install(agent, (received, total) => heard.push([received, total ?? null])),
                true,
              )
        return yield* Effect.match(done, {
          onFailure: (failed) => ({ failed: failed.summary, of: failed.agentId }) as unknown,
          onSuccess: (well) => well as unknown,
        })
      })
      const answered = await Effect.runPromise(
        Effect.provide(
          work,
          Installs.layer({
            ...(all.noRoot === true ? {} : { root }),
            platform: all.platform ?? 'linux',
            arch: all.arch ?? 'x64',
            musl: all.musl ?? false,
            fetch: network(step.network ?? [], asked),
            search: { env: { PATH: '' }, dirs: [] },
          }),
        ),
      )
      gave.push({
        gave: JSON.parse(JSON.stringify(answered ?? null).replaceAll(folder, '$FOLDER')) as unknown,
        asked,
        heard: heard.at(-1) ?? null,
        kept: heldIn(root, folder),
      })
    }
    removeTreeSync(folder)
    vector(name, all, gave)
  })
})
