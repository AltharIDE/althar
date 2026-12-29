import { createHash, randomUUID, X509Certificate } from 'node:crypto'
import type { Duplex } from 'node:stream'
import { createServer as createTlsServer, type TLSSocket } from 'node:tls'
import { create, fromBinary, toBinary } from '@bufbuild/protobuf'
import { Server, ServerCredentials, status, type MethodDefinition, type ServerDuplexStream } from '@grpc/grpc-js'
import { removedFrame, runAgentMethod, type AgentWorkerPool } from '../agentRuns/agentRuns.ts'
import { agentToolsMethod, connectAgentTools } from '../agentRuns/agentTools.ts'
import { agentPreviewMethod } from '../agentRuns/agentPreviews.ts'
import { askWhenFree, framesInOrder, LEDGER_BUSY } from '../agentRuns/ledgerFrames.ts'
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
} from '../index.ts'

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
  readonly workspaceId: string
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
const frame = (payload: HomeFrame['payload']) => Buffer.from(toBinary(HomeFrameSchema, create(HomeFrameSchema, { payload })))

export const workerCertificateFingerprint = (der: Uint8Array): string => createHash('sha256').update(der).digest('hex')
/**
 * A worker's own key, as a workspace that signs its workers' certificates enrolls it: its public key (SPKI DER), so the same
 * worker keeps its identity through a certificate signed again. Its workspace's authority must still have signed the certificate.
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

/**
 * A connection that came some other way, its TLS not yet begun, as Althar's relay brings a worker's
 * (apps/relay/PROTOCOL.md, section 9), handed to the listener: the same mutual TLS, certificates and services as one on
 * its port. `verified` is told once its TLS is through and its certificate is a worker's the workspace has now; one that
 * never gets there, or whose certificate is the authority's but no worker's the workspace has (one it removed), is never told.
 */
export type InjectWorker = (connection: Duplex, verified: () => void) => void

