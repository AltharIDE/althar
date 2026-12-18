import {
  codedError,
  type PlanUnfit,
  type ProjectWorker,
  workerModelUnfit,
  workerName,
  workerNameOf,
  workerPlanUnfit,
  workerUnfit,
  type WorkerUnfit,
} from '@althar/contracts'
import type { ActorId, ProjectId } from '@althar/domain'
import { Cause, Effect, Option, Semaphore } from 'effect'
import { SqlClient } from 'effect/sql'

import { touchCard } from '../../store/threads/cards'
import { RuntimeConfig } from '../../store/instance/config'
import { type Carried, saidOf } from '../../kit/errors/errorCodes'
import { NotFound } from '../../kit/errors/errors'
import { refusalWords } from '../../store/tools/toolRefusal'
import { fromWorker } from './workerPush'
import type { PlanStep } from '../../store/plans/parameters'
import { change, fact } from '../../store/records/records'
import type { Sessions } from '../../sessions/sessions'
import { addItem } from '../../store/threads/threads'
import { thisDevice } from '../../store/words/device'
import { workspaceOnlyOf, workerRequirementsOf } from '../../agents/installs/workerRequirements'

/*
 * Moving a task between the workspace and its workers, and between workers (ADR-103), from its ⋯ menu: between its lead's
 * turns, one under way ending first (the move is kept on its plan, and tried again as its lead finishes), with its work
 * coming along. On a worker, every turn's end brings the work back already, and the move brings it once more, so what
 * the worker had at the end is in the workspace's worktree; from there the next place gets it as any task's start does. Its
 * plan says where it runs now, and its lead's next turn starts afresh there, handed the work so far. Where the lead's
 * model isn't offered there, the person picks one that is, and the fresh session starts on it.
 */

/** Where a task runs: the workspace, or one of its workers by id (`wrk_…`). */
export type PlaceTo = string

export type TaskPlaced =
  | { readonly kind: 'placed'; readonly said: string }
  | { readonly kind: 'waits'; readonly why: string }
  | { readonly kind: 'same' }

export interface MovingTo {
  readonly to: PlaceTo
  readonly lead?: { readonly model?: string; readonly effort?: string }
  /** Moving from what its last turn brought back, where the worker can't bring the rest. */
  readonly fromLastTurn?: boolean
  /** What the task says of it meanwhile. */
  readonly why?: string
}

interface PlanRow {
  readonly id: string
  readonly projectId: ProjectId
  readonly parameters: string
}

/** Where a task runs that can't be as asked, as its refusal's code: why, and what its words name. */
export type Placement = Omit<Carried<'PlacementRefused'>, '_tag'>

/** Why no worker can take a task as its plan has it, as a code. */
export const planRefusal = (unfit: PlanUnfit): Placement =>
  unfit.kind === 'unknown'
    ? { why: 'update_workspace' }
    : unfit.kind === 'repositories'
      ? { why: 'repositories', count: unfit.count, most: unfit.limit }
      : { why: unfit.kind }

/** Why this worker can't take it, as a code, by the worker's name. */
export const workerRefusal = (unfit: WorkerUnfit, name: string): Placement => {
  switch (unfit.kind) {
    case 'signedOut':
      return { why: 'signed_out', name }
    case 'agentStarts':
      return { why: 'agent_starts', name, ...(unfit.problem === undefined ? {} : { problem: unfit.problem }) }
    case 'sandbox':
      return { why: 'sandbox', name, problem: unfit.problem }
    case 'disk':
      return { why: 'disk', name, freeMib: unfit.freeMib }
    case 'repositories':
      return { why: 'repositories', name, count: unfit.count, most: unfit.limit }
    case 'fetch':
      return {
        why: 'fetch',
        name,
        repository: unfit.repository,
        problem: unfit.problem,
        ...(unfit.host === undefined ? {} : { host: unfit.host }),
        ...(unfit.signIn === undefined ? {} : { signIn: unfit.signIn }),
      }
    // Words of no worker: a lead to choose.
    case 'lead':
      return { why: 'lead' }
    default:
      return { why: unfit.kind, name }
  }
}

