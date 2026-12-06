import {
  ApiError,
  planUnfitWords,
  workerModelUnfit,
  workerModelWords,
  workerName,
  workerNameOf,
  workerPlanUnfit,
  workerUnfit,
  workerUnfitWords,
} from '@althar/contracts'
import type { ActorId, ProjectId } from '@althar/domain'
import { Cause, Effect, Exit, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { touchCard } from './cards'
import { RuntimeConfig } from './Config'
import { redact } from './diagnostics'
import { NotFound } from './errors'
import { change, fact } from './records'
import type { PlanStep } from './runRecords'
import type { Sessions } from './Sessions'
import { addItem } from './threads'
import { workerRequirementsOf } from './workerRequirements'
import { sentence } from './words'

/*
 * Moving a task between the home and its workers, and between workers (ADR-103), from its ⋯ menu: between its lead's
 * turns, one under way ending first (the move is kept on its plan, and tried again as its lead finishes), with its work
 * coming along. On a worker, every turn's end brings the work home already, and the move brings it once more, so what
 * the worker had at the end is in the home's worktree; from there the next place gets it as any task's start does. Its
 * plan says where it runs now, and its lead's next turn starts afresh there, handed the work so far. Where the lead's
 * model isn't offered there, the person picks one that is, and the fresh session starts on it.
 */

/** Where a task runs: the home, or one of its workers by id (`wrk_…`). */
export type PlaceTo = string

export type TaskPlaced =
  | { readonly kind: 'placed'; readonly said: string }
  | { readonly kind: 'waits'; readonly why: string }
  | { readonly kind: 'same' }

export interface MovingTo {
  readonly to: PlaceTo
  readonly lead?: { readonly model?: string; readonly effort?: string }
  /** Moving from what its last turn brought home, where the worker can't bring the rest. */
  readonly fromLastTurn?: boolean
  /** What the task says of it meanwhile. */
  readonly why?: string
}

interface PlanRow {
  readonly id: string
  readonly projectId: ProjectId
  readonly parameters: string
}

const invalid = (message: string) => new ApiError({ reason: 'Invalid', message })

/** The tasks whose move waits for their lead's turn to end, and where to. */
export const placesWaiting = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const rows = yield* sql<{ taskId: string; movingTo: string }>`
    SELECT p.task_id, json_extract(p.parameters, '$.movingTo') AS moving_to FROM task_plans p JOIN tasks k ON k.id = p.task_id
    WHERE p.state = 'accepted' AND json_extract(p.parameters, '$.movingTo') IS NOT NULL AND k.state = 'open'`
  return rows.flatMap((row) => {
    try {
      return [{ taskId: row.taskId, movingTo: JSON.parse(row.movingTo) as MovingTo }]
    } catch {
      return []
    }
  })
})

/** A task's move that waits for its lead's turn to end, where it has one: where to, and what it says meanwhile. */
export const placingOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ movingTo: string | null }>`
      SELECT json_extract(parameters, '$.movingTo') AS moving_to FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'
      ORDER BY decided_at DESC, rowid DESC LIMIT 1`
    if (row?.movingTo == null) return undefined
    try {
      const moving = JSON.parse(row.movingTo) as MovingTo
      return { to: moving.to, why: moving.why ?? 'Moves once its lead’s turn ends.' }
    } catch {
      return undefined
    }
  })

/**
 * Rewrites the task's running run's and accepted plan's parameters, each said as a fact: by default that its plan changed,
 * or as `said` names it. Rows `update` leaves as they are (it returns undefined) are left alone.
 */
const rewritePlan = (
  taskId: string,
  update: (parameters: Record<string, unknown>) => Record<string, unknown> | undefined,
  actorId: ActorId,
  said?: { readonly run: string; readonly plan: string },
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ table: 'runs' | 'task_plans'; id: string; projectId: ProjectId; parameters: string }>`
      SELECT 'runs' AS "table", id, project_id, parameters FROM runs WHERE task_id = ${taskId} AND state = 'running'
      UNION ALL
      SELECT 'task_plans' AS "table", id, project_id, parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'`
    for (const row of rows) {
      const parameters = update(JSON.parse(row.parameters) as Record<string, unknown>)
      if (parameters === undefined) continue
      const revision = yield* change(row.table, row.id, { parameters: JSON.stringify(parameters) })
      yield* fact({
        projectId: row.projectId,
        aggregateType: row.table === 'runs' ? 'run' : 'task_plan',
        aggregateId: row.id,
        revision,
        type: row.table === 'runs' ? (said?.run ?? 'run.plan_changed') : (said?.plan ?? 'task_plan.changed'),
        payload: { workerId: parameters.workerId ?? null },
        actorId,
      })
    }
  })

