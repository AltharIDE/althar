import { randomBytes } from 'node:crypto'
import { create } from '@bufbuild/protobuf'

import {
  AgentFileRefSchema,
  AgentReconcileCheckoutSchema,
  type AgentFileRef,
  type AgentReconcileCheckout,
  type AgentWorkerFrame,
} from '../gen/althar/worker/v1/control_pb.ts'
import { commitsAgree, gitObjectId as objectId, heldFor } from './agentCheckout.ts'
import { MAX_WORKER_FILE_BYTES, MAX_WORKER_LISTED_FILES, validWorkerFilePath } from './agentFiles.ts'
import { receiveParts, type ReceivingParts, type WorkerBytes } from './agentReceived.ts'

/** A checkout of a run the workspace reconciles, asked for from what the workspace last took of it. */
export interface WorkerCheckoutAsked {
  /** The repository's ID in a repository set, or empty for a run of one repository. */
  readonly folderId: string
  /** Its folder in a repository set's, or empty for a run of one repository. */
  readonly directory: string
  readonly baseTree: string
  readonly baseHead: string
  /** Commits the workspace holds, as the project's main: what of them its commits have the worker leaves out (`heldFor`). */
  readonly holds?: ReadonlyArray<string>
}

/** What came back of one checkout asked for: its changes since its base, as a snapshot brings them. */
export interface WorkerCheckoutBrought {
  readonly folderId: string
  readonly tree: string
  readonly head: string
  readonly patch: WorkerBytes
  readonly commits: WorkerBytes
  /** Its patch is against its head's tree, not the base's, as a snapshot's may be (`WorkerPatch.fromHead`). */
  readonly fromHead?: boolean
  /** Lets the files it was received into go, once taken in or not. */
  readonly release: () => void
}

/**
 * What came of a run the workspace reconciles, as its worker said how the run ended: all it asked for, whole, its canvases
 * by their paths beneath `.althar/canvases` where it asked for them, each in a file of its own until `release`; nothing,
 * from a worker of a release that sends none (`older`) or one whose project no longer grants it the run (`withdrawn`); or
 * less than that, and why: something unavailable, damaged or missing, or the stream ended first.
 */
export type WorkerBrought =
  | {
      readonly kind: 'whole'
      readonly checkouts: ReadonlyArray<WorkerCheckoutBrought>
      readonly canvases?: ReadonlyMap<string, WorkerBytes>
      /** Lets the files its canvases were received into go, once taken in or not. */
      readonly release?: () => void
    }
  | { readonly kind: 'older' }
  | { readonly kind: 'withdrawn' }
  | { readonly kind: 'short'; readonly why: string }

/**
 * What the workspace brings back of a run it reconciles, where it kept what it last took of its folder: as a worker comes back
 * without a run it kept, after it restarted, its folder there still holds what its lead did since the workspace's last
 * checkpoint. The worker sends each checkout asked for, and the canvases above a repository set's repositories where
 * asked, before it lets the folder go (`AgentRunReconcile`).
 */
export interface BringingBack {
  readonly asked: ReadonlyArray<WorkerCheckoutAsked>
  /** It asks for the canvases above a repository set's repositories too. */
  readonly canvases?: boolean
  /**
   * Lands what came, before the run's end is recorded, as the worker removes its folder only then: true where all of it
   * is workspace, and the end is recorded; false where not, the end isn't, the folder stays on the worker, and it is asked for
   * again as the worker comes back. Called once, whatever happens; what it is given it releases. `permitted` says whether
   * the worker's project still grants it the run, asked before each write: where it no longer does, nothing more lands.
   */
  readonly take: (brought: WorkerBrought, permitted?: () => boolean) => Promise<boolean>
}

type BringFrame = Extract<
  AgentWorkerFrame['payload'],
  { case: 'snapshot' | 'patch' | 'commits' | 'indexPatch' | 'fileListing' | 'fileResult' | 'fileChunk' }
>

