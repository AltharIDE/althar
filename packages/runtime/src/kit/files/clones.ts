import { constants } from 'node:fs'
import { copyFile, cp, mkdir } from 'node:fs/promises'
import { join } from 'node:path'

import { cleanUp, removeFully } from '@althar/provider-adapters'
import { Duration, Effect, Option } from 'effect'

import { startApart } from '../machine/spawner'

/*
 * Copies that are clones where the disk can make one (DEV-349): APFS on a Mac,
 * Btrfs or XFS on Linux. A clone shares the blocks of what it copies until one
 * side changes them, so it takes no room and is made in moments, however big.
 * Where the disk can't make one, a file is copied byte by byte, or, where only a
 * clone is worth making, nothing is.
 *
 * Node can't ask Windows for a clone (libuv's copy there refuses a forced one),
 * so nothing is cloned or said to be there: a file is copied as Windows copies it.
 */

/** How a copy was made: as a clone, or byte by byte. */
export type Made = 'cloned' | 'copied'

/** A file or folder copied whole, never over or into what is there. */
const WHOLE = { recursive: true, force: false, errorOnExist: true } as const

/** Node's own copy of a file or folder: whether it went through. Interrupted, it stops between two files, and is over first. */
const copying = (from: string, to: string, options: { readonly mode: number; readonly verbatimSymlinks?: boolean }) =>
  Effect.suspend(() => {
    let stopped = false
    const filter = () => {
      if (stopped) throw new Error('Stopped')
      return true
    }
    const made = cp(from, to, { ...WHOLE, ...options, filter }).then(
      () => true,
      () => false,
    )
    return Effect.promise(() => made).pipe(
      Effect.onInterrupt(() => {
        stopped = true
        return Effect.promise(() => made)
      }),
    )
  })

/**
 * Copies a file or folder to where nothing is yet, as a clone where the disk
 * can make one. It is cloned first, which fails at its first file where the
 * disk can't, and what that made is taken away before it is copied, as a clone
 * of each file where one can be made after all. Null where it can't be copied.
 */
export const cloneOrCopy = (from: string, to: string): Effect.Effect<Made | null> =>
  Effect.gen(function* () {
    if (yield* copying(from, to, { mode: constants.COPYFILE_FICLONE_FORCE })) return 'cloned'
    const cleared = yield* removeFully(to).pipe(
      Effect.as(true),
      Effect.orElseSucceed(() => false),
    )
    if (!cleared) return null
    return (yield* copying(from, to, { mode: constants.COPYFILE_FICLONE })) ? ('copied' as const) : null
  }).pipe(
    // Stopped part way, it leaves no half a folder for the next setup to take as there already.
    Effect.onInterrupt(() => cleanUp(to, 'a copy Althar stopped')),
  )

/** How long a folder's clone may take before it is stopped, and nothing is cloned. */
const CLONING = Duration.minutes(2)
/** How long a clone stopped is waited for before what it made is taken away. */
const STOPPING = Duration.seconds(5)
/** Where the probe goes, inside the folder the clone makes, and out again at once. */
const PROBE = '.althar-clone'

/** The system's own command that clones a folder, symbolic links as they are, or fails: undefined where Althar knows none. */
const clonerOn = (platform: NodeJS.Platform, from: string, to: string) =>
  platform === 'darwin'
    ? // The Mac's own cp, by its path: GNU's, which Homebrew can put first on the PATH, has no -c.
      { command: '/bin/cp', args: ['-c', '-R', '-P', '-p', '--', from, to] }
    : platform === 'linux'
      ? { command: 'cp', args: ['-R', '-P', '--reflink=always', '--preserve=mode,timestamps', '--', from, to] }
      : undefined

/** How the system's own command went: it cloned the folder, it failed, or it took too long and was stopped. */
const bySystem = (cloner: { readonly command: string; readonly args: ReadonlyArray<string> }) =>
  Effect.gen(function* () {
    const started = startApart({ ...cloner, env: process.env, detached: false, max: 64 * 1024 })
    // Stopped, it is waited for a moment, so it makes nothing more once what it made is taken away.
    const stop = Effect.suspend(() => {
      started.stop()
      return Effect.promise(() => started.result).pipe(Effect.timeoutOption(STOPPING), Effect.asVoid)
    })
    const ended = yield* Effect.promise(() => started.result).pipe(
      Effect.timeoutOption(CLONING),
      Effect.onInterrupt(() => stop),
    )
    if (Option.isSome(ended)) return ended.value.code === 0 && ended.value.error === null ? 'cloned' : 'failed'
    yield* stop
    return 'slow'
  })

/**
 * Clones a folder to where nothing is yet, only where the disk can: never
 * byte by byte, which for a folder of installed packages takes the room and
 * the time a clone saves. Whether it can is tried first with `probe`, a file on
 * the same disk as the folder, cloned into the new one and taken out again;
 * where it can't, that fails at once. Then the system's own copy clones it,
 * many times faster than Node's file by file (`cp -c` on a Mac,
 * `cp --reflink=always` on Linux), on the runner's thread; where there is
 * none, or it fails, Node's clones it, file by file. Its symbolic links are
 * copied as they are, so one that points inside it still does. Where it fails
 * or takes too long, what it made is taken away, and it says so.
 */
export const cloneTree = (from: string, to: string, probe: string, platform = process.platform): Effect.Effect<boolean> =>
  Effect.gen(function* () {
    const made = yield* Effect.promise(() =>
      mkdir(to).then(
        () => true,
        () => false,
      ),
    )
    if (!made) return false
    const cloned = yield* Effect.gen(function* () {
      const clones = yield* Effect.promise(() =>
        copyFile(probe, join(to, PROBE), constants.COPYFILE_FICLONE_FORCE | constants.COPYFILE_EXCL).then(
          () => true,
          () => false,
        ),
      )
      if (!clones) return false
      // Made afresh by the clone, so the folder is the copy of `from` rather than holding one.
      yield* removeFully(to)
      const cloner = clonerOn(platform, from, to)
      const system = cloner === undefined ? 'failed' : yield* bySystem(cloner)
      if (system !== 'failed') return system === 'cloned'
      yield* removeFully(to)
      return yield* copying(from, to, { verbatimSymlinks: true, mode: constants.COPYFILE_FICLONE_FORCE })
    }).pipe(
      Effect.orElseSucceed(() => false),
      // Stopped part way, as Althar quits, it leaves no half a folder of packages for an install to take as installed.
      Effect.onInterrupt(() => cleanUp(to, 'a clone of installed packages Althar stopped')),
    )
    if (!cloned) yield* cleanUp(to, 'a clone of installed packages that didn’t go through')
    return cloned
  })
