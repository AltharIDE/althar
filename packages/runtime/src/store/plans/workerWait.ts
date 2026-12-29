import { WORKER_RECONNECT_ROUND_MS } from '@althar/worker-protocol'
import { Data, Duration } from 'effect'

import type { EnrolledWorkerState, WorkerExecutionPlatform, WorkerHeld } from './workerExecution'

/** A pending update can wait on a task's open folder. Once started, it admits no work. */
export const updatePending = (update: EnrolledWorkerState['update']) => update?.state === 'asked' || update?.state === 'waiting'

/**
 * What keeps a worker from taking a lead's run now, where something does. A worker of an older release runs one agent at
 * a time: another task's run there, one being readied, or a run of this task's own that it hasn't said has stopped (as
 * after a lost connection, until it reconnects and reconciles) holds it. One that runs tasks side by side is held only
 * while it updates, or, as Busy says (`gateStarts`), while as many tasks are at work there as its own number. Either is
 * held while it isn't connected, for a while, as between two runs or while it reconnects. Nothing where it is free to
 * take the run.
 */
export type WorkerHold =
  /** Not connected now; `never` where it has never connected to this workspace, as one that can't reach it hasn't. */
  | { readonly kind: 'away'; readonly folderId?: string; readonly never?: boolean }
  | { readonly kind: 'busy'; readonly folderId?: string }
  /** It runs tasks side by side, and updates now. */
  | { readonly kind: 'updating'; readonly folderId?: undefined }
  /** It runs tasks side by side, as many at work there as its own number. */
  | { readonly kind: 'full'; readonly running: number; readonly atOnce: number; readonly folderId?: undefined }

/** The worker as the workspace has it now, by its own list of the workers it enrolled where it has one, else the project's. */
export const holdOn = (
  platform: WorkerExecutionPlatform,
  projectId: string,
  workerId: string,
  folderId?: string,
): WorkerHold | undefined => {
  const enrolled = platform.enrolled?.()?.find((one) => one.workerId === workerId)
  if (enrolled !== undefined) {
    const holding = enrolled.folderId === undefined ? {} : { folderId: enrolled.folderId }
    if (!enrolled.connected) return { kind: 'away', ...holding, ...(enrolled.seen === null ? { never: true } : {}) }
    // At work on other tasks, one that runs them side by side takes this one too, up to its number, which Busy keeps
    // (`gateStarts`); it holds a start here only while it updates.
    if (enrolled.sideBySide === true) {
      if (enrolled.update?.state === 'started') return { kind: 'updating' }
      if (folderId !== undefined && enrolled.update !== undefined) {
        const resume = platform.resumeOf?.(workerId, folderId)
        // The worker can report the result before its kept folder's stream comes back.
        if (resume === 'away') return { kind: 'away' }
        if (updatePending(enrolled.update) && resume === 'ready') return undefined
      }
      return platform.list(projectId).find((one) => one.workerId === workerId)?.busy === true ? { kind: 'updating' } : undefined
    }
    return enrolled.busy ? { kind: 'busy', ...holding } : undefined
  }
  const listed = platform.list(projectId).find((one) => one.workerId === workerId)
  if (listed === undefined) return { kind: 'away' }
  return listed.busy ? { kind: 'busy' } : undefined
}

/**
 * How a start waits for its worker: how often it looks again; how long it waits for one that isn't connected before it
 * says so (`AWAY_ROUNDS`); and how long it waits before the thread says what it waits for, so a worker free again within
 * moments, as between two runs, isn't said at all.
 */
export interface WorkerWait {
  readonly every: Duration.Duration
  readonly away: Duration.Duration
  readonly sayAfter: Duration.Duration
}

/**
 * How many of a worker's reconnect rounds a start waits for it, by its own timing: it tries its home again at least once
 * each round, so up again after a restart, a slow server's reboot or an update's, it is back within one. Ten of them
 * carry a reboot of a few minutes; a worker away for longer is off, or can't reach its home, and its lead says so.
 */
export const AWAY_ROUNDS = 10

export const WORKER_WAIT: WorkerWait = {
  every: Duration.seconds(2),
  away: Duration.millis(AWAY_ROUNDS * WORKER_RECONNECT_ROUND_MS),
  sayAfter: Duration.seconds(3),
}

/** The task that holds a worker, by the folder its run holds: this one's own, or another's by its title. */
export type WorkerHolder = { readonly own: true } | { readonly own: false; readonly title: string }

/** What the thread says while its lead waits for its worker: what holds it, and who. */
export const holdWords = (
  worker: string,
  hold: WorkerHold,
  holder: WorkerHolder | undefined,
  /** What of the task holding it runs there now, where the workspace has its folder open. */
  uses?: WorkerHeld,
): { readonly title: string; readonly description: string | null } => {
  if (hold.kind === 'away' && hold.never === true)
    return {
      title: `Waiting for ${worker}: it hasn’t connected to this workspace yet.`,
      description: 'Where it can’t reach this workspace, Settings › Computers says why and what to do.',
    }
  if (hold.kind === 'away') return { title: `Waiting for ${worker} to connect again.`, description: null }
  if (hold.kind === 'updating') return { title: `Waiting for ${worker} to finish updating.`, description: null }
  if (hold.kind === 'full')
    return {
      title: `Waiting for ${worker}: ${hold.running} of ${hold.atOnce} at work there.`,
      description: `The lead starts there once one of them is done. Settings › Computers sets how many ${worker} runs at once.`,
    }
  if (holder?.own === true) return { title: `Waiting for ${worker} to stop this task’s last run there.`, description: null }
  // Held only by what the person ran there, it holds it until they stop that: no lead's turn ends it.
  if (uses !== undefined && uses.agents === 0 && uses.commands > 0)
    return {
      title:
        holder === undefined
          ? `Waiting for ${worker}: a run of another task holds it.`
          : `Waiting for ${worker}: a run of “${holder.title}” holds it.`,
      description:
        'The lead starts there once that run is stopped: its release works on one task at a time. Update it to run tasks side by side.',
    }
  return {
    title: holder === undefined ? `Waiting for ${worker}: another run holds it.` : `Waiting for ${worker}: “${holder.title}” runs there.`,
    description:
      'The lead starts there once that one is done: its release works on one task at a time. Update it to run tasks side by side.',
  }
}

/**
 * Why a lead's start gives up on a worker that stayed away longer than a reconnect takes: one that has never connected
 * most often can't reach this workspace, which Computers says why of; one that has, may be off or have lost its way back.
 */
export const awayWords = (worker: string, hold: Extract<WorkerHold, { kind: 'away' }>): string =>
  hold.never === true
    ? `${worker} has never connected to this workspace, so the lead can’t start there. Settings › Computers says why and what to do; or run this task on the workspace.`
    : `${worker} isn’t connected to this workspace, so the lead can’t start there. It may be off, or unable to reach this workspace: Settings › Computers says why.`

/**
 * A lead's start its worker turned away only because another run took it first, between looking and asking: the start
 * waits for the worker again (sessions/sessions.ts), rather than failing or being tried again afresh.
 */
export class WorkerTaken extends Data.TaggedError('WorkerTaken')<{ readonly workerId: string; readonly reason: string }> {}
