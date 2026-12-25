import type { ActorId, DeviceId, ProjectId, RuntimeInstanceId } from '@althar/domain'
import { osStartTime, platformTrees, stopProcessGroup, type StopReport } from '@althar/provider-adapters'
import { Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { moveAttention } from '../records/attentionRequests'
import { currentBranch, git } from '../../kit/git/git'
import { takeOverRuns } from '../records/generations'
import { change, fact, timestamp } from '../records/records'

/*
 * What an earlier launch of the runtime left unfinished, settled before
 * anything new starts (docs/architecture/02, Runtime crash). Nothing is
 * resumed or repeated: a session is marked lost, a turn whose end was never
 * seen is marked uncertain, and a request no one answered is cancelled.
 * A run attempt still active becomes this launch's, a controller generation
 * up, so nothing the earlier launch left going can write to it any more
 * (store/records/generations.ts); carrying its steps on is the runs' own.
 *
 * A process is stopped only when it is provably the one that was started: its
 * pid is alive and the OS gives the start time recorded when it was launched.
 * A pid alone may have been reused. A leaderless Unix group can still run.
 */

interface StaleProcess {
  readonly id: string
  readonly pid: number | null
  readonly osStartedAt: string | null
}

const gone = (pid: number) => {
  try {
    process.kill(pid, 0)
    return false
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === 'ESRCH'
  }
}

export interface Reconciled {
  readonly processesStopped: number
  readonly processesUnknown: number
  readonly sessionsLost: number
  readonly turnsUncertain: number
  readonly turnsFailed: number
  readonly requestsCancelled: number
  readonly runsTakenOver: number
}

export const reconcile = Effect.fn('reconcile')(function* (instance: {
  readonly id: RuntimeInstanceId
  readonly deviceId: DeviceId
  readonly systemId: ActorId
}) {
  const sql = yield* SqlClient.SqlClient
  const actorId = instance.systemId

  const processes = yield* sql<StaleProcess>`
    SELECT id, pid, os_started_at FROM processes
    WHERE state IN ('launching', 'running') AND device_id = ${instance.deviceId} AND runtime_instance_id <> ${instance.id}`
  let processesStopped = 0
  for (const stale of processes) {
    let stop: StopReport | undefined
    if (stale.pid !== null) {
      const leaderStarted = yield* osStartTime(stale.pid)
      // Ours when the leader is the process recorded; or, on Unix, when the leader has gone but its group lives on, since a
      // pid isn't reused while a group with that id exists. Then what the agent left running, such as a dev server, is stopped too.
      // On Windows the tree went with its keeper, the leader recorded, and a pid without its start is another process's.
      // A failed lookup is also undefined. In that case, never assume a live PID is the process we recorded.
      const ours = leaderStarted === undefined ? platformTrees().outlivesRoot && gone(stale.pid) : leaderStarted === stale.osStartedAt
      if (ours) stop = yield* stopProcessGroup(stale.pid, Duration.seconds(2))
    }
    if (stop?.survivors === true) {
      yield* Effect.logWarning('A process group from an earlier launch would not stop', { id: stale.id, pid: stale.pid })
      continue
    }
    const stopped = stop !== undefined && stop.signal !== 'none'
    if (stopped) processesStopped += 1
    yield* change('processes', stale.id, {
      state: stopped ? 'killed' : 'unknown',
      signal: stopped ? stop?.signal : null,
      endedAt: yield* timestamp,
    })
  }

  // A worktree a crash interrupted: ready if git finished adding it, on its branch or, a plain task's, on none; failed otherwise.
  // A Local task's checkout waiting to be taken is the person's, and waits on (ADR-091).
  // A review's copy starts where its pull request's change does, as its review keeps it, not at the head it holds.
  const preparing = yield* sql<{
    id: string
    projectId: ProjectId
    path: string
    branch: string
    branched: number
    starts: string | null
  }>`
    SELECT w.id, w.project_id, w.path, w.branch, w.branched_at IS NOT NULL AS branched,
      (SELECT json_extract(x.snapshot, '$.baseCommit') FROM external_links x WHERE x.task_id = w.task_id AND x.kind = 'review'
        ORDER BY x.created_at LIMIT 1) AS starts
    FROM folders w WHERE w.state = 'preparing' AND w.device_id = ${instance.deviceId} AND w.kind IS NULL`
  for (const folder of preparing) {
    const branch = yield* currentBranch(folder.path)
    // With no branch, git finished once the folder is a worktree with a head, which reading it says.
    const added = folder.branched === 1 ? branch === folder.branch : branch === undefined
    const head = added ? yield* git(folder.path, 'rev-parse', 'HEAD').pipe(Effect.option) : Option.none()
    const revision = yield* change(
      'folders',
      folder.id,
      Option.isSome(head) ? { state: 'ready', baseCommit: folder.starts ?? head.value } : { state: 'failed' },
    )
    yield* fact({
      projectId: folder.projectId,
      aggregateType: 'folder',
      aggregateId: folder.id,
      revision,
      type: Option.isSome(head) ? 'folder.ready' : 'folder.failed',
      payload: { reason: 'runtime_restarted' },
      actorId,
    })
  }

  const sessions = yield* sql<{ id: string; projectId: ProjectId; threadId: string | null; state: string }>`
    SELECT id, project_id, thread_id, state FROM provider_sessions
    WHERE state IN ('starting', 'active', 'waiting_approval', 'cancelling')`
  for (const session of sessions) {
    // Every lifecycle edge out of a live state: a session still starting failed, one cancelling is uncertain, the rest are lost.
    // The thread doesn't say so: a lead starts again when the person next writes to it.
    const state = session.state === 'cancelling' ? 'uncertain' : ['active', 'waiting_approval'].includes(session.state) ? 'lost' : 'failed'
    const revision = yield* change('provider_sessions', session.id, { state, endedAt: yield* timestamp })
    yield* fact({
      projectId: session.projectId,
      aggregateType: 'provider_session',
      aggregateId: session.id,
      revision,
      type: `provider_session.${state}`,
      payload: { reason: 'runtime_restarted' },
      actorId,
    })
  }

  const turns = yield* sql<{ id: string; projectId: ProjectId; state: string }>`
    SELECT id, project_id, state FROM turn_deliveries WHERE state IN ('pending', 'delivered')`
  for (const turn of turns) {
    // A turn sent to the agent may have acted; one never sent did nothing.
    const state = turn.state === 'delivered' ? 'interruption_uncertain' : 'failed'
    const revision = yield* change('turn_deliveries', turn.id, { state, errorClass: 'runtime_restarted', endedAt: yield* timestamp })
    yield* fact({
      projectId: turn.projectId,
      aggregateType: 'turn_delivery',
      aggregateId: turn.id,
      revision,
      type: `turn_delivery.${state}`,
      actorId,
    })
  }

  const requests = yield* sql<{ id: string; projectId: ProjectId }>`SELECT id, project_id FROM permission_requests WHERE state = 'open'`
  for (const request of requests) {
    const revision = yield* change('permission_requests', request.id, { state: 'cancelled' })
    yield* fact({
      projectId: request.projectId,
      aggregateType: 'permission_request',
      aggregateId: request.id,
      revision,
      type: 'permission_request.cancelled',
      payload: { reason: 'runtime_restarted' },
      actorId,
    })
  }
  const attention = yield* sql<{ id: string; projectId: ProjectId }>`
    SELECT id, project_id FROM attention_requests WHERE state = 'open' AND kind = 'permission'`
  for (const request of attention) {
    const revision = yield* moveAttention(request.id, { to: 'withdrawn', by: 'reconcile.reconcile' })
    yield* fact({
      projectId: request.projectId,
      aggregateType: 'attention_request',
      aggregateId: request.id,
      revision,
      type: 'attention_request.withdrawn',
      actorId,
    })
  }

  // Taken over before anything of this launch reads a run: what it reads then is the generation it writes under.
  const taken = yield* takeOverRuns(instance.id)
  for (const attempt of taken)
    yield* fact({
      projectId: attempt.projectId,
      aggregateType: 'run_attempt',
      aggregateId: attempt.id,
      revision: attempt.revision,
      type: 'run_attempt.taken_over',
      payload: { reason: 'runtime_restarted', controllerGeneration: attempt.controllerGeneration },
      actorId,
    })

  yield* sql`UPDATE runtime_instances SET ended_at = ${yield* timestamp} WHERE ended_at IS NULL AND id <> ${instance.id}`
  return {
    processesStopped,
    processesUnknown: processes.length - processesStopped,
    sessionsLost: sessions.length,
    turnsUncertain: turns.filter((turn) => turn.state === 'delivered').length,
    turnsFailed: turns.filter((turn) => turn.state === 'pending').length,
    requestsCancelled: requests.length,
    runsTakenOver: taken.length,
  } satisfies Reconciled
})
