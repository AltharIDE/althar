import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, readlinkSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type AgentDefinition, agents, agyServer, type LaunchSpec, usingLocated, type PinnedDownload } from '@althar/provider-adapters'
import { assert, describe, expect, it } from '@effect/vitest'
import { Deferred, Effect, Exit, Fiber } from 'effect'
import { TestClock } from 'effect/testing'
import { zipSync } from 'fflate'

import { DOWNLOAD_WITHIN, Installs, type InstallsOptions, isInstalled, RELEASE_WITHIN } from '../../../src/agents/installs/installs'

/** Windows, where what some tests stand on isn't (each says what). */
const windows = process.platform === 'win32'

/*
 * Downloading an agent for a person who has none: its latest release's file
 * for this computer, kept only when it is exactly what the release says,
 * and run from Althar's folder only where the person has no copy of their own.
 */

const opencode = agents.opencode
const ASSET = 'opencode-linux-x64.tar.gz'

/** Packs files in a folder as a release's gzipped tar, there: by relative names, which GNU tar on Windows would read a drive (C:) in as a host. */
const pack = (dir: string, ...names: ReadonlyArray<string>) => {
  execFileSync('tar', ['-czf', ASSET, ...names], { cwd: dir })
  return join(dir, ASSET)
}

/** A release archive with an `opencode` in it that says its version. */
const archive = (version = '9.9.9') => {
  const dir = mkdtempSync(join(tmpdir(), 'althar-release-'))
  const bin = join(dir, 'opencode')
  writeFileSync(bin, `#!/bin/sh\necho ${version}\n`)
  chmodSync(bin, 0o755)
  return readFileSync(pack(dir, 'opencode'))
}

const sha = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex')

/** Whether a download asks GitHub which releases there are, rather than for a file. */
const listing = (url: string) => url.includes('/releases?')

/**
 * GitHub as far as a download asks it: OpenCode's releases, newest first, and
 * the file. A newer 1.x and a 2.x prerelease come before the release it takes,
 * as 1.x is still GitHub's latest.
 */
const github = (bytes: Buffer, { digest = `sha256:${sha(bytes)}` as string | null, tag = 'v2.2.5', asset = ASSET } = {}) => {
  const asked: Array<string> = []
  const fetch = async (url: string) => {
    asked.push(url)
    const assets = [{ name: asset, browser_download_url: 'https://github.example/download', ...(digest === null ? {} : { digest }) }]
    if (listing(url))
      return Response.json([
        { tag_name: 'v1.99.0', assets },
        { tag_name: 'v2.99.0-beta.1', prerelease: true, assets },
        { tag_name: 'process-daemon-v0.4.0', assets },
        { tag_name: tag, assets },
      ])
    return new Response(new Uint8Array(bytes))
  }
  return { fetch, asked }
}

const using = (options: Partial<InstallsOptions>) => {
  const root = mkdtempSync(join(tmpdir(), 'althar-agents-'))
  const layer = Installs.layer({ root, platform: 'linux', arch: 'x64', musl: false, search: { env: { PATH: '' }, dirs: [] }, ...options })
  return { root, run: <A, E>(effect: Effect.Effect<A, E, Installs>) => Effect.runPromiseExit(Effect.provide(effect, layer)) }
}

