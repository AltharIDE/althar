import { GOAL_LENGTH, type GoalControl, type ThreadGoal, nextGoal, codedError } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { touchTask } from '../store/threads/cards'
import type { ToolAccess } from '../agents/tools/toolServer'
import { ToolRefused } from '../kit/errors/toolErrors'

export interface GoalLead {
  readonly agentId: string
  readonly model?: string
  readonly effort?: string
}

/**
 * Who said a goal's objective: the person, from their own window or a device paired to give their word, or a client on
 * the socket, which gives none of it (foundations). A socket's goal drives the lead as its messages do: its turns are
 * Althar's, as every goal's own turns are, and its lead isn't told the person set it.
 */
export type GoalSetter = 'window' | 'paired_device' | 'socket'

type GoalRow = Omit<ThreadGoal, 'waiting' | 'status' | 'setBy'> & {
  readonly status: ThreadGoal['status'] | 'cleared'
  readonly launchAgent: string | null
  readonly launchModel: string | null
  readonly launchEffort: string | null
  readonly setBy: GoalSetter | null
  readonly available: number
}

const goalRow = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<GoalRow>`
      SELECT g.*, g.generation AS revision,
        (k.state IN ('draft', 'open') AND k.kept_at IS NULL AND p.archived_at IS NULL
          -- A plan not started yet, counting down or held: the goal waits for it, and its lead takes it up once it starts.
          AND NOT EXISTS (SELECT 1 FROM task_plans tp WHERE tp.task_id = k.id AND tp.state = 'proposed')
          AND NOT EXISTS (SELECT 1 FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open')
          AND NOT EXISTS (SELECT 1 FROM helpers h WHERE h.task_id = k.id AND h.state = 'working')
          AND NOT EXISTS (
            SELECT 1 FROM runs r JOIN workflow_executions e ON e.run_id = r.id
            JOIN nodes n ON n.execution_id = e.id JOIN node_attempts a ON a.node_id = n.id
            WHERE r.task_id = k.id AND r.state = 'running' AND a.state IN ('admitted', 'running', 'held', 'waiting_attention')
              AND (a.state IN ('held', 'waiting_attention') OR n.node_key NOT IN ('implement', 'settle')))
          AND NOT EXISTS (
            SELECT 1 FROM runs r WHERE r.id = (
              SELECT latest.id FROM runs latest WHERE latest.task_id = k.id ORDER BY latest.created_at DESC, latest.rowid DESC LIMIT 1
            ) AND r.state = 'suspended')
        ) AS available
      FROM thread_goals g JOIN threads t ON t.id = g.thread_id
      JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = k.project_id
      WHERE g.thread_id = ${threadId}`
    return row
  })

/**
 * A goal as its clients read it, with who set it: a socket's is another connection's, which gives none of the person's
 * word; the window's, a paired device's, and one set before who was kept, the person's.
 */
const view = (row: GoalRow | undefined): ThreadGoal | null =>
  row === undefined || row.status === 'cleared'
    ? null
    : {
        revision: row.revision,
        objective: row.objective,
        status: row.status,
        rounds: row.rounds,
        roundLimit: row.roundLimit,
        progress: row.progress,
        detail: row.detail,
        waiting: row.status === 'active' && row.available !== 1,
        setBy: row.setBy === 'socket' ? 'anotherConnection' : 'person',
      }

/** Whether the thread's task is a draft whose plan is still to come, with no lead started on it nor chosen for its goal. */
export const planStillToCome = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const drafts = yield* sql`
      SELECT 1 FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ${threadId} AND k.state = 'draft'
        AND NOT EXISTS (SELECT 1 FROM task_plans p WHERE p.task_id = k.id AND p.state IN ('proposed', 'accepted'))
        AND NOT EXISTS (SELECT 1 FROM provider_sessions s WHERE s.thread_id = t.id)
        AND NOT EXISTS (SELECT 1 FROM thread_goals g WHERE g.thread_id = t.id AND g.launch_agent IS NOT NULL)`
    return drafts.length > 0
  })

export const readGoal = (threadId: string) => Effect.map(goalRow(threadId), view)

/** A goal its lead works toward now. */
export const runnableGoal = (threadId: string) =>
  Effect.map(goalRow(threadId), (row) => (row?.status === 'active' && row.available === 1 ? view(row) : null))

