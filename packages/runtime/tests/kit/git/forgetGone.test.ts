import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, realpathSync, renameSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, normalize } from 'node:path'

import { removeTreeSync } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { forgetGone, restoreDetachedWorktree, restoreWorktree } from '../../../src/kit/git/git'

/*
 * A worktree whose folder is gone, forgotten by git to put it back or to be
 * done with it: that one alone, and none of the person's whose folder is only
 * away, as on a disk that isn't plugged in.
 */

const git = (cwd: string, ...args: ReadonlyArray<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd, encoding: 'utf8' }).trim()

/** A repository with a task's worktree on `task`, and one of the person's on a disk of its own, detached at a commit nothing else holds. */
const yard = () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-gone-')))
  const [repository, task, disk] = [join(root, 'app'), join(root, 'trees', 'pay', 'app'), join(root, 'disk')] as const
  const theirs = join(disk, 'app')
  for (const folder of [repository, dirname(task), disk]) mkdirSync(folder, { recursive: true })
  git(repository, 'init', '-q', '-b', 'main')
  git(repository, 'commit', '-q', '--allow-empty', '-m', 'Start')
  git(repository, 'worktree', 'add', '-q', '-b', 'task', task)
  git(repository, 'worktree', 'add', '-q', '--detach', theirs)
  git(theirs, 'commit', '-q', '--allow-empty', '-m', 'Only here')
  writeFileSync(join(theirs, 'staged.md'), 'staged\n')
  git(theirs, 'add', '-A')
  const places = () =>
    git(repository, 'worktree', 'list', '--porcelain')
      .split('\n')
      .filter((line) => line.startsWith('worktree '))
      // Git writes a path of Windows' with slashes.
      .map((line) => normalize(line.slice('worktree '.length)))
  /** The person's disk, off while this runs and plugged in after: their worktree is as it was. */
  const unplugged = <A, E>(run: Effect.Effect<A, E>) =>
    Effect.gen(function* () {
      renameSync(disk, `${disk}-off`)
      yield* run
      renameSync(`${disk}-off`, disk)
      assert.strictEqual(git(theirs, 'log', '-1', '--format=%s'), 'Only here')
      assert.strictEqual(git(theirs, 'status', '--porcelain'), 'A  staged.md')
    })
  return { root, repository, task, places, unplugged }
}

describe('a worktree whose folder is gone', () => {
  it.effect('is put back on its branch, and one whose disk is away is not forgotten', () =>
    Effect.gen(function* () {
      const { repository, task, unplugged } = yard()
      removeTreeSync(task)
      yield* unplugged(restoreWorktree(repository, task, 'task'))
      assert.strictEqual(git(task, 'branch', '--show-current'), 'task')
    }),
  )

  it.effect('is put back on its branch where another worktree, gone too, had it', () =>
    Effect.gen(function* () {
      const { root, repository, task, places, unplugged } = yard()
      removeTreeSync(dirname(task))
      const elsewhere = join(root, 'trees', 'pay-2')
      yield* unplugged(restoreWorktree(repository, elsewhere, 'task'))
      assert.strictEqual(git(elsewhere, 'branch', '--show-current'), 'task')
      assert.notInclude(places(), task)
    }),
  )

  it.effect('is put back detached, and one whose disk is away is not forgotten', () =>
    Effect.gen(function* () {
      const { repository, task, unplugged } = yard()
      const head = git(repository, 'rev-parse', 'HEAD')
      git(task, 'checkout', '-q', '--detach')
      removeTreeSync(task)
      yield* unplugged(restoreDetachedWorktree(repository, task, head))
      assert.strictEqual(git(task, 'rev-parse', 'HEAD'), head)
      assert.strictEqual(git(task, 'branch', '--show-current'), '')
    }),
  )

  it.effect('is forgotten with the folders it was in gone too, by whichever name it is asked for', () =>
    Effect.gen(function* () {
      const { root, repository, task, places, unplugged } = yard()
      const link = `${root}-link`
      if (process.platform !== 'win32') symlinkSync(root, link)
      removeTreeSync(join(root, 'trees'))
      yield* unplugged(forgetGone(repository, process.platform === 'win32' ? task : task.replace(root, link)))
      assert.notInclude(places(), task)
    }),
  )

  it.effect('is not forgotten while it is there, nor where it is locked or can’t be looked at', () =>
    Effect.gen(function* () {
      const { root, repository, task, places } = yard()
      yield* forgetGone(repository, task, 'task')
      assert.isTrue(existsSync(task))
      const trees = join(root, 'trees')
      if (process.platform !== 'win32') {
        renameSync(trees, `${trees}-away`)
        // A link to itself: nobody can look past it, whoever they are.
        symlinkSync(trees, trees)
        yield* forgetGone(repository, task, 'task')
        assert.include(places(), task)
        removeTreeSync(trees)
        renameSync(`${trees}-away`, trees)
      }
      git(repository, 'worktree', 'lock', task)
      removeTreeSync(trees)
      yield* forgetGone(repository, task, 'task')
      assert.include(places(), task)
    }),
  )
})
