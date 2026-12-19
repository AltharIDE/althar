import { lstat, readFile, realpath } from 'node:fs/promises'
import { dirname, join, sep } from 'node:path'

import { Effect } from 'effect'

import { cloneOrCopy, cloneTree } from '../../kit/files/clones'
import { installedIn } from '../../kit/machine/runCommand'

/*
 * What a task's folder takes from the person's checkout as it is set up
 * (ADR-080, DEV-349): the ignored files a recorded setup copies, and, before
 * an install, the packages the checkout has installed. Each is a clone where
 * the disk can make one (kit/files/clones.ts), and what the thread says of the
 * setup names what was cloned and what was copied, so a slow start says why.
 */

/**
 * Where a path in the worktree stands for a copy: `out` where a folder on
 * the way to it, or it, is a symbolic link, which a commit can make point
 * anywhere; `there` where the worktree has it already, which is never
 * copied over, nor copied into, as a folder could hold such a link; `new`
 * where the copy makes it, in real folders of the worktree.
 */
const placeOf = async (worktree: string, path: string): Promise<'out' | 'there' | 'new'> => {
  const root = await realpath(worktree).catch(() => null)
  if (root === null) return 'out'
  let at = root
  for (const part of path.split('/')) {
    at = join(at, part)
    const found = await lstat(at).catch(() => null)
    if (found === null) return 'new'
    if (found.isSymbolicLink()) return 'out'
  }
  return 'there'
}

/**
 * Copies what a setup names from the person's checkout into a worktree:
 * each that is there and stays inside the checkout, never over or into
 * what the worktree has, nor through a link out of it, as a clone where the
 * disk can make one. It says, a line each, what it cloned or copied and what
 * it couldn't, and gives what it cloned, what it copied byte by byte, and
 * those it couldn't, which fail the setup (ADR-080).
 */
export const copyInto = (checkout: string | null, worktree: string, paths: ReadonlyArray<string>) =>
  Effect.gen(function* () {
    const said: Array<string> = []
    const cloned: Array<string> = []
    const copied: Array<string> = []
    const missing: Array<string> = []
    const missed = (path: string, why: string) => {
      said.push(why)
      missing.push(path)
    }
    const root = checkout === null ? null : yield* Effect.promise(() => realpath(checkout).catch(() => null))
    for (const path of paths) {
      if (root === null) {
        missed(path, `Not copied, with no checkout of the repository on this computer: ${path}`)
        continue
      }
      const from = yield* Effect.promise(() => realpath(join(root, path)).catch(() => null))
      if (from === null) {
        missed(path, `Not in the checkout: ${path}`)
        continue
      }
      if (from !== root && !from.startsWith(`${root}${sep}`)) {
        missed(path, `Not copied, as it leads outside the checkout: ${path}`)
        continue
      }
      const place = yield* Effect.promise(() => placeOf(worktree, path))
      if (place === 'out') {
        missed(path, `Not copied, as it leads outside the task's folder: ${path}`)
        continue
      }
      if (place === 'there') {
        said.push(`Already there: ${path}`)
        continue
      }
      const made = yield* cloneOrCopy(from, join(worktree, path))
      if (made === 'cloned') {
        said.push(`Cloned ${path}`)
        cloned.push(path)
      } else if (made === 'copied') {
        said.push(`Copied ${path}`)
        copied.push(path)
      } else missed(path, `Couldn't copy ${path}`)
    }
    return { said, cloned, copied, missing }
  })

/**
 * Clones the packages the person's checkout has installed into a task's
 * folder, before its setup installs (DEV-349): only where the lockfile is the
 * same as the checkout's, byte for byte, and the disk can clone them, so the
 * install finds what it would install there already and only checks it. Each
 * folder of them goes only where the task's folder has none, beside a folder
 * it has, and never through a link out of it; none where the task's folder is
 * the checkout itself, as a Local task's is. Never a Python environment, whose
 * scripts name the folder it was made in. It says, a line each, what it
 * cloned, and gives those, from the repository's root.
 */
export const clonePackages = (checkout: string | null, worktree: string, folder: string) =>
  Effect.gen(function* () {
    const said: Array<string> = []
    const cloned: Array<string> = []
    const done = { said, cloned }
    const root = checkout === null ? null : yield* Effect.promise(() => realpath(checkout).catch(() => null))
    const own = yield* Effect.promise(() => realpath(worktree).catch(() => null))
    if (root === null || own === null || root === own) return done
    const installed = installedIn(folder, worktree)
    if (installed === null) return done
    const lockfile = join(root, installed.lockfile)
    const [theirs, ours] = yield* Effect.promise(() =>
      Promise.all([readFile(lockfile).catch(() => null), readFile(join(own, installed.lockfile)).catch(() => null)]),
    )
    if (theirs === null || ours === null || !theirs.equals(ours)) return done
    for (const path of installed.folders) {
      const from = yield* Effect.promise(() => lstat(join(root, path)).catch(() => null))
      if (from === null || !from.isDirectory()) continue
      const beside = dirname(path)
      const room = yield* Effect.promise(
        async () => (await placeOf(own, path)) === 'new' && (beside === '.' || (await placeOf(own, beside)) === 'there'),
      )
      if (!room) continue
      // The lockfile is the probe: it is beside them, on the same disk. One the disk can't clone, none of the rest can be.
      if (!(yield* cloneTree(join(root, path), join(own, path), lockfile))) break
      said.push(`Cloned ${path} from the checkout, whose ${installed.lockfile} is the same`)
      cloned.push(path)
    }
    return done
  })
