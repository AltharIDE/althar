import { EventEmitter, once } from 'node:events'
import { createServer, type Server, type Socket } from 'node:net'
import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import { status } from '@grpc/grpc-js'
import { afterEach, expect, it, vi } from 'vitest'

import { makeManagedCommands } from '../../src/agentRuns/agentManaged.ts'
import { makeAgentWorkerPool, type AgentRunLedger, type AgentWorkerPool, type WorkerAgentProcess } from '../../src/agentRuns/agentRuns.ts'
import { connectAgentTools } from '../../src/agentRuns/agentTools.ts'
import { AgentHomeFrameSchema, AgentToolsRequestSchema, AgentWorkerFrameSchema, type AgentHomeFrame } from '../../src/index.ts'
import { askWhenFree, framesInOrder, LEDGER_BUSY } from '../../src/agentRuns/ledgerFrames.ts'

/*
 * A worker's streams while another connection holds the workspace's worker ledger, as an operator's command does from its own
 * process: a tool connection's first frame waits for the ledger, and a check of the ledger as the workspace's output comes
 * ends the connection as busy; a kept run lost as its stream ends is recorded once the ledger is free; a helper's upload
 * and a file's answer wait for it, the stream unread meanwhile. None throws out of a stream's listener or a timer, which
 * would stop the workspace, and none is said to be the worker's fault.
 */

const busyLedger = () => Object.assign(new Error('database is locked'), { code: 'ERR_SQLITE_ERROR', errcode: 5 })
const busy = (error: unknown) => (error as { errcode?: number }).errcode === 5
const workerId = `wrk_${'1'.repeat(32)}`
const runId = `war_${'2'.repeat(32)}`

/** The worker's side of the gRPC stream, as the workspace's side of it sees it. */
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

/** The workspace's tool server: what the connection reaches, and the socket it is reached on. */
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

