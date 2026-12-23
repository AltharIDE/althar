import { createHash, randomUUID } from 'node:crypto'
import { lstat, mkdir, readdir, rename, writeFile } from 'node:fs/promises'
import { dirname, join } from 'node:path'

import { CANVASES_FOLDER } from '@althar/contracts'
import { cleanUp, removeFully } from '@althar/provider-adapters'
import { Effect } from 'effect'
import {
  MAX_WORKER_FILE_BYTES,
  MAX_WORKER_LISTED_FILES,
  readBytes,
  validWorkerFilePath,
  type WorkerBytes,
} from '@althar/worker-protocol/agent-runs'

import { homeCopyFile } from '../../kit/files/homeCopyFile'

/*
 * A task's canvases where no repository's checkout carries them: above a repository set's repositories, in the folder
 * its lead works in. On a worker that folder is the worker's own, so they travel by themselves, file by file: the workspace's
 * go there as the task's folder opens, and the worker's come back with each checkpoint, the workspace's made what the
 * worker's are (`mirrorCanvases`). A canvas's version a lead gets goes to both (coordinator/canvases/canvases.ts).
 */

const missing = (error: unknown) => (error as NodeJS.ErrnoException | undefined)?.code === 'ENOENT'

/** Whether each folder on the way to `path` beneath `root` is a folder, none a link: false where one isn't. */
const plainWay = async (root: string, path: string) => {
  let at = root
  for (const piece of path.split('/').slice(0, -1)) {
    at = join(at, piece)
    try {
      const found = await lstat(at)
      if (!found.isDirectory() || found.isSymbolicLink()) return false
    } catch (error) {
      if (missing(error)) return true
      throw error
    }
  }
  return true
}

/**
 * The canvases' files beneath a folder on the workspace, each by its path from that folder (`.althar/canvases/…`), never
 * through a link: none where it has none, or more than a worker lists.
 */
export const homeCanvasFiles = async (folder: string): Promise<ReadonlyArray<string> | undefined> => {
  const found: string[] = []
  const walk = async (path: string): Promise<boolean> => {
    let entries
    try {
      entries = await readdir(join(folder, path), { withFileTypes: true })
    } catch (error) {
      if (missing(error)) return true
      throw error
    }
    for (const entry of entries.sort((a, b) => a.name.localeCompare(b.name))) {
      const inner = `${path}/${entry.name}`
      if (!validWorkerFilePath(inner)) continue
      if (entry.isDirectory()) {
        if (!(await walk(inner))) return false
      } else if (entry.isFile()) {
        if (found.length === MAX_WORKER_LISTED_FILES) return false
        found.push(inner)
      }
    }
    return true
  }
  return (await walk(CANVASES_FOLDER)) ? found : undefined
}

/** The bytes of each of the workspace's canvas files beneath `folder`, to put on its worker: none that can't be read safely. */
export const readHomeCanvases = async (folder: string) => {
  const paths = await homeCanvasFiles(folder)
  const files: Array<{ readonly path: string; readonly bytes: Uint8Array }> = []
  for (const path of paths ?? []) {
    const file = await homeCopyFile(folder, path)
    if (file !== null) files.push({ path, bytes: file.bytes })
  }
  return files
}

const checkCanvas = (path: string, bytes: Uint8Array) => {
  if (!path.startsWith(`${CANVASES_FOLDER}/`) || !validWorkerFilePath(path) || bytes.byteLength > MAX_WORKER_FILE_BYTES)
    throw new Error(`The worker sent a canvas file the workspace won’t keep: ${path}.`)
}

/** Writes a canvas file in whole or not at all: beside it first, then in its place. */
const writeCanvas = async (folder: string, path: string, bytes: Uint8Array) => {
  const target = join(folder, path)
  await mkdir(dirname(target), { recursive: true })
  const aside = `${target}.${randomUUID()}.part`
  await writeFile(aside, bytes, { flag: 'wx' })
  await rename(aside, target).catch(async (error: unknown) => {
    await Effect.runPromise(cleanUp(aside, 'a canvas file written aside'))
    throw error
  })
}

