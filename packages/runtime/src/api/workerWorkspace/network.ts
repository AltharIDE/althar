import { X509Certificate, createPrivateKey } from 'node:crypto'
import { realpath } from 'node:fs/promises'
import { createServer, isIP } from 'node:net'
import { isAbsolute, join, relative, sep } from 'node:path'
import type { Duplex } from 'node:stream'

import { bindWorkerHandshake, workerCertificateFingerprint } from '@althar/worker-protocol/grpc'
import { makeAgentWorkerPool, type AgentWorkerConnectionChanged, type AgentWorkerPool } from '@althar/worker-protocol/agent-runs'
import { connectHomeRelay, validateHomeRelay } from '@althar/worker-protocol/relay'
import { Clock, Effect, Schema } from 'effect'

import { fileErrorCode, PrivateFileError, readPrivate, writePrivate } from '../../kit/files/privateFiles'
import { WorkerWorkspaceError } from './errors'
import { homeAddresses, SERVER_NAME, workerAuthority } from './authority'
import { keyFingerprint, workerCodes, type WorkerGrant } from './codes'
import { ledgerBusy, openWorkerStore, type EnrolledWorker } from './store'

export interface WorkerWorkspacePaths {
  readonly profile: string
  readonly worktrees: string
  /**
   * The worker release the workspace brings its workers to as they connect: its own, the version of the worker release built
   * beside it (apps/host's package). None names none.
   */
  readonly release?: string
}

const insidePath = (root: string, path: string) => {
  const name = relative(root, path)
  return name === '' || (!isAbsolute(name) && name !== '..' && !name.startsWith(`..${sep}`))
}

const canonical = (path: string) =>
  realpath(path).catch((error: unknown) => {
    if (fileErrorCode(error) === 'ENOENT') return path
    throw error
  })

const Configured = Schema.Struct({
  version: Schema.Literal(1),
  address: Schema.String,
  port: Schema.Int.check(Schema.isBetween({ minimum: 0, maximum: 65535 })),
  ca: Schema.String,
  certificate: Schema.String,
  key: Schema.String,
  relay: Schema.optional(Schema.String),
})
export type WorkerConfiguration = typeof Configured.Type
/** Kept by the workspace itself once the person adds a worker: its own authority's certificates (`authority.ts`), on this port. */
const Managed = Schema.Struct({
  version: Schema.Literal(2),
  port: Schema.Int.check(Schema.isBetween({ minimum: 1, maximum: 65535 })),
})
const Configuration = Schema.Union([Configured, Managed])
/** The port a workspace takes workers on, where it is free; another the system picks where it isn't. */
export const WORKER_PORT = 6770

const invalid = () =>
  new WorkerWorkspaceError(
    'InvalidConfig',
    'Workers need an IP listen address, a certificate authority, and a matching private TLS certificate and key outside project folders',
  )
const configurationPath = (profile: string) => join(profile, 'workers.json')
const RelayLink = Schema.Struct({ url: Schema.String, tokenFile: Schema.String, caFile: Schema.String })

const relayFiles = async (options: WorkerWorkspacePaths, path: string | undefined) => {
  if (path === undefined) return undefined
  try {
    const worktrees = await canonical(options.worktrees)
    if (!isAbsolute(path) || insidePath(worktrees, await realpath(path))) throw invalid()
    const config = await readPrivate(path, 4096, true)
    if (config === null) throw invalid()
    const link = Schema.decodeUnknownSync(RelayLink)(JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(config)))
    if (
      !isAbsolute(link.caFile) ||
      !isAbsolute(link.tokenFile) ||
      insidePath(worktrees, await realpath(link.caFile)) ||
      insidePath(worktrees, await realpath(link.tokenFile))
    )
      throw invalid()
    const ca = await readPrivate(link.caFile, 65536, true)
    if (ca === null) throw invalid()
    const secret = await readPrivate(link.tokenFile, 128, true)
    if (secret === null) throw invalid()
    try {
      const relay = { ca, token: secret.toString('utf8').trim(), url: link.url }
      validateHomeRelay(relay)
      return relay
    } finally {
      secret.fill(0)
    }
  } catch {
    throw new WorkerWorkspaceError('InvalidConfig', 'Choose a private worker relay link and credentials outside project folders.')
  }
}

