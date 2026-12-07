import { create, fromBinary } from '@bufbuild/protobuf'
import { HomeFrameSchema, WorkerFrameSchema, type HomeFrame } from '../gen/althar/worker/v1/control_pb.ts'

export const WORKER_PROTOCOL_VERSION = 1
export const MAX_HELLO_BYTES = 4096
/**
 * The longest a worker waits between its rounds of trying to reach its home again, once it lost it or as it starts
 * (apps/worker/src/main.rs): back on its network, or up again after a restart, it is connected within one of these.
 */
export const WORKER_RECONNECT_ROUND_MS = 30_000

/**
 * The protocol version a home that speaks `home` talks to a worker that speaks `min` to `max` in: the newest both speak,
 * where the home serves it. A home serves a worker one version behind it as well as its own, so one updated ahead of its
 * workers keeps them until their own updates come, and a change to the protocol keeps the version before it working;
 * none further behind, and none ahead of it. None where it serves none of them.
 */
export const workerVersionOf = (min: number, max: number, home: number = WORKER_PROTOCOL_VERSION): number | undefined => {
  const version = Math.min(max, home)
  return min >= 1 && min <= max && version >= min && version >= home - 1 ? version : undefined
}

/** Of a worker and the home that doesn't serve its protocol, the one to update: the home, where the worker is ahead of it. */
export const olderOf = (min: number, home: number = WORKER_PROTOCOL_VERSION): 'worker' | 'home' => (min > home ? 'home' : 'worker')

/** Why a home refuses a worker for its protocol, by which of the two to update. */
export const WORKER_VERSION_REFUSED = {
  worker: 'This worker’s release is too old for its home. Update the worker.',
  home: 'This worker’s release is newer than its home’s. Update Althar on the home.',
} as const

export interface WorkerSessionBinding {
  /** Values from the authenticated transport and the home, before reading the peer's claim. */
  readonly homeId: string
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
    !validWorkerProtocolId(binding.homeId, 'home_') ||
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
        ...binding,
        version,
        supportsDiagnostics,
        supportsDiagnosticLeaseRenewal,
        supportsDiagnosticLogs,
        supportsProjectCommands: supportsDiagnosticLogs && projectCommands && hello.acceptsProjectCommands,
      },
    },
  })
}
