import { createHash, randomBytes } from 'node:crypto'
import { create } from '@bufbuild/protobuf'
import {
  AgentFileChunkSchema,
  AgentFileListSchema,
  AgentFilePutSchema,
  AgentFileRequestSchema,
  type AgentHomeFrame,
  AgentRefsPutSchema,
  type AgentWorkerFrame,
} from '../gen/althar/worker/v1/control_pb.ts'
import { transferMsOf } from './agentCheckout.ts'
import { deferred, type Deferred } from './deferred.ts'

/** The largest file a worker sends of its folder, or the workspace reads of its copy in its place. */
export const MAX_WORKER_FILE_BYTES = 16 * 1024 * 1024
const MAX_FILE = MAX_WORKER_FILE_BYTES
/** The most of a file a worker sends as one part of it. */
export const MAX_WORKER_FILE_PART = 2 * 1024 * 1024
const MAX_CHUNK = 2048
const FILE_TIMEOUT = 60_000

export interface WorkerFile {
  readonly bytes: Uint8Array
  readonly sha256: string
}

/** A part of a file of a worker's folder, with how large the whole is, and what tells its bytes from another version's. */
export interface WorkerFilePart {
  readonly bytes: Uint8Array
  readonly total: number
  readonly version: string
}

export const validWorkerFilePath = (path: string) =>
  Buffer.byteLength(path) <= 512 &&
  !/[\\\p{Cc}]/u.test(path) &&
  path.split('/').every((piece) => piece !== '' && piece !== '..' && piece !== '.' && piece.toLowerCase() !== '.git')

interface PendingFile {
  readonly id: string
  readonly done: Deferred<(WorkerFile & WorkerFilePart) | null>
  readonly timer: ReturnType<typeof setTimeout>
  /** The most that may come: what was asked for of it. */
  readonly most: number
  readonly part: boolean
  about?: { readonly total: number; readonly version: string }
  transfer?: { hash: Uint8Array; bytes: Buffer; offset: number }
}

export type FilePayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'fileResult' | 'fileChunk' }>
export type FilePutPayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'filePutResult' }>
export type FileListingPayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'fileListing' }>
export type RefsResultPayload = Extract<NonNullable<AgentWorkerFrame['payload']>, { case: 'refsResult' }>

/** A ref the workspace brings into a run's checkout, by its full name there, at a commit. */
export interface WorkerRef {
  readonly name: string
  readonly commit: string
}

/** The bundle that carries refs to a worker: its size, its SHA-256, and its bytes as they are read. */
export interface WorkerRefsBundle {
  readonly size: number
  readonly sha256: Uint8Array
  readonly contents: (signal: AbortSignal) => AsyncIterable<Uint8Array>
}