/** Start the worker handshake listener with mutual TLS and explicit enrollment; `inject` takes a connection from elsewhere. */
export const bindWorkerHandshake = async (
  address: string,
  home: HomeWorkerTransport,
): Promise<{ port: number; inject: InjectWorker; close: () => void }> => {
  if (home.certificateAuthorityPem.length === 0) throw new Error('The workspace needs a certificate authority for enrolled workers')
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
          frames.close()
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
          try {
            const enrolled = frames.before(enrolledNow)
            if (!enrolled || (workerId !== undefined && workerId !== enrolled)) {
              reject(status.UNAUTHENTICATED, 'The worker certificate is not enrolled')
              return
            }
            const diagnostics = home.diagnostics
            if (workerId === undefined) {
              workerId = enrolled
              const reply = negotiateWorkerHello(
                bytes,
                { workspaceId: home.workspaceId, workerId, sessionId: `wsn_${randomUUID().replaceAll('-', '')}` },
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
            const worker = workerId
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
              const runForMs = frames.before(() =>
                diagnostics.claim(worker, attemptId, fence, supportsRenewal ? DIAGNOSTIC_RENEWAL_MS : undefined),
              )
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
              const sendCancellation = () => {
                if (!project || !frames.before(() => diagnostics.cancellationRequested?.(worker, attemptId, fence))) return false
                cancellationSent = true
                call.write(
                  frame({ case: 'diagnosticLease', value: create(DiagnosticLeaseSchema, { attemptId, fence, sequence, runForMs: 0 }) }),
                )
                return true
              }
              if (sendCancellation()) return
              const maximumMs = Math.min(DIAGNOSTIC_RENEWAL_MS, Math.floor(execution.budget - at))
              if (maximumMs <= 0) return reject(status.FAILED_PRECONDITION, 'The diagnostic has reached its execution limit')
              const runForMs = frames.before(() => diagnostics.renew?.(worker, attemptId, fence, maximumMs)) ?? 0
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
              if (!frames.before(() => diagnostics.appendLog?.(worker, chunk))) {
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
            if (!frames.before(() => diagnostics.complete(worker, result)))
              return reject(status.FAILED_PRECONDITION, 'The attempt is no longer active')
            return finish()
          } catch (error) {
            if (frames.again(error)) return
            if (error instanceof WorkerHandshakeError) {
              const code = error.reason === 'WrongWorker' ? status.PERMISSION_DENIED : status.INVALID_ARGUMENT
              reject(code, error.message)
              return
            }
            if (home.busy?.(error) === true) return reject(status.UNAVAILABLE, LEDGER_BUSY)
            reject(status.INTERNAL, 'Could not complete the worker exchange')
          }
        }
        // Each frame asks the ledger before it changes anything (`frames.before`), but a hello's offer.
        const frames = framesInOrder(
          receive,
          () => reject(status.INVALID_ARGUMENT, 'The worker exchange ended before completion'),
          home.busy,
          call,
        )
        call.on('data', frames.push)
        call.once('end', frames.end)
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
          const busy = (error: unknown) => home.busy?.(error) === true
          const stop = askWhenFree(
            () => (enrolledNow() !== undefined ? 'enrolled' : removedBy(home, peer.raw) ? 'removed' : 'unknown'),
            (standing) => {
              if (call.cancelled) return
              // Removed while it was away: it hears so in place of a hello, and takes itself off its computer.
              if (standing === 'removed') return void call.write(removedFrame(), () => call.end())
              if (standing === 'unknown') return fail(call, status.UNAUTHENTICATED, 'The worker certificate is not enrolled')
              agentWorkers.connect(call, home.workspaceId, enrolledNow)
            },
            (error) => {
              if (call.cancelled) return
              fail(
                call,
                busy(error) ? status.UNAVAILABLE : status.INTERNAL,
                busy(error) ? LEDGER_BUSY : 'Could not check the worker certificate',
              )
            },
            busy,
          )
          // A worker that gave up meanwhile isn't asked for any more.
          call.once('cancelled', stop)
        },
        agentTools(call: ServerDuplexStream<Buffer, Buffer>) {
          const peer = call.getAuthContext().sslPeerCertificate
          if (!peer) return fail(call, status.UNAUTHENTICATED, 'A verified worker certificate is required')
          connectAgentTools(call, agentWorkers, enrolledBy(home, peer.raw), (error) => home.busy?.(error) === true)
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
    // Its TLS taken here rather than by gRPC's own, so whoever handed it on hears when the worker's certificate is
    // through: the same authority, certificate and key, a certificate required. Node checks a peer's certificate only on
    // a socket a TLS server made, so each connection has a server of its own, never listening, whose one secure
    // connection is this one. gRPC reads the worker's certificate off the TLS socket it is given, as off its own.
    const injector = server.createConnectionInjector(ServerCredentials.createInsecure())
    return {
      port,
      inject: (connection, verified) => {
        const tls = createTlsServer({
          ca: home.certificateAuthorityPem,
          cert: home.certificatePem,
          key: home.privateKeyPem,
          minVersion: 'TLSv1.2',
          requestCert: true,
          rejectUnauthorized: true,
          ALPNProtocols: ['h2'],
        })
        tls.on('tlsClientError', (_error, socket: TLSSocket) => socket.destroy())
        tls.once('secureConnection', (socket: TLSSocket) => {
          socket.on('error', () => socket.destroy())
          connection.once('close', () => socket.destroy())
          if (!socket.authorized) return socket.destroy()
          // Through only as a worker the workspace has now: one it removed, whose certificate is still the workspace's authority's,
          // is still answered (that it was removed), but within the door's limits for one not through, and let go there.
          if (enrolledBy(home, socket.getPeerCertificate().raw)() !== undefined) verified()
          injector.injectConnection(socket)
        })
        tls.emit('connection', connection)
      },
      close: () => {
        injector.destroy()
        server.forceShutdown()
      },
    }
  } catch (error) {
    server.forceShutdown()
    throw error
  }
}
