import { createHash, randomBytes } from 'node:crypto'
import { create } from '@bufbuild/protobuf'

import {
  AgentFileRefSchema,
  AgentReconcileCheckoutSchema,
  type AgentFileRef,
  type AgentReconcileCheckout,
  type AgentWorkerFrame,
} from '../gen/althar/worker/v1/control_pb.ts'
import { gitObjectId as objectId } from './agentCheckout.ts'
import { MAX_WORKER_FILE_BYTES, MAX_WORKER_LISTED_FILES, validWorkerFilePath } from './agentFiles.ts'
import { receiveParts, type ReceivingParts, type WorkerBytes } from './agentReceived.ts'

/** A checkout of a run the home reconciles, asked for from what the home last took of it. */
export interface WorkerCheckoutAsked {
  /** The repository's ID in a repository set, or empty for a run of one repository. */
  readonly workspaceId: string
  /** Its folder in a repository set's, or empty for a run of one repository. */
  readonly directory: string
  readonly baseTree: string
  readonly baseHead: string
}

/** What came home of one checkout asked for: its changes since its base, as a snapshot brings them. */
export interface WorkerCheckoutBrought {
  readonly workspaceId: string
  readonly tree: string
  readonly head: string
  readonly patch: WorkerBytes
  readonly commits: WorkerBytes
  /** Lets the files it was received into go, once taken in or not. */
  readonly release: () => void
}

/**
 * What came of a run the home reconciles, as its worker said how the run ended: all it asked for, whole, its canvases
 * by their paths beneath `.althar/canvases` where it asked for them; nothing, from a worker of a release that sends none;
 * or less than that, and why: something unavailable, damaged or missing, or the stream ended first.
 */
export type WorkerBrought =
  | {
      readonly kind: 'whole'
      readonly checkouts: ReadonlyArray<WorkerCheckoutBrought>
      readonly canvases?: ReadonlyMap<string, Uint8Array>
    }
  | { readonly kind: 'older' }
  | { readonly kind: 'short'; readonly why: string }

/**
 * What the home brings home of a run it reconciles, where it kept what it last took of its folder: as a worker comes back
 * without a run it kept, after it restarted, its folder there still holds what its lead did since the home's last
 * checkpoint. The worker sends each checkout asked for, and the canvases above a repository set's repositories where
 * asked, before it lets the folder go (`AgentRunReconcile`).
 */
export interface BringingHome {
  readonly asked: ReadonlyArray<WorkerCheckoutAsked>
  /** It asks for the canvases above a repository set's repositories too. */
  readonly canvases?: boolean
  /**
   * Lands what came, before the run's end is recorded, as the worker removes its folder only then: true where all of it
   * is home, and the end is recorded; false where not, the end isn't, the folder stays on the worker, and it is asked for
   * again as the worker comes back. Called once, whatever happens; what it is given it releases.
   */
  readonly take: (brought: WorkerBrought) => Promise<boolean>
}

type BringFrame = Extract<
  AgentWorkerFrame['payload'],
  { case: 'snapshot' | 'patch' | 'commits' | 'indexPatch' | 'fileListing' | 'fileResult' | 'fileChunk' }
>

interface Receiving {
  readonly asked: WorkerCheckoutAsked
  readonly tree: string
  readonly head: string
  /** Its patch and commits, as parts 0 and 1; none where the home had no room for them, their bytes let go as they come. */
  readonly parts?: ReceivingParts
  /** Bytes of each part still to come, where they are let go. */
  readonly skipping: [number, number]
}

type Finished = WorkerCheckoutBrought | { readonly failed: string }

/** A worker's own words, as the home shows them: a line, no longer than a few sentences. */
// eslint-disable-next-line no-control-regex -- Refuse control characters in what a peer says.
const SHOWN = /^[^\x00-\x1f\x7f]{1,600}$/u

/**
 * Receives, on a stream reconciling a run, what it asked for, in order: each checkout's `snapshot` frame and the `patch`
 * and `commits` frames that follow, as a snapshot answers; then, where asked, the canvases' listing and each file listed.
 * Returns, for each frame, 'invalid' where the worker sent what it wasn't asked, or a promise to wait on before reading
 * more, where the home's disk is slower than the worker.
 */
