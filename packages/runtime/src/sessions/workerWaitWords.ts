import { workerName, workerNameOf } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'

import { addItem } from '../store/threads/threads'
import { holdWords, type WorkerHold } from '../store/plans/workerWait'
import type { WorkerExecutionPlatform } from '../store/plans/workerExecution'

/*
 * What a lead's thread says as it waits for its worker (sessions.ts): the worker by the person's name for it, what holds it,
 * and the notice that says so, which keeps what waits on the lead from reading as unsent (read/queries/queries.ts).
 */

/**
 * A worker by the name the person gave it: the workspace's own list has one away too, which the project's (connected
 * only) doesn't.
 */
export const workerNameFor = (platform: WorkerExecutionPlatform | undefined, projectId: ProjectId, workerId: string) => {
  const enrolled = platform?.enrolled?.()?.find((one) => one.workerId === workerId)
  const listed = platform?.list(projectId).find((one) => one.workerId === workerId)
  const name = enrolled?.name ?? listed?.name
  return name ?? (listed === undefined ? workerNameOf(workerId) : workerName(listed))
}

/** What the thread says its lead waits for on its worker, by the worker's name and the task that holds it, if known. */
export const waitWords = (
  platform: WorkerExecutionPlatform | undefined,
  projectId: ProjectId,
  workerId: string,
  hold: WorkerHold,
  held: { readonly title: string } | undefined,
  own: boolean,
) =>
  holdWords(
    workerNameFor(platform, projectId, workerId),
    hold,
    held === undefined ? undefined : own ? { own: true } : { own: false, title: held.title },
    // What of the task holding it runs there now, where the workspace has its folder open: a Run alone is said as one.
    platform?.held?.(workerId),
  )

/** Says the thread's lead waits for its worker: said so, what waits for it isn't unsent (read/queries/queries.ts). */
export const sayWaiting = (
  ref: { readonly projectId: ProjectId; readonly threadId: string },
  workerId: string,
  words: { readonly title: string; readonly description: string | null },
) =>
  addItem(ref, 'notice', {
    source: 'runtime',
    severity: 'info',
    title: words.title,
    ...(words.description === null ? {} : { description: words.description }),
    waitsForWorker: workerId,
  })
