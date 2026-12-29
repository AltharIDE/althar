import { productInfo } from '@althar/connectors'
import type { ProjectWorker, RepositoryAccess } from '@althar/contracts'
import { validRemoteUrl } from '@althar/worker-protocol/agent-runs'
import { Clock, Context, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../connections/connections'
import { Background } from '../../kit/background/background'
import { gitSignInFor, namedRemotes } from '../../kit/git/git'
import { RuntimeConfig } from '../../store/instance/config'
import { Instance } from '../../store/instance/instance'
import type { WorkerExecutionPlatform, WorkerFetchSource } from '../../store/plans/workerExecution'
import { ownedOf } from './workerFolders'

/*
 * A worker gets a task's code from its code host, as T3 Code and Orca make a remote task's worktree (ADR-103, 9 Dec): it
 * fetches the project's repository there, and the workspace sends only what the host hasn't. It needs no sign-in of its own:
 * the workspace lends it its own for each fetch and check, the code host connection's or, where none reaches the repository,
 * what its own git signs in with, as one header git sends, never written down there. Here is where from, by the workspace's
 * worktree of it: its code host as the workspace's connection names it, or the remote's own address where no connection knows
 * it, over HTTPS where the workspace's git has a sign-in for that. And the worker's check of each of a project's repositories,
 * whether it can fetch it there, kept a while and asked again behind the lists that show it (Settings › Computers, Runs
 * on): never on their way. Where the workspace has nothing to lend (it reaches the host by an SSH key alone), the worker fetches
 * with its own sign-in, and its check says how to give it one.
 */

/** How long a check that found a worker can fetch a repository stands before a list asks again, behind it. */
export const ACCESS_STANDS = 10 * 60_000
/** How long one that found it can't stands: soon again, as the person signs it in there. */
export const REFUSAL_STANDS = 30_000

/** The remote a repository's work is fetched from here: `origin`, else its only one; none where it has several and no `origin`. */
const remoteNamed = (remotes: ReadonlyArray<{ readonly name: string; readonly url: string }>) => {
  const names = [...new Set(remotes.map((remote) => remote.name))]
  const name = names.includes('origin') ? 'origin' : names.length === 1 ? names[0] : undefined
  return remotes.find((remote) => remote.name === name)
}

/** A remote's address over HTTPS, as git's credential helpers know it: its SSH form's host and path; none for a folder. */
export const httpsOf = (url: string): string | undefined => {
  const scp = /^[A-Za-z0-9._-]+@([A-Za-z0-9.-]+):(?!\/)(.+)$/u.exec(url)
  if (scp !== null) return `https://${scp[1]}/${scp[2]}`
  const ssh = /^ssh:\/\/(?:[^@/]+@)?([^:/]+)(?::\d+)?\/(.+)$/u.exec(url)
  if (ssh !== null) return `https://${ssh[1]}/${ssh[2]}`
  return url.startsWith('https://') ? url : undefined
}

/**
 * Where a worker fetches a worktree's repository from, and the sign-in the workspace lends it there: its code host's address,
 * as the workspace's connection to it names it, with the connection's sign-in, the host's name and the commands that sign a
 * computer's git in to it; or, where no connection knows it, the remote's address over HTTPS with what the workspace's own git
 * signs in with, else as it is written, where a worker may fetch from it. None where it has no such remote.
 */
export const fetchSourceOf = (worktree: string): Effect.Effect<WorkerFetchSource | null, never, Connections> =>
  Effect.gen(function* () {
    const remote = remoteNamed(yield* namedRemotes(worktree).pipe(Effect.orElseSucceed(() => [])))
    if (remote === undefined) return null
    const connections = yield* Connections
    const found = yield* connections.hostOf([remote.url]).pipe(Effect.orElseSucceed(() => null))
    if (found !== null) {
      const target = yield* Effect.flatMap(found.host.repository(found.path), (repository) => found.host.pushTarget(repository)).pipe(
        Effect.orElseSucceed(() => null),
      )
      const url = target?.url
      if (url !== undefined && validRemoteUrl(url)) {
        const { gitSignIn } = found.host.hosting
        const header = target?.header ?? (yield* gitSignInFor(worktree, url))
        return {
          url,
          remote: remote.name,
          repository: found.path.join('/'),
          host: found.host.hosting.service,
          ...(gitSignIn === null ? {} : { signIn: gitSignIn }),
          ...(header === null ? {} : { header }),
        }
      }
    }
    // The code host at its address, where Althar knows it with no connection to it (a hosted service's): named, with the
    // commands that sign a computer's git in to it.
    const place = yield* connections.placeOf(remote.url).pipe(Effect.orElseSucceed(() => null))
    const hosting = place?.code === null || place === null ? undefined : (productInfo(place.code.product)?.hosting ?? undefined)
    const signIn = hosting?.gitSignIn ?? null
    const named =
      place === null || hosting === undefined
        ? { repository: remote.url }
        : { repository: place.path.join('/'), host: hosting.service, ...(signIn === null ? {} : { signIn }) }
    const https = httpsOf(remote.url)
    const header = https === undefined || !validRemoteUrl(https) ? null : yield* gitSignInFor(worktree, https)
    if (https !== undefined && header !== null) return { url: https, remote: remote.name, ...named, header }
    // Nothing to lend: the worker signs in itself. Where its host's commands sign a computer's git in over HTTPS
    // (`gh auth setup-git`), it fetches over HTTPS, so what its check says to run is what lets it.
    if (https !== undefined && signIn !== null && validRemoteUrl(https)) return { url: https, remote: remote.name, ...named }
    return validRemoteUrl(remote.url) ? { url: remote.url, remote: remote.name, ...named } : null
  })

/** Each repository's folder of a project on this device, as its tasks' worktrees are made from. */
const projectRepositories = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const found = yield* sql<{ path: string }>`
      SELECT l.path FROM repository_bindings b
      JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ${instance.deviceId}
      WHERE b.project_id = ${projectId} AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid`
    return found.map((one) => one.path)
  })

