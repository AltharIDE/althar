import { X509Certificate } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { duplexPair } from 'node:stream'
import { connect as connectTls, type TLSSocket } from 'node:tls'

import { create, fromBinary, toBinary, type MessageInitShape } from '@bufbuild/protobuf'
import { status, type ServerDuplexStream } from '@grpc/grpc-js'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { bindWorkerHandshake, workerCertificateFingerprint, workerKeyFingerprint } from '../../src/grpc/grpc.ts'
import type { AgentWorkerPool } from '../../src/agentRuns/agentRuns.ts'
import { LEDGER_BUSY } from '../../src/agentRuns/ledgerFrames.ts'
import {
  AgentHomeFrameSchema,
  DiagnosticOutcome,
  HomeFrameSchema,
  ProjectCommandSchema,
  WorkerFrameSchema,
  type HomeFrame,
} from '../../src/index.ts'
import { Call, ended, workspaceId, workerId } from '../agentRuns/worker.ts'

/*
 * The workspace's listener for its workers, past TLS: who a stream's certificate is, the hello, and a diagnostic or a
 * project's command the worker runs for the workspace, on its grant. gRPC's server is a fake that hands each call to the
 * listener's handlers; its mutual TLS is the interop suite's (integration/workerGrpc.ts).
 */

const grpc = vi.hoisted(() => ({
  services: [] as Array<Record<string, (call: unknown) => void>>,
  bind: undefined as Error | undefined,
  shutdowns: 0,
  /** The connections handed to gRPC from elsewhere, past their TLS, and who waits for the next. */
  injected: [] as Array<TLSSocket>,
  onInject: undefined as (() => void) | undefined,
  injectorsGone: 0,
}))

vi.mock('@grpc/grpc-js', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@grpc/grpc-js')>()
  class Server {
    addService(_definition: unknown, handlers: Record<string, (call: unknown) => void>) {
      grpc.services.push(handlers)
    }
    bindAsync(_address: string, _credentials: unknown, bound: (error: Error | null, port: number) => void) {
      bound(grpc.bind ?? null, 4_000)
    }
    forceShutdown() {
      grpc.shutdowns++
    }
    createConnectionInjector(_credentials: unknown) {
      return {
        injectConnection(socket: TLSSocket) {
          grpc.injected.push(socket)
          grpc.onInject?.()
        },
        destroy() {
          grpc.injectorsGone++
        },
      }
    }
  }
  return { ...actual, Server, ServerCredentials: { createSsl: () => ({}), createInsecure: () => ({}) } }
})

/** A worker's certificate its home signed: enrolled by its key, it keeps its identity through one signed again. */
const signed = new X509Certificate(`-----BEGIN CERTIFICATE-----
MIIBeDCCAR2gAwIBAgIUV5zj/a0Z2Qb/xloGGlEv/hpWW5swCgYIKoZIzj0EAwIw
ETEPMA0GA1UEAwwGd29ya2VyMB4XDTI2MTIwNjIzNTU0M1oXDTI2MTIwNzIzNTU0
M1owETEPMA0GA1UEAwwGd29ya2VyMFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE
R+ekNvVYEOSa+wt5q0JEuc3BOt5mVlcdiVA8jmvLbVDcNJEdZ3+e5TJZRy/qJ0HF
SG8vOvOnlzetkwDiHaGKHqNTMFEwHQYDVR0OBBYEFCjiX1yunM1fHHgSRPaIdy4s
Ewk4MB8GA1UdIwQYMBaAFCjiX1yunM1fHHgSRPaIdy4sEwk4MA8GA1UdEwEB/wQF
MAMBAf8wCgYIKoZIzj0EAwIDSQAwRgIhAMuwJ3NCBOymxNobEo0kWVDp4P2p6Re1
RTeBeQHVlBiFAiEA/tveUeWZ0aDVq+YSFG6jwtA9mpabIdGvrbqdf9eLAKk=
-----END CERTIFICATE-----`)
/** A certificate as TLS verified it, enrolled by itself: not one Node reads, which is all the same to the home. */
const certificate = Buffer.from('a worker certificate')