it('ends a tool connection as busy when the ledger is busy as the workspace’s output comes, rather than stop the workspace', async () => {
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

const projectId = `proj_${'3'.repeat(32)}`
const kept = { runId, projectId, providerId: 'codex', folderId: `ws_${'4'.repeat(32)}` }
const agentFrame = (payload: MessageInitShape<typeof AgentWorkerFrameSchema>['payload']) =>
  Buffer.from(
    toBinary(AgentWorkerFrameSchema, create(AgentWorkerFrameSchema, { payload } as MessageInitShape<typeof AgentWorkerFrameSchema>)),
  )
const said = (call: Call): ReadonlyArray<AgentHomeFrame['payload']['case']> =>
  call.written.map((bytes) => fromBinary(AgentHomeFrameSchema, bytes).payload.case)

/** A workspace taking up a run its worker kept going, while `held` says whether another connection holds the ledger. */
const takingUp = () => {
  const ledger = { held: false }
  const check = <A>(answer: A) => {
    if (ledger.held) throw busyLedger()
    return answer
  }
  const lost: string[] = []
  const pool = makeAgentWorkerPool(
    {
      bind: () => true,
      permits: () => true,
      permitsRun: () => check(true),
      outstanding: () => [kept],
      begin: () => true,
      finish: () => true,
      busy,
    } satisfies AgentRunLedger,
    undefined,
    { takesKeptRuns: true },
  )
  pool.keepRuns({ wants: () => ({}), taken: () => undefined, lost: (_workerId, run) => void lost.push(check(run)) })
  const call = new Call()
  pool.connect(call as never, `home_${'5'.repeat(32)}`, () => check(workerId))
  call.emit(
    'data',
    agentFrame({
      case: 'hello',
      value: {
        version: 1,
        workerId,
        journalId: `wjn_${'6'.repeat(32)}`,
        capabilities: [{ projectId, providerId: 'codex' }],
        detachedRuns: [runId],
      },
    }),
  )
  expect(said(call)).toEqual(['hello', 'resume'])
  return { ledger, lost, call }
}

it('records a kept run lost as its stream closes once the ledger is free, rather than throw out of the close', async () => {
  const { ledger, lost, call } = takingUp()
  ledger.held = true
  expect(() => call.emit('close')).not.toThrow()
  ledger.held = false
  await vi.waitFor(() => expect(lost).toContain(runId))
})

it('records a kept run lost as a frame busy past its wait ends the stream, rather than throw out of the timer', () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
  try {
    const { ledger, lost, call } = takingUp()
    ledger.held = true
    call.emit('data', agentFrame({ case: 'heartbeat', value: { sequence: 1 } }))
    expect(() => vi.advanceTimersByTime(2_100)).not.toThrow()
    expect(call.errors).toMatchObject([{ code: status.UNAVAILABLE, message: LEDGER_BUSY }])
    expect(lost).toEqual([])
    ledger.held = false
    vi.advanceTimersByTime(1_100)
    expect(lost).toContain(runId)
  } finally {
    vi.useRealTimers()
  }
})

it('sends a helper its skills once the ledger is free, rather than end its run as invalid', async () => {
  let held = false
  let asked = 0
  const sent: string[] = []
  const invalid: string[] = []
  const commands = makeManagedCommands(
    runId,
    true,
    () => {
      if (held) throw busyLedger()
      return true
    },
    async (payload) => void sent.push(payload.case ?? ''),
    (message) => void invalid.push(message),
    () => undefined,
    undefined,
    undefined,
    undefined,
    (error) => busy(error) && ++asked > 0,
  )
  void commands
    .start({
      id: `proc_${'7'.repeat(32)}`,
      directory: '',
      providerId: 'codex',
      skills: [{ path: 'notes/SKILL.md', data: Buffer.from('# Notes'), executable: false }],
      output: () => undefined,
    })
    .catch(() => undefined)
  // Its upload goes on once the start has been asked for: another connection holds the ledger as it begins.
  held = true
  await vi.waitFor(() => expect(asked).toBeGreaterThan(0))
  held = false
  await vi.waitFor(() => expect(sent).toEqual(['helperStart', 'helperSkillsChunk']))
  expect(invalid).toEqual([])
})

it('takes a file’s answer again where the ledger is busy as it asks whether the run still owns it', async () => {
  let permits = 0
  let busyAt = 0
  const processes: WorkerAgentProcess[] = []
  const pool = makeAgentWorkerPool(
    {
      bind: () => true,
      permits: () => true,
      permitsRun: () => {
        if (++permits === busyAt) throw busyLedger()
        return true
      },
      outstanding: () => [kept],
      begin: () => true,
      finish: () => true,
      busy,
    } satisfies AgentRunLedger,
    undefined,
    { takesKeptRuns: true },
  )
  pool.keepRuns({ wants: () => ({}), taken: (_workerId, _run, process) => void processes.push(process), lost: () => undefined })
  const call = new Call()
  pool.connect(call as never, `home_${'5'.repeat(32)}`, () => workerId)
  call.emit(
    'data',
    agentFrame({
      case: 'hello',
      value: {
        version: 1,
        workerId,
        journalId: `wjn_${'6'.repeat(32)}`,
        capabilities: [{ projectId, providerId: 'codex', fileReads: true }],
        detachedRuns: [runId],
      },
    }),
  )
  call.emit('data', agentFrame({ case: 'resumed', value: { runId, workspacePath: '/private/worker/workspace' } }))
  await vi.waitFor(() => expect(processes).toHaveLength(1))
  const read = processes[0]?.readFile
  if (read === undefined) throw new Error('Expected the run to read its files.')
  const reading = read('notes.txt')
  const asked = call.written.at(-1)
  const request = asked === undefined ? undefined : fromBinary(AgentHomeFrameSchema, asked).payload
  if (request?.case !== 'fileRequest') throw new Error('Expected the file asked for.')
  // The frame's own check passes; the next, as its answer asks whether the run still owns its files, meets the busy ledger.
  busyAt = permits + 2
  call.emit('data', agentFrame({ case: 'fileResult', value: { file: request.value.file, unavailable: true } }))
  await expect(reading).rejects.toThrow('The file is unavailable in this worker checkout.')
  expect(permits).toBeGreaterThan(busyAt)
  expect(call.errors).toEqual([])
})

it('leaves a stream unread while a frame waits for the ledger, and reads it again once the frame is taken', async () => {
  let held = true
  const taken: string[] = []
  const flow = {
    paused: false,
    pause() {
      this.paused = true
    },
    resume() {
      this.paused = false
    },
    isPaused() {
      return this.paused
    },
  }
  const frames = framesInOrder(
    (bytes) => {
      frames.before(() => {
        if (held) throw busyLedger()
      })
      taken.push(bytes.toString())
    },
    () => undefined,
    busy,
    flow,
  )
  frames.push(Buffer.from('renew'))
  expect(flow.paused).toBe(true)
  // One the stream had read already waits behind it.
  frames.push(Buffer.from('log'))
  held = false
  await vi.waitFor(() => expect(taken).toEqual(['renew', 'log']))
  expect(flow.paused).toBe(false)
})

it('stops asking the ledger whose certificate it is once the stream asking is cancelled', () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
  try {
    let asked = 0
    const failed: unknown[] = []
    const stop = askWhenFree(
      () => {
        asked += 1
        throw busyLedger()
      },
      () => undefined,
      (error) => void failed.push(error),
      busy,
    )
    vi.advanceTimersByTime(100)
    stop()
    const before = asked
    vi.advanceTimersByTime(3_000)
    expect(asked).toBe(before)
    expect(failed).toEqual([])
  } finally {
    vi.useRealTimers()
  }
})