/** What a worker's check of a project's repositories found, as `RepositoryAccess` says it. */
export const accessOf = (
  projectId: string,
  source: Omit<WorkerFetchSource, 'url' | 'remote'>,
  found: { readonly fetches: boolean; readonly problem?: string },
): RepositoryAccess => ({
  projectId,
  repository: source.repository,
  ...(source.host === undefined ? {} : { host: source.host }),
  fetches: found.fetches,
  ...(found.fetches || found.problem === undefined ? {} : { problem: found.problem }),
  ...(found.fetches || source.signIn === undefined ? {} : { signIn: [...source.signIn] }),
})

/**
 * A worker's check of each repository of a project, asked of the worker itself: whether it can fetch it from its code
 * host with its own sign-in. None for a repository with no remote a worker fetches from, or one it couldn't be asked
 * about (not connected, or a release that takes its code from its workspace).
 */
export const checkAccess = (platform: WorkerExecutionPlatform, workerId: string, projectId: string) =>
  Effect.gen(function* () {
    const check = platform.checkRepository
    if (check === undefined) return []
    const sources = yield* Effect.forEach(yield* projectRepositories(projectId), fetchSourceOf, { concurrency: 4 })
    const checked = yield* Effect.forEach(
      sources.filter((source) => source !== null),
      (source) =>
        check(workerId, source.url, source.header).pipe(
          Effect.map((found) => [accessOf(projectId, source, found)]),
          Effect.orElseSucceed((): ReadonlyArray<RepositoryAccess> => []),
        ),
      { concurrency: 4 },
    )
    return checked.flat()
  })

/**
 * Keeps each worker's check of each project, as lists of workers show it: as last found, at once, and none the first
 * time. Where none was found yet, or what was is old (`ACCESS_STANDS`, or `REFUSAL_STANDS` where it found one it can't
 * fetch), one check starts behind the list (`behind`), one at a time for a worker's project however many lists ask
 * meanwhile, and a later list has what it found. A list never waits on a worker or a code host.
 */
export const keptAccess = <R>(
  check: (workerId: string, projectId: string) => Effect.Effect<ReadonlyArray<RepositoryAccess>, never, R>,
  behind: (scan: Effect.Effect<void, never, R>) => Effect.Effect<unknown>,
) => {
  const kept = new Map<string, { readonly at: number; readonly access: ReadonlyArray<RepositoryAccess> }>()
  const checking = new Set<string>()
  return (workerId: string, projectId: string): Effect.Effect<ReadonlyArray<RepositoryAccess> | undefined> =>
    Effect.gen(function* () {
      const key = `${workerId}\u0000${projectId}`
      const was = kept.get(key)
      const stands = was?.access.every((one) => one.fetches) === false ? REFUSAL_STANDS : ACCESS_STANDS
      if ((was === undefined || (yield* Clock.currentTimeMillis) - was.at >= stands) && !checking.has(key)) {
        checking.add(key)
        const scan = Effect.gen(function* () {
          const access = yield* check(workerId, projectId)
          kept.set(key, { at: yield* Clock.currentTimeMillis, access })
        }).pipe(Effect.ensuring(Effect.sync(() => checking.delete(key))))
        yield* behind(scan).pipe(Effect.onError(() => Effect.sync(() => checking.delete(key))))
      }
      return was?.access
    })
}

/** Each connected worker of a project with what its check found of the project's repositories, where it found any. */
export const withAccess = (
  workers: ReadonlyArray<ProjectWorker>,
  accessOf: (workerId: string) => ReadonlyArray<RepositoryAccess> | undefined,
): ReadonlyArray<ProjectWorker> =>
  workers.map((worker) => {
    const access = accessOf(worker.workerId)
    return access === undefined || access.length === 0 ? worker : { ...worker, access }
  })

/**
 * Where workers fetch tasks' repositories from, and what each worker's check of each project found: the worker platform is
 * given the first as the runtime starts (`fetchesFrom`), with which task folders each worker keeps (`ownedOn`), and lists
 * of workers read the second (`accessOf`), each check asked again behind them where it is old.
 */
export class WorkerFetches extends Context.Service<
  WorkerFetches,
  { readonly accessOf: (workerId: string, projectId: string) => Effect.Effect<ReadonlyArray<RepositoryAccess> | undefined> }
>()('@althar/runtime/WorkerFetches') {
  static readonly layer = Layer.effect(
    WorkerFetches,
    Effect.gen(function* () {
      const scope = yield* Effect.scope
      const platform = (yield* RuntimeConfig).workers
      const background = yield* Background
      const context = yield* Effect.context<Connections | SqlClient.SqlClient | Instance>()
      platform?.fetchesFrom?.((worktree) => Effect.runPromise(fetchSourceOf(worktree).pipe(Effect.provideContext(context))))
      // And which task folders each worker keeps for the workspace: those of its tasks placed there that are still at work.
      platform?.ownedOn?.((workerId) => Effect.runPromise(ownedOf(workerId).pipe(Effect.provideContext(context))))
      const accessOf = keptAccess(
        (workerId, projectId) =>
          platform === undefined
            ? Effect.succeed([])
            : checkAccess(platform, workerId, projectId).pipe(
                Effect.provideContext(context),
                Effect.orElseSucceed(() => []),
              ),
        (scan) => background.fork('WorkerFetches.check', scan, scope),
      )
      return { accessOf }
    }),
  )
}