/** Each canvas file by its digest, by its path beneath the folder above its repositories (`.althar/canvases/…`). */
export type CanvasDigests = Readonly<Record<string, string>>

const digestOf = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex')

/**
 * The workspace's canvases beneath `folder`, each by its digest, as the workspace and its worker agree on them now (as the task's
 * folder opens there, and as a checkpoint mirrors them): what tells later which of the two changed one since.
 */
export const homeCanvasDigests = async (folder: string): Promise<CanvasDigests | undefined> => {
  const paths = await homeCanvasFiles(folder).catch(() => undefined)
  if (paths === undefined) return undefined
  const digests: Record<string, string> = {}
  for (const path of paths) {
    const file = await homeCopyFile(folder, path)
    if (file !== null) digests[path] = file.sha256
  }
  return digests
}

/** Where a canvas file the workspace keeps goes beside it, the worker's copy of it: `index.html` → `index.worker.html`. */
export const besideCanvas = (path: string) => {
  const name = path.lastIndexOf('/') + 1
  const dot = path.lastIndexOf('.')
  return dot > name ? `${path.slice(0, dot)}.worker${path.slice(dot)}` : `${path}.worker`
}

/**
 * Brings back the canvases a worker kept through a while away, as it comes back without its run: its copy is from before
 * then, and the workspace's may have moved on since (its lead went on elsewhere, the person drew one), so this adds and
 * updates, and never removes. A canvas the worker didn't change since the two last agreed (`agreed`) stays as the workspace
 * has it; one only the worker changed, or the workspace doesn't have, is taken; one both changed, or any that differs where
 * there's no record of where they agreed, keeps the workspace's, the worker's beside it (`besideCanvas`). The paths of those
 * it put beside. One file is read at a time, from where it was received.
 */
export const bringCanvases = async (folder: string, files: ReadonlyMap<string, WorkerBytes>, agreed: CanvasDigests | undefined) => {
  const beside: string[] = []
  for (const [path, received] of files) {
    const bytes = readBytes(received)
    checkCanvas(path, bytes)
    if (!(await plainWay(folder, path))) throw new Error(`A link stands where a canvas’s folder goes: ${dirname(path)}.`)
    const there = await homeCopyFile(folder, path)
    const theirs = digestOf(bytes)
    if (there?.sha256 === theirs) continue
    const was = agreed?.[path]
    // The worker didn't change it: what the workspace did since stands.
    if (was !== undefined && was === theirs) continue
    // Only the worker changed it, or the workspace has none: taken.
    if (there === null || (agreed !== undefined && there.sha256 === was)) {
      await writeCanvas(folder, path, bytes)
      continue
    }
    const kept = besideCanvas(path)
    if (!validWorkerFilePath(kept)) throw new Error(`The worker’s copy of a canvas has no room beside the workspace’s: ${path}.`)
    await writeCanvas(folder, kept, bytes)
    beside.push(kept)
  }
  return beside
}

/**
 * Makes the workspace's canvases beneath `folder` what the worker's are: each file written where it differs or isn't there,
 * each the worker no longer has removed; nothing outside `.althar/canvases`, and never through a link.
 */
export const mirrorCanvases = async (folder: string, files: ReadonlyMap<string, Uint8Array>, whole = true) => {
  for (const [path, bytes] of files) {
    checkCanvas(path, bytes)
    if (!(await plainWay(folder, path))) throw new Error(`A link stands where a canvas’s folder goes: ${dirname(path)}.`)
    const there = await homeCopyFile(folder, path)
    if (there !== null && Buffer.from(there.bytes).equals(Buffer.from(bytes))) continue
    await writeCanvas(folder, path, bytes)
  }
  // Only where every file it listed came: one that didn't keeps the workspace's bytes, not removed as if gone there.
  if (!whole) return
  for (const path of (await homeCanvasFiles(folder)) ?? []) {
    if (files.has(path) || !(await plainWay(folder, path))) continue
    await Effect.runPromise(removeFully(join(folder, path)))
  }
}
