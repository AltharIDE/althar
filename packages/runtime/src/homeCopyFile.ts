import { createHash } from 'node:crypto'
import { lstat, readFile, realpath } from 'node:fs/promises'
import { join, relative, sep } from 'node:path'

import { MAX_WORKER_FILE_BYTES, validWorkerFilePath } from '@althar/worker-protocol/agent-runs'

/**
 * A file of a worker task's, read from the home's copy of its folder, as the worker would send it from its own: where
 * nothing of the task is open on the worker, the home's copy is all of its work. The same paths a worker reads, and no
 * further than the folder, links included. Null where there is no such file to read.
 */
export const homeCopyFile = async (
  worktree: string,
  path: string,
): Promise<{ readonly bytes: Uint8Array; readonly sha256: string } | null> => {
  if (!validWorkerFilePath(path)) return null
  try {
    const root = await realpath(worktree)
    const real = await realpath(join(root, ...path.split('/')))
    const within = relative(root, real)
    if (within === '' || within === '..' || within.startsWith(`..${sep}`)) return null
    const found = await lstat(real)
    if (!found.isFile() || found.size > MAX_WORKER_FILE_BYTES) return null
    const bytes = await readFile(real)
    return { bytes, sha256: createHash('sha256').update(bytes).digest('hex') }
  } catch {
    return null
  }
}