export const receiveBrought = (runId: string, bringing: BringingHome) => {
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
  /** No canvases' folder there: the home's stay as they are, as a checkpoint leaves them. */
  let absent = false
  const files = new Map<string, Uint8Array>()
  let file:
    | { readonly path: string; readonly size: number; readonly sha256: Uint8Array; readonly chunks: Array<Uint8Array>; got: number }
    | undefined
  /** Canvases answered so far, whether they came or not. */
  let answered = 0
  const finish = (receiving: Receiving): void => {
    const { parts } = receiving
    current = undefined
    if (parts === undefined) return
    finishing.push(
      parts.finish().then(
        ([patch = new Uint8Array(), commits = new Uint8Array()]): Finished => ({
          workspaceId: receiving.asked.workspaceId,
          tree: receiving.tree,
          head: receiving.head,
          patch,
          commits,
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
  const fileFrame = (payload: Extract<BringFrame, { case: 'fileListing' | 'fileResult' | 'fileChunk' }>): 'invalid' | undefined => {
    if (!sameRef(payload.value.file) || next < bringing.asked.length || current !== undefined) return 'invalid'
    if (payload.case === 'fileListing') {
      if (listed !== undefined) return 'invalid'
      const { unavailable, files: names, problem } = payload.value
      if (unavailable) {
        listed = []
        // None there: the home's stay as they are. One there it couldn't list whole stays on the worker, with the folder.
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
      file = { path: asked.path, size, sha256, chunks: [], got: 0 }
    } else {
      if (file === undefined || file.got + payload.value.data.byteLength > file.size) return 'invalid'
      file.chunks.push(payload.value.data)
      file.got += payload.value.data.byteLength
    }
    if (file !== undefined && file.got === file.size) {
      const bytes = Buffer.concat(file.chunks)
      if (createHash('sha256').update(bytes).digest().equals(file.sha256)) files.set(file.path, bytes)
      else short.push(`The canvas ${file.path} arrived damaged.`)
      file = undefined
      answered += 1
    }
    return undefined
  }
  const frame = (payload: BringFrame): 'invalid' | Promise<void> | undefined => {
    if (taken) return 'invalid'
    if (payload.case === 'fileListing' || payload.case === 'fileResult' || payload.case === 'fileChunk') return fileFrame(payload)
    if (payload.value.runId !== runId || payload.case === 'indexPatch') return 'invalid'
    if (payload.case === 'snapshot') {
      const asked = bringing.asked[next]
      const { size, sha256, tree, head, commitsSize, commitsSha256, unavailable, index, workspaceId, problem } = payload.value
      if (current !== undefined || asked === undefined || workspaceId !== asked.workspaceId) return 'invalid'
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
        (head === asked.baseHead) !== (commitsSize === 0) ||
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
        short.push('The home had no room for the changes the worker sent.')
        parts = undefined
      }
      const receiving: Receiving = { asked, tree, head, ...(parts === undefined ? {} : { parts }), skipping: [size, commitsSize] }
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
  const end = async (said: boolean): Promise<boolean> => {
    if (taken) return false
    taken = true
    current?.parts?.discard()
    const unfinished = current !== undefined
    current = undefined
    const came = await Promise.all(finishing)
    const release = () => {
      for (const one of came) if ('release' in one) one.release()
    }
    const shortOf = (why: string) => {
      release()
      return bringing.take({ kind: 'short', why }).then(
        () => false,
        () => false,
      )
    }
    if (!said) return shortOf('The worker’s connection ended before the task’s last changes there came home.')
    // A worker of a release that sends none answered nothing at all: its end is recorded as it says it, as before.
    if (next === 0 && listed === undefined) return bringing.take({ kind: 'older' }).catch(() => false)
    const failed = came.flatMap((one) => ('failed' in one ? [one.failed] : []))
    const missing =
      next < bringing.asked.length ||
      unfinished ||
      (canvases !== undefined && (listed === undefined || answered < listed.length || file !== undefined))
    const why = [...short, ...failed, ...(missing ? ['The worker didn’t send all of the task’s last changes there.'] : [])]
    if (why.length > 0) return shortOf(why.join(' '))
    const checkouts = came.flatMap((one) => ('failed' in one ? [] : [one]))
    return bringing.take({ kind: 'whole', checkouts, ...(canvases === undefined || absent ? {} : { canvases: files }) }).catch(() => false)
  }
  const checkouts: Array<AgentReconcileCheckout> = bringing.asked.map((one) => create(AgentReconcileCheckoutSchema, one))
  return { checkouts, canvases, frame, end }
}

export type ReceivingBrought = ReturnType<typeof receiveBrought>
