import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { TestClock } from 'effect/testing'

import { DocumentRefused, NotFound } from '../../../src/kit/errors/errors'
import { BLOB_READ, blobPiece, diskPiece, heldFiles } from '../../../src/workspace/worktrees/fileBytes'

/*
 * A file's bytes a piece at a time, as a viewer is given them: from the disk
 * as it is now, or from git as a commit has it, what Git LFS keeps too.
 */

const bytesOf = (body: string) => Buffer.from(body, 'base64')
/** Every byte there is, so one spoiled by being read as text is seen. */
const EVERY = Buffer.from(Array.from({ length: 1024 }, (_, at) => at % 256))

const repository = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-bytes-'))
  const git = (...args: ReadonlyArray<string>) =>
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', '-c', 'filter.lfs.clean=cat', ...args], { cwd: root })
      .toString()
      .trim()
  const write = (path: string, body: string | Uint8Array) => {
    mkdirSync(dirname(join(root, path)), { recursive: true })
    writeFileSync(join(root, path), body)
  }
  git('init', '-q', '-b', 'main')
  return { root, git, write }
}

describe('a piece of a file on the disk', () => {
  it.effect('gives the bytes asked for, how many there are, and a version that moves as the file does', () =>
    Effect.gen(function* () {
      const { root, write } = repository()
      write('deck.pptx', EVERY)
      const path = join(root, 'deck.pptx')
      const first = yield* diskPiece(path, [root], { offset: 0, length: 300 })
      assert.strictEqual(first.bytes, 1024)
      assert.deepStrictEqual(bytesOf(first.bodyBase64), EVERY.subarray(0, 300))
      const last = yield* diskPiece(path, [root], { offset: 1000, length: 300 })
      assert.deepStrictEqual(bytesOf(last.bodyBase64), EVERY.subarray(1000))
      assert.strictEqual(last.version, first.version)
      // Past its end there is nothing, and no error: the file may have been cut short.
      assert.strictEqual((yield* diskPiece(path, [root], { offset: 5000, length: 10 })).bodyBase64, '')
      write('deck.pptx', EVERY.subarray(1))
      assert.notStrictEqual((yield* diskPiece(path, [root], { offset: 0, length: 1 })).version, first.version)
    }),
  )

  it.effect('gives nothing outside its folders, a link out of them too, nor what isn’t a file', () =>
    Effect.gen(function* () {
      const { root, write } = repository()
      const outside = repository()
      outside.write('secret.pdf', 'secret')
      write('inside/a.pdf', 'a')
      symlinkSync(join(outside.root, 'secret.pdf'), join(root, 'inside', 'linked.pdf'))
      const folder = join(root, 'inside')
      for (const path of [
        join(folder, 'linked.pdf'),
        join(outside.root, 'secret.pdf'),
        join(folder, '..', '..', 'x.pdf'),
        folder,
        join(folder, 'gone.pdf'),
      ])
        assert.instanceOf(yield* Effect.flip(diskPiece(path, [folder], { offset: 0, length: 10 })), NotFound)
    }),
  )
})

describe('a piece of a file at a commit', () => {
  it.effect('gives its bytes as they were, held from the first piece to the last', () =>
    Effect.gen(function* () {
      const { root, git, write } = repository()
      write('docs/report.pdf', EVERY)
      git('add', '.')
      git('commit', '-q', '-m', 'Start')
      const commit = git('rev-parse', 'HEAD')
      write('docs/report.pdf', 'changed since')
      const held = heldFiles()
      const piece = (offset: number, length: number, version?: string) =>
        blobPiece(held, root, commit, 'docs/report.pdf', { offset, length, version })
      const first = yield* piece(0, 1000)
      assert.deepStrictEqual([first.bytes, held.size()], [1024, 1])
      const last = yield* piece(1000, 1000, first.version)
      assert.deepStrictEqual(Buffer.concat([bytesOf(first.bodyBase64), bytesOf(last.bodyBase64)]), EVERY)
      assert.deepStrictEqual([last.version, held.size()], [first.version, 0])
    }),
  )

  it.effect('refuses a path that climbs out, a folder, one that isn’t there, and one too large for git to give', () =>
    Effect.gen(function* () {
      const { root, git, write } = repository()
      write('docs/a.pdf', 'a')
      write('docs/huge.mp4', '')
      truncateSync(join(root, 'docs/huge.mp4'), BLOB_READ + 1)
      git('add', '.')
      git('-c', 'core.compression=0', 'commit', '-q', '-m', 'Start')
      const read = (path: string) => Effect.flip(blobPiece(heldFiles(), root, 'HEAD', path, { offset: 0, length: 10 }))
      for (const path of ['../a.pdf', '/etc/hosts', 'docs//a.pdf', 'docs/./a.pdf', 'docs', 'docs/gone.pdf'])
        assert.instanceOf(yield* read(path), NotFound, path)
      const large = yield* read('docs/huge.mp4')
      assert.instanceOf(large, DocumentRefused)
      assert.strictEqual(large instanceof DocumentRefused ? large.reason : '', 'too_large')
    }),
  )

  it.effect('gives the file Git LFS keeps in its place, and nothing where it was never fetched', () =>
    Effect.gen(function* () {
      const { root, git, write } = repository()
      const digest = createHash('sha256').update(EVERY).digest('hex')
      write('clip.mp4', `version https://git-lfs.github.com/spec/v1\noid sha256:${digest}\nsize 1024\n`)
      git('add', '.')
      git('commit', '-q', '-m', 'Start')
      const read = blobPiece(heldFiles(), root, 'HEAD', 'clip.mp4', { offset: 0, length: 2000 })
      assert.instanceOf(yield* Effect.flip(read), NotFound)
      write(join('.git/lfs/objects', digest.slice(0, 2), digest.slice(2, 4), digest), EVERY)
      assert.deepStrictEqual(bytesOf((yield* read).bodyBase64), EVERY)
      rmSync(root, { recursive: true, force: true })
    }),
  )
})

describe('files held whole for their pieces', () => {
  const file = (megabytes: number, version = 'a') => ({ version, bytes: new Uint8Array(megabytes * 1024 * 1024) })

  it.effect('reads again for other bytes than those held, and lets go of one no piece was asked of for a minute', () =>
    Effect.gen(function* () {
      const held = heldFiles()
      let reads = 0
      const read = (version: string) =>
        Effect.sync(() => {
          reads += 1
          return file(1, version)
        })
      const first = yield* held.piece('one', { offset: 0, length: 10 }, read('a'))
      yield* held.piece('one', { offset: 10, length: 10, version: first.version }, read('a'))
      assert.strictEqual(reads, 1)
      // A new opening names no version: it is read as it is now.
      assert.strictEqual((yield* held.piece('one', { offset: 0, length: 10 }, read('b'))).version, 'b')
      assert.strictEqual(reads, 2)
      yield* TestClock.adjust('61 seconds')
      yield* held.piece('two', { offset: 0, length: 10 }, read('a'))
      assert.strictEqual(held.size(), 1)
    }),
  )

  it.effect('holds no more than its room, letting go of the one asked of longest ago', () =>
    Effect.gen(function* () {
      const held = heldFiles()
      for (const key of ['one', 'two', 'three']) yield* held.piece(key, { offset: 0, length: 10 }, Effect.succeed(file(40)))
      assert.strictEqual(held.size(), 2)
      const kept = yield* held.piece('three', { offset: 0, length: 10, version: 'a' }, Effect.die('read again'))
      assert.strictEqual(kept.bytes, 40 * 1024 * 1024)
    }),
  )
})
