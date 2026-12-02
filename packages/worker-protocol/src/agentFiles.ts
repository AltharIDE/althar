import { createHash, randomBytes } from 'node:crypto'
import { create } from '@bufbuild/protobuf'
import {
  AgentFileChunkSchema,
  AgentFileListSchema,
  AgentFilePutSchema,
  AgentFileRequestSchema,
  type AgentHomeFrame,
  type AgentWorkerFrame,
} from './gen/althar/worker/v1/control_pb.ts'
import { deferred, type Deferred } from './deferred.ts'

/** The largest file a worker sends of its folder, or the home reads of its copy in its place. */
export const MAX_WORKER_FILE_BYTES = 16 * 1024 * 1024
const MAX_FILE = MAX_WORKER_FILE_BYTES
const MAX_CHUNK = 2048
const FILE_TIMEOUT = 60_000

export interface WorkerFile {
  readonly bytes: Uint8Array
  readonly sha256: string
}

export const validWorkerFilePath = (path: string) =>
  Buffer.byteLength(path) <= 512 &&
  !/[\\\p{Cc}]/u.test(path) &&
  path.split('/').every((piece) => piece !== '' && piece !== '..' && piece !== '.' && piece.toLowerCase() !== '.git')

interface PendingFile {
  readonly id: string
  readonly done: Deferred<WorkerFile>
  readonly timer: ReturnType<typeof setTimeout>
  transfer?: { hash: Uint8Array; bytes: Buffer; offset: number }
}

export type FilePayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'fileResult' | 'fileChunk' }>
export type FilePutPayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'filePutResult' }>
export type FileListingPayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'fileListing' }>

/** A file beneath a folder of a worker's checkout, by its path from that folder, as a listing says it. */
export interface WorkerListedFile {
  readonly path: string
  readonly size: number
}

/** The most files a worker lists of a folder: more, and it says it can't. */
export const MAX_WORKER_LISTED_FILES = 512

/** Where a worker takes a file the home puts in a run's checkout: beneath its .althar folder, and nowhere else. */
export const validWorkerPutPath = (path: string) => path.startsWith('.althar/') && validWorkerFilePath(path)

