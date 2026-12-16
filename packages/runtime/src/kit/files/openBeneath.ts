import { constants } from 'node:fs'
import { lstat, open, realpath, type FileHandle } from 'node:fs/promises'
import { join, resolve } from 'node:path'

interface Identity {
  readonly dev: number
  readonly ino: number
}

/** A folder files are opened beneath: where it really is, and which folder it was when that was asked. */
export interface Anchor extends Identity {
  readonly path: string
}

/**
 * The folder at a path, for files to be opened beneath: its identity is taken before its links are followed, so one put in
 * its place from then on is told from it. Null where there is none, or where a link stands in its own place.
 */
export const anchorOf = async (folder: string): Promise<Anchor | null> => {
  const place = resolve(folder)
  const found = await lstat(place).catch(() => null)
  if (found === null || !found.isDirectory()) return null
  return { path: await realpath(place), dev: found.dev, ino: found.ino }
}

const same = (one: Identity, other: Identity | undefined) => one.dev === other?.dev && one.ino === other.ino

/** The folders on the way to a file beneath the anchor, and the file, each by its identity: none where the anchor is another folder by now, or one on the way is a link, or missing. */
const walk = async (anchor: Anchor, pieces: ReadonlyArray<string>) => {
  const root = await lstat(anchor.path)
  if (!root.isDirectory() || !same(root, anchor)) return null
  const seen: Array<Identity> = []
  let at = anchor.path
  for (const [index, piece] of pieces.entries()) {
    at = join(at, piece)
    const found = await lstat(at)
    const last = index === pieces.length - 1
    if (found.isSymbolicLink() || (last ? !found.isFile() : !found.isDirectory())) return null
    seen.push({ dev: found.dev, ino: found.ino })
  }
  return seen
}

/**
 * Opens a file beneath a folder that others change as it is read, through no link on the way: its path is walked before and
 * after it is opened, from the anchor, and must be the same file both times, the one that was opened, so a rename or a link
 * put in its way meanwhile, or in the folder's own place, opens nothing. Null where there is no such file; the caller
 * closes it.
 */
export const openBeneath = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  const before = await walk(anchor, pieces)
  if (before === null) return null
  // Never waited on, as a pipe would be.
  const file = await open(join(anchor.path, ...pieces), constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
  try {
    const opened = await file.stat()
    const after = await walk(anchor, pieces)
    if (opened.isFile() && after !== null && before.every((one, at) => same(one, after[at])) && same(opened, after.at(-1))) return file
  } catch {
    // Gone from its place as it was opened: not the file that was asked for.
  }
  await file.close()
  return null
}