const tlsFiles = async (options: WorkerWorkspacePaths, config: WorkerConfiguration) => {
  if (!isIP(config.address) || ![config.ca, config.certificate, config.key].every(isAbsolute)) throw invalid()
  const keyPath = await realpath(config.key)
  if (insidePath(await canonical(options.profile), keyPath) || insidePath(await canonical(options.worktrees), keyPath)) throw invalid()
  const ca = await readPrivate(config.ca, 65536, true)
  const certificate = await readPrivate(config.certificate, 65536, true)
  if (!ca || !certificate) throw invalid()
  const key = await readPrivate(config.key, 65536, true)
  if (!key) throw invalid()
  try {
    if (!new X509Certificate(ca).ca || !new X509Certificate(certificate).checkPrivateKey(createPrivateKey(key))) throw invalid()
    return { certificateAuthorityPem: ca, certificatePem: certificate, privateKeyPem: key }
  } catch (error) {
    key.fill(0)
    throw error
  }
}

const configureFailure = (error: unknown) =>
  error instanceof WorkerWorkspaceError || error instanceof PrivateFileError ? error : invalid()

export const configureWorkers = (options: WorkerWorkspacePaths, config: WorkerConfiguration | undefined) =>
  Effect.tryPromise({
    try: async () => {
      const files = config === undefined ? undefined : await tlsFiles(options, config)
      try {
        await relayFiles(options, config?.relay)
        await writePrivate(configurationPath(options.profile), JSON.stringify(config ?? null), true)
      } finally {
        files?.privateKeyPem.fill(0)
      }
      return { enabled: config !== undefined }
    },
    catch: configureFailure,
  })

const readConfiguration = async (profile: string) => {
  const bytes = await readPrivate(configurationPath(profile), 16384, true)
  if (!bytes) return undefined
  const raw: unknown = JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes))
  if (raw === null) return undefined
  return Schema.decodeUnknownSync(Configuration)(raw)
}

/** Every address of this computer, as a listener names them: IPv6's, which takes IPv4 too, or IPv4's alone where it has no IPv6. */
const everyAddress = () =>
  new Promise<string>((resolve) => {
    const tried = createServer()
    tried.once('error', () => resolve('0.0.0.0'))
    tried.listen(0, '::', () => tried.close(() => resolve('::')))
  })

/** A workspace's worker listener, open: its port, its workers connected now, and its ledger of every one it enrolled. */
export interface WorkerListener {
  readonly port: number
  readonly agentWorkers: AgentWorkerPool
  /** The workspace's enrolled workers, connected or not, for its own list of them. */
  readonly workers: () => ReadonlyArray<EnrolledWorker>
  /** Where a worker may reach the workspace now, `host:port`, best first: what it gives a worker it adds. */
  readonly addresses?: () => ReadonlyArray<string>
  /**
   * Takes a worker out of this workspace: its certificate is no longer accepted, and it gets no more work. Connected now, it
   * hears so and takes itself off its computer; away, it hears so once it connects again.
   */
  readonly revoke: (workerId: string) => void
  /** The runs a worker may still be at, through a dropped connection, until it says each ended. */
  readonly outstanding: (workerId: string) => ReadonlyArray<{ readonly runId: string; readonly folderId: string }>
  /** What the workspace keeps of each task folder a worker holds for it, to take it up again after a restart. */
  readonly folders: Awaited<ReturnType<typeof openWorkerStore>>['folders']
  /** The workspace keeps its own authority: it enrolls workers itself (`managed`), rather than an operator's certificates. */
  readonly managed?: WorkerEnrollment
  /** Takes a worker's connection that came through Althar's relay, its TLS not yet begun: as one on its port. */
  readonly inject: (connection: Duplex, verified: () => void) => void
  readonly close: () => void
}

/** What the workspace's own authority lets it do: sign a worker's key, make a one-time code, and say which projects it works on. */
export interface WorkerEnrollment {
  readonly enroll: (input: { readonly publicKey: Uint8Array; readonly name: string; readonly ssh: string | null }) => WorkerGrant
  readonly code: (name: string) => Promise<{ readonly code: string; readonly expiresAt: number; readonly id?: string }>
  /** The ids of the codes a worker joined with, while each is kept: a window tells the worker its code added by them. */
  readonly joinedWith?: (workerId: string) => ReadonlyArray<string>
  readonly assign: (workerId: string, projectIds: ReadonlyArray<string>) => void
}

