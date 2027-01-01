import { readNetworkConfiguration, networkFiles } from '../network/network'
import { hostname, homedir } from 'node:os'
import { join } from 'node:path'

import { API_VERSION } from '@althar/contracts'
import { Effect, type Layer, Scope } from 'effect'
import { type Secrets, signInsOf } from '@althar/runtime'
import { type HostOptions as RuntimeOptions, startHost } from '@althar/runtime/host'

import { configuredHome } from '../config/configuration'
import { readRelayPassFile } from '../network/relay'
import { HostError } from '../config/errors'
import type { HostOptions } from '../config/options'
import { journalStderr } from './agentLog'
import { initializeVault, openVault } from '../service/vault'
import { listenWorkers, openWorkers } from '../workerPort/workers'
import { workerExecution } from './agentExecution'
import { HOST_VERSION } from '../config/version'

export { HOST_VERSION } from '../config/version'
export type HostDependencies = Pick<
  RuntimeOptions,
  'agents' | 'connectors' | 'agentSearch' | 'agentConfigs' | 'usage' | 'fetch' | 'workers' | 'modelFacts' | 'release'
> & { readonly maintenanceToken?: string }
export interface WorkspaceReady {
  readonly workspaceId: string
  readonly hostDeviceId: string
  readonly apiVersion: number
  readonly version: string
  readonly pid: number
  readonly workerPort?: number
}

/**
 * Althar's own apps' public ids, as the build baked them unless the workspace's environment says otherwise: GitHub's and
 * GitLab's for a sign-in whose code shows in the window and is typed in any browser, the GitHub App's slug for its install
 * page, and Copilot's.
 */
const signIns = () => signInsOf(__ALTHAR_SIGN_IN__, process.env)

const runtime = (options: HostOptions, secrets: Layer.Layer<Secrets>, dependencies: HostDependencies) => {
  const { maintenanceToken, ...runtimeDependencies } = dependencies
  return startHost({
    database: join(options.profile, 'althar.sqlite'),
    backups: join(options.profile, 'backups'),
    worktreeRoot: options.worktrees,
    accountsRoot: join(options.profile, 'accounts'),
    artifactsRoot: join(options.profile, 'artifacts'),
    agentsRoot: join(options.profile, 'agents'),
    skills: { root: join(options.profile, 'skills') },
    agentConfigs: { homeDir: homedir(), folder: join(options.profile, 'agent-sync') },
    appVersion: HOST_VERSION,
    deviceName: hostname(),
    secrets,
    ...signIns(),
    // The person's browser is on another computer, so no sign-in comes back to the workspace's loopback address, as Linear's would.
    loopbackSignIn: false,
    // What agents and the MCP servers they start say on stderr, in the workspace's journal, as the desktop keeps agents.log.
    agentStderr: journalStderr(),
    // Phones' approval keys, checked to Google's and Apple's roots, App Store builds alone; Google's revocation list read where the workspace reaches it.
    approvals: { fetch: runtimeDependencies.fetch ?? ((input, init) => globalThis.fetch(input, init)) },
    ...(maintenanceToken === undefined ? {} : { databaseMaintenanceToken: maintenanceToken }),
    ...runtimeDependencies,
  })
}

/** Local operator provisioning opens no person-authority socket and starts no input turn. */
export const initializeWorkspace = (given: HostOptions, dependencies: HostDependencies = {}) =>
  Effect.scoped(
    Effect.gen(function* () {
      const options = yield* configuredHome(given, true)
      yield* initializeVault(options)
      const vault = yield* openVault(options)
      const host = yield* runtime(options, vault.secrets, dependencies)
      const opened = yield* Effect.forEach(options.projects, (path) => host.openProject(path))
      return {
        workspaceId: host.workspaceId,
        profile: options.profile,
        worktrees: options.worktrees,
        projects: opened.map((project) => project.projectId),
      }
    }),
  )

