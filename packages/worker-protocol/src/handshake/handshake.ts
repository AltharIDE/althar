import { create, fromBinary } from '@bufbuild/protobuf'
import { HomeFrameSchema, WorkerFrameSchema, type HomeFrame } from '../gen/althar/worker/v1/control_pb.ts'

export const WORKER_PROTOCOL_VERSION = 2
export const MAX_HELLO_BYTES = 4096
/**
 * The longest a worker waits between its rounds of trying to reach its home again, once it lost it or as it starts
 * (apps/worker/src/main.rs): back on its network, or up again after a restart, it is connected within one of these.
 */
export const WORKER_RECONNECT_ROUND_MS = 30_000

/**
 * The protocol version a workspace that speaks `workspace` talks to a worker that speaks `min` to `max` in: the newest both speak,
 * where the workspace serves it. A workspace serves a worker one version behind it as well as its own, so one updated ahead of its
 * workers keeps them until their own updates come, and a change to the protocol keeps the version before it working;
 * none further behind, and none ahead of it. None where it serves none of them.
 */
export const workerVersionOf = (min: number, max: number, workspace: number = WORKER_PROTOCOL_VERSION): number | undefined => {
  const version = Math.min(max, workspace)
  return min >= 1 && min <= max && version >= min && version >= workspace - 1 ? version : undefined
}

/** Of a worker and the workspace that doesn't serve its protocol, the one to update: the workspace, where the worker is ahead of it. */
export const olderOf = (min: number, workspace: number = WORKER_PROTOCOL_VERSION): 'worker' | 'workspace' =>
  min > workspace ? 'workspace' : 'worker'

/** Why a workspace refuses a worker for its protocol, by which of the two to update. */
export const WORKER_VERSION_REFUSED = {
  worker: 'This worker’s release is too old for its workspace. Update the worker.',
  workspace: 'This worker’s release is newer than its workspace’s. Update Althar on the workspace.',
} as const

export interface WorkerSessionBinding {
  /** Values from the authenticated transport and the workspace, before reading the peer's claim. */
  readonly workspaceId: string
  readonly workerId: string
  readonly sessionId: string
}

type Rejection = 'InvalidIdentity' | 'OversizedFrame' | 'InvalidFrame' | 'WrongWorker' | 'IncompatibleVersion'
export class WorkerHandshakeError extends Error {
  readonly reason: Rejection

  /** `message`, for the worker: where it says more than the reason, as which side to update. */
  constructor(reason: Rejection, message: string = reason) {
    super(message)
    this.name = 'WorkerHandshakeError'
    this.reason = reason
  }
}

export const validWorkerProtocolId = (value: string, prefix: string): boolean =>
  value.startsWith(prefix) && value.length === prefix.length + 32 && /^[a-f0-9]{32}$/.test(value.slice(prefix.length))

/** The caller must authenticate the worker and allocate its session before accepting its first frame. */
export const negotiateWorkerHello = (
  bytes: Uint8Array,
  binding: WorkerSessionBinding,
  diagnostics = false,
  renewals = false,
  logs = false,
  projectCommands = false,
): HomeFrame => {
  if (
    !validWorkerProtocolId(binding.workspaceId, 'home_') ||
    !validWorkerProtocolId(binding.workerId, 'wrk_') ||
    !validWorkerProtocolId(binding.sessionId, 'wsn_')
  )
    throw new WorkerHandshakeError('InvalidIdentity')
  if (bytes.byteLength > MAX_HELLO_BYTES) throw new WorkerHandshakeError('OversizedFrame')
  const frame = (() => {
    try {
      return fromBinary(WorkerFrameSchema, bytes, { readUnknownFields: false })
    } catch {
      throw new WorkerHandshakeError('InvalidFrame')
    }
  })()
  if (frame.payload.case !== 'hello') throw new WorkerHandshakeError('InvalidFrame')
  const hello = frame.payload.value
  if (hello.workerId !== binding.workerId) throw new WorkerHandshakeError('WrongWorker')
  const version = workerVersionOf(hello.minVersion, hello.maxVersion)
  if (version === undefined) throw new WorkerHandshakeError('IncompatibleVersion', WORKER_VERSION_REFUSED[olderOf(hello.minVersion)])
  const supportsDiagnostics = diagnostics && hello.acceptsDiagnostics
  const supportsDiagnosticLeaseRenewal = supportsDiagnostics && renewals && hello.renewsDiagnosticLease
  const supportsDiagnosticLogs = supportsDiagnosticLeaseRenewal && logs && hello.streamsDiagnosticLogs
  return create(HomeFrameSchema, {
    payload: {
      case: 'hello',
      value: {
        // The message keeps the workspace's id as `homeId`, as every worker reads it.
        homeId: binding.workspaceId,
        workerId: binding.workerId,
        sessionId: binding.sessionId,
        version,
        supportsDiagnostics,
        supportsDiagnosticLeaseRenewal,
        supportsDiagnosticLogs,
        supportsProjectCommands: supportsDiagnosticLogs && projectCommands && hello.acceptsProjectCommands,
      },
    },
  })
}
