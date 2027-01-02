import { existsSync } from 'node:fs'
import { dirname, join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import type { WorkerTorn } from '@althar/worker-protocol/agent-runs'
import { Duration, Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { composeEnvOf } from '../../kit/machine/machine'
import { redact } from '../../store/artifacts/diagnostics'
import { RuntimeConfig } from '../../store/instance/config'
import { Instance } from '../../store/instance/instance'
import { taskWorker } from '../../store/plans/workerExecution'
import { change, fact } from '../../store/records/records'
import { addItem } from '../../store/threads/threads'
import { workerCalled } from '../workers/workerRun'
import { recordedOf } from './recordedSetup'
import { lineOf, runLine, type SetUp, setUpOf } from './setups'

/*
 * A task's folder torn down the way it was set up, just before it goes
 * (ADR-023): the teardown recorded beside its repository's setup, by a lead
 * with record_setup or by the person under Running, undoes what the setup
 * started outside the folder that would outlive it, such as a Compose stack
 * and its volumes. Althar offers none of its own: a teardown is only what
 * was recorded.
 *
 * It runs wherever a task's worktree goes: its finished folder removed
 * (folderCleanup.ts), a change of it joined to another or dropped
 * (changePublishing.ts), or the task moved to the person's checkout
 * (local.ts). As its setup does: in the repository's folder in the
 * worktree, outside any sandbox, in the person's login shell, as Althar's
 * own process, with the stack name the task's folder gives everything that
 * starts in it (`composeOf`), so it acts on that task's stack alone. It
 * carries no task's mark, as settling stops what does. It runs the teardown
 * recorded now, whatever the folder was set up with: what undoes a setup is
 * best known last. A stack the task's other changes in the repository
 * still work beside is left to the last of them to go: joining one change
 * to another, dropping one or moving one to Local undoes nothing they use.
 * Never where nothing set the folder up (an aside's), in
 * another tool's folder, nor in the person's own checkout, Local; nor here
 * for a task on a worker, whose setup ran there. A worker that keeps each
 * task's folder keeps its teardown too (`worker_setup`'s, else the
 * repository's), as each start there sends it (workerOpening.ts), and runs
 * it as it lets the folder go; `workerTornDown` says one that didn't go
 * through. An older worker's folders, a run's own there, close without one.
 *
 * A teardown never holds the folder up: it has two minutes, and one that
 * fails, runs out of time or can't start is logged and said in the task's
 * thread, with the end of what it printed, and the folder goes all the same.
 */

/** How long a teardown may run before it is stopped, unless a test says otherwise. */
const WITHIN = Duration.minutes(2)

/** What the thread says of a teardown that didn't go through, here or on the worker named (`on`): the folder goes all the same. */
export const tornWords = (
  name: string,
  ran: { readonly code: number | null; readonly timedOut: boolean; readonly started: boolean },
  on?: string,
) =>
  `${name}’s teardown${on === undefined ? '' : ` on ${on}`} ${ran.timedOut ? 'ran out of time and was stopped' : !ran.started ? 'couldn’t start' : ran.code === null ? 'didn’t finish' : `failed with exit code ${ran.code}`}, so what its setup started${on === undefined ? '' : ' there'} may still be running.`

/**
 * Runs the teardown recorded for a worktree's repository in it, before it goes; nothing where there is none, or it
 * isn't one to tear down. Whether it ran. Never fails.
 */
export const tearDown = (folderId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const options = (yield* RuntimeConfig).setups ?? {}
    // A worktree of Althar's, set up as it was made (an aside's never is), on this computer.
    const [one] = yield* sql<{
      projectId: ProjectId
      taskId: string
      bindingId: string
      worktree: string
      within: string | null
      name: string
      recorded: string | null
      setup: string
      threadId: string | null
    }>`
      SELECT w.project_id, w.task_id, w.setup, w.binding_id, w.path AS worktree, b.folder AS within, b.display_name AS name, b.recorded_setup AS recorded,
        (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1) AS thread_id
      FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
      WHERE w.id = ${folderId} AND w.device_id = ${instance.deviceId} AND w.kind IS NULL AND w.made_by IS NULL
        AND (w.access = 'write' OR w.trust = 'full') AND w.setup IS NOT NULL`
    const teardown = recordedOf(one?.recorded ?? null)?.teardown ?? []
    if (one === undefined || teardown.length === 0) return false
    // On a worker, its setup ran there, and nothing of it is in the workspace's copy to undo.
    if ((yield* taskWorker(one.taskId)) !== null) return false
    // The task's other changes in this repository, beside it in the task's folder, share its stack: it is undone only as
    // the last of them goes, which would tear it down itself.
    const sharing = yield* sql<{ path: string }>`
      SELECT path FROM folders
      WHERE task_id = ${one.taskId} AND binding_id = ${one.bindingId} AND device_id = ${instance.deviceId} AND id != ${folderId}
        AND state = 'ready' AND kind IS NULL AND made_by IS NULL AND (access = 'write' OR trust = 'full') AND setup IS NOT NULL`
    if (sharing.some(({ path }) => dirname(path) === dirname(one.worktree))) return false
    const folder = one.within === null ? one.worktree : join(one.worktree, one.within)
    // Gone already, as one deleted by hand: there is nowhere to run it.
    if (!existsSync(folder)) return false
    // From here on it is set up no more, whether it goes, stays or Althar quits meanwhile: work in it again sets it up first.
    const setUp = setUpOf(one.setup)
    if (setUp !== null) {
      const undoing: SetUp = { ...setUp, unfinished: true }
      yield* sql.withTransaction(
        Effect.gen(function* () {
          const revision = yield* change('folders', folderId, { setup: JSON.stringify(undoing) })
          yield* fact({
            projectId: one.projectId,
            aggregateType: 'folder',
            aggregateId: folderId,
            revision,
            type: 'folder.tearing_down',
            payload: {},
            actorId: instance.systemId,
          })
        }),
      )
    }
    const shown = teardown.join('\n')
    const ran = yield* runLine({
      projectId: one.projectId,
      folder,
      line: lineOf(teardown, process.platform),
      within: options.teardownWithin ?? WITHIN,
      shell: options.shell ?? process.env.SHELL,
      env: composeEnvOf(dirname(one.worktree)),
    })
    if (ran.code === 0) {
      yield* Effect.logInfo(`Tore down ${one.name}'s folder before it went`, { folderId })
      return true
    }
    const words = tornWords(one.name, ran)
    yield* Effect.logWarning(words, { folderId, code: ran.code, timedOut: ran.timedOut })
    if (one.threadId !== null)
      yield* addItem({ projectId: one.projectId, threadId: one.threadId }, 'notice', {
        source: 'runtime',
        severity: 'warning',
        title: words,
        description: null,
        details: ran.printed === '' ? shown : `${shown}\n\n${ran.printed}`,
      })
    return true
  }).pipe(Effect.catchCause((cause) => Effect.as(Effect.logWarning('Could not tear down a task’s folder before it went', cause), true)))

/**
 * Says in each task's thread a teardown its worker ran as it let the task's folder go (ADR-103) that didn't go through, as one
 * here is said: each repository's, with the teardown recorded now and the end of what it printed there. The folder went all
 * the same, and one that went through says nothing. Never fails.
 */
export const workerTornDown = (workerId: string, torn: ReadonlyArray<WorkerTorn>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const platform = (yield* RuntimeConfig).workers
    for (const ran of torn.flatMap((one) => one.repositories)) {
      if (ran.code === 0 && !ran.timedOut) continue
      const [one] = yield* sql<{
        projectId: ProjectId
        name: string
        recorded: string | null
        worker: string | null
        threadId: string | null
      }>`
        SELECT w.project_id, b.display_name AS name, b.recorded_setup AS recorded, b.worker_setup AS worker,
          (SELECT t.id FROM threads t WHERE t.task_id = w.task_id AND t.kind = 'task' ORDER BY t.created_at, t.rowid LIMIT 1) AS thread_id
        FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
        WHERE w.id = ${ran.folderId}`
      if (one === undefined) continue
      // What a worker runs: what a lead recorded on one, where one did; else the repository's own.
      const shown = (recordedOf(one.worker)?.teardown ?? recordedOf(one.recorded)?.teardown ?? []).join('\n')
      const printed = redact(ran.printed)
      const words = tornWords(
        one.name,
        { code: ran.code, timedOut: ran.timedOut, started: true },
        workerCalled(platform, one.projectId, workerId),
      )
      yield* Effect.logWarning(words, { folderId: ran.folderId, workerId, code: ran.code, timedOut: ran.timedOut })
      if (one.threadId !== null)
        yield* addItem({ projectId: one.projectId, threadId: one.threadId }, 'notice', {
          source: 'runtime',
          severity: 'warning',
          title: words,
          description: null,
          details: printed === '' ? shown : shown === '' ? printed : `${shown}\n\n${printed}`,
        })
    }
  }).pipe(Effect.catchCause((cause) => Effect.logWarning('Could not say how a worker’s teardown went', cause)))
