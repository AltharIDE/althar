import { type QueryClient, useQuery } from '@tanstack/react-query'
import { useCallback, useSyncExternalStore } from 'react'

import { type WorkspaceWorker, type WorkspaceWorkers, workerName } from '@althar/contracts'
import type { UpdatingWorker, WorkerUpdateView } from '@althar/ui/setup'
import { words } from '@althar/words'

import { newer } from '../../../workspaces/workspaces'
import type { Client } from '../../data/client'
import { keys } from '../../data/reads'
import { useServices } from '../../data/Services'
import { tasksOf } from './useWorkers'

/*
 * A worker's update, as the window offers and runs it: the release its update
 * really brings it to, which is its workspace's own, named to the worker as it
 * is asked (`WorkspaceWorkers.release`), and never a newer one published that
 * the workspace doesn't run, since its workers run its release and no other.
 * From an older workspace, which names none, only a worker whose own updater
 * moves to the newest published (0.3.4 or before) has a release to go to. Each
 * worker's release against it, and what its workspace says of its update
 * (`WorkspaceWorker.update`), as the kit says it (`WorkerUpdateView`).
 *
 * What the person pressed shows at once and holds, by worker, until a read
 * the workspace answered after taking it says so: a read that left before it
 * (the poll, a refresh, another view's) can't put Update or Cancel back
 * meanwhile. Where the workspace refuses an update, that worker's update says
 * why, with Try again, until it's asked again; a Cancel too late says so on
 * the update under way.
 */

export const updateText = words.app.connections.workerUpdates

/**
 * The releases a workspace's workers update by: its own, which it names to each it asks (none from an older workspace), and
 * the newest published, where main can find it, which its workers get only once the workspace runs it.
 */
export interface WorkerReleases {
  readonly workspace: string | null
  readonly published: string | null
}

/** The releases a workspace's workers update by, as it names its own and main finds the newest published. */
export const useWorkerReleases = (workers: WorkspaceWorkers | null | undefined): WorkerReleases => {
  const workspace = workers?.release ?? null
  const published = useNewestWorkerRelease((workers?.workers ?? []).some((one) => one.release !== undefined || one.connected))
  return { workspace, published }
}

/**
 * The release a worker's update really brings it to: its workspace's own, the one its workspace names as it asks; from an older
 * workspace, which names none, the newest published, but only for a worker whose own updater moves to that by itself (one that
 * takes its workspace's release would be asked with none, and refuses). Null where it has none to go to.
 */
export const targetOf = (worker: WorkspaceWorker, releases: WorkerReleases): string | null =>
  releases.workspace ?? (worker.takesNamedRelease === true ? null : releases.published)

/** A newer release is published than the workspace runs: its workers get it only once the workspace updates, first. */
export const workspaceFirst = (releases: WorkerReleases): boolean =>
  releases.workspace !== null && releases.published !== null && newer(releases.published, releases.workspace)

/** The newest worker release published, where main can find it: null where none is, or it can't be found out. */
const useNewestWorkerRelease = (enabled = true): string | null => {
  const { host } = useServices()
  const release = host.workers?.release
  return (
    useQuery({
      queryKey: ['workers', 'release'],
      queryFn: async () => {
        const found = await release!(false)
        return found.kind === 'ready' ? found.version : null
      },
      enabled: enabled && release !== undefined,
      staleTime: 10 * 60_000,
      refetchInterval: 30 * 60_000,
      retry: false,
    }).data ?? null
  )
}

/* ---- what was pressed, and what the workspace refused, by worker ----------------------------------- */

/** An update asked, asked anyway, or taken back, by worker: held until a read the workspace answered after taking it. */
export type Intent = 'update' | 'anyway' | 'cancel'

interface Pressed {
  /** Pressed, and not yet confirmed by a fresh read. */
  readonly intents: ReadonlyMap<string, Intent>
  /** Why the workspace refused to ask a worker, as it said: until it's asked again. */
  readonly refused: ReadonlyMap<string, string>
  /** A Cancel the workspace refused, as the update had started: said on it until it ends, or the next press. */
  readonly cancelRefused: ReadonlyMap<string, string>
}

let pressed: Pressed = { intents: new Map(), refused: new Map(), cancelRefused: new Map() }
const listeners = new Set<() => void>()
const change = (next: (was: Pressed) => Partial<Pressed>) => {
  pressed = { ...pressed, ...next(pressed) }
  for (const listener of listeners) listener()
}
const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => void listeners.delete(listener)
}
const without = <V>(map: ReadonlyMap<string, V>, id: string) => {
  const next = new Map(map)
  next.delete(id)
  return next
}
/** Each worker's last press, by a number of its own: a confirmation for an earlier one lets nothing go. */
const presses = new Map<string, number>()
let pressCount = 0
const press = (workerId: string): number => {
  pressCount += 1
  presses.set(workerId, pressCount)
  return pressCount
}
/** How soon a confirming read that failed is tried again, doubling up to the last. */
export const confirmTiming = { firstMs: 1_000, maxMs: 30_000 }