interface Receiving {
  readonly asked: WorkerCheckoutAsked
  readonly tree: string
  readonly head: string
  readonly fromHead: boolean
  /** Its patch and commits, as parts 0 and 1; none where the workspace had no room for them, their bytes let go as they come. */
  readonly parts?: ReceivingParts
  /** Bytes of each part still to come, where they are let go. */
  readonly skipping: [number, number]
}

type Finished = WorkerCheckoutBrought | { readonly failed: string }

/** A canvas received whole, by its path, in the file it was received into. */
interface CanvasCame {
  readonly path: string
  readonly bytes: WorkerBytes
  readonly release: () => void
}

/** Lets go the files of each that came, once taken in or not. */
const releaseAll = (came: ReadonlyArray<object>) => {
  for (const one of came) if ('release' in one && typeof one.release === 'function') one.release()
}

/** A worker's own words, as the home shows them: a line, no longer than a few sentences. */
// eslint-disable-next-line no-control-regex -- Refuse control characters in what a peer says.
const SHOWN = /^[^\x00-\x1f\x7f]{1,600}$/u

/**
 * Receives, on a stream reconciling a run, what it asked for, in order: each checkout's `snapshot` frame and the `patch`
 * and `commits` frames that follow, as a snapshot answers; then, where asked, the canvases' listing and each file listed.
 * Returns, for each frame, 'invalid' where the worker sent what it wasn't asked, or a promise to wait on before reading
 * more, where the workspace's disk is slower than the worker.
 */
