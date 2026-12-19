import { type WorkspaceWorker, type WorkspaceWorkers, type ProjectWorker, type WorkerUpdate, workerName } from '@althar/contracts'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { WorkerLoad } from '../../workflow/busy/busy'
import type { WorkerExecutionPlatform } from '../../store/plans/workerExecution'

/*
 * The workspace's workers as Settings › Computers and the load popover list them
 * (ADR-103): each worker the workspace enrolled, from its ledger, whether it is
 * connected now and what it reported, the projects it may work on by name,
 * and what it runs. One that runs tasks side by side runs the tasks whose
 * agents are at work there (Busy's `workers`), against its own number: a
 * folder it keeps open for a task done, stopped or at rest is no task it runs.
 * An older release runs the task whose folder its run holds, a follow-up
 * to a settled task included and through a dropped connection; while it is
 * still being readied, before it holds one, the running task whose accepted
 * plan placed it there. A workspace that isn't listening for workers says so,
 * with none.
 */

/** When a worker was last connected, as the window reads it: ISO 8601 times; null for one that never has. */
const seenOf = (seen: { readonly connectedAt: number; readonly leftAt?: number } | null) =>
  seen === null
    ? null
    : {
        connectedAt: new Date(seen.connectedAt).toISOString(),
        ...(seen.leftAt === undefined ? {} : { leftAt: new Date(seen.leftAt).toISOString() }),
      }

