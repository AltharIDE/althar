import type { WorkspaceState } from '../../workspaces/workspaces'
import { ApiError, type DomMessagePort, errorWords, refusedAs } from '@althar/contracts'

import { checkedPositions } from './checkedWatch'
import { tabsStoreOf } from '../features/tabs/store'
import { makeRouter } from '../router'
import { connect } from './client'
import { foldersOnWorkspace } from './workspaceConnection'
import { follow } from './feed'
import { readModelsAhead } from './models'
import { makeQueryClient, reads } from './reads'
import type { Host, Services } from './Services'
import { keptFor, startSync } from './synced'

/*
 * The window opening: it connects to the runtime, starts its store, which
 * holds the projects for as long as the window is open and watches every
 * change after its read, reads the projects as listed, then reads what the
 * place it opens on shows, and opens. Every other open tab's place is read
 * once it has opened, so going to any of them is instant without the launch
 * waiting on the slowest; one clicked before its read is done joins that
 * read. Each agent is asked again, once a launch, without holding up the
 * window. Models are read ahead for a workspace with projects, and otherwise on
 * demand.
 */

/** Why the window didn't open, in words: a refusal by its code in the window's words, else as it was said. */
export const failedOpenWords = (failure: unknown): string =>
  failure instanceof ApiError ? errorWords(failure) : failure instanceof Error && failure.message !== '' ? failure.message : String(failure)

export const openWindow = async (port: DomMessagePort, host: Host, workspace?: WorkspaceState) => {
  host.startup?.('open-window-start')
  const began = performance.now()
  const timed = async <A>(stage: string, read: () => Promise<A>): Promise<A> => {
    host.startup?.(`${stage}-start`)
    const at = performance.now()
    try {
      return await read()
    } finally {
      host.startup?.(stage, Math.round(performance.now() - at))
    }
  }
  const answerPermission = workspace?.current.kind === 'https' ? host.workspaces?.answerPermission : undefined
  const client = await timed('client-created', () => connect(port, workspace?.identity, answerPermission))
  // A workspace's relay names, as it says them now, kept with it: one paired before its relay was on is reached from anywhere next time.
  const relays = client.connection?.relays
  if (workspace?.current.kind === 'https' && relays !== undefined) void host.workspaces?.relays?.(relays).catch(() => undefined)
  const cache = makeQueryClient()
  const read = reads(client)
  // The window's store, kept in memory for this workspace while the window lives: one connected again opens on it.
  const synced = await startSync(
    client.workspace,
    keptFor(workspace !== undefined && workspace.current.kind !== 'local' ? workspace.current.workspace.workspaceId : 'local'),
  )
  // The store watches from where it first read, the projects, held for as long as the window is: what is read after it
  // is followed from there, and nothing after is missed.
  await timed('first-collections', () => synced.hold({ of: 'projects' }))
  const listed = await timed('first-projects', () =>
    cache.fetchQuery(read.projects()).catch((failure: unknown) => {
      // A runtime of another API version answers every call the same; the window never half-opens over it.
      if ((workspace !== undefined && workspace.current.kind !== 'local') || refusedAs(failure, 'ApiVersionMismatch')) throw failure
      return null
    }),
  )
  // Where each of the workspace's logs stood as the projects were read: on another computer's workspace, checked as its own.
  if (workspace !== undefined && workspace.current.kind !== 'local')
    checkedPositions(listed?.positions, workspace.current.workspace.workspaceId)
  const feed = follow(client, cache, synced)
  // On another computer's workspace, a new project's folders are the workspace's own.
  const services: Services = {
    client,
    host: client.connection === undefined ? host : foldersOnWorkspace(host, client),
    cache,
    feed,
    synced,
  }
  const router = makeRouter({ client, cache, synced })
  await timed('first-route', () => router.load())
  host.startup?.('open-window-resolved', Math.round(performance.now() - began))

  const kept = tabsStoreOf(client).get().kept
  const known = new Set(listed?.projects.map((project) => project.id) ?? [])
  const readAhead = () =>
    (kept?.open ?? [])
      .filter((projectId) => known.has(projectId))
      .map((projectId) => {
        const place = kept?.places[projectId]
        return place?.kind === 'thread'
          ? router.preloadRoute({ to: '/threads/$threadId', params: { threadId: place.threadId } })
          : router.preloadRoute({ to: '/projects/$projectId', params: { projectId } })
      })
  const hasProjects = (listed?.projects.length ?? 0) > 0
  let started = false
  const afterOpen = () => {
    if (started) return
    started = true
    // Join a mounted screen's status read instead of starting a second set of cold CLIs.
    void cache.fetchQuery(read.status()).catch(() => undefined)
    if (hasProjects) readModelsAhead(client)
    void Promise.allSettled(readAhead())
  }
  return { services, router, afterOpen, hasProjects }
}