describe('downloading an agent', () => {
  it('needs no engine or download, and ignores an old managed OpenCode copy', async () => {
    const personal = mkdtempSync(join(tmpdir(), 'althar-personal-engine-'))
    const name = process.platform === 'win32' ? 'opencode.exe' : 'opencode'
    writeFileSync(join(personal, name), 'unrelated engine')
    chmodSync(join(personal, name), 0o755)
    const native = agents['copilot-direct']
    const { root, run } = using({ platform: process.platform, search: { env: { PATH: personal }, dirs: [personal] } })
    const result = await run(
      Effect.gen(function* () {
        const installs = yield* Installs
        expect(installs.locate(native)).toBeNull()
        expect(isInstalled(installs, native)).toBe(true)
        expect((yield* installs.state(native)).downloadable).toBe(false)
        const managed = join(root, 'copilot-direct', 'current')
        mkdirSync(managed, { recursive: true })
        writeFileSync(join(managed, name), 'managed engine')
        chmodSync(join(managed, name), 0o755)
        expect(installs.locate(native)).toBeNull()
      }),
    )
    expect(Exit.isSuccess(result)).toBe(true)
  })
  it.effect.each(['release headers', 'release body', 'archive headers', 'archive body'] as const)(
    'aborts stalled %s, cleans up, keeps its installed version, and allows another attempt',
    (stage) =>
      Effect.gen(function* () {
        const entered = yield* Deferred.make<void>()
        const bytes = archive()
        const good = github(bytes).fetch
        let first = true
        let aborted = false
        const hang = (signal: AbortSignal) =>
          new Promise<never>((_resolve, reject) => {
            signal.addEventListener(
              'abort',
              () => {
                aborted = true
                reject(new Error('Aborted'))
              },
              { once: true },
            )
            Effect.runSync(Deferred.succeed(entered, undefined))
          })
        const fetch = async (url: string, init?: RequestInit) => {
          const release = stage.startsWith('release')
          if (listing(url) !== release) return good(url)
          // The retry reaches the network again and fails normally, rather than being left "already downloading".
          if (!first) throw new Error('A new attempt reached the network')
          first = false
          const signal = init?.signal
          assert.isNotNull(signal)
          if (signal == null) throw new Error('No abort signal')
          if (stage.endsWith('headers')) return hang(signal)
          // An archive is read as it comes: its body never sends a byte.
          if (!release) return new Response(new ReadableStream<Uint8Array>({ pull: () => hang(signal) }))
          const response = new Response()
          Object.defineProperty(response, 'json', { value: () => hang(signal) })
          return response
        }
        const { root } = using({})
        // A previous working install must stay in place throughout a failed replacement, on every platform.
        const old = join(root, 'opencode', 'v2.0.0')
        mkdirSync(old, { recursive: true })
        writeFileSync(join(old, 'opencode'), 'previous install')
        symlinkSync(
          process.platform === 'win32' ? old : 'v2.0.0',
          join(root, 'opencode', 'current'),
          process.platform === 'win32' ? 'junction' : 'dir',
        )
        const layer = Installs.layer({ root, fetch, platform: 'linux', arch: 'x64', musl: false, search: { env: { PATH: '' }, dirs: [] } })
        yield* Effect.gen(function* () {
          const installs = yield* Installs
          const attempt = yield* Effect.forkChild(Effect.exit(installs.install(opencode)))
          yield* Deferred.await(entered)
          assert.isTrue((yield* installs.state(opencode)).installing)
          yield* TestClock.adjust(stage.startsWith('release') ? RELEASE_WITHIN : DOWNLOAD_WITHIN)
          const stopped = yield* Fiber.join(attempt)
          assert.isTrue(Exit.isFailure(stopped))
          assert.include(JSON.stringify(stopped), 'took too long')
          assert.isTrue(aborted)
          assert.isFalse((yield* installs.state(opencode)).installing)
          assert.strictEqual(readFileSync(join(root, 'opencode', 'current', 'opencode'), 'utf8'), 'previous install')
          assert.deepStrictEqual(readdirSync(join(root, 'opencode')).toSorted(), ['current', 'v2.0.0'])
          const retry = yield* Effect.exit(installs.install(opencode))
          assert.isTrue(Exit.isFailure(retry))
          assert.include(JSON.stringify(retry), 'A new attempt reached the network')
          assert.isFalse((yield* installs.state(opencode)).installing)
          assert.deepStrictEqual(readdirSync(join(root, 'opencode')).toSorted(), ['current', 'v2.0.0'])
        }).pipe(Effect.provide(layer))
      }),
  )

  it.effect('aborts an interrupted download and frees its install reservation', () =>
    Effect.gen(function* () {
      const entered = yield* Deferred.make<void>()
      let aborted = false
      const { root } = using({})
      const layer = Installs.layer({
        root,
        platform: 'linux',
        arch: 'x64',
        musl: false,
        search: { env: { PATH: '' }, dirs: [] },
        fetch: (_url, init) =>
          new Promise<never>((_resolve, reject) => {
            init?.signal?.addEventListener(
              'abort',
              () => {
                aborted = true
                reject(new Error('Aborted'))
              },
              { once: true },
            )
            Effect.runSync(Deferred.succeed(entered, undefined))
          }),
      })
      yield* Effect.gen(function* () {
        const installs = yield* Installs
        const attempt = yield* Effect.forkChild(installs.install(opencode))
        yield* Deferred.await(entered)
        yield* Fiber.interrupt(attempt)
        assert.isTrue(aborted)
        assert.isFalse((yield* installs.state(opencode)).installing)
        assert.deepStrictEqual(readdirSync(join(root, 'opencode')), [])
      }).pipe(Effect.provide(layer))
    }),
  )

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('keeps its newest 2.x release, checked, and runs it where the person has none', async () => {
    const { fetch, asked } = github(archive())
    const { root, run } = using({ fetch })
    const before = await run(Effect.flatMap(Installs, (installs) => installs.state(opencode)))
    assert.isTrue(
      Exit.isSuccess(before) &&
        before.value.located === null &&
        before.value.downloadable &&
        before.value.size === '45 MB' &&
        before.value.pinned === null,
    )
    const done = await run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    assert.isTrue(Exit.isSuccess(done))
    // Not GitHub's latest, which is still 1.x: that can't open a data folder 2.x has moved on.
    assert.strictEqual(asked[0], 'https://api.github.com/repos/anomalyco/opencode/releases?per_page=30')
    assert.strictEqual(readlinkSync(join(root, 'opencode', 'current')), 'v2.2.5')
    assert.strictEqual(execFileSync(join(root, 'opencode', 'current', 'opencode'), { encoding: 'utf8' }).trim(), '9.9.9')
    const after = await run(Effect.map(Installs, (installs) => installs.locate(opencode)))
    assert.deepStrictEqual(Exit.isSuccess(after) ? after.value : null, {
      command: join(root, 'opencode', 'current', 'opencode'),
      whose: 'althar',
    })
  })

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('replaces the version before, leaving nothing of the download behind', async () => {
    const first = github(archive('2.0.0'), { tag: 'v2.0.0' })
    const { root, run } = using({ fetch: first.fetch })
    await run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    const second = github(archive('2.1.0'), { tag: 'v2.1.0' })
    const again = Installs.layer({
      root,
      platform: 'linux',
      arch: 'x64',
      musl: false,
      fetch: second.fetch,
      search: { env: { PATH: '' }, dirs: [] },
    })
    await Effect.runPromise(
      Effect.provide(
        Effect.flatMap(Installs, (installs) => installs.install(opencode)),
        again,
      ),
    )
    assert.deepStrictEqual(readdirSync(join(root, 'opencode')).toSorted(), ['current', 'v2.1.0'])
  })

  it('keeps no release whose tag can’t name its folder, and touches nothing beside it', async () => {
    for (const tag of ['..', '.', 'current', '.v2']) {
      const { root, run } = using({ fetch: github(archive(), { tag }).fetch })
      writeFileSync(join(root, 'kept'), '')
      const definition = { ...opencode, cli: { ...opencode.cli!, download: { ...opencode.cli!.download!, line: tag.slice(0, 1) } } }
      const refused = await run(Effect.flatMap(Installs, (installs) => installs.install(definition as typeof opencode)))
      assert.include(JSON.stringify(refused), 'has no download for this computer')
      assert.isTrue(existsSync(join(root, 'kept')))
    }
  })

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('clears away what a download cut short by a crash left', async () => {
    const { root, run } = using({ fetch: github(archive()).fetch })
    const home = join(root, 'opencode')
    for (const left of ['.download-1', '.adopt-2']) mkdirSync(join(home, left, 'unpacked'), { recursive: true })
    symlinkSync('v2.0.0', join(home, '.current-3'))
    assert.isTrue(Exit.isSuccess(await run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))))
    assert.deepStrictEqual(readdirSync(home).toSorted(), ['current', 'v2.2.5'])
  })

  it('keeps nothing that isn’t exactly the release’s file, or that its release gives no digest for', async () => {
    const wrong = using({ fetch: github(archive(), { digest: `sha256:${'0'.repeat(64)}` }).fetch })
    const refused = await wrong.run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    assert.isTrue(Exit.isFailure(refused))
    assert.include(JSON.stringify(refused), 'didn’t match its release'.replace('’', "'"))
    assert.isFalse(existsSync(join(wrong.root, 'opencode', 'current')))
    const unchecked = using({ fetch: github(archive(), { digest: null }).fetch })
    const unsure = await unchecked.run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    assert.include(JSON.stringify(unsure), "can't be checked")
  })

  it('says so where there is nothing for this computer, or nowhere to keep it', async () => {
    const none = using({ fetch: github(archive()).fetch, platform: 'freebsd' })
    const state = await none.run(Effect.flatMap(Installs, (installs) => installs.state(opencode)))
    assert.isTrue(Exit.isSuccess(state) && !state.value.downloadable)
    const failed = await none.run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    assert.include(JSON.stringify(failed), 'no OpenCode for this computer')
    const nowhere = Installs.layer({ fetch: github(archive()).fetch })
    const cant = await Effect.runPromiseExit(
      Effect.provide(
        Effect.flatMap(Installs, (installs) => installs.install(opencode)),
        nowhere,
      ),
    )
    assert.include(JSON.stringify(cant), "can't download OpenCode")
    // Codex has a bundled CLI for sign-in, but it is not downloadable as an agent.
    const bundled = await none.run(Effect.flatMap(Installs, (installs) => installs.state(agents.codex)))
    assert.isTrue(Exit.isSuccess(bundled) && !bundled.value.downloadable)
  })

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('runs the person’s own copy over Althar’s: on their PATH, or where an installer put it', async () => {
    const { fetch } = github(archive())
    const theirs = mkdtempSync(join(tmpdir(), 'althar-theirs-'))
    mkdirSync(join(theirs, 'bin'))
    writeFileSync(join(theirs, 'bin', 'opencode'), '#!/bin/sh\necho mine\n')
    chmodSync(join(theirs, 'bin', 'opencode'), 0o755)
    const onPath = using({ fetch, search: { env: { PATH: join(theirs, 'bin') }, dirs: [] } })
    await onPath.run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    const found = await onPath.run(Effect.map(Installs, (installs) => installs.locate(opencode)))
    assert.deepStrictEqual(Exit.isSuccess(found) ? found.value : null, { command: 'opencode', whose: 'theirs' })
    const usual = using({ fetch, search: { env: { PATH: '' }, dirs: [join(theirs, 'bin')] } })
    const there = await usual.run(Effect.map(Installs, (installs) => installs.locate(opencode)))
    assert.deepStrictEqual(Exit.isSuccess(there) ? there.value : null, { command: join(theirs, 'bin', 'opencode'), whose: 'theirs' })
  })

  it('in a sandbox that cannot see the device, finds and runs the person’s own command out there', async () => {
    const ran: Array<string> = []
    const onDevice = {
      reachable: true,
      where: (name: string) => (name === 'opencode' ? '/device/bin/opencode' : null),
      run: (spec: LaunchSpec, at: { readonly env: Readonly<Record<string, string>> }) => {
        ran.push(spec.command)
        return { command: 'flatpak-spawn', args: ['--host', spec.command, ...spec.args], env: at.env }
      },
    }
    const { run } = using({ onDevice, platform: process.platform, arch: process.arch })
    const found = await run(Effect.map(Installs, (installs) => installs.locate(opencode)))
    const located = Exit.isSuccess(found) ? found.value : null
    assert.strictEqual(located?.command, '/device/bin/opencode')
    assert.strictEqual(located?.whose, 'theirs')
    const launched = usingLocated(opencode, () => located)
      .launch('node')
      .onDevice?.({ env: {} })
    assert.strictEqual(launched?.command, 'flatpak-spawn')
    assert.deepStrictEqual(launched?.args, ['--host', '/device/bin/opencode', 'acp'])
    assert.deepStrictEqual(ran, ['/device/bin/opencode'])
    // A copy that is here still stands where the device cannot be reached...
    const unreachable = { ...onDevice, reachable: false, where: () => null }
    const shipped = await using({ onDevice: unreachable, platform: process.platform, arch: process.arch }).run(
      Effect.map(Installs, (installs) => installs.locate(agents['claude-code'])),
    )
    assert.isTrue(Exit.isSuccess(shipped) && shipped.value?.whose === 'bundled' && shipped.value.out === undefined)
    // ...and where there is none here either, the run goes out there anyway, so its failure says what to put right.
    const theirs = await using({ onDevice: unreachable }).run(Effect.map(Installs, (installs) => installs.locate(opencode)))
    assert.isTrue(Exit.isSuccess(theirs) && theirs.value?.command === 'opencode' && typeof theirs.value.out === 'function')
  })

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('keeps a copy downloaded at the person’s asking in the sandbox, even where the device has its own', async () => {
    const { fetch } = github(archive())
    const onDevice = {
      reachable: true,
      where: () => '/device/bin/opencode',
      run: () => ({ command: 'flatpak-spawn', args: [] }),
    }
    const { root, run } = using({ fetch, onDevice })
    await run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    const found = await run(Effect.map(Installs, (installs) => installs.locate(opencode)))
    assert.deepStrictEqual(Exit.isSuccess(found) ? found.value : null, {
      command: join(root, 'opencode', 'current', 'opencode'),
      whose: 'althar',
    })
  })

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('says what stopped it at each step, and lets only one download of an agent run at a time', async () => {
    const said = async (fetch: (url: string) => Promise<Response>, options: Partial<InstallsOptions> = {}) =>
      JSON.stringify(await using({ fetch, ...options }).run(Effect.flatMap(Installs, (installs) => installs.install(opencode))))
    const bytes = archive()
    const good = github(bytes).fetch
    expect(await said(async () => Promise.reject(new Error('offline')))).toContain("GitHub couldn't be reached")
    expect(await said(async () => new Response('', { status: 403 }))).toContain("GitHub didn't say where")
    expect(await said(async () => new Response('not json'))).toContain("couldn't be read")
    expect(await said(async () => Response.json([{ tag_name: 'v2.../../x', assets: [] }]))).toContain('has no download for this computer')
    expect(await said(async () => Response.json([{ tag_name: 'v1.99.0', assets: [] }]))).toContain('has no download for this computer')
    expect(await said(async (url) => (listing(url) ? good(url) : new Response('', { status: 404 })))).toContain(
      "OpenCode couldn't be downloaded",
    )
    expect(await said(async (url) => (listing(url) ? good(url) : Promise.reject(new Error('reset'))))).toContain(
      "OpenCode couldn't be downloaded",
    )
    // An archive without the command, and one whose command won't run here.
    const empty = mkdtempSync(join(tmpdir(), 'althar-empty-'))
    writeFileSync(join(empty, 'README'), 'nothing')
    pack(empty, 'README')
    expect(await said(github(readFileSync(join(empty, ASSET))).fetch)).toContain('has no opencode in it')
    // A link in the archive is never followed: what it points at was never checked.
    const linked = mkdtempSync(join(tmpdir(), 'althar-linked-'))
    writeFileSync(join(linked, 'payload'), '#!/bin/sh\necho outside\n')
    chmodSync(join(linked, 'payload'), 0o755)
    symlinkSync(join(linked, 'payload'), join(linked, 'opencode'))
    pack(linked, 'opencode')
    expect(await said(github(readFileSync(join(linked, ASSET))).fetch)).toContain('has no opencode in it')
    const broken = mkdtempSync(join(tmpdir(), 'althar-broken-'))
    writeFileSync(join(broken, 'opencode'), '#!/bin/sh\nexit 3\n')
    chmodSync(join(broken, 'opencode'), 0o755)
    pack(broken, 'opencode')
    expect(await said(github(readFileSync(join(broken, ASSET))).fetch)).toContain("wouldn't run on this computer")
    expect(await said(github(Buffer.from('not an archive')).fetch)).toContain("couldn't be unpacked")
    // A second download while the first runs is refused; the first finishes.
    let release: () => void = () => {}
    const slow = async (url: string) => {
      if (!listing(url)) await new Promise<void>((resolve) => (release = resolve))
      return good(url)
    }
    const once = using({ fetch: slow })
    const both = await once.run(
      Effect.flatMap(Installs, (installs) =>
        Effect.all(
          [
            installs.install(opencode),
            Effect.gen(function* () {
              yield* Effect.sleep('50 millis')
              const during = yield* installs.state(opencode)
              const second = yield* Effect.exit(installs.install(opencode))
              release()
              return { during: during.installing, second: JSON.stringify(second) }
            }),
          ],
          { concurrency: 'unbounded' },
        ),
      ),
    )
    expect(Exit.isSuccess(both) && both.value[1].during).toBe(true)
    expect(Exit.isSuccess(both) ? both.value[1].second : '').toContain('already downloading')
  })

  it('runs Claude Code from the copy beside its adapter where the person has none that fits, and theirs where it does', async () => {
    // The SDK installs the build for the computer the tests run on, in this repository.
    const { run } = using({ platform: process.platform, arch: process.arch })
    const shipped = await run(Effect.map(Installs, (installs) => installs.locate(agents['claude-code'])))
    assert.isTrue(
      Exit.isSuccess(shipped) && shipped.value?.whose === 'bundled' && /[/\\]claude(\.exe)?$/.test(shipped.value.command),
      JSON.stringify(shipped),
    )
    // Where no build ships it, the package the lockfile pins is what Althar downloads.
    const state = await run(Effect.flatMap(Installs, (installs) => installs.state(agents['claude-code'])))
    assert.isTrue(Exit.isSuccess(state) && state.value.downloadable && state.value.pinned === '0.3.355', JSON.stringify(state))
    const program = process.platform === 'win32' ? 'claude.exe' : 'claude'
    const theirs = (folder: string) => {
      mkdirSync(folder, { recursive: true })
      const mine = join(folder, program)
      writeFileSync(mine, '#!/bin/sh\necho mine\n')
      chmodSync(mine, 0o755)
      return mine
    }
    const found = async (folder: string) => {
      const own = using({ platform: process.platform, arch: process.arch, search: { env: { PATH: folder }, dirs: [] } })
      const located = await own.run(Effect.map(Installs, (installs) => installs.locate(agents['claude-code'])))
      return Exit.isSuccess(located) ? located.value : null
    }
    // A Claude Code of theirs whose version can't be read isn't one its adapter is known to drive: passed over.
    const unknown = mkdtempSync(join(tmpdir(), 'althar-claude-'))
    theirs(unknown)
    assert.strictEqual((await found(unknown))?.whose, 'bundled')
    // One its installer keeps by version, at or past the release its SDK names, is the one that runs.
    const versions = join(mkdtempSync(join(tmpdir(), 'althar-claude-')), 'claude', 'versions', '2.1.999')
    const mine = theirs(versions)
    // Named bare, as the shell finds it; on Windows by the path it was found at, as a launch there needs.
    assert.deepStrictEqual(await found(versions), { command: process.platform === 'win32' ? mine : 'claude', whose: 'theirs' })
  })

  // Not on Windows: the release it downloads is a shell script, which Althar runs (--version) to check it.
  it.skipIf(windows)('takes the release’s musl build on a musl Linux, as Alpine is', async () => {
    const bytes = archive()
    const { fetch, asked } = github(bytes, { asset: 'opencode-linux-x64-musl.tar.gz' })
    const { run } = using({ fetch, musl: true })
    const done = await run(Effect.flatMap(Installs, (installs) => installs.install(opencode)))
    assert.isTrue(Exit.isSuccess(done))
    assert.lengthOf(asked, 2)
  })
})

