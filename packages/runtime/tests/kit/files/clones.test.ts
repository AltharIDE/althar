import { existsSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { cloneOrCopy, cloneTree } from '../../../src/kit/files/clones'
import { clonesHere } from '../../support/support'

/*
 * Copies that are clones where the disk can make one (DEV-349). Which way a
 * test goes is the disk's: APFS, Btrfs and XFS clone; ext4 and Windows' don't.
 * Each test says what it shows either way.
 */

const folder = () => mkdtempSync(join(tmpdir(), 'althar-clones-'))

/** A folder of packages, as an install leaves one: nested files, and a link to another inside it. */
const packages = (at: string) => {
  mkdirSync(join(at, 'greet', 'lib'), { recursive: true })
  mkdirSync(join(at, '.bin'))
  writeFileSync(join(at, 'greet', 'lib', 'index.js'), "module.exports = 'hello'\n")
  writeFileSync(join(at, 'greet', 'cli.js'), '#!/usr/bin/env node\n', { mode: 0o755 })
  symlinkSync('../greet/cli.js', join(at, '.bin', 'greet'))
  return at
}

describe('a copy that is a clone where the disk can make one', () => {
  it.effect('copies a file or a folder whole, as a clone where the disk clones and byte by byte where it doesn’t', () =>
    Effect.gen(function* () {
      const from = folder()
      const to = folder()
      writeFileSync(join(from, '.env'), 'API_KEY=local\n')
      packages(join(from, 'node_modules'))
      assert.strictEqual(yield* cloneOrCopy(join(from, '.env'), join(to, '.env')), clonesHere ? 'cloned' : 'copied')
      assert.strictEqual(
        yield* cloneOrCopy(join(from, 'node_modules'), join(to, 'nested', 'node_modules')),
        clonesHere ? 'cloned' : 'copied',
      )
      assert.strictEqual(readFileSync(join(to, '.env'), 'utf8'), 'API_KEY=local\n')
      assert.strictEqual(readFileSync(join(to, 'nested', 'node_modules', 'greet', 'lib', 'index.js'), 'utf8'), "module.exports = 'hello'\n")
      // Where it can't be copied at all, as under a file, it says so.
      assert.isNull(yield* cloneOrCopy(join(from, '.env'), join(to, '.env', 'inside')))
      for (const one of [from, to]) rmSync(one, { recursive: true, force: true })
    }),
  )
})

describe('a clone of a folder of packages', () => {
  it.effect('is made only where the disk clones, with its links as they are; elsewhere nothing is left', () =>
    Effect.gen(function* () {
      const from = packages(join(folder(), 'node_modules'))
      const probe = join(from, '..', 'bun.lock')
      writeFileSync(probe, '{}\n')
      const task = folder()
      const to = join(task, 'node_modules')
      const cloned = yield* cloneTree(from, to, probe)
      assert.strictEqual(cloned, clonesHere)
      if (cloned) {
        assert.strictEqual(readFileSync(join(to, 'greet', 'lib', 'index.js'), 'utf8'), "module.exports = 'hello'\n")
        // A link inside it points where it did, inside the clone, not back into the folder it was cloned from.
        assert.strictEqual(readlinkSync(join(to, '.bin', 'greet')), '../greet/cli.js')
        assert.strictEqual(statSync(join(to, 'greet', 'cli.js')).mode & 0o777, 0o755)
        assert.isFalse(existsSync(join(to, '.althar-clone')))
      } else assert.isFalse(existsSync(to))
      rmSync(task, { recursive: true, force: true })
      rmSync(join(from, '..'), { recursive: true, force: true })
    }),
  )

  it.effect('is Node’s, file by file, where the system has no command that clones, or it fails', () =>
    Effect.gen(function* () {
      const from = packages(join(folder(), 'node_modules'))
      const probe = join(from, 'greet', 'cli.js')
      const task = folder()
      const to = join(task, 'node_modules')
      assert.strictEqual(yield* cloneTree(from, to, probe, 'freebsd'), clonesHere)
      if (clonesHere) assert.strictEqual(readlinkSync(join(to, '.bin', 'greet')), '../greet/cli.js')
      else assert.isFalse(existsSync(to))
      rmSync(task, { recursive: true, force: true })
      rmSync(join(from, '..'), { recursive: true, force: true })
    }),
  )

  it.effect('is never made over a folder that is there, nor left where it failed', () =>
    Effect.gen(function* () {
      const from = packages(join(folder(), 'node_modules'))
      const probe = join(from, 'greet', 'cli.js')
      const task = folder()
      const there = join(task, 'node_modules')
      mkdirSync(there)
      writeFileSync(join(there, 'own'), 'the task’s')
      assert.isFalse(yield* cloneTree(from, there, probe))
      assert.strictEqual(readFileSync(join(there, 'own'), 'utf8'), 'the task’s')
      assert.isFalse(existsSync(join(there, 'greet')))
      // Where the clone itself fails, as of a folder gone by then, nothing is left either.
      const gone = join(task, 'gone')
      assert.isFalse(yield* cloneTree(join(from, 'not-there'), gone, probe))
      assert.isFalse(existsSync(gone))
      rmSync(task, { recursive: true, force: true })
      rmSync(join(from, '..'), { recursive: true, force: true })
    }),
  )
})