const startListener = async (
  options: WorkerWorkspacePaths,
  workspaceId: string,
  config: typeof Configuration.Type,
  now: () => number,
  connectionChanged: AgentWorkerConnectionChanged | undefined,
): Promise<WorkerListener> => {
  const relay = config.version === 1 ? await relayFiles(options, config.relay) : undefined
  const authority = config.version === 2 ? await workerAuthority(options.profile, now()) : undefined
  const tls =
    config.version === 1
      ? await tlsFiles(options, config)
      : {
          certificateAuthorityPem: Buffer.from(authority?.certificate ?? ''),
          certificatePem: Buffer.from(authority?.workspace.certificate ?? ''),
          privateKeyPem: Buffer.from(authority?.workspace.key ?? ''),
        }
  try {
    const store = await openWorkerStore(options.profile, workspaceId, now)
    let listener: Awaited<ReturnType<typeof bindWorkerHandshake>> | undefined
    let codes: ReturnType<typeof workerCodes> | undefined
    try {
      const address = config.version === 1 ? config.address : await everyAddress()
      const ip = address.includes(':') ? `[${address}]` : address
      // Each worker's connections kept as they come: the window tells one that never reached this workspace from one gone offline.
      // Its kept runs are taken up by what the workspace gives once this listener is its own (`keepRuns`): none reconciled before.
      // Its streams, as its other listener, take a frame again where the ledger was busy (`ledgerBusy`).
      const agentWorkers = makeAgentWorkerPool(
        { ...store.agents, busy: ledgerBusy },
        (outcome, workerId) => {
          try {
            store.seen(workerId, outcome)
          } catch {
            // What it keeps of when a worker was seen must never cut a worker's connection off.
          }
          connectionChanged?.(outcome, workerId)
        },
        { takesKeptRuns: true, ...(options.release === undefined ? {} : { release: options.release }) },
      )
      const bound = await bindWorkerHandshake(`${ip}:${config.port}`, {
        workspaceId,
        ...tls,
        workerForCertificate: store.workerForCertificate,
        workerRemoved: store.workerRemoved,
        busy: ledgerBusy,
        diagnostics: store,
        agentWorkers,
      })
      listener = bound
      // Its workers hear where it may be reached now with each heartbeat, and keep it for when it moves.
      agentWorkers.homeAddresses(() => homeAddresses(bound.port))
      const target = address === '0.0.0.0' ? '127.0.0.1' : address === '::' ? '::1' : address
      const stopRelay =
        config.version === 1 && relay !== undefined ? connectHomeRelay(relay, { host: target, port: bound.port }) : undefined
      const grant = (workerId: string, publicKey: Uint8Array): WorkerGrant => {
        if (authority === undefined)
          throw new WorkerWorkspaceError('InvalidConfig', 'This workspace takes workers by its operator’s certificates.')
        return {
          workspaceId,
          workerId,
          authority: authority.certificate,
          certificate: authority.issue(publicKey, workerId, now()),
          serverName: SERVER_NAME,
          port: bound.port,
          addresses: homeAddresses(bound.port),
        }
      }
      const enroll = (input: { readonly publicKey: Uint8Array; readonly name: string; readonly ssh: string | null }) => {
        if (authority === undefined)
          throw new WorkerWorkspaceError('InvalidConfig', 'This workspace takes workers by its operator’s certificates.')
        // Refused before anything is kept, where it is no key to sign: else a worker nothing can connect as stays listed.
        authority.issue(input.publicKey, 'worker', now())
        // The certificate is made for its worker ID, which its fingerprint gives: name it, then sign for that.
        const fingerprint = keyFingerprint(input.publicKey)
        const workerId = store.enrollNamed(fingerprint, input.name, input.ssh)
        return grant(workerId, input.publicKey)
      }
      if (authority !== undefined)
        codes = workerCodes({
          workspaceId,
          authority,
          port: bound.port,
          now,
          enroll: (publicKey, name) => enroll({ publicKey, name, ssh: null }),
        })
      return {
        port: bound.port,
        inject: bound.inject,
        agentWorkers,
        workers: () => store.workers(),
        addresses: () => homeAddresses(bound.port),
        revoke: (workerId: string) => {
          store.revoke(workerId)
          agentWorkers.remove(workerId)
        },
        outstanding: (workerId: string) => store.agents.outstanding(workerId),
        folders: store.folders,
        ...(codes === undefined
          ? {}
          : {
              managed: {
                enroll,
                code: codes.make,
                joinedWith: codes.joinedWith,
                assign: (workerId, projectIds) => store.assign(workerId, projectIds),
              },
            }),
        close: () => {
          codes?.close()
          stopRelay?.()
          bound.close()
          store.close()
        },
      }
    } catch {
      codes?.close()
      listener?.close()
      store.close()
      throw new WorkerWorkspaceError(
        'HostUnavailable',
        'Could not start the worker listener. Check its certificate files, address and port.',
      )
    }
  } finally {
    tls.privateKeyPem.fill(0)
  }
}

