import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { madeOnto, sameWorkOn } from '../../../src/kit/git/sameContent'
import { repository } from '../../support/support'

/*
 * Whether a branch holds a pull request's work on another history, told by trees and patches, never by commits' ids
 * (kit/git/sameContent.ts): the squash of what merged before with its commits made again on it, or a branch moved onto
 * main by hand. Only where its own commits come after all the copies can a plain push carry it.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

/** A commit of a file's whole text on what is checked out. */
const commit = (cwd: string, file: string, text: string, message: string) => {
  writeFileSync(join(cwd, file), text)
  git(cwd, 'add', file)
  git(cwd, 'commit', '-q', '-m', message)
  return git(cwd, 'rev-parse', 'HEAD')
}

/** A pull request's branch, two commits on main: and main, moved on by someone else's change since. */
const parted = () => {
  const cwd = repository()
  const base = git(cwd, 'rev-parse', 'HEAD')
  git(cwd, 'checkout', '-q', '-b', 'theirs')
  const a = commit(cwd, 'a.txt', 'a\n', 'A')
  const b = commit(cwd, 'b.txt', 'CPU load\n', 'B')
  git(cwd, 'checkout', '-q', '-B', 'main', base)
  const main = commit(cwd, 'main.txt', 'main\n', 'Someone else’s')
  return { cwd, a, b, main }
}

/** A branch from main of these commits picked in order, and commits of its own where named. */
const picked = (cwd: string, main: string, steps: ReadonlyArray<string | { readonly own: string }>) => {
  git(cwd, 'checkout', '-q', '-B', 'mine', main)
  return steps.map((step) =>
    typeof step === 'string'
      ? (git(cwd, 'cherry-pick', step), git(cwd, 'rev-parse', 'HEAD'))
      : commit(cwd, `${step.own}.txt`, `${step.own}\n`, step.own),
  )
}

describe('the same work on another history', () => {
  it.effect('is the commit whose tree is the pull request’s, its own commits after it', () =>
    Effect.gen(function* () {
      const { cwd, b, main } = parted()
      git(cwd, 'checkout', '-q', '-B', 'mine', main)
      const squash = git(cwd, 'commit-tree', `${b}^{tree}`, '-p', main, '-m', 'Squashed')
      git(cwd, 'reset', '-q', '--hard', squash)
      const c = commit(cwd, 'c.txt', 'c\n', 'C')
      assert.deepStrictEqual(yield* sameWorkOn(cwd, b, 'HEAD'), { from: squash, after: [c] })
    }),
  )

  it.effect('is its copies of each of the pull request’s commits, patch for patch, and only its own after them goes', () =>
    Effect.gen(function* () {
      const { cwd, a, b, main } = parted()
      const [, copyOfB = '', c = ''] = picked(cwd, main, [a, b, { own: 'c' }])
      assert.deepStrictEqual(yield* sameWorkOn(cwd, b, 'HEAD', [main]), { from: copyOfB, after: [c] })
      // Made again on the pull request: one commit past it, with C's file and what the pull request had.
      const onto = yield* madeOnto(cwd, b, 'HEAD', [main])
      assert.deepStrictEqual(onto?.after, [c])
      assert.strictEqual(git(cwd, 'rev-parse', `${onto?.made}^`), b)
      assert.deepStrictEqual(git(cwd, 'ls-tree', '--name-only', onto?.made ?? '').split('\n'), ['README.md', 'a.txt', 'b.txt', 'c.txt'])
    }),
  )

  it.effect('isn’t where a commit of its own sits among the copies: no plain push carries it', () =>
    Effect.gen(function* () {
      const { cwd, a, b, main } = parted()
      picked(cwd, main, [a, { own: 'x' }, b])
      assert.isNull(yield* sameWorkOn(cwd, b, 'HEAD', [main]))
      assert.isNull(yield* madeOnto(cwd, b, 'HEAD', [main]))
    }),
  )

  it.effect('isn’t where a copy differs from the pull request’s commit in its whitespace alone, which git’s patch ids leave out', () =>
    Effect.gen(function* () {
      const { cwd, a, b, main } = parted()
      picked(cwd, main, [a])
      commit(cwd, 'b.txt', 'CPUload\n', 'B')
      commit(cwd, 'c.txt', 'c\n', 'C')
      // Git counts it a copy…
      assert.deepStrictEqual(
        git(cwd, 'rev-list', '--right-only', '--cherry-mark', '--no-merges', `${b}...HEAD`, `^${main}`)
          .split('\n')
          .map((row) => row[0]),
        ['+', '=', '='],
      )
      // …but its files aren't the pull request's: parted, never made again over it.
      assert.isNull(yield* sameWorkOn(cwd, b, 'HEAD', [main]))
      assert.isNull(yield* madeOnto(cwd, b, 'HEAD', [main]))
    }),
  )

  it.effect('isn’t where a commit of the pull request’s has no copy, nor where its head is in the history already', () =>
    Effect.gen(function* () {
      const { cwd, a, b, main } = parted()
      picked(cwd, main, [a, { own: 'c' }])
      assert.isNull(yield* sameWorkOn(cwd, b, 'HEAD', [main]))
      git(cwd, 'checkout', '-q', '-B', 'mine', b)
      commit(cwd, 'c.txt', 'c\n', 'C')
      assert.isNull(yield* sameWorkOn(cwd, b, 'HEAD', [main]))
    }),
  )
})