const attemptId = `watt_${'a'.repeat(32)}`
const projectAttempt = `wpr_${'a'.repeat(32)}`
const fence = `wfn_${'b'.repeat(32)}`

/** A gRPC call of a worker, verified by its certificate, or by none. */
class WorkerCall extends Call {
  constructor(private readonly raw: Buffer | null) {
    super()
  }
  getAuthContext() {
    return { sslPeerCertificate: this.raw === null ? undefined : { raw: this.raw } }
  }
}

type WorkerPayload = MessageInitShape<typeof WorkerFrameSchema>['payload']
const say = (call: Call, payload: WorkerPayload) =>
  void call.emit(
    'data',
    Buffer.from(toBinary(WorkerFrameSchema, create(WorkerFrameSchema, { payload } as MessageInitShape<typeof WorkerFrameSchema>))),
  )
const said = (call: Call): ReadonlyArray<HomeFrame['payload']> => call.written.map((bytes) => fromBinary(HomeFrameSchema, bytes).payload)
const kinds = (call: Call) => said(call).map((one) => one.case)
const hello = (call: Call, given: Record<string, unknown> = {}) =>
  say(call, {
    case: 'hello',
    value: {
      workerId,
      minVersion: 1,
      maxVersion: 1,
      acceptsDiagnostics: true,
      renewsDiagnosticLease: true,
      streamsDiagnosticLogs: true,
      acceptsProjectCommands: true,
      ...given,
    },
  })

type Home = Parameters<typeof bindWorkerHandshake>[1]
type Diagnostics = NonNullable<Home['diagnostics']>

/** A workspace listening for its workers, with what a test gives it: its handlers, by the call they take. */
const listening = async (given: Partial<Home> = {}) => {
  grpc.services.length = 0
  const listener = await bindWorkerHandshake('localhost:0', {
    workspaceId,
    certificateAuthorityPem: Buffer.from('authority'),
    certificatePem: Buffer.from('home'),
    privateKeyPem: Buffer.from('key'),
    workerForCertificate: (fingerprint) => (fingerprint === workerCertificateFingerprint(certificate) ? workerId : undefined),
    ...given,
  })
  const [control, agents] = grpc.services
  const open = (handler: (call: ServerDuplexStream<Buffer, Buffer>) => void, raw: Buffer | null = certificate) => {
    const call = new WorkerCall(raw)
    handler(call as never)
    return call
  }
  return {
    listener,
    connect: (raw?: Buffer | null) => open(control!.connect!, raw),
    agents: agents as Record<string, (call: ServerDuplexStream<Buffer, Buffer>) => void> | undefined,
    open,
  }
}

/** A diagnostic the workspace has for the worker, its grants as a test gives them. */
const diagnostics = (given: Partial<Diagnostics> = {}): Diagnostics => ({
  next: () => ({ attemptId, fence, claimableForMs: 5_000 }),
  claim: () => 2_000,
  renew: () => 2_000,
  appendLog: () => true,
  complete: () => true,
  ...given,
})

/** A project's command the workspace has for the worker to run, as a diagnostic is. */
const projectOffer = () => ({
  attemptId: projectAttempt,
  fence,
  claimableForMs: 5_000,
  projectCommand: create(ProjectCommandSchema, { projectId: 'proj_1', commandName: 'test' }),
})

/** A worker's stream with its diagnostic offered and claimed, its grant given. */
const claimed = async (given: Partial<Diagnostics> = {}, project = false) => {
  const home = await listening({
    diagnostics: diagnostics({ ...(project ? { next: projectOffer } : {}), cancellationRequested: () => false, ...given }),
  })
  const call = home.connect()
  hello(call)
  say(call, { case: 'diagnosticClaim', value: { attemptId: project ? projectAttempt : attemptId, fence } })
  return { ...home, call, attempt: project ? projectAttempt : attemptId }
}

afterEach(() => {
  vi.useRealTimers()
  grpc.bind = undefined
  grpc.shutdowns = 0
  grpc.injectorsGone = 0
  for (const socket of grpc.injected.splice(0)) socket.destroy()
  grpc.onInject = undefined
})

