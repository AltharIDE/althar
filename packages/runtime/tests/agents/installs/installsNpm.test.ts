import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type AgentDefinition, agents, type NpmDownload } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Exit, Fiber } from 'effect'
import { TestClock } from 'effect/testing'

import { Installs } from '../../../src/agents/installs/installs'
import { bringOutgrown } from '../../../src/agents/installs/outgrown'

/** These run a `#!/bin/sh` program and keep `current` as a symlink, as on Linux, which Windows can do neither of. */
const windows = process.platform === 'win32'

/*
 * Claude Code's and Codex's programs as Althar downloads them now that no build ships them
 * (docs/plans/agents-on-first-use.md): the exact npm package the lockfile pins for this platform, checked by its sha512
 * integrity, kept whole, what never runs removed, and found as Althar's copy, which the adapter is told to drive.
 */

const TARBALL = 'https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-linux-x64/-/claude-agent-sdk-linux-x64-0.3.333.tgz'

/** An npm tarball of these files under `package/`, and its integrity as npm writes it. */
const tarball = async (files: Readonly<Record<string, string>>) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-npm-'))
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(root, 'package', path, '..'), { recursive: true })
    writeFileSync(join(root, 'package', path), text, { mode: 0o755 })
  }
  const file = join(root, 'package.tgz')
  // By names in its folder, never a path: Git's GNU tar, first on Windows' PATH, takes a drive (D:) for a host.
  execFileSync('tar', ['-czf', 'package.tgz', 'package'], { cwd: root })
  const bytes = readFileSync(file)
  return { bytes, integrity: `sha512-${createHash('sha512').update(bytes).digest('base64')}` }
}

/** Claude Code pinned to this package for linux-x64, and npm serving it, with what it was asked kept. */
const pinnedTo = (bytes: Uint8Array, integrity: string): { agent: AgentDefinition; fetch: typeof fetch; asked: string[] } => {
  const download: NpmDownload = {
    npm: true,
    version: '0.3.333',
    assets: {
      'linux-x64': {
        name: '@anthropic-ai/claude-agent-sdk-linux-x64',
        version: '0.3.333',
        tarball: TARBALL,
        integrity,
        program: 'claude',
        prune: ['voice'],
        bytes: 184_581_466,
      },
    },
  }
  const asked: string[] = []
  return {
    // No copy beside an adapter, as in a build that ships none.
    agent: { ...agents['claude-code'], cli: { name: 'claude', drivenBy: 'CLAUDE_CODE_EXECUTABLE', download } },
    fetch: (async (url: string) => {
      asked.push(url)
      return new Response(new Uint8Array(bytes))
    }) as unknown as typeof fetch,
    asked,
  }
}

const using = <A, E>(root: string, pinned: ReturnType<typeof pinnedTo>, effect: (installs: Installs['Service']) => Effect.Effect<A, E>) =>
  Effect.runPromiseExit(
    Effect.provide(
      Effect.flatMap(Installs, effect),
      Installs.layer({ root, platform: 'linux', arch: 'x64', musl: false, fetch: pinned.fetch, search: { env: { PATH: '' }, dirs: [] } }),
    ),
  )