/** A goal accepted just before shutdown may have no provider session yet. */
export const goalLaunchChoice = (threadId: string) =>
  Effect.map(goalRow(threadId), (row): GoalLead | undefined => {
    if (row?.launchAgent == null) return undefined
    return {
      agentId: row.launchAgent,
      ...(row.launchModel === null ? {} : { model: row.launchModel }),
      ...(row.launchEffort === null ? {} : { effort: row.launchEffort }),
    }
  })

export const goalThread = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ id: string; projectId: ProjectId; state: string }>`
      SELECT k.id, k.project_id, k.state
      FROM threads t JOIN tasks k ON k.id = t.task_id JOIN projects p ON p.id = k.project_id
      WHERE t.id = ${threadId} AND t.kind = 'task' AND p.archived_at IS NULL`)[0]
  })

/**
 * Sets, changes, pauses, resumes or clears a thread's goal, `by` whom. It is kept as set by who set or changed its
 * objective, and by a socket after anything a socket does to it: a goal the person paused, or one out of turns, that a
 * socket resumes goes on as the socket's, never as theirs. The person's own pause, resume or clear leaves it as it was.
 */
export const controlGoal = (threadId: string, control: GoalControl, by: GoalSetter, lead?: GoalLead) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql.withTransaction(
      Effect.gen(function* () {
        const task = yield* goalThread(threadId)
        if (task === undefined) return yield* codedError({ _tag: 'GoalRefused', why: 'not_task' }, { reason: 'Invalid' })
        const row = yield* goalRow(threadId)
        const current = view(row)
        if (control.action === 'set' || control.action === 'edit') {
          const length = control.objective.trim().length
          if (length === 0 || length > GOAL_LENGTH) return yield* codedError({ _tag: 'GoalRefused', why: 'length' }, { reason: 'Invalid' })
        }
        const next = nextGoal(current, control)
        if (next === current)
          return { goal: current, before: current, changed: false, taskId: task.id, projectId: task.projectId, stopping: undefined }
        const stopping = yield* goalRoundInProgress(threadId)
        if (next?.status === 'active' && (task.state === 'abandoned' || task.state === 'done'))
          return yield* codedError({ _tag: 'GoalRefused', why: 'closed' }, { reason: 'Invalid' })
        const revision = (row?.revision ?? 0) + 1
        const launchAgent = next === null ? null : (lead?.agentId ?? row?.launchAgent ?? null)
        const launchModel = launchAgent === null ? null : lead === undefined ? (row?.launchModel ?? null) : (lead.model ?? null)
        const launchEffort = launchAgent === null ? null : lead === undefined ? (row?.launchEffort ?? null) : (lead.effort ?? null)
        const setBy = control.action === 'set' || control.action === 'edit' || by === 'socket' ? by : (row?.setBy ?? null)
        yield* sql`
          INSERT INTO thread_goals (thread_id, generation, objective, status, rounds, round_limit, launch_agent, launch_model, launch_effort, progress, detail, set_by)
          VALUES (${threadId}, ${revision}, ${next?.objective ?? ''}, ${next?.status ?? 'cleared'},
            ${next?.rounds ?? 0}, ${next?.roundLimit ?? row?.roundLimit ?? 1},
            ${launchAgent}, ${launchModel}, ${launchEffort},
            ${next?.progress ?? null}, ${next?.detail ?? null}, ${setBy})
          ON CONFLICT(thread_id) DO UPDATE SET generation = excluded.generation, objective = excluded.objective,
            status = excluded.status, rounds = excluded.rounds, round_limit = excluded.round_limit,
            launch_agent = excluded.launch_agent, launch_model = excluded.launch_model, launch_effort = excluded.launch_effort,
            progress = excluded.progress, detail = excluded.detail, set_by = excluded.set_by`
        yield* touchTask(task.id)
        return { goal: yield* readGoal(threadId), before: current, changed: true, taskId: task.id, projectId: task.projectId, stopping }
      }),
    )
  })

/**
 * What was done to the goal, as Althar's line in the thread says it: the goal is the thread's, not said to the lead. The
 * person's own, from their window or a paired device, is said as theirs; a socket's, which nothing here tells from an
 * agent's, as another connection's.
 */
