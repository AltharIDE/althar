import { mkdirSync } from 'node:fs'
import { join } from 'node:path'

import { configureWorkers, withWorkerStore, workerCertificate } from '@althar/runtime/workerWorkspace'
import { apiClient, openLocalConnection, readLocalEndpoint } from '@althar/transport-node'
import { Effect } from 'effect'

import { WORKER_PROTOCOL_VERSION } from '../../../../packages/worker-protocol/src/handshake/handshake'
import type { testAgentWorker } from '../../../../packages/worker-protocol/integration/workerAgentClient'
import { workerCertificates } from '../../../../packages/worker-protocol/integration/workerCertificates'
import { expect } from './driver'

/*
 * A worker enrolled with the workspace of an app on a home, as `althar workers` does: what the spec of Settings › Computers
 * and the native app's whole windows (apps/native/conformance/windows) connect as with `testAgentWorker`.
 */

type Certificate = ReturnType<typeof workerCertificates>
type Hello = Parameters<ReturnType<typeof testAgentWorker>['hello']>[0]

/**
 * Lets the workspace of `home` take workers before it starts, as `althar workers configure` does, on a port it takes for
 * itself and says. One found free here and let go is free only until another listener takes it, as one of the app's own may
 * as it starts, and a worker would reach that one instead.
 */
export const takesWorkers = async (home: string): Promise<Certificate> => {
  const paths = { profile: join(home, 'profile'), worktrees: join(home, 'worktrees') }
  mkdirSync(paths.profile, { mode: 0o700 })
  const tls = join(home, 'tls')
  mkdirSync(tls, { mode: 0o700 })
  const certificate = workerCertificates(tls)
  await Effect.runPromise(
    configureWorkers(paths, {
      version: 1,
      address: '127.0.0.1',
      port: 0,
      ca: certificate('home-ca.pem'),
      certificate: certificate('home.pem'),
      key: certificate('home.key'),
    }),
  )
  return certificate
}

/** Enrolls a worker for the first project of the app running on `home`: what it says as it connects, and the port it reaches it at. */
export const enrollWorker = async (home: string, certificate: Certificate): Promise<{ readonly hello: Hello; readonly port: number }> => {
  const profile = join(home, 'profile')
  const { workspaceId, projectId } = await Effect.runPromise(
    Effect.scoped(
      Effect.gen(function* () {
        const endpoint = yield* readLocalEndpoint(profile)
        const { api } = yield* apiClient(yield* openLocalConnection(profile, endpoint.workspaceId))
        const [project] = (yield* api.ListProjects()).projects
        if (project === undefined) return yield* Effect.die('The project should be made')
        return { workspaceId: endpoint.workspaceId, projectId: project.id }
      }),
    ),
  )
  const workerId = await Effect.runPromise(
    withWorkerStore(profile, workspaceId, async (store) => store.enroll(await workerCertificate(certificate('enrolled.pem')), projectId)),
  )
  // The port the workspace took, as it says where a worker reaches it once it has one enrolled.
  const listening = () =>
    Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const { api } = yield* apiClient(yield* openLocalConnection(profile, workspaceId))
          return Number(/:(\d+)$/u.exec((yield* api.GetWorkers({})).addresses?.[0] ?? '')?.[1] ?? 0)
        }),
      ),
    )
  await expect.poll(listening).toBeGreaterThan(0)
  const hello: Hello = {
    $typeName: 'althar.worker.v1.AgentWorkerHello',
    sideBySide: false,
    detachedRuns: [],
    // A worker on its home's own version: its streams name the connection they share.
    connectionId: `wcn_${'4'.repeat(32)}`,
    fetchesFromCodeHost: false,
    keepsTaskFolders: false,
    tearsDown: false,
    runsMcpServers: false,
    moreDetached: false,
    takesNamedRelease: false,
    bringsHome: false,
    anyProject: false,
    reportsSignIn: false,
    signedIn: [],
    release: '',
    reserveBeforeTransfer: false,
    keepsHistory: false,
    histories: [],
    updatesOnRequest: false,
    version: WORKER_PROTOCOL_VERSION,
    workerId,
    journalId: `wjn_${'3'.repeat(32)}`,
    capabilities: [
      {
        $typeName: 'althar.worker.v1.AgentWorkerCapability',
        manyCommands: false,
        terminals: false,
        folderFiles: false,
        folderRuns: false,
        refPuts: false,
        keptHelpers: false,
        fileParts: false,
        projectId,
        providerId: 'codex',
        workspaceSetup: false,
        managedCommands: false,
        managedPreview: false,
        workspaceSets: false,
        helperAgents: false,
        skillFiles: false,
        helperSkillFiles: false,
        helperCheckouts: false,
        fileReads: false,
        workspaceIndex: false,
        fileWrites: false,
      },
    ],
  }
  return { hello, port: await listening() }
}
