import { EventEmitter } from 'node:events'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { status } from '@grpc/grpc-js'
import { describe, expect, it } from 'vitest'

import { makeAgentWorkerPool, type AgentRunLedger, type AgentWorkerPool } from '../../src/agentRuns/agentRuns.ts'
import { AgentHomeFrameSchema, AgentWorkerFrameSchema, WORKER_VERSION_REFUSED } from '../../src/index.ts'

/*
 * A worker's hello, as its home takes it by the protocol version it speaks: its own, and one behind it, which it serves
 * all the same and says the worker is the one to update; any further apart refused, in words that say which of the two
 * to update, which the home keeps for its list of its workers until a hello it takes.
 */

const workerId = `wrk_${'1'.repeat(32)}`
const projectId = `proj_${'2'.repeat(32)}`

/** The worker's side of the gRPC stream, as the home's side of it sees it. */
class Call extends EventEmitter {
  readonly errors: Array<Error & { code?: status }> = []
  readonly written: Buffer[] = []
  readonly cancelled = false
  readonly writableLength = 0
  constructor() {
    super()
    this.on('error', (error: Error) => this.errors.push(error))
  }
  write(bytes: Buffer, done?: () => void) {
    this.written.push(bytes)
    done?.()
    return true
  }
  end() {}
  pause() {
    return this
  }
  resume() {
    return this
  }
  isPaused() {
    return false
  }
}

const ledger: AgentRunLedger = {
  bind: () => true,
  permits: () => true,
  permitsRun: () => true,
  outstanding: () => [],
  begin: () => true,
  finish: () => true,
}

/** A home that speaks `home` (its own, where none is said), and a stream of its worker's that says hello in `version`. */
const hello = (
  home: number | undefined,
  version: number,
  pool: AgentWorkerPool = makeAgentWorkerPool(ledger, undefined, home === undefined ? {} : { version: home }),
) => {
  const call = new Call()
  pool.connect(call as never, `home_${'3'.repeat(32)}`, () => workerId)
  const frame = create(AgentWorkerFrameSchema, {
    payload: {
      case: 'hello',
      value: {
        version,
        workerId,
        journalId: `wjn_${'4'.repeat(32)}`,
        capabilities: [{ projectId, providerId: 'codex' }],
        // From version 2, the connection its streams share.
        ...(version >= 2 ? { connectionId: `wcn_${'5'.repeat(32)}` } : {}),
      },
    },
  })
  call.emit('data', Buffer.from(toBinary(AgentWorkerFrameSchema, frame)))
  const answer = call.written.map((bytes) => fromBinary(AgentHomeFrameSchema, bytes).payload).find((one) => one.case === 'hello')
  return { pool, call, answer }
}

describe('a worker’s protocol, as its home takes it', () => {
  it('serves a worker a version behind it in that worker’s version, and says the worker is the one to update', () => {
    const { pool, call, answer } = hello(2, 1)
    expect(call.errors).toEqual([])
    // Its home's hello names the version they speak, which the worker checks is its own, and the home's own, past which
    // the worker's updater takes no release; and its stream's lease, which its version renews with each heartbeat.
    expect(answer?.value).toMatchObject({ workerId, version: 1, homeVersion: 2, leaseMs: 8_000 })
    expect(pool.connected()).toMatchObject([{ workerId, behind: true }])
    expect(pool.refusedFor(workerId)).toBeUndefined()
  })

  it('serves its own version as it always did, behind nothing, its runs with no lease', () => {
    const { pool, answer } = hello(undefined, 2)
    expect(answer?.value).toMatchObject({ version: 2, homeVersion: 2, leaseMs: 0 })
    expect(pool.connected()[0]).not.toHaveProperty('behind')
  })

  it('refuses a worker further behind, or ahead of it, saying which of the two to update, until it takes one', () => {
    const behind = hello(3, 1)
    expect(behind.answer).toBeUndefined()
    expect(behind.call.errors).toMatchObject([{ code: status.PERMISSION_DENIED, message: WORKER_VERSION_REFUSED.worker }])
    expect(behind.pool.refusedFor(workerId)).toBe('worker')
    expect(behind.pool.connected()).toEqual([])
    const ahead = hello(undefined, 3)
    expect(ahead.call.errors).toMatchObject([{ code: status.PERMISSION_DENIED, message: WORKER_VERSION_REFUSED.home }])
    expect(ahead.pool.refusedFor(workerId)).toBe('home')
    // One that says no version at all is no newer than its home.
    expect(hello(undefined, 0).pool.refusedFor(workerId)).toBe('worker')
    // Updated, it's taken, and nothing is said of its version any more.
    hello(undefined, 2, ahead.pool)
    expect(ahead.pool.refusedFor(workerId)).toBeUndefined()
    expect(ahead.pool.connected()).toMatchObject([{ workerId }])
  })
})