export const workspaceWorkers = (
  platform: WorkerExecutionPlatform | undefined,
  /** How busy each is against its own number, by id (Busy's `workers`); none where it can't be read. */
  loads: ReadonlyMap<string, WorkerLoad> = new Map(),
) =>
  Effect.gen(function* () {
    const enrolled = platform?.enrolled?.() ?? null
    // A workspace that is its own authority adds workers itself, listening or not yet.
    const adds = platform?.admin === undefined || platform.adds?.() === false ? {} : { adds: true }
    if (enrolled === null) return { enabled: false, workers: [], ...adds } satisfies WorkspaceWorkers
    if (enrolled.length === 0) return { enabled: true, workers: [], ...adds } satisfies WorkspaceWorkers
    const sql = yield* SqlClient.SqlClient
    const ids = [...new Set(enrolled.flatMap((worker) => worker.projectIds))]
    const names = ids.length === 0 ? [] : yield* sql<{ id: string; name: string }>`SELECT id, name FROM projects WHERE id IN ${sql.in(ids)}`
    const nameOf = new Map(names.map(({ id, name }) => [id, name]))
    type Task = { taskId: string; threadId: string; title: string; project: string }
    // The task each worker's run holds a folder of, by that folder.
    const held = enrolled.flatMap((worker) => (worker.folderId === undefined ? [] : [worker.folderId]))
    const holding =
      held.length === 0
        ? []
        : yield* sql<Task & { folderId: string }>`
          SELECT w.id AS folder_id, t.id AS task_id, th.id AS thread_id, t.title, p.name AS project
          FROM folders w JOIN tasks t ON t.id = w.task_id JOIN projects p ON p.id = t.project_id
          JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
          WHERE w.id IN ${sql.in(held)}`
    const byWorkspace = new Map(holding.map(({ folderId, ...task }) => [folderId, task]))
    // The tasks at work on those that run side by side, by id.
    const atWork = [
      ...new Set(
        enrolled.flatMap((worker) => (worker.connected && worker.sideBySide === true ? (loads.get(worker.workerId)?.running ?? []) : [])),
      ),
    ]
    const working =
      atWork.length === 0
        ? []
        : yield* sql<Task>`
          SELECT t.id AS task_id, th.id AS thread_id, t.title, p.name AS project
          FROM tasks t JOIN projects p ON p.id = t.project_id JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
          WHERE t.id IN ${sql.in(atWork)}`
    const byTask = new Map(working.map((task) => [task.taskId, task]))
    // A worker still being readied holds no folder yet: which of the workspace's running tasks were placed on which worker.
    const running = enrolled.some((worker) => worker.busy && worker.folderId === undefined)
      ? yield* sql<Task & { workerId: string | null }>`
          SELECT t.id AS task_id, th.id AS thread_id, t.title, p.name AS project, (
            SELECT json_extract(tp.parameters, '$.workerId') FROM task_plans tp
            WHERE tp.task_id = t.id AND tp.state = 'accepted' ORDER BY tp.decided_at DESC, tp.rowid DESC LIMIT 1
          ) AS worker_id
          FROM tasks t JOIN projects p ON p.id = t.project_id JOIN threads th ON th.task_id = t.id AND th.kind = 'task'
          WHERE EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.id AND r.state = 'running')`
      : []
    const placed = new Map(running.flatMap(({ workerId, ...task }) => (workerId === null ? [] : [[workerId, task] as const])))
    // The tasks an update that waits waits for, by the worktree of each one's folder there.
    const waitedOn = [...new Set(enrolled.flatMap((worker) => (worker.updateWaitsFor ?? []).map((wait) => wait.worktree)))]
    const byWorktree =
      waitedOn.length === 0
        ? new Map<string, { taskId: string; title: string }>()
        : new Map(
            (yield* sql<{ path: string; taskId: string; title: string }>`
              SELECT w.path, t.id AS task_id, t.title FROM folders w JOIN tasks t ON t.id = w.task_id
              WHERE w.path IN ${sql.in(waitedOn)}`).map(({ path, ...task }) => [path, task] as const),
          )
    /** Where its update stands, with what of the workspace's it waits for, where it waits for that. */
    const updateOf = (worker: (typeof enrolled)[number]): WorkerUpdate | undefined => {
      const update = worker.update
      if (update?.state !== 'waiting') return update
      const waits = (worker.updateWaitsFor ?? []).flatMap(({ worktree, why }) => {
        const task = byWorktree.get(worktree)
        return task === undefined ? [] : [{ ...task, why }]
      })
      return waits.length === 0 ? { state: 'waiting' } : { state: 'waiting', for: waits }
    }
    const taskOf = (worker: (typeof enrolled)[number]): Task | null =>
      (worker.folderId === undefined ? undefined : byWorkspace.get(worker.folderId)) ?? placed.get(worker.workerId) ?? null
    /** What it runs: side by side, the tasks at work there, and whether it takes no more; else the one task it holds. */
    const runs = (worker: (typeof enrolled)[number]) => {
      const load = loads.get(worker.workerId)
      if (worker.connected && worker.sideBySide === true) {
        const tasks = (load?.running ?? []).flatMap((taskId) => {
          const task = byTask.get(taskId)
          return task === undefined ? [] : [task]
        })
        return {
          busy: load?.full ?? worker.updating === true,
          tasks,
          ...(load === undefined ? {} : { atOnce: load.atOnce }),
          // What its transport holds open, a run or a kept folder: what keeps it from being taken out (`revoke`).
          ...(worker.busy ? { inUse: true as const } : {}),
        }
      }
      const task = worker.busy ? taskOf(worker) : null
      return { busy: worker.busy, tasks: task === null ? [] : [task] }
    }
    const workers = enrolled.map((worker): WorkspaceWorker => {
      const { busy, tasks, ...more } = runs(worker)
      const load = loads.get(worker.workerId)
      // An update asked for or waiting on its tasks isn't one under way: it works on, as Busy has it (`updateAsked`).
      const pending = worker.update?.state === 'asked' || worker.update?.state === 'waiting'
      const activity = !worker.connected
        ? undefined
        : worker.updating === true && !pending
          ? 'updating'
          : load === undefined
            ? undefined
            : load.running.length > 0
              ? 'working'
              : 'idle'
      const update = updateOf(worker)
      return {
        workerId: worker.workerId,
        ...(worker.name === undefined ? {} : { name: worker.name }),
        ...(worker.ssh === undefined ? {} : { ssh: worker.ssh }),
        ...(worker.signedIn === undefined ? {} : { signedIn: worker.signedIn }),
        ...(worker.release === undefined ? {} : { release: worker.release }),
        ...(worker.updatesOnRequest === true ? { updatesOnRequest: true } : {}),
        ...(worker.takesNamedRelease === true ? { takesNamedRelease: true } : {}),
        ...(worker.behind === undefined ? {} : { behind: worker.behind }),
        ...(update === undefined ? {} : { update }),
        ...(worker.readiness === undefined ? {} : { readiness: worker.readiness }),
        ...(worker.anyProject === undefined ? {} : { anyProject: worker.anyProject }),
        connected: worker.connected,
        busy,
        ...(activity === undefined ? {} : { activity }),
        tasks,
        ...(more.atOnce === undefined ? {} : { atOnce: more.atOnce }),
        ...(more.inUse === undefined ? {} : { inUse: more.inUse }),
        ...(worker.capacity === undefined ? {} : { capacity: worker.capacity }),
        providers: worker.providers,
        projects: worker.projectIds.flatMap((id) => {
          const name = nameOf.get(id)
          return name === undefined ? [] : [{ id, name }]
        }),
        task: tasks[0] ?? null,
        ...(worker.seen === undefined ? {} : { seen: seenOf(worker.seen) }),
        ...(worker.joinedWith === undefined ? {} : { joinedWith: [...worker.joinedWith] }),
      }
    })
    const addresses = platform?.addresses?.() ?? null
    const release = platform?.release?.()
    return {
      enabled: true,
      workers,
      ...adds,
      ...(addresses === null ? {} : { addresses: [...addresses] }),
      ...(release === undefined ? {} : { release }),
    } satisfies WorkspaceWorkers
  })

