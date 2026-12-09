import { createRoute, redirect } from '@tanstack/react-router'

import type { ProjectList } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import type { QueryClient } from '@tanstack/react-query'

import type { Client } from '../../data/client'
import { held, keys, type Read, readFirst, reads, threadReads } from '../../data/reads'
import { rootRoute } from '../../root'
import { ThreadPending } from '../../shared/window/Pending'
import { keptStoreOf, keyOf, useShown } from '../tabs/kept'

/**
 * The task on show: each task has a screen of its own, so nothing read for
 * the one before, its face or which project it is in, carries over to it;
 * kept while the person is elsewhere and shown again as they come back (`KeptScreens`).
 */
function Task() {
  const { threadId } = taskRoute.useParams()
  useShown({ kind: 'thread', threadId })
  return null
}

/** How long a task opening anew waits for its thread read again, where the window holds it out of date, before it opens on that. */
export const FRESH_WITHIN = 250

/**
 * What a task's screen opens on: what the window holds, at once. Unless its screen isn't kept, and what the window holds of
 * it, read ahead as the person reached for it before (`intent.ts`), the feed has said is out of date since: its screen,
 * opening anew, decides once what it opens on (its outputs, ready; else its conversation), so it waits for the read the
 * press began, briefly, and opens on what is held only past that, as a busy runtime would keep it.
 */
const opening = (client: Client, cache: QueryClient, threadId: string, options: Read): Promise<unknown> => {
  const kept = keptStoreOf(client)
    .get()
    .screens.some((screen) => screen.key === keyOf({ kind: 'thread', threadId }))
  if (kept || cache.getQueryState(options.queryKey)?.isInvalidated !== true) return held(cache, options)
  let waited: ReturnType<typeof setTimeout> | undefined
  return Promise.race([
    cache.fetchQuery(options),
    new Promise((resolve) => (waited = setTimeout(resolve, FRESH_WITHIN))).then(() => held(cache, options)),
  ]).finally(() => clearTimeout(waited))
}

/** A task, by its thread. */
export const taskRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: '/threads/$threadId',
  component: Task,
  pendingComponent: ThreadPending,
  // A coordinator's thread, as a question it asks opens from the workspace, a notification or the edge, is its project's conversation.
  // One the window holds as a task's is none, and goes on at once. Which project's it is, is read from the projects held: a
  // project's coordinator keeps its thread for good. Only with none held yet does the window wait for them first.
  beforeLoad: async ({ context: { client, cache }, params: { threadId } }) => {
    if (cache.getQueryData(keys.thread(threadId)) !== undefined) return
    const listed = cache.getQueryData<ProjectList>(keys.projects) ?? (await cache.fetchQuery(reads(client).projects()).catch(() => null))
    const project = listed?.projects.find((one) => one.coordinatorThreadId === threadId)
    if (project !== undefined)
      throw redirect({ to: '/projects/$projectId', params: { projectId: project.id }, search: { room: Room.Talk } })
  },
  // The thread and the agents, so it shows whole from the first frame; one the window holds shows at once, and is read again behind it.
  loader: ({ context: { client, cache, synced }, params: { threadId } }) =>
    readFirst(
      ...threadReads(reads(client), threadId).map((options) => opening(client, cache, threadId, options)),
      synced.opening({ of: 'items', threadId }),
    ),
})