/**
 * A workspace that is its own authority listens on its port; where something else holds it (gRPC says only that it couldn't
 * bind), on one the system picks, for this run, rather than not at all. A worker set up meanwhile is told that one.
 */
const startManaged = async (
  options: WorkerWorkspacePaths,
  workspaceId: string,
  port: number,
  now: () => number,
  connectionChanged: AgentWorkerConnectionChanged | undefined,
) => {
  try {
    return await startListener(options, workspaceId, { version: 2, port }, now, connectionChanged)
  } catch (error) {
    if (!(error instanceof WorkerWorkspaceError) || error.code !== 'HostUnavailable') throw error
    return startListener(options, workspaceId, { version: 2, port: 0 }, now, connectionChanged)
  }
}
const startKept = (
  options: WorkerWorkspacePaths,
  workspaceId: string,
  config: typeof Configuration.Type,
  now: () => number,
  connectionChanged: AgentWorkerConnectionChanged | undefined,
) =>
  config.version === 1
    ? startListener(options, workspaceId, config, now, connectionChanged)
    : startManaged(options, workspaceId, config.port, now, connectionChanged)

export const listenWorkers = (options: WorkerWorkspacePaths, workspaceId: string, connectionChanged?: AgentWorkerConnectionChanged) =>
  Clock.clockWith((clock) =>
    Effect.acquireRelease(
      Effect.tryPromise({
        try: async () => {
          const config = await readConfiguration(options.profile)
          if (config === undefined) return undefined
          return startKept(options, workspaceId, config, () => clock.currentTimeMillisUnsafe(), connectionChanged)
        },
        catch: configureFailure,
      }),
      (listener) => Effect.sync(() => listener?.close()),
    ),
  )

/**
 * Lets a workspace take workers, now, without a restart (the person's Add a worker): it keeps a managed configuration, makes
 * its own authority, and opens its worker port, `WORKER_PORT` where that is free. A workspace already listening stays as it is.
 */
export const openWorkers = (options: WorkerWorkspacePaths, workspaceId: string, connectionChanged?: AgentWorkerConnectionChanged) =>
  Clock.clockWith((clock) =>
    Effect.acquireRelease(
      Effect.tryPromise({
        try: async () => {
          const now = () => clock.currentTimeMillisUnsafe()
          const kept = await readConfiguration(options.profile)
          if (kept !== undefined) return startKept(options, workspaceId, kept, now, connectionChanged)
          // Where its own port is taken, the one the system picks, kept, so a worker finds it there again after a restart.
          const listening = await startManaged(options, workspaceId, WORKER_PORT, now, connectionChanged)
          await writePrivate(configurationPath(options.profile), JSON.stringify({ version: 2, port: listening.port }), true)
          return listening
        },
        catch: configureFailure,
      }),
      (listener) => Effect.sync(() => listener.close()),
    ),
  )

export const workerCertificate = async (path: string) => {
  const bytes = await readPrivate(path, 65536, true)
  try {
    if (!bytes) throw invalid()
    const certificate = new X509Certificate(bytes)
    if (certificate.ca) throw invalid()
    return workerCertificateFingerprint(certificate.raw)
  } catch {
    throw new WorkerWorkspaceError('InvalidConfig', 'Choose the worker client certificate in PEM format')
  }
}
