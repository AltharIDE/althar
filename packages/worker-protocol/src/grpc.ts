import { createHash, randomUUID, X509Certificate } from 'node:crypto'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { Server, ServerCredentials, status, type MethodDefinition, type ServerDuplexStream } from '@grpc/grpc-js'
import { removedFrame, runAgentMethod, type AgentWorkerPool } from './agentRuns.ts'
import { agentToolsMethod, connectAgentTools } from './agentTools.ts'
import { agentPreviewMethod } from './agentPreviews.ts'
import {
  DiagnosticOutcome,
  DiagnosticLeaseSchema,
  DiagnosticOfferSchema,
  DiagnosticStartSchema,
  HomeFrameSchema,
  MAX_HELLO_BYTES,
  WorkerControlService,
  WorkerFrameSchema,
  WorkerHandshakeError,
  negotiateWorkerHello,
  validWorkerProtocolId,
  type DiagnosticLog,
  type DiagnosticOffer,
  type DiagnosticResult,
  type HomeFrame,
} from './index.ts'

const identity = (value: Buffer): Buffer => value
const connect: MethodDefinition<Buffer, Buffer> = {
  path: `/${WorkerControlService.typeName}/${WorkerControlService.method.connect.name}`,
  requestStream: true,
  responseStream: true,
  requestSerialize: identity,
  requestDeserialize: identity,
  responseSerialize: identity,
  responseDeserialize: identity,
}

interface HomeWorkerTransport {
  readonly homeId: string
  readonly certificateAuthorityPem: Buffer
  readonly certificatePem: Buffer
  readonly privateKeyPem: Buffer
  /** Look up a currently enrolled worker by SHA-256 of its verified certificate in DER format. */
  readonly workerForCertificate: (fingerprint: string) => string | undefined
  /** Whether the person removed the worker of this fingerprint, and it hasn't been added again since. */
  readonly workerRemoved?: (fingerprint: string) => boolean
  /**
   * Whether a call failed only because another connection held the ledger for a moment, as an operator's command does
   * from its own process: the frame is taken again shortly, rather than end the exchange and a run it granted with it.
   */
  readonly busy?: (error: unknown) => boolean
  readonly agentWorkers?: AgentWorkerPool
  readonly diagnostics?: {
    readonly cancellationRequested?: (workerId: string, attemptId: string, fence: string) => boolean
    readonly next: (workerId: string, supportsProjectCommands?: boolean) => Omit<DiagnosticOffer, '$typeName'> | undefined
    readonly claim: (workerId: string, attemptId: string, fence: string, maximumMs?: number) => number
    readonly renew?: (workerId: string, attemptId: string, fence: string, maximumMs: number) => number
    readonly appendLog?: (workerId: string, chunk: DiagnosticLog) => boolean
    readonly complete: (workerId: string, result: DiagnosticResult) => boolean
  }
}

export const MAX_DIAGNOSTIC_OUTPUT = 1024
export const MAX_PROJECT_LOG_BYTES = 64 * 1024
export const MAX_DIAGNOSTIC_LOG_CHUNK = 256
export const DIAGNOSTIC_LEASE_MS = 15_000
export const DIAGNOSTIC_RENEWAL_MS = 2_000
export const PROJECT_RUNTIME_MS = 60_000
const DIAGNOSTIC_RUNTIME_MS = 3_000
const MAX_DIAGNOSTIC_RENEWALS = 8
const MAX_DIAGNOSTIC_LOG_CHUNKS = 16
const MAX_PROJECT_LOG_CHUNKS = 1024
/** As often as an operator's command asks a busy ledger again. */
const LEDGER_RETRY_MS = 25
const frame = (payload: HomeFrame['payload']) => Buffer.from(toBinary(HomeFrameSchema, create(HomeFrameSchema, { payload })))

export const workerCertificateFingerprint = (der: Uint8Array): string => createHash('sha256').update(der).digest('hex')
/**
 * A worker's own key, as a home that signs its workers' certificates enrolls it: its public key (SPKI DER), so the same
 * worker keeps its identity through a certificate signed again. Its home's authority must still have signed the certificate.
 */
export const workerKeyFingerprint = (spki: Uint8Array): string => `key:${createHash('sha256').update(spki).digest('hex')}`

/** The enrolled worker a verified peer certificate is: by the certificate itself, or by the key its home signed. */
const enrolledBy = (home: Pick<HomeWorkerTransport, 'workerForCertificate'>, raw: Buffer): (() => string | undefined) => {
  const certificate = workerCertificateFingerprint(raw)
  let key: string | undefined
  try {
    key = workerKeyFingerprint(new X509Certificate(raw).publicKey.export({ type: 'spki', format: 'der' }))
  } catch {
    key = undefined
  }
  return () => home.workerForCertificate(certificate) ?? (key === undefined ? undefined : home.workerForCertificate(key))
}

