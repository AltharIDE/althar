import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { uncommittedFiles } from '../../../src/kit/git/git'
import { commitsInSubmodules, uncommittedWhole } from '../../../src/kit/git/submodules'

/*
 * What a checkout's submodules hold that goes with it: files not committed,
 * however git is told to leave them out, and commits no remote has.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', '-c', 'protocol.file.allow=always', ...args], { cwd })
    .toString()
    .trim()

const write = (file: string, text: string) => {
  mkdirSync(dirname(file), { recursive: true })
  writeFileSync(file, text)
}

const commit = (cwd: string, file: string) => {
  write(join(cwd, file), `${file}\n`)
  git(cwd, 'add', file)
  git(cwd, 'commit', '-q', '-m', `Write ${file}`)
}

/**
 * A project whose submodule `mid` has one of its own, `deep/inner`, which it has git ignore; and a worktree of it, with none
 * checked out.
 */
const project = () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'althar-submodules-')))
  for (const name of ['inner', 'mid', 'top']) {
    git(root, 'init', '-q', '-b', 'main', name)
    commit(join(root, name), 'kept.md')
  }
  const [inner, mid, top, task] = [join(root, 'inner'), join(root, 'mid'), join(root, 'top'), join(root, 'task')]
  // The commit it is used at is on no branch: a tag alone names it, as a release's does.
  commit(inner, 'released.md')
  git(inner, 'tag', 'v1')
  git(mid, 'submodule', 'add', '-q', inner, 'deep/inner')
  git(inner, 'reset', '-q', '--hard', 'HEAD~1')
  git(mid, 'config', '-f', '.gitmodules', 'submodule.deep/inner.ignore', 'all')
  git(mid, 'add', '-A')
  git(mid, 'commit', '-q', '-m', 'Inner')
  git(top, 'submodule', 'add', '-q', mid, 'mid')
  git(top, 'commit', '-q', '-m', 'Mid')
  git(top, 'worktree', 'add', '-q', '-b', 'task', task)
  return task
}

describe('what a checkout’s submodules hold', () => {
  it.live('is its files, new and changed, however git is told to ignore them', () =>
    Effect.gen(function* () {
      const task = project()
      assert.deepStrictEqual(yield* uncommittedWhole(task), [])
      // Where one isn't checked out, git names nothing.
      write(join(task, 'mid', 'notes', 'one.md'), 'one\n')
      assert.deepStrictEqual(yield* uncommittedFiles(task), [])
      assert.deepStrictEqual(yield* uncommittedWhole(task), ['mid/notes/one.md'])
      rmSync(join(task, 'mid', 'notes'), { recursive: true })

      git(task, 'submodule', 'update', '-q', '--init', '--recursive')
      assert.deepStrictEqual(yield* uncommittedWhole(task), [])
      const inner = join(task, 'mid', 'deep', 'inner')
      write(join(inner, 'new.md'), 'new\n')
      write(join(inner, 'kept.md'), 'changed\n')
      write(join(task, 'mid', 'new.md'), 'new\n')
      write(join(task, 'work.md'), 'work\n')
      assert.deepStrictEqual(yield* uncommittedFiles(task), ['work.md'])
      assert.deepStrictEqual(yield* uncommittedWhole(task), ['mid/deep/inner/kept.md', 'mid/deep/inner/new.md', 'mid/new.md', 'work.md'])
      // Committed in it, it is at another commit than the one recorded, though its repository ignores it.
      git(inner, 'add', '-A')
      git(inner, 'commit', '-q', '-m', 'In')
      assert.deepStrictEqual(yield* uncommittedWhole(task), ['mid/deep/inner', 'mid/new.md', 'work.md'])
      // One git can't read says nothing is known of what is in it.
      // Git hides the file on Windows, which writes over no hidden one: made again.
      rmSync(join(inner, '.git'))
      write(join(inner, '.git'), 'gitdir: nowhere\n')
      assert.strictEqual((yield* Effect.result(uncommittedWhole(task)))._tag, 'Failure')
    }),
  )

  it.live('is its commits no remote has, each submodule’s', () =>
    Effect.gen(function* () {
      const task = project()
      const lost = commitsInSubmodules(task, git(task, 'rev-parse', 'HEAD'))
      assert.strictEqual(yield* lost, 0)
      git(task, 'submodule', 'update', '-q', '--init', '--recursive')
      // Used at a commit no branch of the remote's has, which its repository recorded before the task.
      assert.strictEqual(yield* lost, 0)
      const mid = join(task, 'mid')
      const inner = join(mid, 'deep', 'inner')
      commit(inner, 'one.md')
      commit(inner, 'two.md')
      git(mid, 'switch', '-q', '-c', 'work')
      commit(mid, 'three.md')
      git(mid, 'switch', '-q', '--detach', 'origin/main')
      assert.strictEqual(yield* lost, 3)
      // A repository made there before it was added is its own folder's.
      git(task, 'init', '-q', '-b', 'main', 'own')
      commit(join(task, 'own'), 'own.md')
      git(task, '-c', 'advice.addEmbeddedRepo=false', 'add', 'own')
      assert.strictEqual(yield* lost, 4)
      git(mid, 'push', '-q', 'origin', 'work')
      assert.strictEqual(yield* lost, 3)
      // Not checked out any more, its commits are kept still.
      git(mid, 'submodule', 'deinit', '-q', '-f', 'deep/inner')
      assert.strictEqual(yield* lost, 3)
    }),
  )
})