/** What was pressed and not yet confirmed, and what the workspace refused, by worker. */
export const usePressed = (): Pressed => useSyncExternalStore(subscribe, () => pressed)

/**
 * The workers as a read says them, with what was pressed and not yet confirmed laid over: an update asked shows asked
 * where the read doesn't yet say it's under way; one taken back shows none where the read still has it asked.
 */
export const withIntents = (workers: WorkspaceWorkers | null, intents: ReadonlyMap<string, Intent>): WorkspaceWorkers | null =>
  workers === null || intents.size === 0
    ? workers
    : {
        ...workers,
        workers: workers.workers.map((one) => {
          const intent = intents.get(one.workerId)
          const state = one.update?.state
          const going = state === 'asked' || state === 'started' || state === 'waiting'
          if (intent === 'update' && !going) return { ...one, update: { state: 'asked' } }
          // Anyway: told now, whatever runs there.
          if (intent === 'anyway' && state !== 'started') return { ...one, update: { state: 'started' } }
          if (intent === 'cancel' && (state === 'asked' || state === 'waiting')) {
            const { update: _, ...rest } = one
            return rest
          }
          return one
        }),
      }

/**
 * Where a worker's update stands, as the window shows it, against the release its update brings it to (`targetOf`): none where
 * it runs that one and none was asked for, or neither its release nor that one is known.
 */
export const workerUpdateOf = (
  worker: WorkspaceWorker,
  target: string | null,
  refused?: string,
  cancelRefused?: string,
): WorkerUpdateView | undefined => {
  // Behind that release; where it doesn't say its own, behind its workspace's, as one its workspace serves a version behind is.
  // One its workspace turns away for its release isn't connected, and its reach says to update it: not said twice.
  const behind =
    target !== null && (worker.release === undefined ? worker.connected && worker.behind === 'worker' : newer(target, worker.release))
  const to = target ?? worker.release ?? ''
  // Update anyway moves only a worker whose updater can: an older one's waits for its runs whatever it's told.
  const anyway = worker.takesNamedRelease === true ? {} : { anyway: false }
  if (refused !== undefined) return { state: 'failed', to, message: refused }
  const update = worker.update
  switch (update?.state) {
    case 'asked':
      // Asked and not yet told: away, once it connects; else once nothing runs there, before its next task. Nothing is
      // got until its updater runs (`started`), so it never shows as getting, and Update anyway moves it now.
      return !worker.connected ? { state: 'whenOnline', to } : { state: 'afterTask', to, ...anyway }
    case 'waiting':
      // Something runs there: it is told once that's over, and says what of its workspace's it waits for, where it knows; where
      // it knows none, that something still runs on it.
      return !worker.connected
        ? { state: 'whenOnline', to }
        : update.for === undefined || update.for.length === 0
          ? { state: 'afterTask', to, ...anyway, ...(tasksOf(worker).length === 0 ? { busy: true } : {}) }
          : { state: 'afterTask', to, ...anyway, waitsFor: update.for.map(({ title, why }) => ({ title, why })) }
    case 'started':
      // Told: its updater looks whether anything runs there, then gets the release and restarts it, gone from its workspace
      // meanwhile. Nothing says when it gets the release, so it says only that the update starts: one that finds work
      // there answers waiting, and says so.
      return {
        state: 'running',
        to,
        step: worker.connected ? 'starting' : 'restarting',
        ...(cancelRefused === undefined ? {} : { note: cancelRefused }),
      }
    case 'done':
      return { state: 'done', version: update.version }
    case 'failed':
      return { state: 'failed', to, message: update.message }
    case 'current':
      // Its updater stayed on another release than the one asked: failed, saying both, at once; one that says none, and is
      // still behind, found nothing it trusts.
      if (update.version !== undefined && target !== null && update.version !== target)
        return { state: 'failed', to, message: updateText.otherRelease(update.version, target) }
      return behind ? { state: 'failed', to, message: updateText.noneNewer } : undefined
    case undefined:
      if (!behind || target === null) return undefined
      return worker.updatesOnRequest === true
        ? { state: 'offer', to: target, ...(worker.release === undefined ? {} : { from: worker.release }) }
        : { state: 'byItself', to: target }
  }
}

