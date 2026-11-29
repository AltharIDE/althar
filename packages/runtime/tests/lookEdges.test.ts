import { execFileSync } from 'node:child_process'
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, relative } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { lookAt, statusCount } from '../src/elsewhere/look'
import { placesOf } from '../src/elsewhere/places'

import { gitIn } from './elsewhereFixtures'
import { repository } from './support'

/*
 * The worktrees git lists that no tool's store knows, read as git leaves them (elsewhere/look.ts): one on no branch, its
 * facts read on their own; one locked; one whose folder is gone, left out; one whose `.git` file points at its git folder
 * relatively; each saying what no remote has of it. A repository whose default branch is nowhere, or not known, says
 * nothing of how far past it each is, and a folder that isn't a repository finds nothing, without failing.
 */

const folder = (name: string) => realpathSync(mkdtempSync(join(tmpdir(), `althar-${name}-`)))

const commit = (cwd: string, file: string) => {
  writeFileSync(join(cwd, file), `${file}\n`)
  gitIn(cwd, 'add', file)
  gitIn(cwd, 'commit', '-q', '-m', file)
}

const nothingElse = { ours: () => false, sessions: new Set<string>() }

describe('worktrees no tool knows', () => {
  it.effect('read on no branch, locked, gone or pointed at relatively, beside a remote', () =>
    Effect.gen(function* () {
      const root = repository()
      const remote = folder('remote')
      execFileSync('git', ['clone', '-q', '--bare', root, remote])
      gitIn(root, 'remote', 'add', 'origin', remote)
      gitIn(root, 'fetch', '-q', 'origin')
      const away = folder('away')

      // On no branch: its own commit, which no remote has.
      const detached = join(away, 'detached')
      gitIn(root, 'worktree', 'add', '-q', '--detach', detached)
      commit(detached, 'loose.txt')
      writeFileSync(join(detached, 'draft.txt'), 'not yet\n')

      // On a branch with no upstream, locked, its `.git` file pointing at its git folder from where it is.
      const locked = join(away, 'locked')
      gitIn(root, 'worktree', 'add', '-q', '-b', 'kept', locked)
      commit(locked, 'kept.txt')
      gitIn(root, 'worktree', 'lock', locked)
      const gitDir = join(root, '.git', 'worktrees', 'locked')
      writeFileSync(join(locked, '.git'), `gitdir: ${relative(locked, gitDir)}\n`)

      // Past the upstream it follows: as far as git tracks it.
      const tracked = join(away, 'tracked')
      gitIn(root, 'worktree', 'add', '-q', '-b', 'tracked', tracked)
      gitIn(root, 'branch', '-q', '--set-upstream-to=origin/main', 'tracked')
      commit(tracked, 'one.txt')
      commit(tracked, 'two.txt')

      // One whose `.git` file no longer says where its git folder is: git can't read it, and it holds nothing that can be said.
      const broken = join(away, 'broken')
      gitIn(root, 'worktree', 'add', '-q', '-b', 'broken', broken)
      writeFileSync(join(broken, '.git'), 'not a pointer\n')

      // One whose folder was removed: git calls it prunable, and it isn't there to read.
      const gone = join(away, 'gone')
      gitIn(root, 'worktree', 'add', '-q', '-b', 'went', gone)
      rmSync(gone, { recursive: true, force: true })

      const found = yield* lookAt(
        [{ bindingId: 'b', name: 'meridian', path: root, defaultBranch: 'main' }],
        placesOf(folder('home'), {}, 'linux'),
        nothingElse,
      )
      assert.sameMembers(
        found.worktrees.map((one) => one.path),
        [detached, locked, tracked, broken],
      )
      const loose = found.worktrees.find((one) => one.path === detached)
      assert.deepInclude(loose, { branch: null, locked: false, uncommitted: 1, unpushed: 1, ahead: 1, name: 'detached' })
      assert.strictEqual(loose?.head, gitIn(detached, 'rev-parse', 'HEAD').trim())
      assert.isNotNull(loose?.lastAt)
      const kept = found.worktrees.find((one) => one.path === locked)
      assert.deepInclude(kept, { branch: 'kept', locked: true, uncommitted: 0, unpushed: 1, ahead: 1 })
      assert.isNotNull(kept?.lastAt)
      assert.deepInclude(
        found.worktrees.find((one) => one.path === tracked),
        { branch: 'tracked', unpushed: 2, ahead: 2 },
      )
      assert.deepInclude(
        found.worktrees.find((one) => one.path === broken),
        { branch: 'broken', uncommitted: 0, unpushed: null, ahead: 0 },
      )
      assert.deepStrictEqual(found.setups, [])
    }),
  )

  it.effect(
    'says nothing of how far past a default branch that is nowhere or unknown, and finds nothing in a folder that isn’t a repository',
    () =>
      Effect.gen(function* () {
        const root = repository()
        const worktree = join(folder('away'), 'feature')
        gitIn(root, 'worktree', 'add', '-q', '-b', 'feature', worktree)
        commit(worktree, 'feature.txt')
        const unnamed = repository()
        const elsewhere = join(folder('away'), 'elsewhere')
        gitIn(unnamed, 'worktree', 'add', '-q', '-b', 'elsewhere', elsewhere)
        const notGit = folder('plain')
        const found = yield* lookAt(
          [
            { bindingId: 'b', name: 'meridian', path: root, defaultBranch: 'trunk' },
            { bindingId: 'c', name: 'unnamed', path: unnamed, defaultBranch: null },
            { bindingId: 'd', name: 'plain', path: notGit, defaultBranch: 'main' },
          ],
          placesOf(folder('home'), {}, 'linux'),
          nothingElse,
        )
        assert.lengthOf(found.worktrees, 2)
        assert.deepInclude(found.worktrees[0], { path: worktree, branch: 'feature', unpushed: null, ahead: null, bindingId: 'b' })
        assert.deepInclude(found.worktrees[1], { path: elsewhere, branch: 'elsewhere', unpushed: null, ahead: null, bindingId: 'c' })
        assert.deepStrictEqual(found.conversations, [])
      }),
  )
})

describe('what git status lists', () => {
  it('counts a copy’s second path with it, and an empty field as nothing', () => {
    assert.strictEqual(statusCount('C  copy\0original\0\0 M other\0'), 2)
  })
})