/*
 * Antigravity's server: one version from Google's address, the zip and each
 * of its two programs pinned by sha256, kept together as they run together.
 */
describe('downloading a pinned agent', () => {
  const SERVER = '#!/bin/sh\necho server\n'
  const HARNESS = '#!/bin/sh\necho harness\n'
  const URL = 'https://dl.google.example/agy-acp-server-linux-x86_64.zip'
  const text = (words: string) => new TextEncoder().encode(words)
  const sum = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')

  /** A zip of what it holds, and Antigravity with it pinned: its own sha256 and its files', unless told otherwise. */
  const pinnedTo = (held: Readonly<Record<string, string>>, pins: { zip?: string; files?: Readonly<Record<string, string>> } = {}) => {
    const zip = zipSync(Object.fromEntries(Object.entries(held).map(([name, body]) => [name, text(body)])))
    const download = agents.antigravity.cli?.download as PinnedDownload | undefined
    if (download === undefined || !('version' in download)) throw new Error('Antigravity has a pinned download')
    const agent: AgentDefinition = {
      ...agents.antigravity,
      cli: {
        name: 'agy_acp_server.par',
        download: {
          ...download,
          assets: {
            'linux-x64': {
              url: URL,
              sha256: pins.zip ?? sum(zip),
              files: pins.files ?? {
                'agy_acp_server.par': sum(text(SERVER)),
                localharness_external: sum(text(HARNESS)),
              },
            },
          },
        },
      },
    }
    const asked: Array<string> = []
    const fetch = async (url: string) => {
      asked.push(url)
      return new Response(new Uint8Array(zip))
    }
    return { agent, fetch, asked }
  }
  const whole = { 'agy_acp_server.par': SERVER, localharness_external: HARNESS }

  // Not on Windows: the pinned release's programs are shell scripts, which it runs.
  it.skipIf(windows)('keeps the version it is pinned at, whole and checked, from its maker’s address alone', async () => {
    const { agent, fetch, asked } = pinnedTo(whole)
    const { root, run } = using({ fetch })
    const before = await run(Effect.flatMap(Installs, (installs) => installs.state(agent)))
    assert.isTrue(Exit.isSuccess(before) && before.value.downloadable && before.value.pinned === '1.3.0')
    const done = await run(Effect.flatMap(Installs, (installs) => installs.install(agent)))
    assert.isTrue(Exit.isSuccess(done), JSON.stringify(done))
    assert.deepStrictEqual(asked, [URL])
    assert.strictEqual(readlinkSync(join(root, 'antigravity', 'current')), '1.3.0')
    // Both programs, side by side, as the server finds its harness beside itself.
    assert.strictEqual(execFileSync(join(root, 'antigravity', 'current', 'agy_acp_server.par'), { encoding: 'utf8' }).trim(), 'server')
    assert.strictEqual(execFileSync(join(root, 'antigravity', 'current', 'localharness_external'), { encoding: 'utf8' }).trim(), 'harness')
    assert.deepStrictEqual(readdirSync(join(root, 'antigravity')).toSorted(), ['1.3.0', 'current'])
    const after = await run(Effect.map(Installs, (installs) => installs.locate(agent)))
    // Found in the folder of the version pinned, never through `current`, so a pin that moves finds no copy of the one before.
    assert.deepStrictEqual(Exit.isSuccess(after) ? after.value : null, {
      command: join(root, 'antigravity', '1.3.0', 'agy_acp_server.par'),
      whose: 'althar',
    })
  })

  it('keeps nothing whose archive, or any file in it, isn’t what it was pinned with, or that holds more', async () => {
    const refused = async (held: Readonly<Record<string, string>>, pins: Parameters<typeof pinnedTo>[1], says: string) => {
      const { agent, fetch } = pinnedTo(held, pins)
      const { root, run } = using({ fetch })
      const exit = await run(Effect.flatMap(Installs, (installs) => installs.install(agent)))
      assert.isTrue(Exit.isFailure(exit), says)
      assert.include(JSON.stringify(exit), says)
      assert.isFalse(existsSync(join(root, 'antigravity', 'current')), says)
      assert.deepStrictEqual(existsSync(join(root, 'antigravity')) ? readdirSync(join(root, 'antigravity')) : [], [], says)
    }
    await refused(whole, { zip: '0'.repeat(64) }, "didn't match its release")
    await refused(
      whole,
      { files: { 'agy_acp_server.par': '0'.repeat(64), localharness_external: sum(text(HARNESS)) } },
      "didn't hold what it was pinned with",
    )
    await refused({ ...whole, 'extra.sh': 'echo planted' }, {}, "couldn't be unpacked")
    await refused({ ...whole, '../escaped': 'echo planted' }, {}, "couldn't be unpacked")
    await refused({ 'agy_acp_server.par': SERVER }, {}, "didn't hold what it was pinned with")
  })

  it('has nothing to download where its maker has no build, as for 32-bit Windows, and says there is none', async () => {
    const { fetch } = pinnedTo(whole)
    const { run } = using({ fetch, platform: 'win32', arch: 'ia32' })
    const state = await run(Effect.flatMap(Installs, (installs) => installs.state(agents.antigravity)))
    assert.isTrue(Exit.isSuccess(state) && !state.value.downloadable && state.value.noBuild)
    const failed = await run(Effect.flatMap(Installs, (installs) => installs.install(agents.antigravity)))
    assert.include(JSON.stringify(failed), 'no Google Antigravity for this computer')
  })

  it('offers its download on Windows, on Intel and Arm alike, and on every other system Google builds it for', async () => {
    for (const [platform, arch] of [
      ['win32', 'x64'],
      ['win32', 'arm64'],
      ['darwin', 'arm64'],
      ['darwin', 'x64'],
      ['linux', 'x64'],
      ['linux', 'arm64'],
    ] as const) {
      const { run } = using({ platform, arch })
      const state = await run(Effect.flatMap(Installs, (installs) => installs.state(agents.antigravity)))
      assert.isTrue(
        Exit.isSuccess(state) && state.value.downloadable && !state.value.noBuild && state.value.pinned === '1.3.0',
        platform + arch,
      )
    }
    // One that has its own installer is never said to have no build, wherever its download has none.
    const { run } = using({ platform: 'win32', arch: 'ia32' })
    const opencodeState = await run(Effect.flatMap(Installs, (installs) => installs.state(opencode)))
    assert.isTrue(Exit.isSuccess(opencodeState) && !opencodeState.value.noBuild)
  })

  it('keeps Windows’ server and harness, `.exe`s, together, and runs the server from them', async () => {
    const pins = agents.antigravity.cli?.download as PinnedDownload | undefined
    if (pins === undefined || !('version' in pins)) throw new Error('Antigravity has a pinned download')
    // The names Google's Windows zip holds, as the registry pins them.
    assert.deepStrictEqual(Object.keys(pins.assets['win32-x64']?.files ?? {}).toSorted(), [
      'agy_acp_server.exe',
      'localharness_external.exe',
    ])
    const held = { 'agy_acp_server.exe': 'server', 'localharness_external.exe': 'harness' }
    const zip = zipSync(Object.fromEntries(Object.entries(held).map(([name, body]) => [name, text(body)])))
    const agent: AgentDefinition = {
      ...agents.antigravity,
      cli: {
        name: agyServer('win32'),
        download: {
          ...pins,
          assets: {
            'win32-x64': {
              url: URL,
              sha256: sum(zip),
              files: Object.fromEntries(Object.entries(held).map(([name, body]) => [name, sum(text(body))])),
            },
          },
        },
      },
    }
    const { root, run } = using({ fetch: async () => new Response(new Uint8Array(zip)), platform: 'win32', arch: 'x64' })
    const done = await run(Effect.flatMap(Installs, (installs) => installs.install(agent)))
    assert.isTrue(Exit.isSuccess(done), JSON.stringify(done))
    const current = join(root, 'antigravity', 'current')
    assert.strictEqual(readFileSync(join(current, 'agy_acp_server.exe'), 'utf8'), 'server')
    assert.strictEqual(readFileSync(join(current, 'localharness_external.exe'), 'utf8'), 'harness')
    const found = await run(Effect.map(Installs, (installs) => installs.locate(agent)))
    const command = join(root, 'antigravity', '1.3.0', 'agy_acp_server.exe')
    assert.deepStrictEqual(Exit.isSuccess(found) ? found.value : null, { command, whose: 'althar' })
    // Its launch names the same program, so Althar runs the copy it kept.
    const pointed = usingLocated({ ...agent, launch: () => ({ ...agents.antigravity.launch(''), command: agyServer('win32') }) }, () =>
      Exit.isSuccess(found) ? found.value : null,
    )
    assert.strictEqual(pointed.launch('').command, command)
  })
})
