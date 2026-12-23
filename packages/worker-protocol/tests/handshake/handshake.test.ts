import { deepEqual, throws } from 'node:assert/strict'
import { it as test } from 'vitest'
import { create, toBinary } from '@bufbuild/protobuf'

import {
  MAX_HELLO_BYTES,
  WORKER_VERSION_REFUSED,
  WorkerFrameSchema,
  negotiateWorkerHello,
  olderOf,
  workerVersionOf,
} from '../../src/index.ts'

const binding = {
  workspaceId: 'home_0123456789abcdef0123456789abcdef',
  workerId: 'wrk_0123456789abcdef0123456789abcdef',
  sessionId: 'wsn_0123456789abcdef0123456789abcdef',
}
const offer = (
  minVersion: number,
  maxVersion: number,
  workerId = binding.workerId,
  acceptsDiagnostics = false,
  renewsDiagnosticLease = false,
  streamsDiagnosticLogs = false,
  acceptsProjectCommands = false,
) =>
  toBinary(
    WorkerFrameSchema,
    create(WorkerFrameSchema, {
      payload: {
        case: 'hello',
        value: {
          workerId,
          minVersion,
          maxVersion,
          acceptsDiagnostics,
          renewsDiagnosticLease,
          streamsDiagnosticLogs,
          acceptsProjectCommands,
        },
      },
    }),
  )

test('selects the newest version both speak from an overlapping range and binds the enrolled worker', () => {
  const reply = negotiateWorkerHello(offer(1, 3), binding)
  deepEqual(reply.payload, {
    case: 'hello',
    value: {
      $typeName: 'althar.worker.v1.HomeHello',
      homeId: binding.workspaceId,
      workerId: binding.workerId,
      sessionId: binding.sessionId,
      version: 2,
      supportsDiagnostics: false,
      supportsDiagnosticLeaseRenewal: false,
      supportsDiagnosticLogs: false,
      supportsProjectCommands: false,
    },
  })
})

test('enables diagnostics only when both peers offer it', () => {
  const worker = offer(1, 1, binding.workerId, true)
  for (const [bytes, homeSupports, expected] of [
    [offer(1, 1), true, false],
    [worker, false, false],
    [worker, true, true],
  ] as const) {
    const reply = negotiateWorkerHello(bytes, binding, homeSupports)
    deepEqual(reply.payload.case === 'hello' && reply.payload.value.supportsDiagnostics, expected)
  }
})

test('advertises renewal only when both peers support diagnostic leases', () => {
  const renewable = offer(1, 1, binding.workerId, true, true)
  const legacy = offer(1, 1, binding.workerId, true)
  for (const [bytes, diagnostics, renewal, expected] of [
    [renewable, false, true, false],
    [legacy, true, true, false],
    [renewable, true, false, false],
    [renewable, true, true, true],
  ] as const) {
    const reply = negotiateWorkerHello(bytes, binding, diagnostics, renewal)
    deepEqual(reply.payload.case === 'hello' && reply.payload.value.supportsDiagnosticLeaseRenewal, expected)
  }
})

test('negotiates live logs only with a renewable diagnostic lease and matching capabilities', () => {
  const logWorker = offer(1, 1, binding.workerId, true, true, true)
  const noRenewal = offer(1, 1, binding.workerId, true, false, true)
  const noLogs = offer(1, 1, binding.workerId, true, true)
  for (const [bytes, logs, expected] of [
    [logWorker, true, true],
    [logWorker, false, false],
    [noRenewal, true, false],
    [noLogs, true, false],
  ] as const) {
    const reply = negotiateWorkerHello(bytes, binding, true, true, logs)
    deepEqual(reply.payload.case === 'hello' && reply.payload.value.supportsDiagnosticLogs, expected)
  }
})

test('offers project execution only with explicit support and renewable logs', () => {
  const legacy = offer(1, 1, binding.workerId, true, true, true)
  const project = offer(1, 1, binding.workerId, true, true, true, true)
  for (const [bytes, logs, projects, expected] of [
    [legacy, true, true, false],
    [project, false, true, false],
    [project, true, false, false],
    [project, true, true, true],
  ] as const) {
    const reply = negotiateWorkerHello(bytes, binding, true, true, logs, projects)
    deepEqual(reply.payload.case === 'hello' && reply.payload.value.supportsProjectCommands, expected)
  }
})

test('rejects absent versions, inverted ranges and unsupported versions', () => {
  for (const [min, max] of [
    [0, 1],
    [1, 0],
    [3, 2],
    [3, 4],
  ] as const) {
    throws(() => negotiateWorkerHello(offer(min, max), binding), { reason: 'IncompatibleVersion' })
  }
})

test('says which side to update where it refuses a worker’s versions', () => {
  throws(() => negotiateWorkerHello(offer(3, 4), binding), { reason: 'IncompatibleVersion', message: WORKER_VERSION_REFUSED.workspace })
  throws(() => negotiateWorkerHello(offer(0, 0), binding), { reason: 'IncompatibleVersion', message: WORKER_VERSION_REFUSED.worker })
})

test('serves a worker a version behind its home as well as its own, and none further apart', () => {
  // A workspace on version 2: the newest both speak, down to 1.
  deepEqual([workerVersionOf(1, 1, 2), workerVersionOf(2, 2, 2), workerVersionOf(1, 3, 2), workerVersionOf(1, 2, 2)], [1, 2, 2, 2])
  // Further behind, or only ahead: none, and which side to update.
  deepEqual([workerVersionOf(1, 1, 3), workerVersionOf(3, 4, 2)], [undefined, undefined])
  deepEqual([olderOf(1, 3), olderOf(3, 2)], ['worker', 'workspace'])
})

test('checks the worker claim against the authenticated transport', () => {
  throws(() => negotiateWorkerHello(offer(1, 1, 'wrk_ffffffffffffffffffffffffffffffff'), binding), { reason: 'WrongWorker' })
  throws(() => negotiateWorkerHello(offer(1, 1), { ...binding, workspaceId: binding.workspaceId + '\n' }), { reason: 'InvalidIdentity' })
})

test('rejects missing, malformed and oversized first frames', () => {
  for (const bytes of [new Uint8Array(), Uint8Array.of(0xff)]) {
    throws(() => negotiateWorkerHello(bytes, binding), { reason: 'InvalidFrame' })
  }
  throws(() => negotiateWorkerHello(new Uint8Array(MAX_HELLO_BYTES + 1), binding), { reason: 'OversizedFrame' })
})
