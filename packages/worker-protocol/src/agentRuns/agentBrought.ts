import { create } from '@bufbuild/protobuf'

import { AgentReconcileCheckoutSchema, type AgentReconcileCheckout, type AgentWorkerFrame } from '../gen/althar/worker/v1/control_pb.ts'
import { gitObjectId as objectId } from './agentCheckout.ts'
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
 * What the home brings home of a run it reconciles, where it kept what it last took of its folder: as a worker comes back
 * without a run it kept, after it restarted, its folder there still holds what its lead did since the home's last
 * checkpoint. The worker sends each checkout asked for before it lets the folder go (`AgentRunReconcile.checkouts`).
 */
export interface BringingHome {
  readonly asked: ReadonlyArray<WorkerCheckoutAsked>
  /**
   * Takes in what came, once the worker has said how the run ended (`said`) and before that is recorded, as the worker
   * removes its folder only then: each checkout that came whole, none where the worker is of a release that sends none.
   * Called once, whatever happens: with nothing and `said` false where the stream ended first, the run still the worker's
   * to reconcile when it comes back, and asked for again then. What it is given it releases.
   */
  readonly take: (brought: ReadonlyArray<WorkerCheckoutBrought>, said: boolean) => Promise<void>
}

/** What a reconcile frame carries of what the home asks for. */
export const checkoutsAsked = (bringing: BringingHome | undefined): Array<AgentReconcileCheckout> =>
  (bringing?.asked ?? []).map((one) => create(AgentReconcileCheckoutSchema, one))

type BringFrame = Extract<AgentWorkerFrame['payload'], { case: 'snapshot' | 'patch' | 'commits' | 'indexPatch' }>

interface Receiving {
  readonly asked: WorkerCheckoutAsked
  readonly tree: string
  readonly head: string
  /** Its patch and commits, as parts 0 and 1; none where the home had no room for them, their bytes let go as they come. */
  readonly parts?: ReceivingParts
  /** Bytes of each part still to come, where they are let go. */
  readonly skipping: [number, number]
}

/**
 * Receives, on a stream reconciling a run, the checkouts it asked for, in order: each `snapshot` frame says one, and its
 * `patch` and `commits` frames follow, as a snapshot answers. Returns, for each frame, 'invalid' where the worker sent what
 * it wasn't asked, or a promise to wait on before reading more, where the home's disk is slower than the worker.
 */
export const receiveBrought = (runId: string, bringing: BringingHome) => {
  let next = 0
  let current: Receiving | undefined
  let taken = false
  const finishing: Array<Promise<WorkerCheckoutBrought | undefined>> = []
  const finish = (receiving: Receiving): void => {
    const { parts } = receiving
    current = undefined
    if (parts === undefined) return
    finishing.push(
      parts.finish().then(
        ([patch = new Uint8Array(), commits = new Uint8Array()]) => ({
          workspaceId: receiving.asked.workspaceId,
          tree: receiving.tree,
          head: receiving.head,
          patch,
          commits,
          release: parts.discard,
        }),
        () => {
          parts.discard()
          return undefined
        },
      ),
    )
  }
  const done = (receiving: Receiving): boolean =>
    receiving.parts === undefined ? receiving.skipping[0] === 0 && receiving.skipping[1] === 0 : receiving.parts.complete()
  const frame = (payload: BringFrame): 'invalid' | Promise<void> | undefined => {
    if (taken || payload.value.runId !== runId || payload.case === 'indexPatch') return 'invalid'
    if (payload.case === 'snapshot') {
      const asked = bringing.asked[next]
      const { size, sha256, tree, head, commitsSize, commitsSha256, unavailable, index, workspaceId } = payload.value
      if (current !== undefined || asked === undefined || workspaceId !== asked.workspaceId) return 'invalid'
      next += 1
      // Not there, or not readable: nothing of it comes.
      if (unavailable) return undefined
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
        // No room for them here: they stay on the worker until it lets the folder go.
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
  /** Hands what came whole to `take`, once: on the worker's word that the run ended, or with nothing, as its stream ends first. */
  const end = async (whole: boolean): Promise<void> => {
    if (taken) return
    taken = true
    current?.parts?.discard()
    current = undefined
    const came = whole ? (await Promise.all(finishing)).filter((one) => one !== undefined) : []
    if (!whole) void Promise.all(finishing).then((all) => all.forEach((one) => one?.release()))
    await bringing.take(came, whole)
  }
  return { frame, end }
}

export type ReceivingBrought = ReturnType<typeof receiveBrought>
