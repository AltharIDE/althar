import { once } from 'node:events'
import { createServer, type AddressInfo, type Socket } from 'node:net'
import { setImmediate as nextTurn } from 'node:timers/promises'

import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import { status } from '@grpc/grpc-js'
import { waitFor } from '@althar/testing'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { AgentWorkerPool } from '../../src/agentRuns/agentRuns.ts'
import { agentToolsMethod, connectAgentTools } from '../../src/agentRuns/agentTools.ts'
import { LEDGER_BUSY } from '../../src/agentRuns/ledgerFrames.ts'
import { AgentToolsRequestSchema, AgentToolsResponseSchema } from '../../src/index.ts'
import { Call, ended, workerId } from './worker.ts'

/*
 * An agent on a worker reaches its home's tools through a stream of the worker's own: its first frame names the run, and
 * from then what the agent sends goes to the home's tool server on this computer, and what that answers comes back, for
 * as long as the run holds the connection.
 */

const runId = `war_${'1'.repeat(32)}`
const busyError = new Error('The ledger is busy.')

const closing: Array<() => unknown> = []
afterEach(async () => {
  vi.useRealTimers()
  for (const close of closing.splice(0).reverse()) await close()
})

/** The workspace's tool server on this computer: what it was sent, and each connection, which answers what it is sent. */
const toolServer = async () => {
  const sockets: Socket[] = []
  const server = createServer({ allowHalfOpen: true }, (socket) => {
    sockets.push(socket)
    socket.on('data', (bytes) => socket.write(bytes))
  })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  closing.push(() => new Promise((resolve) => server.close(resolve)))
  closing.push(() => sockets.forEach((socket) => socket.destroy()))
  return { port: (server.address() as AddressInfo).port, sockets, connected: () => once(server, 'connection') }
}

const say = (call: Call, payload: NonNullable<MessageInitShape<typeof AgentToolsRequestSchema>['payload']>) =>
  void call.emit('data', Buffer.from(toBinary(AgentToolsRequestSchema, create(AgentToolsRequestSchema, { payload }))))
const answered = (call: Call) => Buffer.concat(call.written.map((bytes) => fromBinary(AgentToolsResponseSchema, bytes).data)).toString()

/** A worker's tool stream for its run, on a pool that leases it the tool server while `holds` says so. */
const tools = async ({
  holds = (): boolean => true,
  enrolled = (): string | undefined => workerId,
  port = undefined as number | undefined,
  lease = true,
} = {}) => {
  const server = await toolServer()
  let invalidate: () => void = () => undefined
  const released: string[] = []
  const pool = {
    openTools: (worker: string, run: string, invalidated: () => void) => {
      if (!lease || worker !== workerId || run !== runId) return undefined
      invalidate = invalidated
      return { port: port ?? server.port, release: () => void released.push(run), active: holds }
    },
  } as unknown as AgentWorkerPool
  const call = new Call()
  connectAgentTools(call as never, pool, enrolled, (error) => error === busyError)
  return { call, server, released, invalidate: () => invalidate() }
}

/** A stream with its run named, its connection to the tool server open. */
const opened = async (given: Parameters<typeof tools>[0] = {}) => {
  const made = await tools(given)
  const connected = made.server.connected()
  say(made.call, { case: 'runId', value: runId })
  await connected
  return made
}