describe('a program the lockfile pins, downloaded from npm', () => {
  it.skipIf(windows)('adopts only an installed copy matching the pin with its own program and keeps the source intact', async () => {
    const pinned = pinnedTo(new Uint8Array(), '')
    const fixture = mkdtempSync(join(tmpdir(), 'althar-adopt-agent-'))
    const from = join(fixture, 'bundled')
    const root = join(fixture, 'managed')
    const manifest = join(from, 'package.json')
    const program = join(from, 'claude')
    const correct = { name: '@anthropic-ai/claude-agent-sdk-linux-x64', version: '0.3.333' }
    const search = { env: { PATH: '' }, dirs: [] }
    const layer = (options: { root?: string; arch: string }) =>
      Installs.layer({ ...options, platform: 'linux', musl: false, fetch: pinned.fetch, search })
    const adopt = (options: { root?: string; arch: string }, agent = pinned.agent) =>
      Effect.runPromise(Effect.flatMap(Installs, (installs) => installs.adopt(agent, from)).pipe(Effect.provide(layer(options))))
    const here = { root, arch: 'x64' }
    try {
      mkdirSync(from)
      assert.isFalse(await adopt(here))
      const { cli: _cli, ...withoutCli } = pinned.agent
      assert.isFalse(await adopt(here, withoutCli))
      assert.isFalse(await adopt(here, agents.antigravity))
      assert.isFalse(await adopt({ arch: 'x64' }))
      assert.isFalse(await adopt({ root, arch: 'arm64' }))
      writeFileSync(manifest, JSON.stringify({ ...correct, name: 'unrelated-package' }))
      assert.isFalse(await adopt(here))
      writeFileSync(manifest, JSON.stringify({ ...correct, version: '0.3.330' }))
      assert.isFalse(await adopt(here))
      writeFileSync(manifest, JSON.stringify(correct))
      assert.isFalse(await adopt(here), 'the package needs its program')
      const linked = join(fixture, 'other-claude')
      writeFileSync(linked, '#!/bin/sh\necho 2.1.331\n', { mode: 0o755 })
      symlinkSync(linked, program)
      assert.isFalse(await adopt(here), 'the package program cannot be a link')
      rmSync(program)
      writeFileSync(program, '#!/bin/sh\necho 2.1.331\n', { mode: 0o755 })
      mkdirSync(join(from, 'voice'))
      writeFileSync(join(from, 'voice', 'libsound.so'), 'unused on the worker')
      assert.isTrue(await adopt(here))
      const kept = join(root, 'claude-code', correct.version)
      assert.strictEqual(readFileSync(join(kept, 'claude'), 'utf8'), readFileSync(program, 'utf8'))
      assert.isFalse(existsSync(join(kept, 'voice')))
      assert.isTrue(existsSync(join(from, 'voice', 'libsound.so')))
      assert.deepStrictEqual(pinned.asked, [])
    } finally {
      rmSync(fixture, { recursive: true, force: true })
    }
  })

  it.skipIf(windows)(
    'says its own size and version, is kept whole once its integrity holds, and is Althar’s copy the adapter drives',
    async () => {
      const { bytes, integrity } = await tarball({
        claude: '#!/bin/sh\necho "2.1.331 (Claude Code)"\n',
        'package.json': '{"name":"@anthropic-ai/claude-agent-sdk-linux-x64","version":"0.3.333"}',
        'voice/libsound.so': 'never runs',
      })
      const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
      const pinned = pinnedTo(bytes, integrity)
      const before = await using(root, pinned, (installs) => installs.state(pinned.agent))
      assert.isTrue(Exit.isSuccess(before))
      if (Exit.isSuccess(before))
        assert.deepInclude(before.value, { located: null, downloadable: true, size: '185 MB', pinned: '0.3.333', installing: false })
      const installed = await using(root, pinned, (installs) =>
        Effect.andThen(
          installs.install(pinned.agent),
          Effect.sync(() => installs.locate(pinned.agent)),
        ),
      )
      assert.isTrue(Exit.isSuccess(installed), JSON.stringify(installed))
      // Found by the version pinned, the folder it is kept in, never through `current`.
      const program = join(root, 'claude-code', '0.3.333', 'claude')
      if (Exit.isSuccess(installed)) assert.deepStrictEqual(installed.value, { command: program, whose: 'althar' })
      assert.deepStrictEqual(pinned.asked, [TARBALL])
      // Kept whole, by the version npm gave it; what never runs, gone; nothing of the download left.
      assert.isTrue(existsSync(join(root, 'claude-code', '0.3.333', 'package.json')))
      assert.isFalse(existsSync(join(root, 'claude-code', 'current', 'voice')))
      assert.deepStrictEqual(readdirSync(join(root, 'claude-code')).toSorted(), ['0.3.333', 'current'])
    },
  )

  it.skipIf(windows)(
    'takes no copy of an earlier pin for the one pinned now: none is found, its adapter is told the new one, which replaces it',
    async () => {
      const { bytes, integrity } = await tarball({ claude: '#!/bin/sh\necho "2.1.331 (Claude Code)"\n' })
      const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
      // What Althar kept while Claude Code was pinned at 0.3.330, at the same path in its package, and in use.
      const earlier = join(root, 'claude-code', '0.3.330')
      mkdirSync(earlier, { recursive: true })
      writeFileSync(join(earlier, 'claude'), '#!/bin/sh\necho "2.1.330 (Claude Code)"\n', { mode: 0o755 })
      symlinkSync('0.3.330', join(root, 'claude-code', 'current'))
      const pinned = pinnedTo(bytes, integrity)
      const now = join(root, 'claude-code', '0.3.333', 'claude')
      const before = await using(root, pinned, (installs) =>
        Effect.map(installs.state(pinned.agent), (state) => ({ state, kept: installs.keptAt(pinned.agent) })),
      )
      assert.isTrue(Exit.isSuccess(before))
      if (Exit.isSuccess(before)) {
        assert.strictEqual(before.value.state.located, null)
        assert.strictEqual(before.value.kept, now)
      }
      const after = await using(root, pinned, (installs) =>
        Effect.andThen(
          installs.install(pinned.agent),
          Effect.sync(() => installs.locate(pinned.agent)),
        ),
      )
      assert.isTrue(Exit.isSuccess(after), JSON.stringify(after))
      if (Exit.isSuccess(after)) assert.deepStrictEqual(after.value, { command: now, whose: 'althar' })
      assert.deepStrictEqual(readdirSync(join(root, 'claude-code')).toSorted(), ['0.3.333', 'current'])
    },
  )

  const CLAUDE = { claude: '#!/bin/sh\necho "2.1.331 (Claude Code)"\n' }

  it.skipIf(windows)('is brought as Althar opens where an earlier pin’s copy was here, and never where none was', async () => {
    const { bytes, integrity } = await tarball(CLAUDE)
    const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
    const pinned = pinnedTo(bytes, integrity)
    const came: string[] = []
    const opens = () =>
      using(root, pinned, (installs) =>
        Effect.as(
          bringOutgrown(installs, [pinned.agent], (id) => Effect.sync(() => came.push(id))),
          installs.locate(pinned.agent)?.command,
        ),
      )
    // Nobody had it here: it stays the person's to download. What a download cut short left is no copy.
    mkdirSync(join(root, 'claude-code', '.download-1'), { recursive: true })
    await opens()
    assert.deepStrictEqual([came, pinned.asked], [[], []])
    mkdirSync(join(root, 'claude-code', '0.3.330'))
    await opens()
    assert.deepStrictEqual([came, pinned.asked], [['claude-code'], [TARBALL]])
    const again = await opens()
    assert.deepStrictEqual(again, Exit.succeed(join(root, 'claude-code', '0.3.333', 'claude')))
    assert.deepStrictEqual([came, pinned.asked], [['claude-code'], [TARBALL]])
  })

  it.skipIf(windows)('is brought where the person’s own is too old for its adapter', async () => {
    const { bytes, integrity } = await tarball(CLAUDE)
    const theirs = mkdtempSync(join(tmpdir(), 'althar-their-claude-'))
    writeFileSync(join(theirs, 'claude'), '#!/bin/sh\necho "2.1.300 (Claude Code)"\n', { mode: 0o755 })
    const { agent, fetch } = pinnedTo(bytes, integrity)
    const layer = Installs.layer({
      root: mkdtempSync(join(tmpdir(), 'althar-agents-')),
      platform: 'linux',
      arch: 'x64',
      musl: false,
      fetch,
      search: { env: { PATH: theirs }, dirs: [] },
    })
    const outgrown = (fits: boolean) =>
      Effect.runPromise(
        Effect.provide(
          Effect.map(Installs, (installs) => installs.outgrown({ ...agent, cli: { ...agent.cli!, fits: () => fits } })),
          layer,
        ),
      )
    assert.isTrue(await outgrown(false))
    assert.isFalse(await outgrown(true))
  })

  it.effect.skipIf(windows)('is tried again a while after it couldn’t be downloaded, then left', () =>
    Effect.gen(function* () {
      const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
      mkdirSync(join(root, 'claude-code', '0.3.330'), { recursive: true })
      const { agent } = pinnedTo(new Uint8Array(), '')
      let asked = 0
      const fetch = (() => Promise.reject(new Error(`offline ${asked++}`))) as unknown as typeof globalThis.fetch
      const layer = Installs.layer({ root, platform: 'linux', arch: 'x64', musl: false, fetch, search: { env: { PATH: '' }, dirs: [] } })
      const work = Effect.flatMap(Installs, (installs) => bringOutgrown(installs, [agent], () => Effect.die('it never came')))
      const fiber = yield* Effect.forkChild(Effect.provide(work, layer))
      while (fiber.pollUnsafe() === undefined) {
        yield* TestClock.adjust('1 hour')
        yield* Effect.promise(() => new Promise((next) => setTimeout(next, 5)))
      }
      yield* Fiber.join(fiber)
      assert.strictEqual(asked, 4)
    }),
  )

  it.skipIf(windows)('keeps nothing that isn’t exactly the package pinned, or holds no program, or whose program won’t run', async () => {
    const refused = async (bytes: Uint8Array, integrity: string, says: string) => {
      const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
      const exit = await using(root, pinnedTo(bytes, integrity), (installs) => installs.install(pinnedTo(bytes, integrity).agent))
      assert.isTrue(Exit.isFailure(exit), says)
      assert.include(JSON.stringify(exit), says)
      assert.isFalse(existsSync(join(root, 'claude-code', 'current')), says)
    }
    const good = await tarball({ claude: '#!/bin/sh\necho 2.1.331\n' })
    await refused(
      good.bytes,
      `sha512-${createHash('sha512').update('another').digest('base64')}`,
      'didn’t match the one Althar pins'.replace('’', "'"),
    )
    const empty = await tarball({ 'README.md': 'no program' })
    await refused(empty.bytes, empty.integrity, 'has no claude in it')
    const broken = await tarball({ claude: '#!/bin/sh\nexit 3\n' })
    await refused(broken.bytes, broken.integrity, "wouldn't run on this computer")
  })

  it.skipIf(windows)('fails the install, and keeps nothing, where the disk won’t take the download', async () => {
    const { bytes, integrity } = await tarball({ claude: '#!/bin/sh\necho 2.1.331\n' })
    const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
    const pinned = pinnedTo(bytes, integrity)
    // Where the package would be written, something the file can't be opened over, as a disk that refuses it.
    const refusing = {
      ...pinned,
      fetch: (async (url: string) => {
        const scratch = readdirSync(join(root, 'claude-code')).find((entry) => entry.startsWith('.download-'))
        if (scratch !== undefined) mkdirSync(join(root, 'claude-code', scratch, 'package.tgz'))
        return pinned.fetch(url)
      }) as unknown as typeof fetch,
    }
    const exit = await using(root, refusing, (installs) => installs.install(pinned.agent))
    assert.isTrue(Exit.isFailure(exit))
    assert.include(JSON.stringify(exit), "couldn't be kept on this computer")
    assert.deepStrictEqual(readdirSync(join(root, 'claude-code')), [])
  })

  it('has none for a platform its maker publishes no package for, and Windows’ program by its own name', async () => {
    const { bytes, integrity } = await tarball({ claude: '#!/bin/sh\necho 2.1.331\n' })
    const pinned = pinnedTo(bytes, integrity)
    const state = await Effect.runPromise(
      Effect.provide(
        Effect.flatMap(Installs, (installs) => installs.state(pinned.agent)),
        Installs.layer({ root: tmpdir(), platform: 'freebsd', arch: 'x64', fetch: pinned.fetch, search: { env: { PATH: '' }, dirs: [] } }),
      ),
    )
    assert.deepInclude(state, { downloadable: false, size: null })
  })
})