/** The most refs one bring sets on a worker. */
export const MAX_WORKER_REFS = 16
const MAX_BUNDLE = 2 ** 32 - 1
/** Where a worker sets a ref the workspace brings: never HEAD, nor a name of Althar's own transfer. */
export const validWorkerRef = (ref: WorkerRef) =>
  /^refs\/(remotes|tags|heads|althar)\//.test(ref.name) &&
  !/^refs\/althar\/(incoming|have)\//.test(ref.name) &&
  Buffer.byteLength(ref.name) <= 255 &&
  !/[\p{Cc} ~^:?*[\\]|\.\.|@\{|\/\/|\/$|\.lock$|\/\./u.test(ref.name) &&
  /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(ref.commit)

/** A file beneath a folder of a worker's checkout, by its path from that folder, as a listing says it. */
export interface WorkerListedFile {
  readonly path: string
  readonly size: number
}

/** The most files a worker lists of a folder: more, and it says it can't. */
export const MAX_WORKER_LISTED_FILES = 512

/** Where a worker takes a file the workspace puts in a run's checkout: beneath its .althar folder, and nowhere else. */
export const validWorkerPutPath = (path: string) => path.startsWith('.althar/') && validWorkerFilePath(path)

export const makeWorkerFiles = (
  runId: string,
  owns: () => boolean,
  send: (payload: AgentHomeFrame['payload']) => void,
  invalid: (message: string) => void,
  /** Sends a frame once the stream has room for it: a bundle's many frames go this way, in order. */
  sendInTurn: (payload: AgentHomeFrame['payload']) => Promise<void> = async (payload) => send(payload),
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
    file.done.resolve({
      bytes: transfer.bytes,
      sha256: actual.toString('hex'),
      ...(file.about ?? { total: transfer.bytes.length, version: '' }),
    })
  }
  /** Asks for a file, or a part of one: null where the worker's folder has no such file it can give. */
  const ask = (folderId: string, relativePath: string, part?: { readonly offset: number; readonly length: number }) => {
    const fileId = 'wfl_' + randomBytes(16).toString('hex')
    const done: PendingFile['done'] = deferred()
    void done.promise.catch(() => undefined)
    active = {
      id: fileId,
      done,
      most: part?.length ?? MAX_FILE,
      part: part !== undefined,
      timer: setTimeout(() => invalid('The worker did not return the requested file.'), FILE_TIMEOUT).unref(),
    }
    send({
      case: 'fileRequest',
      value: create(AgentFileRequestSchema, {
        file: { runId, fileId },
        workspaceId: folderId,
        relativePath,
        ...(part === undefined ? {} : { part: { offset: BigInt(part.offset), length: part.length } }),
      }),
    })
    return done.promise
  }
  const unavailable = () => new Error('This worker file is unavailable.')
  /** The reads waiting their turn, each after the one before it: a viewer asks for several parts of a file at once. */
  let turn: Promise<unknown> = Promise.resolve()
  let closed: Error | undefined
  /** The file the workspace is putting in the checkout now, one at a time, until the worker says it was written. */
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
  /** The refs being brought into the checkout now, one bring at a time, until the worker says they are set. */
  let bringing:
    | {
        readonly id: string
        readonly done: Deferred<void>
        readonly timer: ReturnType<typeof setTimeout>
        readonly abort: AbortController
      }
    | undefined
  const bringDone = () => {
    const bring = bringing
    bringing = undefined
    if (bring !== undefined) {
      clearTimeout(bring.timer)
      bring.abort.abort()
    }
    return bring
  }
  return {
    /**
     * Brings refs into a repository of the checkout, from a bundle thin against what it holds: settles once the worker
     * says each is set at its commit, or fails with why not, in words to show.
     */
    async bring(folderId: string, refs: ReadonlyArray<WorkerRef>, bundle: WorkerRefsBundle) {
      if (
        !owns() ||
        bringing !== undefined ||
        refs.length === 0 ||
        refs.length > MAX_WORKER_REFS ||
        !refs.every(validWorkerRef) ||
        new Set(refs.map((ref) => ref.name)).size !== refs.length ||
        bundle.size <= 0 ||
        bundle.size > MAX_BUNDLE ||
        bundle.sha256.byteLength !== 32
      )
        throw new Error('The worker can’t take these refs now.')
      const fileId = 'wfl_' + randomBytes(16).toString('hex')
      const done = deferred<void>()
      void done.promise.catch(() => undefined)
      const abort = new AbortController()
      bringing = {
        id: fileId,
        done,
        abort,
        timer: setTimeout(
          () => invalid('The worker did not say whether it took the refs.'),
          FILE_TIMEOUT + transferMsOf(bundle.size),
        ).unref(),
      }
      const file = { runId, fileId }
      try {
        await sendInTurn({
          case: 'refsPut',
          value: create(AgentRefsPutSchema, {
            file,
            workspaceId: folderId,
            size: bundle.size,
            sha256: bundle.sha256,
            refs: refs.map(({ name, commit }) => ({ name, commit })),
          }),
        })
        let sent = 0
        for await (const chunk of bundle.contents(abort.signal))
          for (let offset = 0; offset < chunk.byteLength; offset += MAX_CHUNK) {
            if (bringing?.id !== fileId) return done.promise
            const data = chunk.subarray(offset, offset + MAX_CHUNK)
            sent += data.byteLength
            if (sent > bundle.size) throw new Error('The refs’ bundle grew as it was sent.')
            await sendInTurn({ case: 'refsChunk', value: create(AgentFileChunkSchema, { file, data }) })
          }
        if (sent !== bundle.size) throw new Error('The refs’ bundle ended early.')
      } catch (error) {
        if (bringing?.id === fileId) {
          bringDone()
          done.reject(error instanceof Error ? error : new Error('The worker couldn’t take the refs.'))
        }
      }
      return done.promise
    },
    brought(frame: RefsResultPayload) {
      const bring = bringing
      if (bring === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== bring.id)
        return invalid('The worker answered refs the workspace didn’t bring.')
      bringDone()
      const { unavailable, problem } = frame.value
      if (unavailable)
        bring.done.reject(
          new Error(
            // Its own words, where they are one plain line.
            problem !== '' && problem.length <= 300 && !/\p{Cc}/u.test(problem)
              ? problem
              : 'The worker couldn’t set the refs in its checkout.',
          ),
        )
      else bring.done.resolve()
    },
    /** The regular files beneath a folder of the checkout, by their paths from it, as the worker lists them. */
    list(folderId: string, relativePath: string): Promise<ReadonlyArray<WorkerListedFile>> {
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
      send({ case: 'fileList', value: create(AgentFileListSchema, { file: { runId, fileId }, workspaceId: folderId, relativePath }) })
      return done.promise
    },
    listed(frame: FileListingPayload) {
      const list = listing
      if (list === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== list.id)
        return invalid('The worker listed a folder the workspace didn’t ask for.')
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
    async write(folderId: string, relativePath: string, bytes: Uint8Array) {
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
      // A frame at a time, as the stream has room: a large file's are many more than may wait at once.
      try {
        await sendInTurn({
          case: 'filePut',
          value: create(AgentFilePutSchema, { file, workspaceId: folderId, relativePath, size: bytes.byteLength, sha256 }),
        })
        for (let offset = 0; offset < bytes.byteLength && putting?.id === fileId; offset += MAX_CHUNK)
          await sendInTurn({
            case: 'filePutChunk',
            value: create(AgentFileChunkSchema, { file, data: bytes.subarray(offset, offset + MAX_CHUNK) }),
          })
      } catch (error) {
        if (putting?.id === fileId) putDone()?.done.reject(error instanceof Error ? error : new Error('The worker couldn’t take the file.'))
      }
      return done.promise
    },
    written(frame: FilePutPayload) {
      const put = putting
      if (put === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== put.id)
        return invalid('The worker answered a file the workspace didn’t put.')
      putDone()
      if (frame.value.unavailable) put.done.reject(new Error('The worker couldn’t write the file in its checkout.'))
      else put.done.resolve()
    },
    async read(folderId: string, relativePath: string): Promise<WorkerFile> {
      // The parts a viewer is reading are waited out: they are many, and each is short.
      while (active?.part === true) await turn
      if (!owns() || active !== undefined || !validWorkerFilePath(relativePath)) throw unavailable()
      const found = await ask(folderId, relativePath)
      if (found === null) throw new Error('The file is unavailable in this worker checkout.')
      return { bytes: found.bytes, sha256: found.sha256 }
    },
    /**
     * A part of a file, after the reads asked for before it; null where the worker has no such file to give, and failing
     * where it can't be asked.
     */
    part(folderId: string, relativePath: string, offset: number, length: number): Promise<WorkerFilePart | null> {
      const asked = turn.then(async () => {
        // A whole file being read is waited out as another part is.
        while (active !== undefined) await active.done.promise.catch(() => undefined)
        if (closed !== undefined) throw closed
        if (!owns()) throw unavailable()
        if (!validWorkerFilePath(relativePath)) return null
        const found = await ask(folderId, relativePath, { offset, length: Math.min(length, MAX_WORKER_FILE_PART) })
        return found === null ? null : { bytes: found.bytes, total: found.total, version: found.version }
      })
      turn = asked.catch(() => undefined)
      return asked
    },
    receive(frame: FilePayload) {
      const pending = active
      if (pending === undefined || !owns() || frame.value.file?.runId !== runId || frame.value.file.fileId !== pending.id)
        return invalid('The worker sent a file for a different request.')
      if (frame.case === 'fileResult') {
        const { unavailable, size, sha256, total, version } = frame.value
        if (
          pending.transfer !== undefined ||
          size > pending.most ||
          (unavailable ? size !== 0 || sha256.length !== 0 : sha256.length !== 32) ||
          (pending.part &&
            !unavailable &&
            (total < BigInt(size) || total > Number.MAX_SAFE_INTEGER || version === '' || version.length > 200))
        )
          return invalid('The worker sent an invalid file header.')
        if (unavailable) {
          clear()
          pending.done.resolve(null)
          return
        }
        if (pending.part) pending.about = { total: Number(total), version }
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
      closed = cause
      clear()?.done.reject(cause)
      putDone()?.done.reject(cause)
      listDone()?.done.reject(cause)
      bringDone()?.done.reject(cause)
    },
  }
}
