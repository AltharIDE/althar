import type { ActorId, DeviceId, ProjectId, RuntimeInstanceId } from '@althar/domain'
import { osStartTime, platformTrees, stopProcessGroup, type StopReport } from '@althar/provider-adapters'
import { Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { moveAttention } from '../records/attentionRequests'
import { currentBranch, git } from '../../kit/git/git'
import { change, fact, timestamp } from '../records/records'
import { lookAtPlaces, sweepPlaces } from './sandboxLeftovers'

/*
 * What an earlier launch of the runtime left unfinished, settled before
 * anything new starts (docs/architecture/02, Runtime crash). Nothing is
 * resumed or repeated: a session is marked lost, a turn whose end was never
 * seen is marked uncertain, and a request no one answered is cancelled.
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
  // What their sandboxes are mounted on, before they are stopped: what may be taken away once they have gone (sandboxLeftovers.ts).
  if (processes.length > 0) yield* lookAtPlaces()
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
  // What the sandboxes of processes that have gone left in the person's repositories, a crash's included (sandboxLeftovers.ts).
  yield* sweepPlaces()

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
    FROM workspaces w WHERE w.state = 'preparing' AND w.device_id = ${instance.deviceId} AND w.kind IS NULL`
  for (const workspace of preparing) {
    const branch = yield* currentBranch(workspace.path)
    // With no branch, git finished once the folder is a worktree with a head, which reading it says.
    const added = workspace.branched === 1 ? branch === workspace.branch : branch === undefined
    const head = added ? yield* git(workspace.path, 'rev-parse', 'HEAD').pipe(Effect.option) : Option.none()
    const revision = yield* change(
      'workspaces',
      workspace.id,
      Option.isSome(head) ? { state: 'ready', baseCommit: workspace.starts ?? head.value } : { state: 'failed' },
    )
    yield* fact({
      projectId: workspace.projectId,
      aggregateType: 'workspace',
      aggregateId: workspace.id,
      revision,
      type: Option.isSome(head) ? 'workspace.ready' : 'workspace.failed',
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

  yield* sql`UPDATE runtime_instances SET ended_at = ${yield* timestamp} WHERE ended_at IS NULL AND id <> ${instance.id}`
  return {
    processesStopped,
    processesUnknown: processes.length - processesStopped,
    sessionsLost: sessions.length,
    turnsUncertain: turns.filter((turn) => turn.state === 'delivered').length,
    turnsFailed: turns.filter((turn) => turn.state === 'pending').length,
    requestsCancelled: requests.length,
  } satisfies Reconciled
})
