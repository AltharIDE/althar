import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { baseFoundAgain, findBasesAgain } from '../src/baseAgain'
import { Instance } from '../src/Instance'
import { runtime } from './support'

/*
 * Where a worktree's branch starts again (baseAgain.ts), read straight from git, where historyRewrite.test.ts doesn't
 * go: a recorded base that names no branch to work toward, a branch known only here, one known nowhere, and refs that
 * meet the branch at different commits, of which the oldest is taken. A look over a device with nothing to move moves
 * nothing.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** A repository with main at its second commit, and a branch `work` from its first with a commit of its own, checked out. */
const repository = () => {
  const root = mkdtempSync(join(tmpdir(), 'althar-base-again-'))
  git(root, 'init', '-q', '-b', 'main')
  const commit = (file: string) => {
    writeFileSync(join(root, file), file)
    git(root, 'add', file)
    git(root, 'commit', '-q', '-m', file)
    return git(root, 'rev-parse', 'HEAD')
  }
  const first = commit('a.txt')
  const second = commit('b.txt')
  git(root, 'checkout', '-q', '-b', 'work', first)
  const own = commit('c.txt')
  return { root, first, second, own }
}

/** A commit no repository has: a base pruned away. */
const GONE = 'f'.repeat(40)

describe('finding a worktree’s base again', () => {
  it.effect('finds nothing to work toward where its recorded base names no branch, and none where its branch is nowhere', () =>
    Effect.gen(function* () {
      const { root } = repository()
      assert.isUndefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: null, toward: null, changeTarget: null }))
      // A remote's branch that isn't here, nor a branch of that name.
      assert.isUndefined(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/nope', toward: null, changeTarget: null }))
    }),
  )

  it.effect('takes a branch named without a remote as the branch here, and says its recorded base was gone', () =>
    Effect.gen(function* () {
      const { root, first } = repository()
      assert.deepStrictEqual(yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'main', toward: null, changeTarget: null }), {
        base: first,
        toward: 'main',
        gone: true,
      })
      // On the person's word where it is still here: from where it meets main, though it recorded its own commit.
      const { root: again, first: met, own } = repository()
      assert.deepStrictEqual(yield* baseFoundAgain(again, { baseCommit: own, baseRef: 'main', toward: null, changeTarget: null }, true), {
        base: met,
        toward: 'main',
        gone: false,
      })
      // Where it meets main already, it needn't move.
      assert.isUndefined(yield* baseFoundAgain(again, { baseCommit: met, baseRef: 'main', toward: null, changeTarget: null }, true))
    }),
  )

  it.effect('where the remote’s branch and Althar’s last fetch of it meet the branch at different commits, takes the oldest', () =>
    Effect.gen(function* () {
      const { root, first, own } = repository()
      // The remote's main as it was, and Althar's fetch of it holding the branch's own commit already.
      git(root, 'update-ref', 'refs/remotes/origin/main', first)
      git(root, 'update-ref', 'refs/althar/base/main', own)
      assert.deepStrictEqual(
        yield* baseFoundAgain(root, { baseCommit: GONE, baseRef: 'origin/main', toward: 'main', changeTarget: 'upstream' }),
        { base: first, toward: 'main', gone: true },
      )
    }),
  )

  it.effect('looks over every worktree of the device where no task is named, and moves none that needn’t', () =>
    Effect.gen(function* () {
      const instance = yield* Instance
      assert.deepStrictEqual(yield* findBasesAgain({ deviceId: instance.deviceId }, instance.systemId), [])
    }).pipe(Effect.provide(runtime())),
  )
})