/** A worker the workspace enrolled as the window names it: as the person added it, else by its system and the end of its id. */
export const enrolledName = (platform: WorkerExecutionPlatform | undefined, workerId: string) => {
  const worker = platform?.enrolled?.()?.find((one) => one.workerId === workerId)
  return workerName({
    workerId,
    ...(worker?.name === undefined ? {} : { name: worker.name }),
    ...(worker?.capacity === undefined ? {} : { capacity: worker.capacity }),
  })
}

/**
 * A project's connected workers as placement and Runs on judge them: each that runs tasks side by side says how busy it is
 * against its own number (Busy's `workers`), and is busy, so a pick of any free worker passes over it, once it is full.
 * The transport's own list says busy of one only while it updates; one place to read them keeps Runs on, a plan's
 * acceptance and a draft's launch on one answer.
 */
export const withLoads = (workers: ReadonlyArray<ProjectWorker>, loads: ReadonlyMap<string, WorkerLoad>): ReadonlyArray<ProjectWorker> =>
  workers.flatMap((worker) => {
    const load = loads.get(worker.workerId)
    // Being removed, it is as good as gone: nothing is placed on it (workflow/runs/workerRemoval.ts).
    if (load?.leaving === true) return []
    if (worker.sideBySide !== true || load === undefined) return [worker]
    return [{ ...worker, busy: worker.busy || load.full, load: { running: load.running.length, atOnce: load.atOnce.count } }]
  })

/**
 * The workers allowed on a project that aren't connected now, as the project's list gives them beside those that are: each
 * named, marked offline, with no agents, so Runs on lists it as Not connected and nothing is placed on it. Placement reads
 * only the connected (`list`), so these never take a task.
 */
export const offlineWorkers = (
  platform: WorkerExecutionPlatform | undefined,
  projectId: string,
  connected: ReadonlyArray<Pick<ProjectWorker, 'workerId'>>,
): ReadonlyArray<ProjectWorker> =>
  (platform?.enrolled?.() ?? []).flatMap((worker): ReadonlyArray<ProjectWorker> =>
    worker.connected || !worker.projectIds.includes(projectId) || connected.some((one) => one.workerId === worker.workerId)
      ? []
      : [
          {
            workerId: worker.workerId,
            ...(worker.name === undefined ? {} : { name: worker.name }),
            providers: [],
            busy: worker.busy,
            offline: true,
          },
        ],
  )
