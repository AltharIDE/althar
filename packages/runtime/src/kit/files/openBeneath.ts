import { constants } from 'node:fs'
import { lstat, open, type FileHandle } from 'node:fs/promises'
import { join } from 'node:path'

interface Identity {
  readonly dev: number
  readonly ino: number
}

/** The folders on the way to a file beneath `root`, and the file, each by its identity: none where one is a link, or missing. */
const walk = async (root: string, pieces: ReadonlyArray<string>) => {
  const seen: Array<Identity> = []
  let at = root
  for (const [index, piece] of pieces.entries()) {
    at = join(at, piece)
    const found = await lstat(at)
    const last = index === pieces.length - 1
    if (found.isSymbolicLink() || (last ? !found.isFile() : !found.isDirectory())) return null
    seen.push({ dev: found.dev, ino: found.ino })
  }
  return seen
}

const same = (a: ReadonlyArray<Identity>, b: ReadonlyArray<Identity>) =>
  a.length === b.length && a.every((one, at) => one.dev === b[at]?.dev && one.ino === b[at]?.ino)

/**
 * Opens a file beneath a folder that others change as it is read, through no link on the way: its path is walked before and
 * after it is opened, and must be the same file both times, the one that was opened, so a rename or a link put in its way
 * meanwhile opens nothing. `root` is the folder as it really is. Null where there is no such file; the caller closes it.
 */
export const openBeneath = async (root: string, pieces: ReadonlyArray<string>): Promise<FileHandle | null> => {
  const before = await walk(root, pieces)
  if (before === null) return null
  // Never waited on, as a pipe would be.
  const file = await open(join(root, ...pieces), constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
  try {
    const opened = await file.stat()
    const after = await walk(root, pieces)
    if (opened.isFile() && after !== null && same(before, after) && same(after.slice(-1), [opened])) return file
  } catch {
    // Gone from its place as it was opened: not the file that was asked for.
  }
  await file.close()
  return null
}