export const makeWorkerFiles = (
  runId: string,
  owns: () => boolean,
  send: (payload: AgentHomeFrame['payload']) => void,
  invalid: (message: string) => void,
) => {
  let active: PendingFile | undefined
  const clear = () => {
    const file = active
    active = undefined
    if (file !== undefined) clearTimeout(file.timer)
    return file
  }
  const finish = (file: PendingFile) => {
    const transfer = file.transfer
    if (transfer === undefined || transfer.offset !== transfer.bytes.length) return
    const actual = createHash('sha256').update(transfer.bytes).digest()
    if (!actual.equals(transfer.hash)) return invalid('The worker returned the wrong file checksum.')
    clear()
    file.done.resolve({ bytes: transfer.bytes, sha256: actual.toString('hex') })
  }
  /** The file the home is putting in the checkout now, one at a time, until the worker says it was written. */
  let putting: { readonly id: string; readonly done: Deferred<void>; readonly timer: ReturnType<typeof setTimeout> } | undefined
  const putDone = () => {
    const put = putting
    putting = undefined
    if (put !== undefined) clearTimeout(put.timer)
    return put
  }
  /** The folder being listed now, one at a time, until the worker says what it holds. */
  let listing:
    | { readonly id: string; readonly done: Deferred<ReadonlyArray<WorkerListedFile>>; readonly timer: ReturnType<typeof setTimeout> }
    | undefined
  const listDone = () => {
    const list = listing
    listing = undefined
    if (list !== undefined) clearTimeout(list.timer)
    return list
  }
  return {
    /** The regular files beneath a folder of the checkout, by their paths from it, as the worker lists them. */
    list(workspaceId: string, relativePath: string): Promise<ReadonlyArray<WorkerListedFile>> {
      if (!owns() || listing !== undefined || !validWorkerFilePath(relativePath))
        return Promise.reject(new Error('The worker can’t list this folder now.'))
      const fileId = 'wfl_' + randomBytes(16).toString('hex')
      const done = deferred<ReadonlyArray<WorkerListedFile>>()
      void done.promise.catch(() => undefined)
      listing = {
        id: fileId,
        done,
        timer: setTimeout(() => invalid('The worker did not list the folder.'), FILE_TIMEOUT).unref(),
      }
      send({ case: 'fileList', value: create(AgentFileListSchema, { file: { runId, fileId }, workspaceId, relativePath }) })
      return done.promise
    },
    listed(frame: FileListingPayload) {
      const list = listing
      if (list === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== list.id)
        return invalid('The worker listed a folder the home didn’t ask for.')
      const { unavailable, files } = frame.value
      if (
        (unavailable && files.length > 0) ||
        files.length > MAX_WORKER_LISTED_FILES ||
        new Set(files.map((one) => one.path)).size !== files.length ||
        files.some((one) => !validWorkerFilePath(one.path))
      )
        return invalid('The worker sent an invalid folder listing.')
      listDone()
      if (unavailable)
        list.done.reject(new Error(`The folder isn’t there on the worker, or holds more than ${MAX_WORKER_LISTED_FILES} files.`))
      else list.done.resolve(files.map(({ path, size }) => ({ path, size })))
    },
    /** Puts a file beneath the checkout's .althar folder, replacing one there: settles once the worker says it was written. */
    async write(workspaceId: string, relativePath: string, bytes: Uint8Array) {
      if (!owns() || putting !== undefined || !validWorkerPutPath(relativePath) || bytes.byteLength > MAX_FILE)
        throw new Error('The worker can’t take this file now.')
      const fileId = 'wfl_' + randomBytes(16).toString('hex')
      const done = deferred<void>()
      void done.promise.catch(() => undefined)
      putting = {
        id: fileId,
        done,
        timer: setTimeout(() => invalid('The worker did not say whether it wrote the file.'), FILE_TIMEOUT).unref(),
      }
      const file = { runId, fileId }
      const sha256 = createHash('sha256').update(bytes).digest()
      send({ case: 'filePut', value: create(AgentFilePutSchema, { file, workspaceId, relativePath, size: bytes.byteLength, sha256 }) })
      for (let offset = 0; offset < bytes.byteLength; offset += MAX_CHUNK)
        send({ case: 'filePutChunk', value: create(AgentFileChunkSchema, { file, data: bytes.subarray(offset, offset + MAX_CHUNK) }) })
      return done.promise
    },
    written(frame: FilePutPayload) {
      const put = putting
      if (put === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== put.id)
        return invalid('The worker answered a file the home didn’t put.')
      putDone()
      if (frame.value.unavailable) put.done.reject(new Error('The worker couldn’t write the file in its checkout.'))
      else put.done.resolve()
    },
    read(workspaceId: string, relativePath: string) {
      if (!owns() || active !== undefined || !validWorkerFilePath(relativePath))
        return Promise.reject(new Error('This worker file is unavailable.'))
      const fileId = 'wfl_' + randomBytes(16).toString('hex')
      const done = deferred<WorkerFile>()
      void done.promise.catch(() => undefined)
      active = { id: fileId, done, timer: setTimeout(() => invalid('The worker did not return the requested file.'), FILE_TIMEOUT).unref() }
      send({ case: 'fileRequest', value: create(AgentFileRequestSchema, { file: { runId, fileId }, workspaceId, relativePath }) })
      return done.promise
    },
    receive(frame: FilePayload) {
      const pending = active
      if (pending === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== pending.id)
        return invalid('The worker sent a file for a different request.')
      if (frame.case === 'fileResult') {
        const { unavailable, size, sha256 } = frame.value
        if (pending.transfer !== undefined || size > MAX_FILE || (unavailable ? size !== 0 || sha256.length !== 0 : sha256.length !== 32))
          return invalid('The worker sent an invalid file header.')
        if (unavailable) {
          clear()
          pending.done.reject(new Error('The file is unavailable in this worker checkout.'))
          return
        }
        pending.transfer = { hash: sha256, bytes: Buffer.alloc(size), offset: 0 }
        finish(pending)
      } else {
        const transfer = pending.transfer
        const bytes = frame.value.data
        if (
          transfer === undefined ||
          bytes.length === 0 ||
          bytes.length > MAX_CHUNK ||
          transfer.offset + bytes.length > transfer.bytes.length
        )
          return invalid('The worker sent an invalid file chunk.')
        transfer.bytes.set(bytes, transfer.offset)
        transfer.offset += bytes.length
        finish(pending)
      }
    },
    close: (cause: Error) => {
      clear()?.done.reject(cause)
      putDone()?.done.reject(cause)
      listDone()?.done.reject(cause)
    },
  }
}