describe('the workspace’s listener', () => {
  it('listens with its authority, and stops listening where it can’t bind', async () => {
    const { listener } = await listening()
    expect(listener.port).toBe(4_000)
    listener.close()
    expect(grpc.shutdowns).toBe(1)
    expect(grpc.injectorsGone).toBe(1)
    await expect(listening({ certificateAuthorityPem: Buffer.alloc(0) })).rejects.toThrow(
      'The workspace needs a certificate authority for enrolled workers',
    )
    grpc.bind = new Error('The port is in use.')
    await expect(listening()).rejects.toThrow('The port is in use.')
    expect(grpc.shutdowns).toBe(2)
  })

  it('serves a worker’s agent streams only where the workspace runs agents on workers', async () => {
    expect((await listening()).agents).toBeUndefined()
    expect(Object.keys((await listening({ agentWorkers: {} as AgentWorkerPool })).agents!)).toEqual([
      'runAgent',
      'agentTools',
      'agentPreview',
    ])
  })
})

describe('a worker’s control stream', () => {
  it('answers an enrolled worker’s hello, and ends where there is nothing for it to run', async () => {
    const { connect } = await listening()
    const call = connect()
    hello(call)
    expect(said(call)[0]).toMatchObject({ case: 'hello', value: { homeId: workspaceId, workerId, version: 1, supportsDiagnostics: false } })
    expect(call.ended).toBe(true)
  })

  it('knows a worker its home signed again by its key', async () => {
    const der = Buffer.from(signed.raw)
    const key = workerKeyFingerprint(signed.publicKey.export({ type: 'spki', format: 'der' }))
    const { connect } = await listening({ workerForCertificate: (fingerprint) => (fingerprint === key ? workerId : undefined) })
    const call = connect(der)
    hello(call)
    expect(kinds(call)).toEqual(['hello'])
  })

  it('ends for a worker that isn’t verified, isn’t enrolled, or says it is another', async () => {
    const { connect } = await listening()
    expect(ended(connect(null))).toEqual([{ code: status.UNAUTHENTICATED, message: 'A verified worker certificate is required' }])
    const stranger = connect(Buffer.from('another certificate'))
    hello(stranger)
    expect(ended(stranger)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled' }])
    const other = connect()
    hello(other, { workerId: `wrk_${'9'.repeat(32)}` })
    expect(ended(other)).toEqual([{ code: status.PERMISSION_DENIED, message: 'WrongWorker' }])
    const ahead = connect()
    hello(ahead, { minVersion: 3, maxVersion: 3 })
    expect(ended(ahead)[0]?.code).toBe(status.INVALID_ARGUMENT)
  })

  it('ends where the worker is unenrolled mid-stream, says nothing in five seconds, or ends before it finished', async () => {
    let enrolled: string | undefined = workerId
    const { connect } = await listening({ workerForCertificate: () => enrolled, diagnostics: diagnostics() })
    const removed = connect()
    hello(removed)
    enrolled = undefined
    say(removed, { case: 'diagnosticClaim', value: { attemptId, fence } })
    expect(ended(removed)).toEqual([{ code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled' }])
    enrolled = workerId
    vi.useFakeTimers()
    const silent = connect()
    vi.advanceTimersByTime(5_000)
    expect(ended(silent)).toEqual([{ code: status.DEADLINE_EXCEEDED, message: 'The worker did not finish the protocol exchange' }])
    vi.useRealTimers()
    const early = connect()
    early.emit('end')
    expect(ended(early)).toEqual([{ code: status.INVALID_ARGUMENT, message: 'The worker exchange ended before completion' }])
  })

  it('ends, not the workspace, where the ledger is busy past its wait or fails', async () => {
    const busyError = new Error('The ledger is busy.')
    const busy = (error: unknown) => error === busyError
    let answer = () => 2_000
    const { connect } = await listening({ busy, diagnostics: diagnostics({ claim: () => answer() }) })
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
    const waited = connect()
    hello(waited)
    answer = () => {
      throw busyError
    }
    say(waited, { case: 'diagnosticClaim', value: { attemptId, fence } })
    await vi.advanceTimersByTimeAsync(2_100)
    expect(ended(waited)).toEqual([{ code: status.UNAVAILABLE, message: LEDGER_BUSY }])
    vi.useRealTimers()
    const failed = connect()
    hello(failed)
    answer = () => {
      throw new Error('disk I/O error')
    }
    say(failed, { case: 'diagnosticClaim', value: { attemptId, fence } })
    expect(ended(failed)).toEqual([{ code: status.INTERNAL, message: 'Could not complete the worker exchange' }])
  })
})

describe('a diagnostic on a worker', () => {
  it('is offered, claimed, renewed, logged and finished on its grant', async () => {
    const logs: string[] = []
    const results: DiagnosticOutcome[] = []
    const { call } = await claimed({
      appendLog: (_worker, chunk) => (logs.push(Buffer.from(chunk.output).toString()), true),
      complete: (_worker, result) => (results.push(result.outcome), true),
    })
    expect(kinds(call)).toEqual(['hello', 'diagnosticOffer', 'diagnosticStart'])
    expect(said(call)[2]).toMatchObject({ value: { attemptId, fence, runForMs: 2_000 } })
    say(call, { case: 'diagnosticRenew', value: { attemptId, fence, sequence: 1 } })
    expect(said(call)[3]).toMatchObject({ case: 'diagnosticLease', value: { sequence: 1, runForMs: 2_000 } })
    say(call, { case: 'diagnosticLog', value: { attemptId, fence, offset: 0, output: Buffer.from('ok') } })
    say(call, { case: 'diagnosticResult', value: { attemptId, fence, outcome: DiagnosticOutcome.SUCCEEDED, output: Buffer.from('ok') } })
    expect([logs, results, call.ended, ended(call)]).toEqual([['ok'], [DiagnosticOutcome.SUCCEEDED], true, []])
  })

  it('is one exchange at a time for a worker', async () => {
    const { connect } = await listening({ diagnostics: diagnostics() })
    hello(connect())
    const second = connect()
    hello(second)
    expect(ended(second)).toEqual([{ code: status.ALREADY_EXISTS, message: 'This worker already has an active exchange' }])
  })

  it('runs a project’s command only on a worker that takes them, with a minute to run it', async () => {
    const { connect } = await listening({ diagnostics: diagnostics({ next: projectOffer }) })
    const older = connect()
    hello(older, { acceptsProjectCommands: false })
    expect(ended(older)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'This worker does not support project commands' }])
    const { call } = await claimed({}, true)
    for (let sequence = 1; sequence <= 3; sequence++)
      say(call, { case: 'diagnosticRenew', value: { attemptId: projectAttempt, fence, sequence } })
    say(call, { case: 'diagnosticResult', value: { attemptId: projectAttempt, fence, outcome: DiagnosticOutcome.CANCELLED } })
    expect(ended(call)).toEqual([])
    expect(call.ended).toBe(true)
  })

  it('is cancelled at its renewal where the person cancelled the project’s command', async () => {
    let cancelled = false
    const { call } = await claimed({ cancellationRequested: () => cancelled }, true)
    cancelled = true
    say(call, { case: 'diagnosticRenew', value: { attemptId: projectAttempt, fence, sequence: 1 } })
    expect(said(call).at(-1)).toMatchObject({ case: 'diagnosticLease', value: { sequence: 1, runForMs: 0 } })
    say(call, { case: 'diagnosticRenew', value: { attemptId: projectAttempt, fence, sequence: 2 } })
    expect(ended(call)).toEqual([
      { code: status.FAILED_PRECONDITION, message: 'There is no current execution lease to renew on this stream' },
    ])
    let renewed = 2_000
    const late = await claimed({ cancellationRequested: () => renewed === 0, renew: () => renewed }, true)
    renewed = 0
    say(late.call, { case: 'diagnosticRenew', value: { attemptId: projectAttempt, fence, sequence: 1 } })
    expect(said(late.call).at(-1)).toMatchObject({ case: 'diagnosticLease', value: { runForMs: 0 } })
  })

  it('ends where the worker steps outside its offer and grant', async () => {
    const refused = async (frames: ReadonlyArray<WorkerPayload>, given: Partial<Diagnostics> = {}, project = false) => {
      const { call } = await claimed(given, project)
      for (const one of frames) say(call, one)
      return ended(call)
    }
    const renew = (sequence: number, id = attemptId): WorkerPayload => ({
      case: 'diagnosticRenew',
      value: { attemptId: id, fence, sequence },
    })
    const log = (output: Uint8Array, offset = 0): WorkerPayload => ({ case: 'diagnosticLog', value: { attemptId, fence, offset, output } })
    const result = (value: Record<string, unknown>): WorkerPayload => ({ case: 'diagnosticResult', value: { attemptId, fence, ...value } })
    const of = (code: status, message: string) => [{ code, message }]
    expect(await refused([{ case: 'diagnosticClaim', value: { attemptId, fence: `wfn_${'c'.repeat(32)}` } }])).toEqual(
      of(status.PERMISSION_DENIED, 'This stream does not own the attempt and fence'),
    )
    expect(await refused([{ case: 'hello', value: { workerId } }])).toEqual(
      of(status.PERMISSION_DENIED, 'This stream does not own the attempt and fence'),
    )
    expect(await refused([{ case: 'diagnosticClaim', value: { attemptId, fence } }])).toEqual(
      of(status.FAILED_PRECONDITION, 'This attempt cannot start again'),
    )
    expect(await refused([], { claim: () => 0 })).toEqual(of(status.FAILED_PRECONDITION, 'The start lease is no longer available'))
    const noLease = of(status.FAILED_PRECONDITION, 'There is no current execution lease to renew on this stream')
    expect(await refused([renew(2)])).toEqual(noLease)
    expect(await refused([renew(1), renew(1)])).toEqual(noLease)
    expect(await refused(Array.from({ length: 9 }, (_, at) => renew(at + 1)))).toEqual(noLease)
    expect(await refused([renew(1)], { renew: () => 0 })).toEqual(of(status.FAILED_PRECONDITION, 'The execution lease has expired'))
    const tooLarge = of(status.INVALID_ARGUMENT, 'The diagnostic log chunk exceeds its size limit')
    expect(await refused([log(new Uint8Array())])).toEqual(tooLarge)
    expect(await refused([log(new Uint8Array(257))])).toEqual(tooLarge)
    expect(await refused([log(new Uint8Array(1), 1_024)])).toEqual(tooLarge)
    expect(await refused(Array.from({ length: 17 }, (_, at) => log(new Uint8Array(1), at)))).toEqual(tooLarge)
    expect(await refused([log(new Uint8Array(1))], { appendLog: () => false })).toEqual(
      of(status.FAILED_PRECONDITION, 'The diagnostic log cursor or lease is no longer current'),
    )
    const invalid = of(status.INVALID_ARGUMENT, 'The worker returned an invalid diagnostic result')
    expect(await refused([result({ outcome: DiagnosticOutcome.CANCELLED })])).toEqual(invalid)
    expect(await refused([result({ outcome: DiagnosticOutcome.UNSPECIFIED })])).toEqual(invalid)
    expect(await refused([result({ outcome: DiagnosticOutcome.UNKNOWN, output: Buffer.from('x') })])).toEqual(invalid)
    expect(await refused([result({ outcome: DiagnosticOutcome.FAILED, output: new Uint8Array(1_025) })])).toEqual(invalid)
    expect(await refused([result({ outcome: DiagnosticOutcome.FAILED })], { complete: () => false })).toEqual(
      of(status.FAILED_PRECONDITION, 'The attempt is no longer active'),
    )
  })

  it('has no renewals or logs where the worker or workspace takes none, and none past its grant', async () => {
    const { next, claim, complete } = diagnostics()
    const { connect } = await listening({ diagnostics: { next, claim, complete } })
    const call = connect()
    hello(call)
    say(call, { case: 'diagnosticClaim', value: { attemptId, fence } })
    expect(said(call).at(-1)).toMatchObject({ case: 'diagnosticStart', value: { runForMs: 2_000 } })
    say(call, { case: 'diagnosticLog', value: { attemptId, fence, offset: 0, output: Buffer.from('x') } })
    expect(ended(call)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'This stream has no live grant for diagnostic logs' }])
    vi.useFakeTimers({ toFake: ['performance'] })
    const { call: spent } = await claimed()
    vi.advanceTimersByTime(3_000)
    say(spent, { case: 'diagnosticRenew', value: { attemptId, fence, sequence: 1 } })
    expect(ended(spent)).toEqual([
      { code: status.FAILED_PRECONDITION, message: 'There is no current execution lease to renew on this stream' },
    ])
    const { call: limited } = await claimed({ renew: () => 2_000 })
    for (let sequence = 1; sequence <= 2; sequence++) {
      vi.advanceTimersByTime(1_500)
      say(limited, { case: 'diagnosticRenew', value: { attemptId, fence, sequence } })
    }
    expect(ended(limited)).toEqual([{ code: status.FAILED_PRECONDITION, message: 'The diagnostic has reached its execution limit' }])
  })

  it('lets the worker go where it closes its stream', async () => {
    const { call, connect } = await claimed()
    call.emit('cancelled')
    const again = connect()
    hello(again)
    expect(kinds(again)).toEqual(['hello', 'diagnosticOffer'])
    again.emit('close')
    const third = connect()
    hello(third)
    expect(ended(third)).toEqual([])
  })
})