export const receiveBrought = (runId: string, bringing: BringingBack, permitted?: () => boolean) => {
  const canvases: AgentFileRef | undefined =
    bringing.canvases === true ? create(AgentFileRefSchema, { runId, fileId: 'wfl_' + randomBytes(16).toString('hex') }) : undefined
  let next = 0
  let current: Receiving | undefined
  let taken = false
  /** Why it isn't all whole, where it isn't. */
  const short: Array<string> = []
  const finishing: Array<Promise<Finished>> = []
  /** The canvases listed, each by its path beneath the canvases' folder, as they come. */
  let listed: ReadonlyArray<{ readonly path: string; readonly size: number }> | undefined
  /** No canvases' folder there: the workspace's stay as they are, as a checkpoint leaves them. */
  let absent = false
  /** Each canvas received whole, by its path, into a file of its own: never held in memory, however many there are. */
  const canvasFiles: Array<Promise<CanvasCame | { readonly failed: string }>> = []
  /** The canvas coming now: its bytes into a file as they arrive, or let go where the workspace had no room for them. */
  let file: { readonly path: string; readonly size: number; readonly parts: ReceivingParts | undefined; got: number } | undefined
  /** Canvases answered so far, whether they came or not. */
  let answered = 0
  const finish = (receiving: Receiving): void => {
    const { parts } = receiving
    current = undefined
    if (parts === undefined) return
    finishing.push(
      parts.finish().then(
        ([patch = new Uint8Array(), commits = new Uint8Array()]): Finished => ({
          folderId: receiving.asked.folderId,
          tree: receiving.tree,
          head: receiving.head,
          patch,
          commits,
          ...(receiving.fromHead ? { fromHead: true } : {}),
          release: parts.discard,
        }),
        (): Finished => {
          parts.discard()
          return { failed: 'The changes the worker sent arrived damaged.' }
        },
      ),
    )
  }
  const done = (receiving: Receiving): boolean =>
    receiving.parts === undefined ? receiving.skipping[0] === 0 && receiving.skipping[1] === 0 : receiving.parts.complete()
  const sameRef = (ref: AgentFileRef | undefined) =>
    canvases !== undefined && ref?.runId === canvases.runId && ref.fileId === canvases.fileId
  const fileFrame = (
    payload: Extract<BringFrame, { case: 'fileListing' | 'fileResult' | 'fileChunk' }>,
  ): 'invalid' | Promise<void> | undefined => {
    if (!sameRef(payload.value.file) || next < bringing.asked.length || current !== undefined) return 'invalid'
    if (payload.case === 'fileListing') {
      if (listed !== undefined) return 'invalid'
      const { unavailable, files: names, problem } = payload.value
      if (unavailable) {
        listed = []
        // None there: the workspace's stay as they are. One there it couldn't list whole stays on the worker, with the folder.
        if (problem === '') absent = true
        else short.push(SHOWN.test(problem) ? problem : 'The worker couldn’t list the task’s canvases there.')
        return undefined
      }
      if (
        names.length > MAX_WORKER_LISTED_FILES ||
        new Set(names.map((one) => one.path)).size !== names.length ||
        names.some((one) => !validWorkerFilePath(one.path) || one.size > MAX_WORKER_FILE_BYTES)
      )
        return 'invalid'
      listed = names.map(({ path, size }) => ({ path, size }))
      return undefined
    }
    if (listed === undefined) return 'invalid'
    if (payload.case === 'fileResult') {
      const asked = listed[answered]
      if (asked === undefined || file !== undefined) return 'invalid'
      const { unavailable, size, sha256 } = payload.value
      if (unavailable) {
        answered += 1
        short.push(`The worker couldn’t send the canvas ${asked.path}.`)
        return undefined
      }
      if (size > MAX_WORKER_FILE_BYTES || sha256.byteLength !== 32) return 'invalid'
      let parts: ReceivingParts | undefined
      try {
        parts = receiveParts([{ size, sha256 }])
      } catch {
        short.push('The workspace had no room for the canvases the worker sent.')
      }
      file = { path: asked.path, size, parts, got: 0 }
    }
    let waits: Promise<void> | undefined
    if (payload.case === 'fileChunk') {
      const { data } = payload.value
      if (file === undefined || data.byteLength === 0 || file.got + data.byteLength > file.size) return 'invalid'
      file.got += data.byteLength
      // Never more than its size, as checked: written, or let go where the workspace had no room for it.
      if (file.parts?.write(0, data) === 'wait') waits = file.parts.drained(0)
    }
    if (file !== undefined && file.got === file.size) {
      const { path, parts } = file
      file = undefined
      answered += 1
      if (parts !== undefined)
        canvasFiles.push(
          parts.finish().then(
            ([bytes = new Uint8Array()]) => ({ path, bytes, release: parts.discard }),
            () => {
              parts.discard()
              return { failed: `The canvas ${path} arrived damaged.` }
            },
          ),
        )
    }
    return waits
  }
  const frame = (payload: BringFrame): 'invalid' | Promise<void> | undefined => {
    if (taken) return 'invalid'
    if (payload.case === 'fileListing' || payload.case === 'fileResult' || payload.case === 'fileChunk') return fileFrame(payload)
    if (payload.value.runId !== runId || payload.case === 'indexPatch') return 'invalid'
    if (payload.case === 'snapshot') {
      const asked = bringing.asked[next]
      const {
        size,
        sha256,
        tree,
        head,
        commitsSize,
        commitsSha256,
        unavailable,
        index,
        workspaceId: folderId,
        problem,
        patchFromHead,
      } = payload.value
      if (current !== undefined || asked === undefined || folderId !== asked.folderId) return 'invalid'
      next += 1
      // Not there, or not readable: it stays on the worker, with the folder.
      if (unavailable) {
        short.push(problem === '' ? 'The worker couldn’t read the task’s checkout there.' : problem)
        return undefined
      }
      if (
        !objectId.test(tree) ||
        !objectId.test(head) ||
        sha256.byteLength !== 32 ||
        commitsSha256.byteLength !== 32 ||
        !commitsAgree(head, asked.baseHead, commitsSize, heldFor(asked.holds, asked.baseHead).length > 0) ||
        index !== undefined
      )
        return 'invalid'
      let parts: ReceivingParts | undefined
      try {
        parts = receiveParts([
          { size, sha256 },
          { size: commitsSize, sha256: commitsSha256 },
        ])
      } catch {
        // No room for them here: they stay on the worker until there is.
        short.push('The workspace had no room for the changes the worker sent.')
        parts = undefined
      }
      const receiving: Receiving = {
        asked,
        tree,
        head,
        fromHead: patchFromHead,
        ...(parts === undefined ? {} : { parts }),
        skipping: [size, commitsSize],
      }
      current = receiving
      if (done(receiving)) finish(receiving)
      return undefined
    }
    const receiving = current
    const at = payload.case === 'patch' ? 0 : 1
    const { data } = payload.value
    if (receiving === undefined) return 'invalid'
    let waits: Promise<void> | undefined
    if (receiving.parts === undefined) {
      if (data.byteLength > receiving.skipping[at]) return 'invalid'
      receiving.skipping[at] -= data.byteLength
    } else {
      const written = receiving.parts.write(at, data)
      if (written === 'invalid') return 'invalid'
      if (written === 'wait') waits = receiving.parts.drained(at)
    }
    if (done(receiving)) finish(receiving)
    return waits
  }
  /**
   * Hands what came to `take`, once: as the worker says how the run ended (`said`), or with nothing as its stream ends
   * first. True where it all came and landed, so the end may be recorded.
   */
  /** Lets go of what was mid-way as it ends: the checkout or canvas coming then. */
  const stop = () => {
    taken = true
    current?.parts?.discard()
    file?.parts?.discard()
    const unfinished = current !== undefined || file !== undefined
    current = undefined
    file = undefined
    return unfinished
  }
  /**
   * Its project no longer grants the worker the run: nothing it sent lands, and what came is let go. The frames after are
   * taken and dropped, so the worker can still say how the run ended.
   */
  const withdraw = (): undefined => {
    if (taken) return undefined
    stop()
    void Promise.all([...finishing, ...canvasFiles]).then(releaseAll)
    void bringing.take({ kind: 'withdrawn' }).catch(() => undefined)
    return undefined
  }
  /**
   * Hands what came to `take`, once: as the worker says how the run ended (`said`), or with nothing as its stream ends
   * first. True where it all came and landed, so the end may be recorded. The worker said it sends what it is asked, so
   * one that sends nothing at all hasn't sent it: it keeps its folder, and is asked again.
   */
  const end = async (said: boolean): Promise<boolean> => {
    if (taken) return false
    const unfinished = stop()
    const came = await Promise.all(finishing)
    const drawn = await Promise.all(canvasFiles)
    const release = () => releaseAll([...came, ...drawn])
    const shortOf = (why: string) => {
      release()
      return bringing.take({ kind: 'short', why }).then(
        () => false,
        () => false,
      )
    }
    if (!said) return shortOf('The worker’s connection ended before the task’s last changes there came back.')
    const failed = [...came, ...drawn].flatMap((one) => ('failed' in one ? [one.failed] : []))
    const missing =
      next < bringing.asked.length || unfinished || (canvases !== undefined && (listed === undefined || answered < listed.length))
    const why = [...short, ...failed, ...(missing ? ['The worker didn’t send all of the task’s last changes there.'] : [])]
    if (why.length > 0) return shortOf(why.join(' '))
    // None failed, as said above.
    const checkouts = came as ReadonlyArray<WorkerCheckoutBrought>
    const canvasesCame = drawn as ReadonlyArray<CanvasCame>
    const brought: WorkerBrought =
      canvases === undefined || absent
        ? { kind: 'whole', checkouts }
        : {
            kind: 'whole',
            checkouts,
            canvases: new Map(canvasesCame.map((one) => [one.path, one.bytes])),
            release: () => releaseAll(canvasesCame),
          }
    return bringing.take(brought, permitted).catch(() => false)
  }
  const checkouts: Array<AgentReconcileCheckout> = bringing.asked.map(({ folderId, directory, baseTree, baseHead, holds }) =>
    create(AgentReconcileCheckoutSchema, {
      workspaceId: folderId,
      directory,
      baseTree,
      baseHead,
      holds: heldFor(holds, baseHead),
      patchFromHead: true,
    }),
  )
  return { checkouts, canvases, frame, end, withdraw }
}

export type ReceivingBrought = ReturnType<typeof receiveBrought>
