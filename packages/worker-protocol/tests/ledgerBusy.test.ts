import { EventEmitter, once } from 'node:events'
import { createServer, type Server, type Socket } from 'node:net'
import { create, toBinary } from '@bufbuild/protobuf'
import { status } from '@grpc/grpc-js'
import { afterEach, expect, it, vi } from 'vitest'

import type { AgentWorkerPool } from '../src/agentRuns.ts'
import { connectAgentTools } from '../src/agentTools.ts'
import { AgentToolsRequestSchema } from '../src/index.ts'
import { LEDGER_BUSY } from '../src/ledgerFrames.ts'

/*
 * A tool connection while another connection holds the home's worker ledger for a moment, as an operator's command does
 * from its own process: its first frame waits for the ledger, and a check of the ledger as the home's output comes ends
 * the connection as busy. Neither throws out of a stream's handler, which would stop the home.
 */

const busyLedger = () => Object.assign(new Error('database is locked'), { code: 'ERR_SQLITE_ERROR', errcode: 5 })
const busy = (error: unknown) => (error as { errcode?: number }).errcode === 5
const workerId = `wrk_${'1'.repeat(32)}`
const runId = `war_${'2'.repeat(32)}`

/** The worker's side of the gRPC stream, as the tool connection sees it. */
class Call extends EventEmitter {
  readonly errors: Array<Error & { code?: status }> = []
  constructor() {
    super()
    this.on('error', (error: Error) => this.errors.push(error))
  }
  write() {
    return true
  }
  end() {}
  pause() {
    return this
  }
  resume() {
    return this
  }
}

/** The home's tool server: what the connection reaches, and the socket it is reached on. */
const servers: Server[] = []
const toolServer = async () => {
  const accepted: Socket[] = []
  const server = createServer((socket) => void accepted.push(socket))
  servers.push(server)
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const address = server.address()
  if (address === null || typeof address === 'string') throw new Error('The tool server has no port.')
  return { port: address.port, accepted }
}
afterEach(() => {
  for (const server of servers.splice(0)) server.close()
})

const opening = Buffer.from(
  toBinary(AgentToolsRequestSchema, create(AgentToolsRequestSchema, { payload: { case: 'runId', value: runId } })),
)

it('takes a tool connection’s first frame once the ledger is free, rather than throw out of its handler', async () => {
  const { port, accepted } = await toolServer()
  let held = true
  const pool = { openTools: () => ({ port, active: () => true, release: () => undefined }) } as unknown as AgentWorkerPool
  const call = new Call()
  connectAgentTools(
    call as never,
    pool,
    () => {
      if (held) throw busyLedger()
      return workerId
    },
    busy,
  )
  expect(() => call.emit('data', opening)).not.toThrow()
  held = false
  await vi.waitFor(() => expect(accepted).toHaveLength(1))
  expect(call.errors).toEqual([])
  call.emit('cancelled')
})

it('ends a tool connection as busy when the ledger is busy as the home’s output comes, rather than stop the home', async () => {
  const { port, accepted } = await toolServer()
  let held = false
  const pool = {
    openTools: () => ({
      port,
      active: () => {
        if (held) throw busyLedger()
        return true
      },
      release: () => undefined,
    }),
  } as unknown as AgentWorkerPool
  const call = new Call()
  connectAgentTools(call as never, pool, () => workerId, busy)
  call.emit('data', opening)
  await vi.waitFor(() => expect(accepted).toHaveLength(1))
  held = true
  accepted[0]?.write('output')
  await vi.waitFor(() => expect(call.errors).toHaveLength(1))
  expect(call.errors[0]).toMatchObject({ code: status.UNAVAILABLE, message: LEDGER_BUSY })
})