describe('a worker’s agent streams', () => {
  const pool = () => {
    const connected: Array<[string, () => string | undefined]> = []
    const previews: Array<() => string | undefined> = []
    const agentWorkers = {
      connect: (_call: unknown, home: string, enrolled: () => string | undefined) => void connected.push([home, enrolled]),
      connectPreview: (_call: unknown, enrolled: () => string | undefined) => void previews.push(enrolled),
    } as unknown as AgentWorkerPool
    return { agentWorkers, connected, previews }
  }

  it('go to the pool for an enrolled worker', async () => {
    const { agentWorkers, connected, previews } = pool()
    const { agents, open } = await listening({ agentWorkers })
    open(agents!.runAgent!)
    open(agents!.agentPreview!)
    expect(connected.map(([home, enrolled]) => [home, enrolled()])).toEqual([[workspaceId, workerId]])
    expect(previews.map((enrolled) => enrolled())).toEqual([workerId])
  })

  it('end for a worker that isn’t verified or enrolled, and tell one the person removed', async () => {
    const { agentWorkers, connected } = pool()
    const removed = workerCertificateFingerprint(Buffer.from('a removed worker'))
    const { agents, open } = await listening({ agentWorkers, workerRemoved: (fingerprint) => fingerprint === removed })
    for (const handler of ['runAgent', 'agentTools', 'agentPreview'])
      expect(ended(open(agents![handler]!, null))).toEqual([
        { code: status.UNAUTHENTICATED, message: 'A verified worker certificate is required' },
      ])
    expect(ended(open(agents!.runAgent!, Buffer.from('another certificate')))).toEqual([
      { code: status.UNAUTHENTICATED, message: 'The worker certificate is not enrolled' },
    ])
    const gone = open(agents!.runAgent!, Buffer.from('a removed worker'))
    expect(gone.written.map((bytes) => fromBinary(AgentHomeFrameSchema, bytes).payload.case)).toEqual(['removed'])
    expect(gone.ended).toBe(true)
    const resigned = await listening({
      agentWorkers,
      workerRemoved: (fingerprint) => fingerprint === workerKeyFingerprint(signed.publicKey.export({ type: 'spki', format: 'der' })),
    })
    expect(resigned.open(resigned.agents!.runAgent!, Buffer.from(signed.raw)).ended).toBe(true)
    expect(connected).toEqual([])
  })

  it('end where the ledger can’t say whose certificate it is', async () => {
    const busyError = new Error('The ledger is busy.')
    const { agentWorkers } = pool()
    const { agents, open } = await listening({
      agentWorkers,
      busy: (error) => error === busyError,
      workerForCertificate: () => {
        throw new Error('disk I/O error')
      },
    })
    expect(ended(open(agents!.runAgent!))).toEqual([{ code: status.INTERNAL, message: 'Could not check the worker certificate' }])
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] })
    const busy = await listening({
      agentWorkers,
      busy: (error) => error === busyError,
      workerForCertificate: () => {
        throw busyError
      },
    })
    const waited = busy.open(busy.agents!.runAgent!)
    vi.advanceTimersByTime(2_100)
    expect(ended(waited)).toEqual([{ code: status.UNAVAILABLE, message: LEDGER_BUSY }])
    const cancelled = busy.open(busy.agents!.runAgent!)
    cancelled.emit('cancelled')
    vi.advanceTimersByTime(2_100)
    expect(ended(cancelled)).toEqual([])
  })
})