/** The workspace's workers as their updates need them, for the kit's `fleetUpdate`. */
export const updatingWorkersOf = (workers: WorkspaceWorkers | null, releases: WorkerReleases, said: Pressed): UpdatingWorker[] =>
  (withIntents(workers, said.intents)?.workers ?? []).map((worker) => ({
    id: worker.workerId,
    name: workerName(worker),
    tasks: tasksOf(worker).map((task) => ({ title: task.title })),
    update: workerUpdateOf(worker, targetOf(worker, releases), said.refused.get(worker.workerId), said.cancelRefused.get(worker.workerId)),
  }))

/** Whether any worker's update is asked for or under way: its workspace is read more often then. */
export const updating = (workers: WorkspaceWorkers | null | undefined) =>
  (workers?.workers ?? []).some(
    (one) => one.update?.state === 'asked' || one.update?.state === 'started' || one.update?.state === 'waiting',
  )

export interface WorkerUpdatesModel {
  /**
   * Asks these workers to update: each shows asked at once; `anyway`, under way at once, what runs there stopping. One the
   * workspace refuses says why.
   */
  readonly update: (workerIds: readonly string[], anyway?: boolean) => void
  /** Takes back an update asked of a worker that hasn't started: at once, back with why where the workspace refuses. */
  readonly cancel: (workerId: string) => void
}

/**
 * The workspace took a press, or refused it: a read of its own, sent now (any read still out is let go), and only its answer,
 * in the cache, lets the press go. Where it fails, as on a dropped connection, the press holds and it's read again,
 * more slowly each time. Pressed again since, that press settles itself.
 */
const confirm = (cache: QueryClient, client: Client, workerId: string, pressed: number, attempt = 0): void => {
  if (presses.get(workerId) !== pressed) return
  void cache
    .cancelQueries({ queryKey: keys.workers })
    .then(() => cache.fetchQuery({ queryKey: keys.workers, queryFn: () => client.getWorkers(), staleTime: 0, retry: false }))
    .then(
      () => {
        if (presses.get(workerId) === pressed) change((was) => ({ intents: without(was.intents, workerId) }))
      },
      () => {
        setTimeout(
          () => confirm(cache, client, workerId, pressed, attempt + 1),
          Math.min(confirmTiming.maxMs, confirmTiming.firstMs * 2 ** attempt),
        )
      },
    )
}

export const useWorkerUpdates = (): WorkerUpdatesModel => {
  const { client, cache } = useServices()
  const settle = useCallback((workerId: string, pressed: number) => confirm(cache, client, workerId, pressed), [cache, client])
  const update = useCallback(
    (workerIds: readonly string[], anyway = false) => {
      if (workerIds.length === 0) return
      void cache.cancelQueries({ queryKey: keys.workers })
      change((was) => {
        const intents = new Map(was.intents)
        const refused = new Map(was.refused)
        const cancelRefused = new Map(was.cancelRefused)
        for (const id of workerIds) {
          intents.set(id, anyway ? 'anyway' : 'update')
          refused.delete(id)
          cancelRefused.delete(id)
        }
        return { intents, refused, cancelRefused }
      })
      for (const workerId of workerIds) {
        const pressed = press(workerId)
        client.updateWorker({ workerId, ...(anyway ? { anyway: true } : {}) }).then(
          () => settle(workerId, pressed),
          (error: unknown) => {
            // Pressed again since: what became of this one says nothing of that.
            if (presses.get(workerId) !== pressed) return
            change((was) => ({ refused: new Map(was.refused).set(workerId, error instanceof Error ? error.message : updateText.refused) }))
            settle(workerId, pressed)
          },
        )
      }
    },
    [cache, client, settle],
  )
  const cancel = useCallback(
    (workerId: string) => {
      void cache.cancelQueries({ queryKey: keys.workers })
      change((was) => ({ intents: new Map(was.intents).set(workerId, 'cancel'), cancelRefused: without(was.cancelRefused, workerId) }))
      const pressed = press(workerId)
      client.cancelWorkerUpdate({ workerId }).then(
        () => settle(workerId, pressed),
        () => {
          if (presses.get(workerId) !== pressed) return
          // Told already: it goes on, and says so where Cancel was pressed.
          change((was) => ({
            intents: without(was.intents, workerId),
            cancelRefused: new Map(was.cancelRefused).set(workerId, updateText.cancelRefused),
          }))
          settle(workerId, pressed)
        },
      )
    },
    [cache, client, settle],
  )
  return { update, cancel }
}

/** For tests: forgets what was pressed. */
export const forgetPressed = () => {
  presses.clear()
  change(() => ({ intents: new Map(), refused: new Map(), cancelRefused: new Map() }))
}