/** Why a worker can't take it, as `workerProblem` says it, as a code; none where it can. */
export const workerRefusalOf = (
  worker: ProjectWorker | undefined,
  steps: Parameters<typeof workerUnfit>[1],
  repositories = 1,
  chosen = false,
): Placement | undefined => {
  const unfit = workerUnfit(worker, steps, repositories, chosen)
  return unfit === undefined ? undefined : workerRefusal(unfit, worker === undefined ? 'That worker' : workerName(worker))
}

/** Refused where a task runs, by its code, as a call refuses what it isn't given: in the workspace's words where only it has them. */
export const placementRefused = (refusal: Placement, said?: string) =>
  codedError({ _tag: 'PlacementRefused', ...refusal }, { reason: 'Invalid', ...(said === undefined ? {} : { said }) })

/**
 * Why a task can't move to Local where it is now: it runs on a worker, whose folder there is its work, and the person's
 * checkout is on the workspace. It goes to the workspace first, then to Local; none where it runs on the workspace.
 */
export const localRefusal = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ projectId: string; parameters: string }>`
      SELECT project_id, parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'
      ORDER BY decided_at DESC, rowid DESC LIMIT 1`
    if (plan === undefined) return undefined
    const { workerId } = JSON.parse(plan.parameters) as { readonly workerId?: string | null }
    if (workerId == null) return undefined
    const worker = ((yield* RuntimeConfig).workers?.list(plan.projectId) ?? []).find((one) => one.workerId === workerId)
    return {
      why: 'on_worker',
      name: worker === undefined ? workerNameOf(workerId) : workerName(worker),
      workspace: thisDevice(),
    } satisfies Placement
  })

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

/** Rewrites the task's running run's and accepted plan's parameters, each said as a fact, in the caller's transaction. */
export const rewritePlacement = (
  taskId: string,
  update: (parameters: Record<string, unknown>) => Record<string, unknown>,
  actorId: ActorId,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ table: 'runs' | 'task_plans'; id: string; projectId: ProjectId; parameters: string }>`
      SELECT 'runs' AS "table", id, project_id, parameters FROM runs WHERE task_id = ${taskId} AND state = 'running'
      UNION ALL
      SELECT 'task_plans' AS "table", id, project_id, parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'`
    for (const row of rows) {
      const parameters = update(JSON.parse(row.parameters) as Record<string, unknown>)
      const revision = yield* change(row.table, row.id, { parameters: JSON.stringify(parameters) })
      yield* fact({
        projectId: row.projectId,
        aggregateType: row.table === 'runs' ? 'run' : 'task_plan',
        aggregateId: row.id,
        revision,
        type: row.table === 'runs' ? 'run.plan_changed' : 'task_plan.changed',
        payload: { workerId: parameters.workerId ?? null },
        actorId,
      })
    }
  })

/** Two moves alike: where to, what the task says meanwhile, the lead picked for there, and from its last turn or not. */
const sameMove = (one: MovingTo | undefined, other: MovingTo) =>
  one !== undefined &&
  one.to === other.to &&
  one.why === other.why &&
  one.fromLastTurn === other.fromLastTurn &&
  one.lead?.model === other.lead?.model &&
  one.lead?.effort === other.lead?.effort

/** A worker connected to the workspace now, by its own list or the workspace's of every worker it enrolled. */
const connectedNow = (config: RuntimeConfig['Service'], projectId: string, workerId: string) =>
  (config.workers?.list(projectId) ?? []).some((one) => one.workerId === workerId) ||
  (config.workers?.enrolled?.() ?? []).some((one) => one.workerId === workerId && one.connected)

