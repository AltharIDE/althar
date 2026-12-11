import { join } from 'node:path'
import {
  configureWorkers as configure,
  listenWorkers as listen,
  openWorkers as open,
  workerCertificate as certificate,
  WorkerHomeError,
  withWorkerStore,
  type WorkerConfiguration,
  type WorkerHomePaths,
} from '@althar/runtime/workerHome'
import { PrivateFileError } from '@althar/runtime/privateFiles'
import { Effect } from 'effect'

import { HostError, storageFailure } from '../config/errors'
import { HOST_VERSION } from '../config/version'
import { hostStatus } from '../service/status'
import { readHomeId } from '../updates/store'
import { openWorkerStore } from './workerStore'

export type { WorkerConfiguration } from '@althar/runtime/workerHome'

export const workerFailure = (error: unknown) =>
  error instanceof WorkerHomeError || error instanceof PrivateFileError
    ? new HostError({ code: error.code, message: error.message })
    : storageFailure(error)

export const configureWorkers = (options: WorkerHomePaths, config: WorkerConfiguration | undefined) =>
  configure(options, config).pipe(Effect.mapError(workerFailure))

/** Its workers, brought to its own release as they connect: one version for the home and its workers. */
const ownRelease = (options: WorkerHomePaths): WorkerHomePaths => ({ ...options, release: HOST_VERSION })

export const listenWorkers = (options: WorkerHomePaths, homeId: string) =>
  listen(ownRelease(options), homeId).pipe(Effect.mapError(workerFailure))

/** Opens the home's worker port now, as its own authority: the person added a worker from a window. */
export const openWorkers = (options: WorkerHomePaths, homeId: string) =>
  open(ownRelease(options), homeId).pipe(Effect.mapError(workerFailure))

export const workerCertificate = async (path: string) => {
  try {
    return await certificate(path)
  } catch (error) {
    throw workerFailure(error)
  }
}

export const workerOperation = <A>(
  profile: string,
  operation: (store: Awaited<ReturnType<typeof openWorkerStore>>) => A | Promise<A>,
  projectId?: string,
) =>
  Effect.gen(function* () {
    // The live runtime holds its database exclusively. Use its authenticated
    // local endpoint, and read the offline identity only while it is stopped.
    const homeId = yield* hostStatus(profile, false, projectId).pipe(
      Effect.map((ready) => ready.homeId),
      Effect.catchIf(
        (error) => projectId === undefined && error.code === 'HostUnavailable',
        () => Effect.try({ try: () => readHomeId(join(profile, 'althar.sqlite')), catch: storageFailure }),
      ),
    )
    return yield* withWorkerStore(profile, homeId, operation).pipe(Effect.mapError(workerFailure))
  })
