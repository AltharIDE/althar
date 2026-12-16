import { createHash } from 'node:crypto'

import { MAX_WORKER_FILE_BYTES, validWorkerFilePath } from '@althar/worker-protocol/agent-runs'

import { anchorOf, openBeneath } from './openBeneath'

/**
 * A file of a worker task's, read from the home's copy of its folder, as the worker reads one from its own: the same paths,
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
    const anchor = await anchorOf(worktree)
    const file = anchor === null ? null : await openBeneath(anchor, pieces)
    if (file === null) return null
    try {
      const opened = await file.stat()
      if (opened.nlink !== 1 || opened.size > MAX_WORKER_FILE_BYTES) return null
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
