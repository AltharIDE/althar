import { setImmediate as nextTurn } from 'node:timers/promises'

import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import { status } from '@grpc/grpc-js'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { agentPreviewMethod, makePreviewTunnels } from '../../src/agentRuns/agentPreviews.ts'
import { LEDGER_BUSY } from '../../src/agentRuns/ledgerFrames.ts'
import { AgentPreviewRequestSchema, AgentPreviewResponseSchema } from '../../src/index.ts'
import { Call, ended, workerId } from './worker.ts'

/*
 * A preview of a port on a worker, tunnelled to the home: the workspace opens it for a command the worker runs, gives the
 * worker its ticket, and the worker attaches a stream of its own with it. What goes either way, and what ends it.
 */

const commandId = `wcm_${'7'.repeat(32)}`
const busyError = new Error('The ledger is busy.')
const busy = (error: unknown) => error === busyError

/** A frame from the worker on its preview stream. */
const send = (call: Call, payload: NonNullable<MessageInitShape<typeof AgentPreviewRequestSchema>['payload']>) =>
  void call.emit('data', Buffer.from(toBinary(AgentPreviewRequestSchema, create(AgentPreviewRequestSchema, { payload }))))
/** The bytes the workspace sent the worker, in order. */
const received = (call: Call) => Buffer.concat(call.written.map((bytes) => fromBinary(AgentPreviewResponseSchema, bytes).data))

/** A preview the workspace opened for the command, and the worker's stream attached to it by its ticket. */
const opened = async ({ active = (): boolean => true, enrolled = (): string | undefined => workerId } = {}) => {
  const tunnels = makePreviewTunnels(busy)
  let ticket = ''
  const opening = tunnels.open(workerId, commandId, active, (id) => (ticket = id))
  const call = new Call()
  tunnels.connect(call as never, enrolled)
  send(call, { case: 'tunnelId', value: ticket })
  const duplex = await opening
  return { tunnels, call, duplex, ticket }
}

afterEach(() => void vi.useRealTimers())

describe('a worker’s preview', () => {
  it('is served as the service’s preview method, its bytes as they are', () => {
    expect(agentPreviewMethod.path).toBe('/althar.worker.v1.WorkerControlService/AgentPreview')
    const bytes = Buffer.from('x')
    expect(agentPreviewMethod.requestSerialize(bytes)).toBe(bytes)
  })

  it('carries the port’s bytes both ways, in chunks, until the worker ends it', async () => {
    const { call, duplex } = await opened()
    duplex.write(Buffer.alloc(3_000, 1))
    await nextTurn()
    expect(call.written).toHaveLength(2)
    expect(received(call).equals(Buffer.alloc(3_000, 1))).toBe(true)
    send(call, { case: 'data', value: Buffer.from('hello') })
    expect(duplex.read()?.toString()).toBe('hello')
    call.emit('end')
    expect(call.ended).toBe(true)
    duplex.resume()
    await new Promise((resolve) => duplex.once('end', resolve))
  })

  it('cancels the worker stream when the browser leaves, even in the middle of a large module', async () => {
    const { call, duplex } = await opened()
    for (let at = 0; at < 100 && !call.paused; at++) send(call, { case: 'data', value: Buffer.alloc(2_048) })
    expect(call.paused).toBe(true)
    duplex.destroy()
    await nextTurn()
    expect(ended(call)).toEqual([{ code: status.CANCELLED, message: 'The worker preview was closed.' }])
  })

  it('waits for whichever side is slower', async () => {
    const { call, duplex } = await opened()
    call.write = (bytes: Buffer) => (call.written.push(bytes), false)
    duplex.write(Buffer.alloc(10))
    await nextTurn()
    duplex.write(Buffer.alloc(10))
    await nextTurn()
    expect(call.written).toHaveLength(1)
    call.emit('drain')
    await nextTurn()
    expect(call.written).toHaveLength(2)
    // Nobody reads the preview: the worker's stream waits once the workspace holds what it can.
    for (let at = 0; at < 100 && !call.paused; at++) send(call, { case: 'data', value: Buffer.alloc(2_048) })
    expect(call.paused).toBe(true)
    duplex.resume()
    await vi.waitFor(() => expect(call.paused).toBe(false))
  })

  it('ends where its command ends, as it is closed, or as the worker stops serving its port', async () => {
    const { tunnels, call, duplex } = await opened()
    const closed = new Promise((resolve) => duplex.once('error', resolve))
    tunnels.close(workerId, commandId)
    expect(await closed).toEqual(new Error('This worker preview has ended.'))
    expect(ended(call)).toEqual([{ code: status.CANCELLED, message: 'This worker preview has ended.' }])
    let active = true
    const stopped = await opened({ active: () => active })
    active = false
    stopped.duplex.write(Buffer.from('x'))
    await nextTurn()
    expect(ended(stopped.call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'The preview has ended.' }])
  })

  it('isn’t opened for a command that ended, nor past four at once', async () => {
    const tunnels = makePreviewTunnels()
    await expect(
      tunnels.open(
        workerId,
        commandId,
        () => false,
        () => undefined,
      ),
    ).rejects.toThrow('This worker preview has ended.')
    await expect(
      tunnels.open(
        workerId,
        commandId,
        () => true,
        () => undefined,
        AbortSignal.abort(),
      ),
    ).rejects.toThrow('This worker preview has ended.')
    for (let at = 0; at < 4; at++)
      void tunnels
        .open(
          workerId,
          commandId,
          () => true,
          () => undefined,
        )
        .catch(() => undefined)
    await expect(
      tunnels.open(
        workerId,
        commandId,
        () => true,
        () => undefined,
      ),
    ).rejects.toThrow('This worker has too many open previews.')
  })

  it('isn’t waited for past four seconds, nor once the person closes it', async () => {
    vi.useFakeTimers()
    const tunnels = makePreviewTunnels()
    const late = tunnels.open(
      workerId,
      commandId,
      () => true,
      () => undefined,
    )
    vi.advanceTimersByTime(4_000)
    await expect(late).rejects.toThrow('The worker could not open the preview port.')
    const abort = new AbortController()
    const closed = tunnels.open(
      workerId,
      commandId,
      () => true,
      () => undefined,
      abort.signal,
    )
    abort.abort()
    await expect(closed).rejects.toThrow('The worker preview was closed.')
  })
})