/**
 * Whether a session of the thread is on its way, recorded but not yet one `sessions.running` knows: started, or taking the
 * thread over, as its lead opens wherever its plan placed it.
 */
const starting = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${threadId} AND state = 'starting' LIMIT 1`
    return rows.length > 0
  })

/** Where the task's accepted plan places it now, and whether its lead has opened there, as read in the caller's transaction. */
const placedNow = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ parameters: string }>`
      SELECT parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted' ORDER BY decided_at DESC, rowid DESC LIMIT 1`
    const parameters = plan === undefined ? {} : (JSON.parse(plan.parameters) as { workerId?: string; workerOpened?: boolean })
    return { workerId: parameters.workerId ?? null, workerOpened: parameters.workerOpened }
  })

/**
 * Its lead's folder opens on `workerId`, the worker its start chose: from now that worker may hold work the home hasn't, so a
 * move away brings it home first. Noted before the worker is sent anything, so a start that fails on the way still counts.
 * A move to a worker says its lead hasn't opened there yet (`workerOpened: false`); only that lets a move away go without
 * bringing anything home (below). False, and nothing noted, where the task has moved since its start chose that worker: its
 * lead must not open there.
 */
export const workerOpened = (taskId: string, workerId: string, actorId: ActorId) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql.withTransaction(
      Effect.gen(function* () {
        if ((yield* placedNow(taskId)).workerId !== workerId) return false
        yield* rewritePlan(taskId, (now) => (now.workerOpened === true ? undefined : { ...now, workerOpened: true }), actorId, {
          run: 'run.worker_opened',
          plan: 'task_plan.worker_opened',
        })
        return true
      }),
    )
  })

/** What went wrong, as the worker or the home said it: one line, its secrets taken out, ending as a sentence. */
const reasonOf = (cause: Cause.Cause<unknown>): string => {
  const error = Cause.findErrorOption(cause)
  const said =
    Option.isSome(error) && typeof error.value === 'object' && error.value !== null && 'message' in error.value
      ? String(error.value.message)
      : Cause.pretty(cause)
  const line = redact(said.split('\n').find((one) => one.trim() !== '') ?? '')
    .trim()
    .replace(/^\w*Error: /u, '')
  return line === '' ? 'It didn’t say why.' : sentence(line)
}