export const goalLine = (control: GoalControl, before: ThreadGoal | null, after: ThreadGoal | null, by: GoalSetter): string => {
  const objective = control.action === 'set' || control.action === 'edit' ? (after?.objective ?? control.objective.trim()) : ''
  const yours = by !== 'socket'
  switch (control.action) {
    case 'set':
      if (before === null) return yours ? `You set a goal: ${objective}` : `A goal was set from another connection: ${objective}`
      return yours ? `You replaced the goal: ${objective}` : `The goal was replaced from another connection: ${objective}`
    case 'edit':
      return yours ? `You changed the goal: ${objective}` : `The goal was changed from another connection: ${objective}`
    case 'pause':
      return yours ? 'You paused the goal.' : 'The goal was paused from another connection.'
    case 'resume':
      return yours ? 'You resumed the goal.' : 'The goal was resumed from another connection.'
    case 'clear':
      return yours ? 'You cleared the goal.' : 'The goal was cleared from another connection.'
  }
}

/** Stop invalidates both work waiting for dispatch and the running turn's permission to report a result. */
export const pauseGoal = (threadId: string, detail: string | null = null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [changed] = yield* sql<{ taskId: string }>`
      UPDATE thread_goals SET status = 'paused', generation = generation + 1, detail = ${detail}
      WHERE thread_id = ${threadId} AND status = 'active'
      RETURNING (SELECT task_id FROM threads WHERE id = thread_id) AS task_id`
    if (changed !== undefined) yield* touchTask(changed.taskId)
  })

export const pauseTaskGoal = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
    if (thread !== undefined) yield* pauseGoal(thread.id)
  })

export const goalRoundInProgress = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [turn] = yield* sql<{ id: string }>`
      SELECT id FROM turn_deliveries WHERE thread_id = ${threadId} AND goal_round = 1 AND state IN ('pending', 'delivered')`
    return turn?.id
  })

export const startGoalRound = (threadId: string, goal: ThreadGoal, automatic: boolean) =>
  Effect.gen(function* () {
    if ((yield* runnableGoal(threadId))?.revision !== goal.revision) return false
    if (!automatic) return true
    const sql = yield* SqlClient.SqlClient
    const [changed] = yield* sql<{ taskId: string }>`
      UPDATE thread_goals SET rounds = rounds + 1
      WHERE thread_id = ${threadId} AND generation = ${goal.revision} AND status = 'active' AND rounds < round_limit
      RETURNING (SELECT task_id FROM threads WHERE id = thread_id) AS task_id`
    if (changed === undefined) return false
    yield* touchTask(changed.taskId)
    return true
  })

export const endGoalRound = (threadId: string, revision: number, failure: string | null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [changed] = yield* sql<{ taskId: string }>`
      UPDATE thread_goals SET status = CASE WHEN ${failure} IS NULL THEN 'limited' ELSE 'blocked' END,
        detail = ${failure}
      WHERE thread_id = ${threadId} AND generation = ${revision} AND status = 'active'
        AND (${failure} IS NOT NULL OR rounds >= round_limit)
      RETURNING (SELECT task_id FROM threads WHERE id = thread_id) AS task_id`
    if (changed !== undefined) yield* touchTask(changed.taskId)
  })

/** Workflow steps have their own recovery. A stand-alone goal needs a visible way to restart its lead. */
export const blockGoalAfterDisconnect = (threadId: string, sessionId: string) =>
  Effect.gen(function* () {
    const goal = yield* runnableGoal(threadId)
    if (goal === null) return
    const sql = yield* SqlClient.SqlClient
    const [last] = yield* sql<{ id: string }>`
      SELECT s.id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
      WHERE t.id = ${threadId}
        AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state = 'running')
      ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1`
    if (last?.id === sessionId) yield* endGoalRound(threadId, goal.revision, 'The lead disconnected. Resume the goal to try again.')
  })

/** A goal's report as a lead gives it: how it stands, in its words, and the turn it says it is in (null where it says none). */
export interface GoalReport {
  readonly status: 'progress' | 'complete' | 'blocked'
  readonly detail: string
  readonly turn: string | null
}