describe('a worker’s preview stream', () => {
  const stream = (enrolled: () => string | undefined = () => workerId) => {
    const tunnels = makePreviewTunnels(busy)
    let ticket = ''
    const opening = tunnels.open(
      workerId,
      commandId,
      () => true,
      (id) => (ticket = id),
    )
    void opening.catch(() => undefined)
    const call = new Call()
    tunnels.connect(call as never, enrolled)
    return { tunnels, call, ticket, opening }
  }

  it('starts with a ticket the workspace gave this worker, for a preview still open', async () => {
    const first = stream()
    send(first.call, { case: 'data', value: Buffer.from('x') })
    expect(ended(first.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The first preview frame needs its ticket.' }])
    const unknown = stream()
    send(unknown.call, { case: 'tunnelId', value: `prv_${'0'.repeat(32)}` })
    expect(ended(unknown.call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'There is no active preview with that ticket.' }])
    const other = stream(() => `wrk_${'9'.repeat(32)}`)
    send(other.call, { case: 'tunnelId', value: other.ticket })
    expect(ended(other.call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'There is no active preview with that ticket.' }])
    const unenrolled = stream(() => undefined)
    send(unenrolled.call, { case: 'tunnelId', value: unenrolled.ticket })
    expect(ended(unenrolled.call)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The certificate is no longer enrolled.' }])
    const { tunnels, ticket } = await opened()
    const again = new Call()
    tunnels.connect(again as never, () => workerId)
    send(again, { case: 'tunnelId', value: ticket })
    expect(ended(again)).toEqual([{ code: status.PERMISSION_DENIED, message: 'There is no active preview with that ticket.' }])
  })

  it('ends where the worker sends what isn’t a preview’s bytes', async () => {
    for (const data of [new Uint8Array(), new Uint8Array(2_049)]) {
      const { call } = await opened()
      send(call, { case: 'data', value: data })
      expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent invalid preview data.' }])
    }
    const { call } = await opened()
    call.emit('data', Buffer.from([0xff]))
    expect(ended(call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker sent an invalid preview frame.' }])
    let active = true
    const stopped = await opened({ active: () => active })
    active = false
    send(stopped.call, { case: 'data', value: Buffer.from('x') })
    expect(ended(stopped.call)).toEqual([{ code: status.PERMISSION_DENIED, message: 'The preview has ended.' }])
  })

  it('ends where the worker doesn’t attach in four seconds, or ends before it does', () => {
    vi.useFakeTimers()
    const late = stream()
    vi.advanceTimersByTime(4_000)
    expect(ended(late.call)).toEqual([{ code: status.DEADLINE_EXCEEDED, message: 'The worker did not attach its preview.' }])
    const early = stream()
    early.call.emit('end')
    expect(ended(early.call)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker did not attach its preview.' }])
  })

  it('ends, not the workspace, where the ledger is busy past its wait or can’t be read', async () => {
    let answer: () => boolean = () => true
    const { call, duplex } = await opened({ active: () => answer() })
    answer = () => {
      throw busyError
    }
    duplex.write(Buffer.from('x'))
    await nextTurn()
    expect(ended(call)).toEqual([{ code: status.UNAVAILABLE, message: LEDGER_BUSY }])
    answer = () => true
    const broken = await opened({ active: () => answer() })
    answer = () => {
      throw new Error('disk I/O error')
    }
    broken.duplex.write(Buffer.from('x'))
    await nextTurn()
    expect(ended(broken.call)).toEqual([{ code: status.UNAVAILABLE, message: 'The workspace couldn’t check the preview.' }])
  })
})
