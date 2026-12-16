import { constants } from 'node:fs'
import { lstat, open, realpath, type FileHandle } from 'node:fs/promises'
import { join, resolve } from 'node:path'

import { type FileIdentity, keeper, keeperFinds } from '@althar/provider-adapters'
import { Effect } from 'effect'

/** A folder files are opened beneath: where it really is, and which folder it was when that was asked. */
export interface Anchor extends FileIdentity {
  readonly path: string
}

/**
 * The folder at a path, for files to be opened beneath: its identity is taken before its links are followed, so one put in
 * its place from then on is told from it. Null where there is none, or where a link stands in its own place.
 */
export const anchorOf = async (folder: string): Promise<Anchor | null> => {
  const place = resolve(folder)
  const found = await lstat(place, { bigint: true }).catch(() => null)
  if (found === null || !found.isDirectory()) return null
  return { path: await realpath(place), dev: found.dev, ino: found.ino }
}

const same = (one: FileIdentity, other: FileIdentity | undefined) => one.dev === other?.dev && one.ino === other.ino

const FOLDER = constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW
/** Never waited on, as a pipe would be. */
const FILE = constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK

/**
 * Where the system finds what is in a folder held open, by the folder itself and never by a path to it, as `openat` does,
 * which Node has no call for: Linux by the open folder, macOS by which folder it is, which no other is while it is held.
 */
const inside = async (folder: FileHandle): Promise<string> => {
  if (process.platform === 'linux') return `/proc/self/fd/${folder.fd}`
  const { dev, ino } = await folder.stat({ bigint: true })
  return `/.vol/${dev}/${ino}`
}

/**
 * Opens a file from the anchor held open, each folder on the way from the one before it, through no link: what any of
 * them is swapped for meanwhile is never gone through.
 */
const openHeld = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  let folder = await open(anchor.path, FOLDER)
  try {
    if (!same(anchor, await folder.stat({ bigint: true }))) return null
    for (const piece of pieces.slice(0, -1)) {
      const next = await open(`${await inside(folder)}/${piece}`, FOLDER)
      await folder.close()
      folder = next
    }
    const file = await open(`${await inside(folder)}/${pieces.at(-1)}`, FILE)
    if ((await file.stat()).isFile()) return file
    await file.close()
    return null
  } finally {
    await folder.close()
  }
}

/**
 * Opens a file by its path on Windows, where Node opens nothing from a folder held open, and gives it only where the
 * keeper, walking from the folder held, finds that same file there (`keeperFinds`): what the path led to meanwhile, if
 * another, is closed unread.
 */
const openFound = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  const file = await open(join(anchor.path, ...pieces), FILE)
  const found = await file
    .stat({ bigint: true })
    .then(
      async (opened) =>
        opened.isFile() && (await Effect.runPromise(Effect.flatMap(keeper(), (path) => keeperFinds(path, anchor, pieces, opened)))),
    )
    .catch(() => false)
  if (found) return file
  await file.close()
  return null
}

/** One name of a file or a folder, never a way to another: on Windows, a backslash is one too, and a colon names a stream. */
const isName = (piece: string) =>
  piece !== '' && piece !== '.' && piece !== '..' && !(process.platform === 'win32' ? /[\\/:\0]/ : /[/\0]/).test(piece)

/**
 * Opens a file beneath a folder that others change as it is read, through no link on the way: from the folder itself,
 * held open, so nothing swapped on the way, however often, leads outside it. Null where there is no such file, and where
 * it can't be told to be beneath: on a volume macOS finds no file on by its identity (exFAT, FAT), or on a Windows with
 * nothing to build the keeper with. The caller closes it.
 */
export const openBeneath = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  if (pieces.length === 0 || !pieces.every(isName)) return null
  return await (process.platform === 'win32' ? openFound(anchor, pieces) : openHeld(anchor, pieces))
}