/** The workspace owns the runtime scope. No client connection, terminal input or desktop first-screen signal owns its lifetime. */
export const serveWorkspace = (
  given: HostOptions,
  ready: (info: WorkspaceReady) => Effect.Effect<void, import('../config/errors').HostError>,
  dependencies: HostDependencies = {},
) =>
  Effect.scoped(
    Effect.gen(function* () {
      const options = yield* configuredHome(given)
      const vault = yield* openVault(options)
      let worker: Effect.Success<ReturnType<typeof listenWorkers>>
      let workspaceId: string | undefined
      // Made before the runtime, so its worker port closes after it: a session that stops as the runtime does stops its agent on a
      // worker, and hears that it has, over the workers' own connections.
      const scope = yield* Scope.fork(yield* Effect.scope, 'sequential')
      /**
       * The runs its workers kept going while it was away go to what takes them up, once each worker port is the workspace's, with
       * its ledger: what takes them up reads that ledger as it does.
       */
      const keepRuns = () => {
        if (worker !== undefined && workers.kept !== undefined) worker.agentWorkers.keepRuns(workers.kept)
      }
      const workers =
        dependencies.workers ??
        workerExecution(
          () => worker?.agentWorkers,
          () => worker,
          // The person adds a worker from a window: the workspace opens its worker port then, as its own authority.
          () =>
            Effect.gen(function* () {
              if (worker !== undefined) return worker
              if (workspaceId === undefined) return yield* Effect.fail('The workspace isn’t ready yet. Try again in a moment.')
              const opened = yield* openWorkers(options, workspaceId).pipe(
                Scope.provide(scope),
                Effect.mapError((error) => error.message),
              )
              worker = opened
              keepRuns()
              return opened
            }),
        )
      const host = yield* runtime(options, vault.secrets, {
        ...dependencies,
        workers,
      })
      workspaceId = host.workspaceId
      // The workspace's own worker port falls back to a free one where it is taken; an operator's configured listener that
      // can't start stops the workspace, as it always has, rather than leave it serving without the workers it was set up for.
      // Open before the relay's door, as the desktop's is: the names the door gives its workers reach their pool.
      worker = yield* listenWorkers(options, host.workspaceId).pipe(Scope.provide(scope))
      keepRuns()
      const network = yield* readNetworkConfiguration(options.profile)
      let networkFingerprint: string | undefined
      if (network !== undefined) {
        const files = yield* networkFiles(options, network, 'load')
        yield* Effect.gen(function* () {
          if (files.approvalKeys !== undefined && files.approvalKeys.workspaceId !== host.workspaceId)
            return yield* new HostError({ code: 'InvalidConfig', message: 'The approval keys belong to a different workspace.' })
          yield* host.listenNetwork({
            ...files.config,
            certificate: files.certificate,
            key: files.key,
            version: HOST_VERSION,
            ...(files.approvalKeys === undefined ? {} : { approvalCredentials: files.approvalKeys.credentials }),
          })
          // Phones in through Althar's relay too, to the same certificate and key, where it is configured.
          const relay = files.relay
          if (relay !== undefined)
            yield* host
              .serveRelay({
                certificate: files.certificate,
                key: files.key,
                domain: relay.domain,
                relayKey: relay.key,
                pass: relay.pass,
                software: `althar-host ${HOST_VERSION}`,
                // Its workers away from its network come through the relay too, by its w- name, to its worker port.
                workers: () => worker?.inject ?? null,
                renewal: readRelayPassFile(relay.passPath),
                ...(relay.ca === undefined ? {} : { ca: relay.ca }),
              })
              .pipe(Effect.mapError((error) => new HostError({ code: 'InvalidConfig', message: error.message })))
        }).pipe(Effect.ensuring(Effect.sync(() => files.key.fill(0))))
        networkFingerprint = files.networkFingerprint
      }
      // Its operator and a window over SSH pair devices and add workers through it, as a workspace's service lets them (`admin`).
      const endpoint = yield* host.listenLocal(options.profile, networkFingerprint === undefined ? {} : { networkFingerprint })
      yield* ready({
        workspaceId: endpoint.workspaceId,
        hostDeviceId: host.deviceId,
        apiVersion: API_VERSION,
        version: HOST_VERSION,
        pid: process.pid,
        ...(worker === undefined ? {} : { workerPort: worker.port }),
      })
      yield* Effect.never
    }),
  )