describe('a worker’s tool stream', () => {
  it('is served as the service’s tools method', () => {
    expect(agentToolsMethod.path).toBe('/althar.worker.v1.WorkerControlService/AgentTools')
  })

  it('carries the agent’s calls to the home’s tools and their answers back, in frames, until the worker ends it', async () => {
    const { call, server, released } = await opened()
    say(call, { case: 'data', value: Buffer.from('{"call":1}') })
    await waitFor(
      () => answered(call),
      (text) => text === '{"call":1}',
      'the tools to answer',
    )
    server.sockets[0]!.write(Buffer.alloc(3_000, 'a'))
    await waitFor(
      () => call.written.length,
      (count) => count === 3,
      'the long answer in frames',
    )
    call.emit('end')
    await once(server.sockets[0]!, 'end')
    server.sockets[0]!.end()
    await waitFor(() => call.ended, Boolean, 'the stream to end with the tools’ side')
    expect([ended(call), released]).toEqual([[], [runId]])
  })

  it('opens only for its run, named first, of an enrolled worker', async () => {
    const first = await tools()
    say(first.call, { case: 'data', value: Buffer.from('x') })
    expect(ended(first.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The first tool frame needs its agent run ID.' }])
    const other = await tools({ lease: false })
    say(other.call, { case: 'runId', value: runId })
    expect(ended(other.call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'This worker has no tool connection for that run.' }])
    const stranger = await tools({ enrolled: () => undefined })
    say(stranger.call, { case: 'runId', value: runId })
    expect(ended(stranger.call)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled.' }])
    const garbled = await tools()
    garbled.call.emit('data', Buffer.from([0xff]))
    expect(ended(garbled.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an invalid tool frame.' }])
  })

  it('ends where the worker sends what isn’t an agent’s bytes, or its certificate is no longer enrolled', async () => {
    for (const payload of [
      { case: 'data' as const, value: new Uint8Array() },
      { case: 'data' as const, value: new Uint8Array(2_049) },
      { case: 'runId' as const, value: runId },
    ]) {
      const { call } = await opened()
      say(call, payload)
      expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid tool data.' }])
    }
    let enrolled: string | undefined = workerId
    const { call } = await opened({ enrolled: () => enrolled })
    enrolled = `wrk_${'9'.repeat(32)}`
    say(call, { case: 'data', value: Buffer.from('x') })
    expect(ended(call)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled.' }])
  })

  it('ends once its run no longer holds it, whichever side speaks', async () => {
    const message = [{ code: status.PERMISSION_DENIED, message: 'The agent tool connection has ended.' }]
    let holding = true
    const worker = await opened({ holds: () => holding })
    holding = false
    say(worker.call, { case: 'data', value: Buffer.from('x') })
    expect(ended(worker.call)).toEqual(message)
    holding = true
    const home = await opened({ holds: () => holding })
    holding = false
    home.server.sockets[0]!.write('late')
    await waitFor(
      () => ended(home.call),
      (errors) => errors.length > 0,
      'the stream to end',
    )
    expect(ended(home.call)).toEqual(message)
    holding = true
    const end = await opened({ holds: () => holding })
    holding = false
    end.call.emit('end')
    expect(ended(end.call)).toEqual(message)
    const told = await opened()
    told.invalidate()
    expect(ended(told.call)).toEqual(message)
  })

  it('ends, not the workspace, where the ledger is busy or the tool server can’t be reached', async () => {
    let answer: () => boolean = () => true
    const { call, server } = await opened({
      holds: () => answer(),
    })
    answer = () => {
      throw busyError
    }
    server.sockets[0]!.write('x')
    await waitFor(
      () => ended(call),
      (errors) => errors.length > 0,
      'the stream to end',
    )
    expect(ended(call)).toEqual([{ code: status.UNAVAILABLE, message: LEDGER_BUSY }])
    answer = () => true
    const broken = await opened({ holds: () => answer() })
    answer = () => {
      throw new Error('disk I/O error')
    }
    broken.server.sockets[0]!.write('x')
    await waitFor(
      () => ended(broken.call),
      (errors) => errors.length > 0,
      'the stream to end',
    )
    expect(ended(broken.call)).toEqual([{ code: status.UNAVAILABLE, message: 'The workspace’s tool connection failed.' }])
    const gone = createServer()
    gone.listen(0, '127.0.0.1')
    await once(gone, 'listening')
    const port = (gone.address() as AddressInfo).port
    await new Promise((resolve) => gone.close(resolve))
    const unreachable = await tools({ port })
    say(unreachable.call, { case: 'runId', value: runId })
    await waitFor(
      () => ended(unreachable.call),
      (errors) => errors.length > 0,
      'the stream to end',
    )
    expect(ended(unreachable.call)).toEqual([{ code: status.UNAVAILABLE, message: 'The workspace tool server could not be reached.' }])
  })

  it('ends where the worker doesn’t open it in five seconds, or ends it first', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const late = await tools()
    vi.advanceTimersByTime(5_000)
    expect(ended(late.call)).toEqual([{ code: status.DEADLINE_EXCEEDED, message: 'The worker did not open the tool connection.' }])
    vi.useRealTimers()
    const early = await tools()
    early.call.emit('end')
    expect(ended(early.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker did not open a tool connection.' }])
  })

  it('waits for whichever side is slower', async () => {
    const { call, server } = await opened()
    call.write = (bytes: Buffer) => (call.written.push(bytes), false)
    server.sockets[0]!.write('x')
    await waitFor(
      () => call.written.length,
      (count) => count === 1,
      'the answer',
    )
    call.emit('drain')
    // The tool server reads nothing: the worker's stream waits once this computer holds what it can.
    server.sockets[0]!.pause()
    for (let at = 0; at < 2_000 && !call.paused; at++) {
      say(call, { case: 'data', value: new Uint8Array(2_048) })
      if (at % 50 === 0) await nextTurn()
    }
    expect(call.paused).toBe(true)
    server.sockets[0]!.resume()
    await waitFor(
      () => call.paused,
      (paused) => !paused,
      'the stream to be read again',
    )
  })
})