export const makeTaskPlaces = ({ sessions }: { readonly sessions: Sessions['Service'] }) => {
  const rewrite = (taskId: string, update: (parameters: Record<string, unknown>) => Record<string, unknown>, actorId: ActorId) =>
    rewritePlan(taskId, update, actorId)

  /**
   * Moves a task where the person asked: at once between its lead's turns, else once the one under way ends. Refused,
   * with words, where it can't go: a worker that isn't ready for it, or a lead whose model isn't offered there.
   */
  const place = (input: {
    readonly taskId: string
    readonly to: PlaceTo
    readonly lead?: MovingTo['lead']
    /** Where the worker it runs on can't bring its work home now: move from what its last turn brought home, as asked. */
    readonly fromLastTurn?: boolean
    /** Tried again as the lead's turn ended, rather than asked now: what refuses it then is said in the thread, and the move dropped. */
    readonly retry?: boolean
    readonly actorId: ActorId
  }) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const config = yield* RuntimeConfig
      const [task] = yield* sql<{ projectId: ProjectId; threadId: string; state: string }>`
        SELECT k.project_id, t.id AS thread_id, k.state FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.id = ${input.taskId}`
      if (task === undefined) return yield* new NotFound({ kind: 'task', id: input.taskId })
      const [plan] = yield* sql<PlanRow>`
        SELECT id, project_id, parameters FROM task_plans WHERE task_id = ${input.taskId} AND state = 'accepted'
        ORDER BY decided_at DESC, rowid DESC LIMIT 1`
      if (task.state !== 'open' || plan === undefined)
        return yield* invalid('Only a task under way moves. Choose where one runs on its plan before it starts.')
      const parameters = JSON.parse(plan.parameters) as {
        readonly workerId?: string
        readonly steps: ReadonlyArray<PlanStep>
        readonly worksIn?: 'worktree' | 'checkout'
        readonly here?: boolean
        readonly reads?: boolean
        readonly movingTo?: MovingTo
        /** On a worker, whether its lead's folder has opened there since it moved there (`workerOpened`, above). */
        readonly workerOpened?: boolean
      }
      const from: PlaceTo = parameters.workerId ?? 'home'
      const workers = config.workers?.list(task.projectId) ?? []
      const nameOf = (place: PlaceTo) =>
        place === 'home'
          ? 'this home'
          : (() => {
              const worker = workers.find((one) => one.workerId === place)
              if (worker !== undefined) return workerName(worker)
              // Not connected now: by the name the home enrolled it under.
              return config.workers?.enrolled?.()?.find((one) => one.workerId === place)?.name ?? workerNameOf(place)
            })()
      // Back where it is: a move that waited is called off.
      if (from === input.to) {
        if (parameters.movingTo !== undefined)
          yield* sql.withTransaction(rewrite(input.taskId, ({ movingTo: _gone, ...rest }) => rest, input.actorId))
        return { kind: 'same' } as TaskPlaced
      }
      // Refused: asked now, the caller hears why; tried again as a turn ended, the thread says so, and the move goes.
      const refuse = (message: string) =>
        Effect.gen(function* () {
          if (input.retry === true) {
            yield* sql.withTransaction(rewrite(input.taskId, ({ movingTo: _dropped, ...rest }) => rest, input.actorId))
            yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
              source: 'runtime',
              severity: 'warning',
              title: `Didn’t move to ${nameOf(input.to)}: ${message}`,
            })
            yield* touchCard(input.taskId)
          }
          return yield* invalid(message)
        })
      // Kept on its plan until its lead is between turns, and tried again then (runCheckouts.ts).
      const waits = Effect.gen(function* () {
        const why = `Moves to ${nameOf(input.to)} once its lead’s turn ends.`
        const movingTo: MovingTo = {
          to: input.to,
          why,
          ...(input.lead === undefined ? {} : { lead: input.lead }),
          ...(input.fromLastTurn === true ? { fromLastTurn: true } : {}),
        }
        yield* sql.withTransaction(rewrite(input.taskId, (now) => ({ ...now, movingTo }), input.actorId))
        yield* touchCard(input.taskId)
        return { kind: 'waits', why } as TaskPlaced
      })
      // A fresh session taking the thread over: the lead that opens where it goes is that one, not yet known here, and a move
      // now would mark the session going out. It waits, and is judged by the incoming lead once that has the thread.
      if (Option.isSome(yield* sessions.handingOver(task.threadId))) return yield* waits
      // The lead that will open where it goes: the agent its session is on, on the model picked for there, else the one picked
      // for its next turn, else the one its session is on, as its handover starts it (Sessions.ts), else its plan's.
      const lead = yield* sessions.running(task.threadId)
      const [latest] = yield* sql<{ agentId: string; model: string | null }>`
        SELECT agent_id, model FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
      const planned = parameters.steps.find((step) => step.key === 'implement')
      const agentId = Option.isSome(lead) ? lead.value.agentId : (latest?.agentId ?? planned?.agentId)
      const next = Option.isSome(lead) && lead.value.nextLead?.agentId === agentId ? lead.value.nextLead : undefined
      const model =
        input.lead?.model ?? next?.model ?? (latest !== undefined && latest.agentId === agentId ? latest.model : (planned?.model ?? null))
      const steps =
        agentId === undefined
          ? parameters.steps
          : parameters.steps.map((step) => (step.key === 'implement' ? { ...step, agentId, model } : step))
      if (input.to !== 'home') {
        const requirements = yield* workerRequirementsOf(input.taskId, {
          homeOnly: parameters.here === true,
          readOnly: parameters.reads === true,
        })
        const kept = workerPlanUnfit(requirements, parameters.worksIn, steps)
        if (kept !== undefined) return yield* refuse(planUnfitWords(kept))
        const worker = workers.find((one) => one.workerId === input.to)
        const unfit = workerUnfit(worker, steps, requirements.repositoryCount)
        if (unfit !== undefined) return yield* refuse(workerUnfitWords(unfit, nameOf(input.to)))
        const offered = workerModelUnfit(worker, steps)
        if (offered !== undefined) return yield* refuse(workerModelWords(nameOf(input.to), offered.model))
      }
      // Between its lead's turns: one under way ends first, and the move is tried again as it does. A lead still starting
      // has chosen where it opens, or is about to, and isn't one a move can redirect yet: the move waits for it too.
      if (Option.isSome(lead) && lead.value.turnRunning) return yield* waits
      if (Option.isNone(lead) && (yield* starting(task.threadId))) return yield* waits
      // Its work comes along: from a worker, brought home and checked against what the home has (workerWorkspace.ts) before
      // anything moves. Where it can't be, the task stays where it runs, unless the person said to move from what its last
      // turn brought home. Where its lead never opened its folder on the worker, the worker has none of its work: the home's
      // worktree is all of it, and it moves at once. Only a move to the worker says so (`workerOpened: false`); a plan that
      // doesn't say, as one placed there from the start, counts as opened once its thread had a session at all.
      let behind = false
      if (from !== 'home') {
        const [session] =
          parameters.workerOpened === undefined
            ? yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} LIMIT 1`
            : []
        const opened = parameters.workerOpened ?? session !== undefined
        if (opened) {
          const checkpoint = config.workers?.checkpointWorktree
          // Connected, whether or not the project still has it: only one that isn't is told to reconnect.
          const enrolled = config.workers?.enrolled?.()?.find((one) => one.workerId === from)
          const online = enrolled?.connected ?? workers.some((one) => one.workerId === from)
          const folders = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${input.taskId} AND access = 'write'`
          const reasons: Array<string> = []
          for (const folder of folders) {
            if (!online) break
            if (checkpoint === undefined) {
              reasons.push('This home can’t bring work back from its workers.')
              break
            }
            const saved = yield* Effect.exit(checkpoint({ workerId: from, projectId: task.projectId, worktree: folder.path }))
            if (Exit.isSuccess(saved)) continue
            const reason = reasonOf(saved.cause)
            yield* Effect.logWarning('A worker couldn’t bring a task’s work home', saved.cause).pipe(
              Effect.annotateLogs({ task: input.taskId, worker: from, worktree: folder.path, reason }),
            )
            if (!reasons.includes(reason)) reasons.push(reason)
          }
          behind = folders.length > 0 && (!online || reasons.length > 0)
          if (behind && input.fromLastTurn !== true)
            return yield* refuse(
              online
                ? `${nameOf(from)} couldn’t bring its work home, so it stays there: ${reasons.join(' ')} Try again, or move it from what its last turn brought home.`
                : `${nameOf(from)} isn’t connected now, so its work stays there. Reconnect it and move it again, or move it from what its last turn brought home.`,
            )
        }
      }
      // Moved only where it still stands as read above, with no lead starting meanwhile: in one transaction with a start's
      // own note that it opens (`workerOpened`), so either that start sees the move and doesn't open where it was, or this
      // move sees it opened and waits to bring its work home.
      const stands = yield* sql.withTransaction(
        Effect.gen(function* () {
          const now = yield* placedNow(input.taskId)
          if ((now.workerId ?? 'home') !== from || now.workerOpened !== parameters.workerOpened) return false
          if (yield* starting(task.threadId)) return false
          yield* rewrite(
            input.taskId,
            ({ workerId: _was, movingTo: _done, workerOpened: _opened, ...rest }) => ({
              ...rest,
              steps: (rest.steps as ReadonlyArray<PlanStep> | undefined)?.map((step) =>
                step.key === 'implement' && input.lead !== undefined
                  ? {
                      ...step,
                      ...(input.lead.model === undefined ? {} : { model: input.lead.model }),
                      ...(input.lead.effort === undefined ? {} : { effort: input.lead.effort }),
                    }
                  : step,
              ),
              // Its lead hasn't opened there yet: until it does, the worker has none of its work (above).
              ...(input.to === 'home' ? {} : { workerId: input.to, workerOpened: false }),
            }),
            input.actorId,
          )
          return true
        }),
      )
      if (!stands) return yield* waits
      // Its lead's next turn starts afresh where it runs now, on the model picked for there.
      yield* sessions.moved(task.threadId, input.lead)
      const said =
        `Moved to ${nameOf(input.to)}: its lead carries on there.` +
        (behind ? ` Its work came along as its last turn on ${nameOf(from)} brought it home, as asked.` : '')
      yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
        source: 'runtime',
        severity: behind ? 'warning' : 'info',
        title: said,
      })
      yield* touchCard(input.taskId)
      return { kind: 'placed', said } as TaskPlaced
    })

  return { place }
}
