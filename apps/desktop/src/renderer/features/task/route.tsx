import { createRoute, redirect } from '@tanstack/react-router'

import type { Machine, ProjectList, ThreadSnapshot } from '@althar/contracts'
import { Room } from '@althar/ui/foundations'

import type { QueryClient } from '@tanstack/react-query'

import { boardSnapshotOf } from '../../data/boards'
import type { Client } from '../../data/client'
import { held, keys, type Read, readFirst, reads, threadReads } from '../../data/reads'
import type { Synced } from '../../data/synced'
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

/**
 * The task of a chat with no project on this thread, which the workspace opens, or null for any other thread. Only where the workspace
 * is the person's own computer, which has a place for such chats, and only from what the window holds: its chats as the
 * place's board has them, or the thread read before. Nothing is waited on before the thread's read: a task opens at once, and
 * a chat reached cold, in a window that held none of it, goes to the home once its thread is read.
 */
const chatOf = (cache: QueryClient, synced: Synced, threadId: string): string | null => {
  const place = cache.getQueryData<Machine>(keys.machine)?.chats?.projectId
  if (place === undefined) return null
  const listed = boardSnapshotOf(synced.screens.board(place).getSnapshot())?.tasks.find((task) => task.threadId === threadId)
  if (listed !== undefined) return listed.taskId
  const thread = cache.getQueryData<ThreadSnapshot>(keys.thread(threadId))
  return thread?.project.id === place ? thread.task.id : null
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
  // A chat of the person's with no project, however it is reached, opens on the home, at the side of their other chats.
  beforeLoad: async ({ context: { client, cache, synced }, params: { threadId } }) => {
    const chat = chatOf(cache, synced, threadId)
    if (chat !== null) throw redirect({ to: '/', search: { chat } })
    if (cache.getQueryData(keys.thread(threadId)) !== undefined) return
    const listed = cache.getQueryData<ProjectList>(keys.projects) ?? (await cache.fetchQuery(reads(client).projects()).catch(() => null))
    const project = listed?.projects.find((one) => one.coordinatorThreadId === threadId)
    if (project !== undefined)
      throw redirect({ to: '/projects/$projectId', params: { projectId: project.id }, search: { room: Room.Talk } })
  },
  // The thread and the agents, so it shows whole from the first frame; one the window holds shows at once, and is read again behind it.
  // With them, where the workspace keeps chats, the machine: a thread read cold that is one of them goes to the home all the same.
  loader: async ({ context: { client, cache, synced }, params: { threadId } }) => {
    const read = reads(client)
    await readFirst(
      ...threadReads(read, threadId).map((options) => opening(client, cache, threadId, options)),
      synced.opening({ of: 'items', threadId }),
      ...(read.allows('GetMachine') ? [held(cache, read.machine())] : []),
    )
    const chat = chatOf(cache, synced, threadId)
    if (chat !== null) throw redirect({ to: '/', search: { chat } })
  },
})
