import { existsSync, mkdirSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { afterEach, vi } from 'vitest'

/*
 * The Mac reader (processReader.ts) built where it can be: a first ask says
 * there is none while it builds, and a later one gives its path. Where it
 * can't be built, as on CI's Linux, every ask says so. A command it can't
 * run at all is no output rather than a failure.
 */

describe('the process reader on a Mac', () => {
  it.live('builds once where it can, says it has none where it can’t, and reads nothing from a path that isn’t there', () =>
    Effect.gen(function* () {
      // A module of its own: what another test built, or tried to, isn't this one's.
      vi.resetModules()
      const reader = yield* Effect.promise(() => import('../src/processReader'))
      const missing = join(tmpdir(), `althar-no-reader-${process.pid}`)
      assert.isNull(yield* Effect.promise(() => reader.runReader(missing)))
      // A path Node can't even hand to a command, as a NUL is: no output, not a thrown error.
      assert.isNull(yield* Effect.promise(() => reader.runReader('\0')))
      const folder = mkdtempSync(join(tmpdir(), 'althar-reader-'))
      const built = yield* Effect.promise(() => reader.buildReader(folder))
      assert.isTrue(built === null || existsSync(built))
      assert.strictEqual(reader.processReader(), built)
    }),
  )
})

/*
 * Building it, on a Mac as this computer isn't: the Command Line Tools and
 * their compiler are given in place of `xcode-select` and `xcrun`, each
 * saying what a Mac's would, and the build goes in a folder of the test's
 * own. Every other command runs as it is.
 */
describe('building the process reader', () => {
  type Answer = { readonly error?: boolean; readonly stdout?: string; readonly builds?: boolean }

  afterEach(() => {
    vi.doUnmock('node:child_process')
    vi.doUnmock('@althar/provider-adapters')
    vi.unstubAllEnvs()
    vi.resetModules()
  })

  /** The reader's module, fresh, where `xcode-select` and the compiler answer as given; and what each was asked. */
  const onAMac = (answers: { readonly tools: Answer; readonly compiler?: Answer }, cleanUpDies = false) =>
    Effect.gen(function* () {
      const asked: Array<string> = []
      vi.resetModules()
      vi.doMock('node:child_process', async (original) => {
        const actual = await original<typeof import('node:child_process')>()
        return {
          ...actual,
          execFile: (
            command: string,
            args: ReadonlyArray<string>,
            options: unknown,
            done: (error: Error | null, stdout: string) => void,
          ) => {
            const answer = command === '/usr/bin/xcode-select' ? answers.tools : command === '/usr/bin/xcrun' ? answers.compiler : undefined
            if (answer === undefined) return actual.execFile(command, [...args], options as object, done)
            asked.push([command, ...args].join(' '))
            // The compiler writes what it was asked to (-o), as clang does.
            if (answer.builds === true) writeFileSync(args[args.indexOf('-o') + 1]!, '#!/bin/sh\n')
            queueMicrotask(() => done(answer.error === true ? new Error(`${command} failed`) : null, answer.stdout ?? ''))
          },
        }
      })
      if (cleanUpDies)
        vi.doMock('@althar/provider-adapters', async (original) => ({
          ...(await original<typeof import('@althar/provider-adapters')>()),
          cleanUp: () => Effect.die('the folder went strange'),
        }))
      const reader = yield* Effect.promise(() => import('../src/processReader'))
      return { reader, asked }
    })

  const folder = () => join(mkdtempSync(join(tmpdir(), 'althar-reader-')), 'althar')
  const tools = () => ({ stdout: `${mkdtempSync(join(tmpdir(), 'althar-tools-'))}\n` })

  it.live('builds it with the tools’ compiler, once, and leaves nothing of the build beside it', () =>
    Effect.gen(function* () {
      const { reader, asked } = yield* onAMac({ tools: tools(), compiler: { builds: true } })
      const at = folder()
      const built = yield* Effect.promise(() => reader.buildReader(at))
      assert.strictEqual(built, join(at, reader.readerName))
      assert.deepStrictEqual(readdirSync(at), [reader.readerName])
      assert.strictEqual(asked.length, 2)
      assert.match(asked[0]!, /^\/usr\/bin\/xcode-select -p$/)
      assert.match(asked[1]!, /^\/usr\/bin\/xcrun clang -O2 -o .*build-.* .*reader\.c$/)
      // However often asked, it is built once.
      assert.strictEqual(yield* Effect.promise(() => reader.buildReader(at)), built)
      assert.strictEqual(reader.processReader(), built)
      assert.strictEqual(asked.length, 2)
    }),
  )

  it.live('takes one already built, and asks for no tools', () =>
    Effect.gen(function* () {
      const { reader, asked } = yield* onAMac({ tools: { error: true } })
      const at = folder()
      mkdirSync(at, { recursive: true })
      writeFileSync(join(at, reader.readerName), '#!/bin/sh\n')
      assert.strictEqual(yield* Effect.promise(() => reader.buildReader(at)), join(at, reader.readerName))
      assert.deepStrictEqual(asked, [])
    }),
  )

  it.live('has none where the tools aren’t installed, or aren’t where they are said to be, and asks for no compiler', () =>
    Effect.gen(function* () {
      for (const answer of [{ error: true }, { stdout: '\n' }, { stdout: join(tmpdir(), `althar-no-tools-${process.pid}`) }]) {
        const { reader, asked } = yield* onAMac({ tools: answer, compiler: { builds: true } })
        const at = folder()
        assert.isNull(yield* Effect.promise(() => reader.buildReader(at)))
        assert.isNull(reader.processReader())
        assert.deepStrictEqual(asked, ['/usr/bin/xcode-select -p'])
        assert.isFalse(existsSync(at))
      }
    }),
  )

  it.live('has none where its folder can’t be made', () =>
    Effect.gen(function* () {
      const { reader, asked } = yield* onAMac({ tools: tools(), compiler: { builds: true } })
      // A file stands where its folder would.
      const at = folder()
      writeFileSync(at, 'not a folder\n')
      assert.isNull(yield* Effect.promise(() => reader.buildReader(join(at, 'inside'))))
      assert.strictEqual(asked.length, 1)
    }),
  )

  it.live('has none where the compiler fails, or says it built and left nothing, and leaves nothing of the build', () =>
    Effect.gen(function* () {
      for (const compiler of [{ error: true, builds: false }, { builds: false }]) {
        const { reader, asked } = yield* onAMac({ tools: tools(), compiler })
        const at = folder()
        assert.isNull(yield* Effect.promise(() => reader.buildReader(at)))
        assert.strictEqual(asked.length, 2)
        assert.deepStrictEqual(readdirSync(at), [])
      }
    }),
  )

  it.live('has none, rather than failing, where the build goes wrong in a way it didn’t foresee', () =>
    Effect.gen(function* () {
      const { reader } = yield* onAMac({ tools: tools(), compiler: { builds: true } }, true)
      assert.isNull(yield* Effect.promise(() => reader.buildReader(folder())))
      assert.isNull(reader.processReader())
    }),
  )

  it.live('says it has none on the first ask, builds in the temporary folder meanwhile, and gives it on a later one', () =>
    Effect.gen(function* () {
      const temporary = mkdtempSync(join(tmpdir(), 'althar-temporary-'))
      vi.stubEnv('TMPDIR', temporary)
      vi.stubEnv('TMP', temporary)
      vi.stubEnv('TEMP', temporary)
      const { reader } = yield* onAMac({ tools: tools(), compiler: { builds: true } })
      assert.isNull(reader.processReader())
      // The ask started the build: the same one, awaited.
      const built = yield* Effect.promise(() => reader.buildReader())
      assert.strictEqual(built, join(temporary, 'althar', reader.readerName))
      assert.strictEqual(reader.processReader(), built)
    }),
  )
})