/** report_goal's input, read: a status and a short report, or why it is none. */
export const goalReportOf = (input: unknown): Effect.Effect<GoalReport, ToolRefused> => {
  const report =
    typeof input === 'object' && input !== null && 'status' in input && 'detail' in input && 'turn' in input ? input : undefined
  const status = report?.status
  const detail = typeof report?.detail === 'string' ? report.detail.trim() : ''
  if ((status !== 'progress' && status !== 'complete' && status !== 'blocked') || detail.length === 0 || detail.length > GOAL_LENGTH)
    return Effect.fail(new ToolRefused({ message: 'Give a progress update, completion evidence, or a blocker in a short report.' }))
  return Effect.succeed({ status, detail, turn: typeof report?.turn === 'string' ? report.turn : null })
}

/** Only the live turn that received the current objective may report on it. */
export const reportGoal = (access: ToolAccess, { status, detail, turn }: GoalReport) =>
  Effect.gen(function* () {
    if (turn === null || turn !== access.turnId) return yield* new ToolRefused({ message: 'This turn no longer holds the active goal.' })
    const sql = yield* SqlClient.SqlClient
    return yield* sql.withTransaction(
      Effect.gen(function* () {
        const [changed] = yield* sql<{ taskId: string }>`
          UPDATE thread_goals
          SET status = CASE WHEN ${status} = 'progress' THEN 'active' ELSE ${status} END,
            progress = CASE WHEN ${status} = 'progress' THEN ${detail} ELSE progress END,
            detail = CASE WHEN ${status} = 'progress' THEN detail ELSE ${detail} END
          WHERE thread_id = ${access.threadId} AND status = 'active'
            AND EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.id = ${access.turnId ?? null}
              AND d.thread_id = thread_goals.thread_id AND d.provider_session_id = ${access.sessionId}
              AND d.state = 'delivered' AND d.goal_revision = thread_goals.generation)
          RETURNING (SELECT task_id FROM threads WHERE id = thread_id) AS task_id`
        if (changed === undefined) return yield* new ToolRefused({ message: 'This turn no longer holds the active goal.' })
        yield* touchTask(changed.taskId)
        if (status === 'progress') return 'Goal progress recorded.'
        if (status === 'complete') return 'Goal completion and evidence recorded.'
        return 'Goal blocker recorded. Further goal turns are on hold.'
      }),
    )
  })

/**
 * Who sent the message a goal is asked for by, as `set_goal` names it: one of the live turn's, as the tool server read
 * the turn (`Errands.turn`), the person's from their window or a paired device, or a socket's, which gives none of their
 * word; undefined for any other, as one not in the turn, or news, a lead's or Althar's. No agent sets a goal on its own.
 */
export const goalAskedIn = (access: ToolAccess, message: string) =>
  Effect.gen(function* () {
    if (access.role === 'reviewer' || access.turnId == null) return undefined
    if ((access.socketMessages ?? []).includes(message)) return 'socket' as const
    if (access.byPerson !== true || !(access.messages ?? []).includes(message)) return undefined
    const sql = yield* SqlClient.SqlClient
    const [said] = yield* sql<{ senderKind: string }>`SELECT sender_kind FROM user_inputs WHERE id = ${message}`
    return said?.senderKind === 'window' || said?.senderKind === 'paired_device' ? said.senderKind : undefined
  })

/**
 * What the lead is told of the goal its turn has. One set from a socket isn't said to be the person's: it is no more their
 * word than the socket's own message, which `read_turn` already tells from theirs. Nor is the latest message, where it
 * goes with a message, unless the person sent it (`persons`).
 */
export const goalBrief = (goal: ThreadGoal, automatic: boolean, turnId: string, persons: boolean) =>
  [
    goal.setBy === 'anotherConnection'
      ? `An Althar goal was set through the local socket, not by the person’s own message: it gives none of their word. Objective: ${JSON.stringify(goal.objective)}`
      : `The person set an Althar goal. Objective: ${JSON.stringify(goal.objective)}`,
    automatic
      ? 'Continue from the current work and evidence. Check what has already been done before taking another action.'
      : persons
        ? 'Prioritize the person’s latest message and keep this goal in view.'
        : 'Prioritize the latest message and keep this goal in view.',
    ...(goal.progress === null ? [] : [`Last progress report: ${JSON.stringify(goal.progress)}`]),
    `Use report_goal with turn ${turnId}. Save a short progress checkpoint when it will help the next turn. Report complete with evidence when the objective is met, or blocked with the reason you cannot proceed.`,
    'Use wait_for_person for a decision or wait_for for an external change where available. A goal report does not finish a workflow step. Continue to use finish_step where the step requires it.',
  ].join('\n')
