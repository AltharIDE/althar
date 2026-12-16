import { constants } from 'node:fs'
import { lstat, open, realpath, stat, type FileHandle } from 'node:fs/promises'
import { join, resolve } from 'node:path'

interface Identity {
  readonly dev: bigint
  readonly ino: bigint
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
  const found = await lstat(place, { bigint: true }).catch(() => null)
  if (found === null || !found.isDirectory()) return null
  return { path: await realpath(place), dev: found.dev, ino: found.ino }
}

const same = (one: Identity, other: Identity | undefined) => one.dev === other?.dev && one.ino === other.ino

const FOLDER = constants.O_RDONLY | constants.O_DIRECTORY | constants.O_NOFOLLOW
/** Never waited on, as a pipe would be. */
const FILE = constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK

/**
 * Where the system finds what is in a folder held open, by the folder itself and never by a path to it, as `openat` does,
 * which Node has no call for: Linux by the open folder, macOS by which folder it is, which no other is while it is held.
 */
const inside = async (folder: FileHandle): Promise<string | null> => {
  if (process.platform === 'linux') return `/proc/self/fd/${folder.fd}`
  if (process.platform !== 'darwin') return null
  const { dev, ino } = await folder.stat({ bigint: true })
  return `/.vol/${dev}/${ino}`
}

/**
 * Opens a file from the anchor held open, each folder on the way from the one before it, through no link: what any of
 * them is swapped for meanwhile is never gone through. Undefined where the system, or the volume, has no such way.
 */
const openHeld = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null | undefined> => {
  const held = [await open(anchor.path, FOLDER)]
  try {
    const root = await held[0]?.stat({ bigint: true })
    if (!same(anchor, root)) return null
    for (const [index, piece] of pieces.entries()) {
      const folder = held.at(-1)
      const within = folder === undefined ? null : await inside(folder)
      if (within === null) return undefined
      if (index === 0) {
        const found = await stat(within, { bigint: true }).catch(() => undefined)
        if (!same(anchor, found)) return undefined
      }
      const last = index === pieces.length - 1
      const next = await open(`${within}/${piece}`, last ? FILE : FOLDER)
      if (!last) held.push(next)
      else if ((await next.stat()).isFile()) return next
      else await next.close()
    }
    return null
  } finally {
    await Promise.all(held.map((folder) => folder.close()))
  }
}

/** The folders on the way to a file beneath the anchor, and the file, each by its identity: none where the anchor is another folder by now, or one on the way is a link, or missing. */
const walk = async (anchor: Anchor, pieces: ReadonlyArray<string>) => {
  const root = await lstat(anchor.path, { bigint: true })
  if (!root.isDirectory() || !same(root, anchor)) return null
  const seen: Array<Identity> = []
  let at = anchor.path
  for (const [index, piece] of pieces.entries()) {
    at = join(at, piece)
    const found = await lstat(at, { bigint: true })
    const last = index === pieces.length - 1
    if (found.isSymbolicLink() || (last ? !found.isFile() : !found.isDirectory())) return null
    seen.push({ dev: found.dev, ino: found.ino })
  }
  return seen
}

/**
 * Opens a file by its path, where nothing opens it from the folder held: the path is walked before and after, from the
 * anchor, and must be the same file both times, the one that was opened. One swap meanwhile opens nothing; several, each
 * timed between two looks of a walk, could still pass.
 */
const openWalked = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  const before = await walk(anchor, pieces)
  if (before === null) return null
  const file = await open(join(anchor.path, ...pieces), FILE)
  try {
    const opened = await file.stat({ bigint: true })
    const after = await walk(anchor, pieces)
    if (opened.isFile() && after !== null && before.every((one, at) => same(one, after[at])) && same(opened, after.at(-1))) return file
  } catch {
    // Gone from its place as it was opened: not the file that was asked for.
  }
  await file.close()
  return null
}

const NAME = /^(?!\.{1,2}$)[^/\0]+$/

/**
 * Opens a file beneath a folder that others change as it is read, through no link on the way. On Linux and macOS it is
 * opened from the folder itself, held open, so nothing swapped on the way, however often, leads outside it. Windows has
 * no such way in Node, nor may a volume that isn't found by identity: there its path is checked round the opening
 * (`openWalked`). Null where there is no such file; the caller closes it.
 */
export const openBeneath = async (anchor: Anchor, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  if (pieces.length === 0 || !pieces.every((piece) => NAME.test(piece))) return null
  const file = process.platform === 'win32' ? undefined : await openHeld(anchor, pieces)
  return file === undefined ? await openWalked(anchor, pieces) : file
}
