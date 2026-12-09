import { EventEmitter } from 'node:events'
import { setImmediate as nextTurn } from 'node:timers/promises'
import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import type { status } from '@grpc/grpc-js'
import { waitFor } from '@althar/testing'

import {
  makeAgentWorkerPool,
  type AgentRunAssignment,
  type AgentRunLedger,
  type AgentWorkerConnection,
  type AgentWorkerPool,
} from '../../src/agentRuns/agentRuns.ts'
import { AgentHomeFrameSchema, AgentWorkerFrameSchema, type AgentHomeFrame, type AgentRunExit } from '../../src/index.ts'

/*
 * A worker's side of its agent stream, as the workspace's pool sees it: the gRPC call it is handed, the frames the worker sends
 * on it and those the workspace writes back, and a ledger kept in memory. No TLS and no gRPC: the pool reads a stream's
 * events and writes its frames, and these are those.
 */

export const workspaceId = `home_${'5'.repeat(32)}`
export const workerId = `wrk_${'1'.repeat(32)}`
export const journalId = `wjn_${'6'.repeat(32)}`
export const projectId = `proj_${'3'.repeat(32)}`
export const folderId = `ws_${'4'.repeat(32)}`
export const head = 'a'.repeat(40)
export const tree = 'b'.repeat(40)

/** The worker's side of the gRPC stream, as the workspace's side of it sees it. */
export class Call extends EventEmitter {
  readonly errors: Array<Error & { code?: status }> = []
  readonly written: Buffer[] = []
  readonly cancelled = false
  writableLength = 0
  ended = false
  paused = false
  constructor() {
    super()
    this.on('error', (error: Error) => this.errors.push(error))
  }
  write(bytes: Buffer, done?: (error?: Error | null) => void) {
    this.written.push(bytes)
    done?.()
    return true
  }
  end() {
    this.ended = true
  }
  pause() {
    this.paused = true
    return this
  }
  resume() {
    this.paused = false
    return this
  }
  isPaused() {
    return this.paused
  }
}

export type WorkerPayload = MessageInitShape<typeof AgentWorkerFrameSchema>['payload']
export type HomePayload = AgentHomeFrame['payload']

/** A frame from the worker. */
export const send = (call: Call, payload: WorkerPayload): void =>
  void call.emit(
    'data',
    Buffer.from(
      toBinary(AgentWorkerFrameSchema, create(AgentWorkerFrameSchema, { payload } as MessageInitShape<typeof AgentWorkerFrameSchema>)),
    ),
  )

/** What the workspace wrote on the stream, in order. */
export const frames = (call: Call): ReadonlyArray<HomePayload> =>
  call.written.map((bytes) => fromBinary(AgentHomeFrameSchema, bytes).payload)
export const kinds = (call: Call): ReadonlyArray<HomePayload['case']> => frames(call).map((frame) => frame.case)

/** The last frame of a kind the workspace wrote: the test fails where it wrote none. */
export const last = <C extends NonNullable<HomePayload['case']>>(call: Call, kind: C): Extract<HomePayload, { case: C }> => {
  const found = frames(call).findLast((frame) => frame.case === kind)
  if (found === undefined) throw new Error(`Expected the workspace to send ${kind}, but it sent ${kinds(call).join(', ')}.`)
  return found as Extract<HomePayload, { case: C }>
}

/** Waits for the workspace to write a frame of a kind, and gives the last: most are written once what is under way settles. */
export const said = async <C extends NonNullable<HomePayload['case']>>(call: Call, kind: C): Promise<Extract<HomePayload, { case: C }>> => {
  await nextTurn()
  await waitFor(
    () => kinds(call),
    (written) => written.includes(kind),
    `the workspace to send ${kind}`,
  )
  return last(call, kind)
}

/** How the stream ended, where the workspace ended it for something the worker did: its status and words. */
export const ended = (call: Call) => call.errors.map(({ code, message }) => ({ code, message }))

/** A workspace's ledger kept in memory: the runs each worker may still be at, and what each said as it ended. */
export const memoryLedger = (given: Partial<AgentRunLedger> = {}) => {
  const outstanding: Array<AgentRunAssignment> = []
  const finished: Array<AgentRunExit> = []
  const ledger: AgentRunLedger = {
    bind: () => true,
    permits: () => true,
    permitsRun: (_worker, runId) => outstanding.some((run) => run.runId === runId),
    outstanding: () => outstanding,
    begin: (_worker, run) => {
      if (outstanding.some((one) => one.folderId === run.folderId)) return false
      outstanding.push(run)
      return true
    },
    finish: (_worker, exit) => {
      const at = outstanding.findIndex((run) => run.runId === exit.runId)
      if (at < 0) return false
      outstanding.splice(at, 1)
      finished.push(exit)
      return true
    },
    ...given,
  }
  return { ledger, outstanding, finished }
}

/** What a test's hello says, as the message is made: not one already made. */
export type Hello = Partial<Extract<Extract<NonNullable<WorkerPayload>, { case: 'hello' }>['value'], { $typeName?: never }>>

/** The connection a worker of version 2 names in each of its streams' hellos. */
export const connectionId = `wcn_${'7'.repeat(32)}`
/**
 * What a worker of version 2 says in its hello, its runs its own: the connection its streams share, and that it runs tasks
 * side by side. A test's hello that doesn't say it is of version 1, whose each stream is a connection with its own lease.
 */
export const current = { version: 2, connectionId, sideBySide: true } as const

/** A worker that runs one agent for the project, on the release it is: as a test's hello says it otherwise. */
export const helloOf = (given: Hello = {}): WorkerPayload => ({
  case: 'hello',
  value: { version: 1, workerId, journalId, capabilities: [{ projectId, providerId: 'codex' }], ...given },
})

/** A pool on a memory ledger, telling what it says of its workers' connections. */
export const home = (given: Partial<AgentRunLedger> = {}, options: Parameters<typeof makeAgentWorkerPool>[2] = {}) => {
  const memory = memoryLedger(given)
  const connections: Array<[AgentWorkerConnection, string]> = []
  const pool: AgentWorkerPool = makeAgentWorkerPool(memory.ledger, (outcome, id) => void connections.push([outcome, id]), options)
  return { ...memory, pool, connections }
}

/** A stream of the worker on the pool, its hello said: as it opens, enrolled by its certificate. */
export const connect = (pool: AgentWorkerPool, hello: Hello = {}, enrolled: () => string | undefined = () => workerId): Call => {
  const call = new Call()
  pool.connect(call as never, workspaceId, enrolled)
  send(call, helloOf(hello))
  return call
}
