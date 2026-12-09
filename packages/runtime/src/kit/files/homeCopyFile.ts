import { constants } from 'node:fs'
import { createHash } from 'node:crypto'
import { lstat, open, realpath } from 'node:fs/promises'
import { join } from 'node:path'

import { MAX_WORKER_FILE_BYTES, validWorkerFilePath } from '@althar/worker-protocol/agent-runs'

/** The folders on the way to a file beneath `root`, and the file, each by its identity: none where one is a link, or missing. */
const walk = async (root: string, pieces: ReadonlyArray<string>) => {
  const seen: Array<{ readonly dev: number; readonly ino: number }> = []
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

const same = (a: ReadonlyArray<{ dev: number; ino: number }>, b: ReadonlyArray<{ dev: number; ino: number }>) =>
  a.length === b.length && a.every((one, at) => one.dev === b[at]?.dev && one.ino === b[at]?.ino)

/**
 * A file of a worker task's, read from the workspace's copy of its folder, as the worker reads one from its own: the same paths,
 * beneath the folder, through no link on the way (so none reaches its .git), one regular file with no other name, read
 * no further than the limit. Its path is walked before and after it is opened, and must be the same file both times, so
 * a rename or a link put in its way meanwhile reads nothing. Null where there is no such file to read.
 */
export const homeCopyFile = async (
  worktree: string,
  path: string,
): Promise<{ readonly bytes: Uint8Array; readonly sha256: string } | null> => {
  if (!validWorkerFilePath(path)) return null
  const pieces = path.split('/')
  try {
    const root = await realpath(worktree)
    const before = await walk(root, pieces)
    if (before === null) return null
    const file = await open(join(root, ...pieces), constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK)
    try {
      const opened = await file.stat()
      if (!opened.isFile() || opened.nlink !== 1 || opened.size > MAX_WORKER_FILE_BYTES) return null
      const after = await walk(root, pieces)
      if (after === null || !same(before, after) || !same(after.slice(-1), [{ dev: opened.dev, ino: opened.ino }])) return null
      // As much as it says it holds, and one byte more to tell one that grew.
      const buffer = Buffer.alloc(opened.size + 1)
      let read = 0
      for (;;) {
        const { bytesRead } = await file.read(buffer, read, buffer.length - read, read)
        if (bytesRead === 0) break
        read += bytesRead
        if (read === buffer.length) return null
      }
      const end = await file.stat()
      if (read !== opened.size || end.size !== opened.size || end.mtimeMs !== opened.mtimeMs) return null
      const bytes = buffer.subarray(0, read)
      return { bytes, sha256: createHash('sha256').update(bytes).digest('hex') }
    } finally {
      await file.close()
    }
  } catch {
    return null
  }
}