export const makeTaskPlaces = ({
  sessions,
  leaving = () => false,
  arriving = (_workerId, effect) => effect,
}: {
  readonly sessions: Sessions['Service']
  /** Whether a worker is being removed (Busy's `isLeaving`): none moves to it. */
  readonly leaving?: (workerId: string) => boolean
  /**
   * A move to a worker, from its last check of the worker through its write, counted as on its way there (Busy's
   * `arriving`), so a removal of that worker waits for it; refused as `leavingNow` where the worker is being removed.
   */
  readonly arriving?: <A, E, R>(
    workerId: string,
    effect: Effect.Effect<A, E, R>,
    leavingNow: Effect.Effect<never, unknown, R>,
  ) => Effect.Effect<A, unknown, R>
}) => {
  /**
   * One move of a task at a time, whoever asks: the person's, a lead's, and the one tried again as a turn ends never cross,
   * so where it runs is never written from two reads of it. Moves of different tasks go side by side.
   */
  const locks = new Map<string, Semaphore.Semaphore>()
  const lockOf = (taskId: string) => {
    const found = locks.get(taskId)
    if (found !== undefined) return found
    const made = Semaphore.makeUnsafe(1)
    locks.set(taskId, made)
    return made
  }
  /** A move of the task, alone: one under way ends first. */
  const alone = <A, E, R>(taskId: string, effect: Effect.Effect<A, E, R>) => lockOf(taskId).withPermits(1)(effect)
  /** A move tried again, alone, where none is under way: one that is is left to end, and this is tried again later. */
  const ifAlone = <A, E, R>(taskId: string, effect: Effect.Effect<A, E, R>) => lockOf(taskId).withPermitsIfAvailable(1)(effect)

  /**
   * Moves a task where the person asked: at once between its lead's turns, else once the one under way ends. Refused,
   * with words, where it can't go: a worker that isn't ready for it, or a lead whose model isn't offered there.
   */
  const placeNow = (input: PlaceInput) =>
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
      if (task.state !== 'open' || plan === undefined) return yield* placementRefused({ why: 'not_under_way' })
      const parameters = JSON.parse(plan.parameters) as {
        readonly workerId?: string
        readonly steps: ReadonlyArray<PlanStep>
        readonly worksIn?: 'worktree' | 'checkout'
        readonly here?: boolean
        readonly workspaceOnly?: boolean
        readonly reads?: boolean
        readonly movingTo?: MovingTo
      }
      const from: PlaceTo = parameters.workerId ?? 'workspace'
      // Tried again as it was read before this move had the task: called off or asked elsewhere since, it is that one's now.
      const waiting = parameters.movingTo
      if (
        input.retry === true &&
        (waiting === undefined ||
          waiting.to !== input.to ||
          waiting.fromLastTurn !== input.fromLastTurn ||
          waiting.lead?.model !== input.lead?.model ||
          waiting.lead?.effort !== input.lead?.effort)
      )
        return { kind: 'same' } as TaskPlaced
      // One being removed takes nothing more: to a move, it is as one not connected.
      const workers = (config.workers?.list(task.projectId) ?? []).filter((one) => !leaving(one.workerId))
      const nameOf = (place: PlaceTo) =>
        place === 'workspace'
          ? 'this workspace'
          : (() => {
              const worker = workers.find((one) => one.workerId === place)
              if (worker !== undefined) return workerName(worker)
              // Not connected now, it is still called as the person named it.
              return config.workers?.enrolled?.()?.find((one) => one.workerId === place)?.name ?? workerNameOf(place)
            })()
      // Back where it is: a move that waited is called off.
      if (from === input.to) {
        if (parameters.movingTo !== undefined)
          yield* sql.withTransaction(rewritePlacement(input.taskId, ({ movingTo: _gone, ...rest }) => rest, input.actorId))
        return { kind: 'same' } as TaskPlaced
      }
      // Refused: asked now, the caller hears why; tried again as a turn ended, the thread says so, and the move goes.
      const refuse = (refusal: Placement, said?: string) =>
        Effect.gen(function* () {
          const message = saidOf({ _tag: 'PlacementRefused', ...refusal }, said)
          if (input.retry === true) {
            yield* sql.withTransaction(rewritePlacement(input.taskId, ({ movingTo: _dropped, ...rest }) => rest, input.actorId))
            yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
              source: 'runtime',
              severity: 'warning',
              title: `Didn’t move to ${nameOf(input.to)}: ${message}`,
            })
            yield* touchCard(input.taskId)
          }
          return yield* placementRefused(refusal, said)
        })
      // Kept on its plan until its lead is between turns, and tried again then (workflow/runs/runCheckouts.ts). Waiting as it
      // was, nothing is written again: a long turn doesn't rewrite its plan and run each time the move is looked at.
      const waits = Effect.gen(function* () {
        const why = `Moves to ${nameOf(input.to)} once its lead’s turn ends.`
        const movingTo: MovingTo = {
          to: input.to,
          why,
          ...(input.lead === undefined ? {} : { lead: input.lead }),
          ...(input.fromLastTurn === true ? { fromLastTurn: true } : {}),
        }
        if (!sameMove(parameters.movingTo, movingTo)) {
          yield* sql.withTransaction(rewritePlacement(input.taskId, (now) => ({ ...now, movingTo }), input.actorId))
          yield* touchCard(input.taskId)
        }
        return { kind: 'waits', why } as TaskPlaced
      })
      // A fresh session taking the thread over: the lead that opens where it goes is that one, not yet known here, and a move
      // now would mark the session going out. It waits, and is judged by the incoming lead once that has the thread.
      if (Option.isSome(yield* sessions.handingOver(task.threadId))) return yield* waits
      // The lead that will open where it goes: the agent its session is on, on the model picked for there, else the one picked
      // for its next turn, else the one its session is on, as its handover starts it (sessions/sessions.ts), else its plan's.
      const lead = yield* sessions.running(task.threadId)
      // Tried again while its lead's turn still runs: it goes on waiting as it was, judged once the turn is over, so a worker
      // that is full for a moment meanwhile doesn't drop it.
      if (input.retry === true && Option.isSome(lead) && lead.value.turnRunning) return yield* waits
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
      if (input.to !== 'workspace') {
        const requirements = yield* workerRequirementsOf(input.taskId, {
          workspaceOnly: workspaceOnlyOf(parameters),
          readOnly: parameters.reads === true,
        })
        const kept = workerPlanUnfit(requirements, parameters.worksIn, steps)
        if (kept !== undefined) return yield* refuse(planRefusal(kept))
        const worker = workers.find((one) => one.workerId === input.to)
        const unfit = workerUnfit(worker, steps, requirements.repositoryCount)
        if (unfit !== undefined) return yield* refuse(workerRefusal(unfit, nameOf(input.to)))
        const offered = workerModelUnfit(worker, steps)
        if (offered !== undefined) return yield* refuse({ why: 'model', name: nameOf(input.to), model: offered.model })
      }
      // Between its lead's turns, held so: no turn starts while it moves, so nothing the lead does lands in a folder the move
      // brings back and closes. What the person says meanwhile waits, and goes where it is once the move is over. One under
      // way ends first, and the move is tried again as it does.
      const held = yield* sessions.holdForMove(task.threadId)
      if (held === 'turn') return yield* waits
      const move = moveNow(input, { task, from, nameOf, refuse, connected: connectedNow(config, task.projectId, from) })
      // To a worker: on its way there until it is written, so removing that worker meanwhile waits for it, or refuses it first.
      return yield* (input.to === 'workspace' ? move : arriving(input.to, move, refuse({ why: 'gone', name: nameOf(input.to) }))).pipe(
        Effect.ensuring(held === 'held' ? sessions.moveDone(task.threadId) : Effect.void),
      )
    })

  /** The move itself, its lead between turns and held there: its work brought along, its plan rewritten, said in the thread. */
  const moveNow = <R>(
    input: PlaceInput,
    at: {
      readonly task: { readonly projectId: ProjectId; readonly threadId: string }
      readonly from: PlaceTo
      readonly nameOf: (place: PlaceTo) => string
      readonly refuse: (refusal: Placement, said?: string) => Effect.Effect<never, unknown, R>
      readonly connected: boolean
    },
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const config = yield* RuntimeConfig
      const { task, from, nameOf, refuse } = at
      let connected = at.connected
      // Its work comes along: from a worker, pushed from there by the worker itself and fetched into the workspace's copy, before
      // anything moves. Where it can't go, the task stays where it runs: with a worker that is connected, always, since its work
      // there is the task's own; with one that isn't, unless the person said to move from its branch as it was last pushed.
      let behind = false
      let stoppedThere = 0
      const placeFolders = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${input.taskId} AND access = 'write'`
      const unbar = Effect.sync(() => {
        if (from !== 'workspace') for (const folder of placeFolders) config.workers?.unbar?.({ workerId: from, worktree: folder.path })
      })
      const moved = Effect.gen(function* () {
        if (from !== 'workspace') {
          // Nothing more opens there from here on, as a lead started for a message sent meanwhile: it would open in a folder
          // the move is about to close.
          for (const folder of placeFolders) config.workers?.bar?.({ workerId: from, worktree: folder.path })
          // A push that failed: logged with the task and the worker, in its words, its secrets taken out
          // (store/tools/toolRefusal.ts), and the worker judged connected again, so one that dropped while it was asked is
          // told to reconnect, and may move from its branch as it was last pushed.
          const failedPush = (refused: Exclude<Effect.Success<ReturnType<typeof fromWorker>>, null>) =>
            Effect.gen(function* () {
              const reason = refusalWords(refused)
              yield* Effect.logWarning('A worker couldn’t bring a task’s work back').pipe(
                Effect.annotateLogs({ task: input.taskId, worker: from, why: refused.why, reason }),
              )
              connected = connectedNow(config, task.projectId, from)
              return reason
            })
          const pushed = yield* fromWorker(input.taskId)
          const problem = pushed === null ? undefined : yield* failedPush(pushed)
          behind = pushed !== null
          if (behind && connected)
            return yield* refuse({ why: 'kept_there', name: nameOf(from), ...(problem === undefined ? {} : { problem }) })
          if (behind && input.fromLastTurn !== true) return yield* refuse({ why: 'not_brought_back', name: nameOf(from) })
          // What still runs there, as a run the person started, stops with the move, so nothing there writes once it is gone.
          // Where anything there isn't pushed, the task stays there with it, unless the person said to move from its last push
          // off a worker that isn't connected.
          for (const folder of placeFolders) {
            // As the worker is judged connected when it is asked: again after a push that failed.
            const close = () =>
              Effect.exit(
                config.workers?.closeFolder?.({
                  workerId: from,
                  worktree: folder.path,
                  // Only off a worker that isn't connected: one that is closes with all of its work back, or not at all.
                  ...(input.fromLastTurn === true && !connected ? { fromLastCheckpoint: true } : {}),
                }) ?? Effect.succeed<{ readonly stopped: number; readonly again?: boolean }>({ stopped: 0 }),
              )
            let closed = yield* close()
            // What it stopped there ran after the push above: its work goes up again, nothing running there now, and then the
            // folder closes.
            if (closed._tag === 'Success' && closed.value.again === true) {
              stoppedThere += closed.value.stopped
              const again = yield* fromWorker(input.taskId)
              if (again !== null) {
                behind = true
                const reason = yield* failedPush(again)
                if (connected) return yield* refuse({ why: 'kept_there', name: nameOf(from), problem: reason })
                if (input.fromLastTurn !== true) return yield* refuse({ why: 'not_brought_back', name: nameOf(from) })
              }
              closed = yield* close()
            }
            if (closed._tag === 'Failure') {
              // Connected as it failed, judged again: one that dropped while it closed is told to reconnect, not to try again.
              connected = connectedNow(config, task.projectId, from)
              const why = Cause.findErrorOption(closed.cause)
              const said = Option.isSome(why) ? why.value.message : `${nameOf(from)} couldn’t push its work.`
              return yield* refuse(
                { why: 'close_failed', name: nameOf(from) },
                connected
                  ? `${said} Try the move again.`
                  : `${said} Reconnect it and move it again, or move it from its branch as it was last pushed.`,
              )
            }
            stoppedThere += closed.value.stopped
          }
        }
        yield* sql
          .withTransaction(
            rewritePlacement(
              input.taskId,
              // Where it runs now is where it is chosen to run too: held and started again, it starts here, not where it was.
              ({ workerId: _was, movingTo: _done, runsOn: _chosen, ...rest }) => ({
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
                ...(input.to === 'workspace' ? {} : { workerId: input.to, runsOn: input.to }),
              }),
              input.actorId,
            ),
          )
          // Where it works now, said before its old folder may open again: a start that read its old place doesn't open it there.
          .pipe(
            Effect.tap(() =>
              Effect.sync(() =>
                config.workers?.placed?.({
                  worktrees: placeFolders.map((folder) => folder.path),
                  workerId: input.to === 'workspace' ? null : input.to,
                }),
              ),
            ),
          )
      })
      // Placed elsewhere or not, its folder there may open again: on a later move back, or as it stays.
      yield* moved.pipe(Effect.ensuring(unbar))
      // Its lead's next turn starts afresh where it runs now, on the model picked for there.
      yield* sessions.moved(task.threadId, input.lead)
      // So does each of its helpers kept to be asked more (coordinator/helpers.ts): its session where it ran ends, so none of
      // it works on where the task was, and an ask starts it again from its thread.
      const kept = yield* sql<{ threadId: string }>`
        SELECT thread_id FROM helpers WHERE task_id = ${input.taskId} AND state = 'done' AND let_go_at IS NULL`
      for (const helper of kept) yield* sessions.stop(helper.threadId).pipe(Effect.ignore)
      const said =
        `Moved to ${nameOf(input.to)}: its lead carries on there.` +
        (behind
          ? ` Its work came along as its last turn on ${nameOf(from)} brought it back, as asked. What it did there after that stays on ${nameOf(from)}.`
          : '') +
        (stoppedThere === 0 ? '' : ` What it ran on ${nameOf(from)} stopped with the move: run it again where it is now.`)
      yield* addItem({ projectId: task.projectId, threadId: task.threadId }, 'notice', {
        source: 'runtime',
        severity: behind ? 'warning' : 'info',
        title: said,
      })
      yield* touchCard(input.taskId)
      return { kind: 'placed', said } as TaskPlaced
    })

  /** A move, alone; tried again while another of the task is under way, it waits as it was, for the next look. */
  const place = (input: PlaceInput) =>
    input.retry === true
      ? ifAlone(input.taskId, placeNow(input)).pipe(
          Effect.map(Option.getOrElse(() => ({ kind: 'waits', why: 'Another move of this task is under way.' }) as TaskPlaced)),
        )
      : alone(input.taskId, placeNow(input))

  return { place, alone, ifAlone }
}

interface PlaceInput {
  readonly taskId: string
  readonly to: PlaceTo
  readonly lead?: MovingTo['lead']
  /** Where the worker it runs on can't bring its work back now: move from what its last turn brought back, as asked. */
  readonly fromLastTurn?: boolean
  /** Tried again as the lead's turn ended, rather than asked now: what refuses it then is said in the thread, and the move dropped. */
  readonly retry?: boolean
  readonly actorId: ActorId
}
