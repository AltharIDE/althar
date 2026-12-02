import { existsSync } from 'node:fs'
import { statfs } from 'node:fs/promises'
import { dirname } from 'node:path'

import { Effect, Option } from 'effect'

import { NoRoom } from '../../kit/errors/errors'
import { git } from '../../kit/git/git'
import { RuntimeConfig } from '../../store/instance/config'

/*
 * Room for a task's folder, asked before git makes it or puts it back
 * (ADR-056): a disk with less free than the folder's files and what its
 * setup, builds and agent need beside them refuses it with what is free and
 * about what it needs (`NoRoom`), so the person reads that, never git's "No
 * space left on device" from halfway through a checkout. Where the disk can't
 * be read, git says what it says.
 */

/** What a task's folder needs free beside its files: its setup's installs and builds, and room for its agent to work. */
export const KEPT_FREE = 1024 ** 3

/** Free space this large is room for any folder, without measuring the commit's files. */
const PLENTY = 16 * 1024 ** 3

/** The disk a folder is on, in bytes: its size and what is free; null where it can't be read. */
export const diskOf = (path: string) =>
  Effect.promise(() =>
    statfs(path).then(
      (stats) => ({
        total: stats.blocks * stats.bsize,
        free: stats.bavail * stats.bsize,
        used: (stats.blocks - stats.bfree) * stats.bsize,
      }),
      () => null,
    ),
  )

/** A folder not made yet, as the nearest folder above it that is there: the disk it would be made on. */
const nearest = (path: string) => {
  let at = path
  while (!existsSync(at) && dirname(at) !== at) at = dirname(at)
  return at
}

/** What a commit's files take, in bytes, as a checkout writes them; 0 where git can't say. */
export const filesOf = (repository: string, commit: string) =>
  git(repository, 'ls-tree', '-r', '-l', '--full-tree', commit).pipe(
    Effect.map((listed) =>
      listed.split('\n').reduce((sum, line) => {
        // `<mode> blob <object> <size>\t<path>`: a submodule's commit has `-` for its size, and takes nothing here.
        const size = Number(line.split('\t')[0]?.trim().split(/\s+/)[3])
        return Number.isFinite(size) ? sum + size : sum
      }, 0),
    ),
    Effect.orElseSucceed(() => 0),
  )

/** What is free on the disk a path is on, in bytes; null where it can't be read. */
const freeOf = (path: string) => Effect.map(diskOf(path), (disk) => (disk === null ? null : disk.free))

/**
 * Fails with `NoRoom` where the disk `folder` goes on hasn't the room for `commit`'s files from `repository` and
 * `KEPT_FREE` beside them. Read as a test says where it gives a disk (`RuntimeConfig.room`).
 */
export const roomFor = (folder: string, repository: string, commit: string) =>
  Effect.gen(function* () {
    const config = Option.getOrUndefined(yield* Effect.serviceOption(RuntimeConfig))
    const free = yield* (config?.room ?? freeOf)(nearest(folder))
    if (free === null || free >= PLENTY) return
    const needed = (yield* filesOf(repository, commit)) + KEPT_FREE
    if (free < needed) return yield* new NoRoom({ path: folder, free, needed })
  })