/** Whether the person removed the worker a verified peer certificate is, by the certificate or by its key. */
const removedBy = (home: Pick<HomeWorkerTransport, 'workerRemoved'>, raw: Buffer): boolean => {
  if (home.workerRemoved === undefined) return false
  if (home.workerRemoved(workerCertificateFingerprint(raw))) return true
  try {
    return home.workerRemoved(workerKeyFingerprint(new X509Certificate(raw).publicKey.export({ type: 'spki', format: 'der' })))
  } catch {
    return false
  }
}

const fail = (call: ServerDuplexStream<Buffer, Buffer>, code: status, message: string): void => {
  call.emit('error', Object.assign(new Error(message), { code }))
}

/** Start the worker handshake listener with mutual TLS and explicit enrollment. */
export const bindWorkerHandshake = async (address: string, home: HomeWorkerTransport): Promise<{ port: number; close: () => void }> => {
  if (home.certificateAuthorityPem.length === 0) throw new Error('The home needs a certificate authority for enrolled workers')
  const credentials = ServerCredentials.createSsl(
    home.certificateAuthorityPem,
    [{ cert_chain: home.certificatePem, private_key: home.privateKeyPem }],
    true,
  )
  const server = new Server({
    'grpc.max_receive_message_length': MAX_HELLO_BYTES,
    'grpc.max_send_message_length': MAX_HELLO_BYTES,
    'grpc.max_concurrent_streams': 12,
  })
  const connected = new Set<string>()
  server.addService(
    { connect },
    {
      connect(call: ServerDuplexStream<Buffer, Buffer>) {
        const peer = call.getAuthContext().sslPeerCertificate
        if (!peer) {
          fail(call, status.UNAUTHENTICATED, 'A verified worker certificate is required')
          return
        }
        const enrolledNow = enrolledBy(home, peer.raw)
        let workerId: string | undefined
        let ownsStream = false
        let offer: Omit<DiagnosticOffer, '$typeName'> | undefined
        let askedToStart = false
        let supportsRenewal = false
        let supportsLogs = false
        let logChunks = 0
        let cancellationSent = false
        let execution: { until: number; budget: number; sequence: number } | undefined
        let finished = false
        // The worker's frames in the order they came, and `undefined` once it ended its side; the first waits while the ledger is busy.
        const waiting: Array<Buffer | undefined> = []
        let retry: ReturnType<typeof setTimeout> | undefined
        let busySince: number | undefined
        const reject = (code: status, message: string): void => {
          if (finished) return
          finished = true
          fail(call, code, message)
        }
        const finish = (): void => {
          finished = true
          release()
          call.end()
        }
        const expired = (): void => reject(status.DEADLINE_EXCEEDED, 'The worker did not finish the protocol exchange')
        let timer = setTimeout(expired, 5_000)
        const clear = (): void => clearTimeout(timer)
        const release = (): void => {
          clear()
          clearTimeout(retry)
          if (ownsStream && workerId !== undefined) connected.delete(workerId)
          ownsStream = false
        }
        call.once('cancelled', () => {
          finished = true
          release()
        })
        call.once('close', release)
        call.once('error', release)
        const receive = (bytes: Buffer): void => {
          if (finished) return
          const hello = workerId === undefined
          try {
            const enrolled = enrolledNow()
            if (!enrolled || (workerId !== undefined && workerId !== enrolled)) {
              reject(status.UNAUTHENTICATED, 'The worker certificate is not enrolled')
              return
            }
            const diagnostics = home.diagnostics
            if (workerId === undefined) {
              workerId = enrolled
              const reply = negotiateWorkerHello(
                bytes,
                { homeId: home.homeId, workerId, sessionId: `wsn_${randomUUID().replaceAll('-', '')}` },
                diagnostics !== undefined,
                diagnostics?.renew !== undefined,
                diagnostics?.appendLog !== undefined,
                diagnostics?.cancellationRequested !== undefined,
              )
              call.write(Buffer.from(toBinary(HomeFrameSchema, reply)))
              if (reply.payload.case === 'hello' && reply.payload.value.supportsDiagnostics) {
                supportsRenewal = reply.payload.value.supportsDiagnosticLeaseRenewal
                supportsLogs = reply.payload.value.supportsDiagnosticLogs
                if (connected.has(workerId)) return reject(status.ALREADY_EXISTS, 'This worker already has an active exchange')
                connected.add(workerId)
                ownsStream = true
                offer = diagnostics?.next(workerId, reply.payload.value.supportsProjectCommands)
                if (offer?.projectCommand !== undefined && !reply.payload.value.supportsProjectCommands)
                  return reject(status.FAILED_PRECONDITION, 'This worker does not support project commands')
              }
              if (offer === undefined) return finish()
              clear()
              timer = setTimeout(expired, DIAGNOSTIC_LEASE_MS + 5_000 + (offer.projectCommand === undefined ? 0 : PROJECT_RUNTIME_MS))
              call.write(frame({ case: 'diagnosticOffer', value: create(DiagnosticOfferSchema, offer) }))
              return
            }
            const payload = fromBinary(WorkerFrameSchema, bytes, { readUnknownFields: false }).payload
            if (
              offer === undefined ||
              diagnostics === undefined ||
              (payload.case !== 'diagnosticClaim' &&
                payload.case !== 'diagnosticRenew' &&
                payload.case !== 'diagnosticLog' &&
                payload.case !== 'diagnosticResult') ||
              payload.value.attemptId !== offer.attemptId ||
              payload.value.fence !== offer.fence
            ) {
              return reject(status.PERMISSION_DENIED, 'This stream does not own the attempt and fence')
            }
            if (payload.case === 'diagnosticClaim') {
              if (askedToStart || offer.claimableForMs === 0) return reject(status.FAILED_PRECONDITION, 'This attempt cannot start again')
              const { attemptId, fence } = offer
              const at = performance.now()
              const runForMs = diagnostics.claim(workerId, attemptId, fence, supportsRenewal ? DIAGNOSTIC_RENEWAL_MS : undefined)
              askedToStart = true
              if (runForMs === 0) return reject(status.FAILED_PRECONDITION, 'The start lease is no longer available')
              if (supportsRenewal)
                execution = {
                  until: at + runForMs,
                  budget: at + (offer.projectCommand === undefined ? DIAGNOSTIC_RUNTIME_MS : PROJECT_RUNTIME_MS),
                  sequence: 0,
                }
              call.write(frame({ case: 'diagnosticStart', value: create(DiagnosticStartSchema, { attemptId, fence, runForMs }) }))
              return
            }
            if (payload.case === 'diagnosticRenew') {
              const { attemptId, fence, sequence } = payload.value
              const at = performance.now()
              if (
                execution === undefined ||
                cancellationSent ||
                sequence !== execution.sequence + 1 ||
                sequence > (offer.projectCommand === undefined ? MAX_DIAGNOSTIC_RENEWALS : PROJECT_RUNTIME_MS / 250) ||
                at >= execution.until
              ) {
                return reject(status.FAILED_PRECONDITION, 'There is no current execution lease to renew on this stream')
              }
              const project = offer.projectCommand !== undefined
              const worker = workerId
              const sendCancellation = () => {
                if (!project || !diagnostics.cancellationRequested?.(worker, attemptId, fence)) return false
                cancellationSent = true
                call.write(
                  frame({ case: 'diagnosticLease', value: create(DiagnosticLeaseSchema, { attemptId, fence, sequence, runForMs: 0 }) }),
                )
                return true
              }
              if (sendCancellation()) return
              const maximumMs = Math.min(DIAGNOSTIC_RENEWAL_MS, Math.floor(execution.budget - at))
              if (maximumMs <= 0) return reject(status.FAILED_PRECONDITION, 'The diagnostic has reached its execution limit')
              const runForMs = diagnostics.renew?.(workerId, attemptId, fence, maximumMs) ?? 0
              if (runForMs === 0) {
                if (sendCancellation()) return
                return reject(status.FAILED_PRECONDITION, 'The execution lease has expired')
              }
              execution = { ...execution, until: at + runForMs, sequence }
              call.write(frame({ case: 'diagnosticLease', value: create(DiagnosticLeaseSchema, { attemptId, fence, sequence, runForMs }) }))
              return
            }
            if (payload.case === 'diagnosticLog') {
              if (!supportsLogs || execution === undefined || performance.now() >= execution.until) {
                return reject(status.FAILED_PRECONDITION, 'This stream has no live grant for diagnostic logs')
              }
              const chunk = payload.value
              if (
                logChunks >= (offer.projectCommand === undefined ? MAX_DIAGNOSTIC_LOG_CHUNKS : MAX_PROJECT_LOG_CHUNKS) ||
                chunk.output.length === 0 ||
                chunk.output.length > MAX_DIAGNOSTIC_LOG_CHUNK ||
                chunk.offset + chunk.output.length > (offer.projectCommand === undefined ? MAX_DIAGNOSTIC_OUTPUT : MAX_PROJECT_LOG_BYTES)
              ) {
                return reject(status.INVALID_ARGUMENT, 'The diagnostic log chunk exceeds its size limit')
              }
              if (!diagnostics.appendLog?.(workerId, chunk)) {
                return reject(status.FAILED_PRECONDITION, 'The diagnostic log cursor or lease is no longer current')
              }
              logChunks += 1
              return
            }
            const result = payload.value
            if (
              !validWorkerProtocolId(result.attemptId, offer.projectCommand === undefined ? 'watt_' : 'wpr_') ||
              !validWorkerProtocolId(result.fence, 'wfn_') ||
              !(
                [DiagnosticOutcome.SUCCEEDED, DiagnosticOutcome.FAILED, DiagnosticOutcome.UNKNOWN].some(
                  (outcome) => outcome === result.outcome,
                ) ||
                (offer.projectCommand !== undefined && result.outcome === DiagnosticOutcome.CANCELLED)
              ) ||
              result.output.length > MAX_DIAGNOSTIC_OUTPUT ||
              (result.outcome === DiagnosticOutcome.UNKNOWN && result.output.length !== 0)
            ) {
              return reject(status.INVALID_ARGUMENT, 'The worker returned an invalid diagnostic result')
            }
            if (!diagnostics.complete(workerId, result)) return reject(status.FAILED_PRECONDITION, 'The attempt is no longer active')
            return finish()
          } catch (error) {
            if (error instanceof WorkerHandshakeError) {
              const code = error.reason === 'WrongWorker' ? status.PERMISSION_DENIED : status.INVALID_ARGUMENT
              reject(code, error.message)
              return
            }
            // After the hello, a frame changes nothing before the ledger has answered it: one the ledger was busy for is
            // taken again shortly, off the event loop, for as long as a grant lasts. Its own checks still end a grant that
            // ran out meanwhile.
            if (!hello && home.busy?.(error) && performance.now() - (busySince ??= performance.now()) < DIAGNOSTIC_RENEWAL_MS) {
              retry = setTimeout(take, LEDGER_RETRY_MS)
              return
            }
            reject(status.INTERNAL, 'Could not complete the worker exchange')
          }
        }
        const take = (): void => {
          retry = undefined
          while (!finished && waiting.length > 0) {
            const bytes = waiting[0]
            if (bytes === undefined) return reject(status.INVALID_ARGUMENT, 'The worker exchange ended before completion')
            receive(bytes)
            if (retry !== undefined) return
            waiting.shift()
            busySince = undefined
          }
        }
        // In order: frames that come while one waits for the ledger wait behind it.
        call.on('data', (bytes: Buffer) => {
          waiting.push(bytes)
          if (retry === undefined) take()
        })
        call.once('end', () => {
          waiting.push(undefined)
          if (retry === undefined) take()
        })
      },
    },
  )
  const { agentWorkers } = home
  if (agentWorkers !== undefined) {
    server.addService(
      { runAgent: runAgentMethod, agentTools: agentToolsMethod, agentPreview: agentPreviewMethod },
      {
        runAgent(call: ServerDuplexStream<Buffer, Buffer>) {
          const peer = call.getAuthContext().sslPeerCertificate
          if (!peer) return fail(call, status.UNAUTHENTICATED, 'A verified worker certificate is required')
          const enrolledNow = enrolledBy(home, peer.raw)
          if (!enrolledNow()) {
            // Removed while it was away: it hears so in place of a hello, and takes itself off its computer.
            if (removedBy(home, peer.raw)) {
              call.write(removedFrame(), () => call.end())
              return
            }
            return fail(call, status.UNAUTHENTICATED, 'The worker certificate is not enrolled')
          }
          agentWorkers.connect(call, home.homeId, enrolledNow)
        },
        agentTools(call: ServerDuplexStream<Buffer, Buffer>) {
          const peer = call.getAuthContext().sslPeerCertificate
          if (!peer) return fail(call, status.UNAUTHENTICATED, 'A verified worker certificate is required')
          connectAgentTools(call, agentWorkers, enrolledBy(home, peer.raw))
        },
        agentPreview(call: ServerDuplexStream<Buffer, Buffer>) {
          const peer = call.getAuthContext().sslPeerCertificate
          if (!peer) return fail(call, status.UNAUTHENTICATED, 'A verified worker certificate is required')
          agentWorkers.connectPreview(call, enrolledBy(home, peer.raw))
        },
      },
    )
  }
  try {
    const port = await new Promise<number>((resolve, reject) => {
      server.bindAsync(address, credentials, (error, bound) => {
        if (error) reject(error)
        else resolve(bound)
      })
    })
    return { port, close: () => server.forceShutdown() }
  } catch (error) {
    server.forceShutdown()
    throw error
  }
}
