import { execFileSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { vi } from 'vitest'

import * as spawner from '../../../src/kit/machine/spawner'
import { asideOf, finishAsides, removeWorktree } from '../../../src/workspace/worktrees/removal'

const windows = process.platform === 'win32'

const worktree = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-worktree-removal-'))
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd: root })
      .toString()
      .trim()
  git('init', '-q', '-b', 'main')
  writeFileSync(join(root, 'kept.txt'), 'Keep this work.\n')
  git('add', '.')
  git('commit', '-q', '-m', 'Keep it')
  const path = join(root, 'copy')
  git('worktree', 'add', '-b', 'task', path)
  return { root, path, git }
}

describe('removing a worktree before its checkout takes the branch', () => {
  it.effect('removes a clean worktree and keeps the branch available', () =>
    Effect.gen(function* () {
      const { root, path, git } = worktree()
      yield* removeWorktree(root, path)
      assert.isFalse(existsSync(path))
      assert.strictEqual(git('show', 'task:kept.txt'), 'Keep this work.')
      assert.notInclude(git('worktree', 'list', '--porcelain'), path.replaceAll('\\', '/'))
    }),
  )

  it.effect('uses forced removal for generated files while retaining the committed work', () =>
    Effect.gen(function* () {
      const { root, path, git } = worktree()
      writeFileSync(join(path, 'generated.log'), 'A generated build log.\n')
      yield* removeWorktree(root, path)
      assert.isFalse(existsSync(path))
      assert.strictEqual(git('show', 'task:kept.txt'), 'Keep this work.')
      assert.notInclude(git('worktree', 'list', '--porcelain'), path.replaceAll('\\', '/'))
    }),
  )

  it.effect('never has git delete a folder where it is, which would leave half of one it can’t delete all of', () =>
    Effect.gen(function* () {
      const { root, path, git } = worktree()
      const spawn = spawner.startApart
      const there: Array<boolean> = []
      const mocked = vi.spyOn(spawner, 'startApart').mockImplementation((...args) => {
        const [command] = args
        if (command.command === 'git' && command.args.includes('remove')) there.push(existsSync(path))
        return spawn(...args)
      })
      yield* removeWorktree(root, path).pipe(Effect.ensuring(Effect.sync(() => mocked.mockRestore())))
      assert.deepStrictEqual(there, [false])
      assert.isFalse(existsSync(asideOf(path)))
      git('switch', 'task')
      assert.strictEqual(readFileSync(join(root, 'kept.txt'), 'utf8'), 'Keep this work.\n')
    }),
  )

  it.live.skipIf(windows || process.getuid?.() === 0)('frees the branch of one it can’t delete all of yet, and the rest goes later', () =>
    Effect.gen(function* () {
      const { root, git } = worktree()
      const tasks = mkdtempSync(join(tmpdir(), 'althar-worktree-removal-'))
      const path = join(tasks, 'project', 'task', 'repo')
      git('worktree', 'add', '-b', 'other', path)
      mkdirSync(join(path, 'locked'))
      writeFileSync(join(path, 'locked', 'kept.txt'), 'kept\n')
      chmodSync(join(path, 'locked'), 0o555)
      yield* removeWorktree(root, path)
      assert.isFalse(existsSync(path))
      git('switch', 'other')
      // Nothing else beside it goes with it.
      writeFileSync(join(tasks, 'project', 'task', 'report.md'), 'theirs\n')
      chmodSync(join(asideOf(path), 'locked'), 0o755)
      yield* finishAsides(tasks)
      assert.deepStrictEqual(readdirSync(join(tasks, 'project', 'task')), ['report.md'])
    }),
  )

  it.effect('preserves a locked worktree even when its reason mentions a busy filesystem', () =>
    Effect.gen(function* () {
      const { root, path, git } = worktree()
      git('worktree', 'lock', '--reason', 'Permission denied; resource busy', path)
      const error = yield* Effect.flip(removeWorktree(root, path))
      if (error._tag !== 'GitFailed') assert.fail(`Expected GitFailed, got ${error._tag}`)
      assert.include(error.stderr, 'locked working tree')
      assert.isTrue(existsSync(path))
      assert.include(git('worktree', 'list', '--porcelain'), 'locked Permission denied; resource busy')
    }),
  )

  it.effect('keeps a folder with a repository of its own at a worktree’s place', () =>
    Effect.gen(function* () {
      const { root, path, git } = worktree()
      renameSync(path, `${path}-moved`)
      mkdirSync(path)
      execFileSync('git', ['init', '-q'], { cwd: path })
      writeFileSync(join(path, 'mine.txt'), 'theirs\n')
      const error = yield* Effect.flip(removeWorktree(root, path))
      assert.strictEqual(error._tag, 'GitFailed')
      assert.strictEqual(readFileSync(join(path, 'mine.txt'), 'utf8'), 'theirs\n')
      assert.include(git('worktree', 'list', '--porcelain'), path.replaceAll('\\', '/'))
    }),
  )

  it.effect('keeps the folder of another repository’s worktree', () =>
    Effect.gen(function* () {
      const [one, other] = [worktree(), worktree()]
      const error = yield* Effect.flip(removeWorktree(one.root, other.path))
      if (error._tag !== 'GitFailed') assert.fail(`Expected GitFailed, got ${error._tag}`)
      assert.include(error.stderr, 'is not a working tree')
      assert.strictEqual(readFileSync(join(other.path, 'kept.txt'), 'utf8'), 'Keep this work.\n')
    }),
  )
})