describe('a worker’s connection brought from elsewhere', () => {
  // Real TLS, over a pair of streams in memory: one certificate, its own authority, is the workspace's and the worker's.
  const fixture = {
    certificate: readFileSync(new URL('../fixtures/tls/certificate.pem', import.meta.url)),
    key: readFileSync(new URL('../fixtures/tls/key.pem', import.meta.url)),
  }
  const raw = new X509Certificate(fixture.certificate).raw
  /** Each worker's side of its TLS, let go after its test. */
  const workers: Array<TLSSocket> = []
  afterEach(() => {
    for (const worker of workers.splice(0)) worker.destroy()
  })

  /** A workspace with the fixture's authority, certificate and key, and a worker's connection to it handed to its listener. */
  const handed = async ({ enrolled = true, signed = true } = {}) => {
    const { listener } = await listening({
      certificateAuthorityPem: fixture.certificate,
      certificatePem: fixture.certificate,
      privateKeyPem: fixture.key,
      workerForCertificate: (fingerprint) => (enrolled && fingerprint === workerCertificateFingerprint(raw) ? workerId : undefined),
    })
    const [connection, far] = duplexPair()
    let verified = 0
    listener.inject(connection, () => verified++)
    const worker = connectTls({
      socket: far,
      ca: fixture.certificate,
      servername: 'localhost',
      ALPNProtocols: ['h2'],
      ...(signed ? { cert: fixture.certificate, key: fixture.key } : {}),
    }).on('error', () => undefined)
    workers.push(worker)
    return { connection, verified: () => verified }
  }
  const injection = () => new Promise<void>((resolve) => (grpc.onInject = resolve))
  const closed = (socket: { once: (event: 'close', listener: () => void) => unknown }) =>
    new Promise<void>((resolve) => void socket.once('close', resolve))

  it('takes a worker the workspace has through mutual TLS, says it is through, and hands it to gRPC with its certificate', async () => {
    const injected = injection()
    const { verified } = await handed()
    await injected
    expect(verified()).toBe(1)
    expect(grpc.injected).toHaveLength(1)
    expect(grpc.injected[0]?.alpnProtocol).toBe('h2')
    expect(grpc.injected[0]?.getPeerCertificate().raw.equals(raw)).toBe(true)
  })

  it('answers a worker its authority signed that the workspace no longer has, but never says it is through', async () => {
    const injected = injection()
    const { verified } = await handed({ enrolled: false })
    await injected
    expect(grpc.injected).toHaveLength(1)
    expect(verified()).toBe(0)
  })

  it('lets its TLS go as the connection it came on closes', async () => {
    const injected = injection()
    const { connection } = await handed()
    await injected
    const gone = closed(grpc.injected[0]!)
    connection.destroy()
    await gone
    expect(grpc.injected[0]?.destroyed).toBe(true)
  })

  it('lets a connection with no certificate go before gRPC hears of it', async () => {
    const { connection, verified } = await handed({ signed: false })
    await closed(connection)
    expect(grpc.injected).toEqual([])
    expect(verified()).toBe(0)
  })
})
