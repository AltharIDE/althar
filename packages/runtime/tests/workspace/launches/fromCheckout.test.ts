import { removeTreeSync } from '@althar/testing'
import { existsSync, mkdirSync, mkdtempSync, realpathSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'

import { installedIn } from '../../../src/kit/machine/runCommand'
import { clonePackages } from '../../../src/workspace/launches/fromCheckout'
import { clonesHere } from '../../support/support'

/*
 * What a task's folder takes from the person's checkout before its install
 * (DEV-349). Where the folders of packages are is the repository's to say, in
 * its package.json, so a workspace it names outside the repository, or a link
 * that leads out of either folder, is never cloned to or from. Where the disk
 * can't clone, nothing is cloned at all; the test says what it shows either way.
 * Its links are junctions, which Windows makes without asking; elsewhere they
 * are plain links to folders.
 */

/** A folder with a package.json naming these workspaces, and a lockfile the same as the other's. */
const repository = (at: string, workspaces: ReadonlyArray<string> = []) => {
  mkdirSync(at, { recursive: true })
  writeFileSync(join(at, 'package.json'), JSON.stringify({ name: 'meridian', private: true, workspaces }))
  writeFileSync(join(at, 'bun.lock'), '{ "lockfileVersion": 1 }\n')
}

/** Installed packages, marked, as the person's checkout has them. */
const installed = (at: string) => {
  mkdirSync(join(at, 'node_modules'), { recursive: true })
  writeFileSync(join(at, 'node_modules', '.mark'), 'installed')
}

describe('the packages a task’s folder takes from the person’s checkout', () => {
  it.effect('never clones to or from outside the checkout and the task’s folder, whatever its package.json names', () =>
    Effect.gen(function* () {
      const base = realpathSync(mkdtempSync(join(tmpdir(), 'althar-from-checkout-')))
      yield* Effect.addFinalizer(() => Effect.sync(() => removeTreeSync(base)))
      const workspaces = ['../outside', '../*', 'linked', 'out']
      // The person's checkout, with packages installed beside it, and a folder of its own that is a link to them.
      const checkout = join(base, 'person', 'checkout')
      repository(checkout, workspaces)
      installed(checkout)
      repository(join(base, 'person', 'outside'))
      installed(join(base, 'person', 'outside'))
      repository(join(base, 'person', 'elsewhere'))
      installed(join(base, 'person', 'elsewhere'))
      symlinkSync(join(base, 'person', 'elsewhere'), join(checkout, 'linked'), 'junction')
      repository(join(checkout, 'out'))
      installed(join(checkout, 'out'))
      // The task's folder, beside another the clone mustn't reach, and with a link of its own to it.
      const worktree = join(base, 'tasks', 'task')
      repository(worktree, workspaces)
      repository(join(worktree, 'linked'))
      repository(join(base, 'tasks', 'outside'))
      symlinkSync(join(base, 'tasks', 'outside'), join(worktree, 'out'), 'junction')

      // Only the folders inside the repository, as its package.json writes them.
      assert.deepStrictEqual(installedIn(worktree), {
        lockfile: 'bun.lock',
        folders: ['node_modules', 'linked/node_modules', 'out/node_modules'],
      })

      const taken = yield* clonePackages(checkout, worktree, worktree)
      // Its own packages, where the disk clones; none from beside the checkout, through its link, or into the other folder.
      assert.deepStrictEqual(taken.cloned, clonesHere ? ['node_modules'] : [])
      assert.strictEqual(existsSync(join(worktree, 'node_modules', '.mark')), clonesHere)
      assert.isFalse(existsSync(join(base, 'tasks', 'outside', 'node_modules')))
      assert.isFalse(existsSync(join(worktree, 'linked', 'node_modules')))
    }),
  )
})
