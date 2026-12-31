import { ApiError, codedError } from '@althar/contracts'
import type { ActorId } from '@althar/domain'
import { Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { RuntimeConfig } from '../../store/instance/config'
import { envelope } from '../../store/records/envelope'
import type { Sessions } from '../../sessions/sessions'
import { enrolledName } from '../../workspace/workers/workspaceWorkers'
import { placingOf, rewritePlacement } from '../../workspace/workers/taskPlaces'
import { type TaskOnWorker, tasksOnWorker } from '../../workspace/workers/workerTasks'
import type { Busy } from '../busy/busy'
import type { Plans } from '../plans/plans'
import type { Runs } from './runs'

/*
 * Removing a worker (ADR-103) brings its tasks home before it goes, so none is left pointing at a worker that is gone,
 * to wait at its next start and fail. Each moves as the person's own Move to the home moves it, and nothing here moves
 * one any other way: one planned there and not begun is placed on the home as its card's Runs on places it
 * (`Plans.place`); one placed there moves between its lead's turns with its work (`Runs.place`,
 * workspace/workers/taskPlaces.ts), which closes its folder there and stops what still runs in it.
 *
 * All the while the worker is closed to new work (Busy's `whileLeaving`): nothing is placed on it, moved to it or starts
 * there. What was already on its way to it as it closed, a move there waiting on its push say, is waited for until it is
 * written (Busy's `arriving`), so what is found on it then is all there is to move. A lead at work there is stopped only where the person said to
 * (`stopWork`), each time one is; else the removal is refused before anything moves, and says how many are at work.
 * Once its tasks are home it is looked at again, and only once nothing is left on it is the worker taken out (`revoke`);
 * one that can't come home keeps the worker, and the refusal says which and why.
 */

/** How long a lead stopped for the removal has to end its turn before its task is moved, each time. */
const TURN_ENDS_WITHIN = Duration.seconds(30)
/** How many times a task whose lead is still at work is stopped and moved, and its worker looked at again, before the removal gives up. */
const ROUNDS = 3
/** How long the worker has to say it runs nothing more, its tasks home, before it is taken out. */
const SETTLES_WITHIN = Duration.seconds(15)
/** How long tasks already on their way to it have to be written there, once it is closed, before the removal gives up. */
const ARRIVALS_WITHIN = Duration.minutes(2)

export interface WorkerRemoval {
  readonly workerId: string
  /** Stop the turns of its tasks' leads at work there, rather than refuse. */
  readonly stopWork: boolean
  /**
   * The person was told it is offline, and its tasks move as its last turn there left them: only then is a task moved off
   * it while it isn't connected. Gone offline after Remove was asked, without it, the removal is refused.
   */
  readonly fromLastTurn: boolean
  readonly actorId: ActorId
}

/** What a removal moves tasks with: the same services the person's own moves go through, and the queue that closes the worker. */
export interface WorkerRemovalServices {
  readonly sessions: Sessions['Service']
  readonly runs: Runs['Service']
  readonly plans: Plans['Service']
  readonly busy: Busy['Service']
}

export const removeWorker = (
  { sessions, runs, plans, busy }: WorkerRemovalServices,
  { workerId, stopWork, fromLastTurn, actorId }: WorkerRemoval,
) =>
  Effect.gen(function* () {
    const config = yield* RuntimeConfig
    const sql = yield* SqlClient.SqlClient
    const revoke = config.workers?.revoke
    if (revoke === undefined) return yield* codedError({ _tag: 'WorkersOff', why: 'none' })
    const name = enrolledName(config.workers, workerId)
    const enrolledNow = () => config.workers?.enrolled?.()?.find((one) => one.workerId === workerId)
    const enrolled = enrolledNow()
    // Gone offline during a task, it holds that task's workspace until it is back and says the run stopped: taken out now,
    // it never could. Nothing moves.
    if (enrolled !== undefined && !enrolled.connected && enrolled.busy)
      return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'stranded', name })
    const atWork = (task: TaskOnWorker) =>
      Effect.map(sessions.running(task.threadId), (lead) => Option.isSome(lead) && lead.value.turnRunning)
    const working = (tasks: ReadonlyArray<TaskOnWorker>) =>
      Effect.filter(tasks, (task) => (task.on === 'placed' ? atWork(task) : Effect.succeed(false)))
    const refusedAtWork = (count: number) => codedError({ _tag: 'WorkerRemoveRefused', why: 'working', name, count })
    /**
     * The tasks whose move home this removal left waiting for a turn to end, a handover's say, which waited for none before:
     * where the removal is refused, each is called off, so none comes home later from a worker that stays.
     */
    const queued = new Set<string>()
    const callOff = Effect.forEach(
      queued,
      (taskId) =>
        sql.withTransaction(
          rewritePlacement(
            taskId,
            ({ movingTo, ...rest }) =>
              (movingTo as { readonly to?: string } | undefined)?.to === 'workspace' ? rest : { ...rest, movingTo },
            actorId,
          ),
        ),
      { discard: true },
    )

    /** A task planned there and not begun: placed on the home, as its card's Runs on would. */
    const plannedHome = (task: TaskOnWorker) =>
      task.planState === 'proposed'
        ? plans.place(task.planId, null, actorId)
        : sql.withTransaction(rewritePlacement(task.taskId, ({ runsOn: _there, runsOnChosenAt: _then, ...rest }) => rest, actorId))

    /**
     * A task placed there: moved home with its work, between its lead's turns. Its lead at work there is stopped first only
     * where the person said to; else, as a turn started after Remove was pressed, the removal is refused. Off a worker
     * that isn't connected, from what its last turn brought home, only where the person was told so (`fromLastTurn`): its
     * work there may not have come home, and taking it off its computer then would lose it.
     */
    const placedHome = (task: TaskOnWorker) =>
      Effect.gen(function* () {
        const refused = (problem: string | undefined) =>
          codedError({ _tag: 'WorkerRemoveRefused', why: 'kept', name, task: task.title, ...(problem === undefined ? {} : { problem }) })
        for (let round = 0; round < ROUNDS; round++) {
          if (yield* atWork(task)) {
            if (!stopWork) return yield* refusedAtWork(1)
            yield* sessions.interrupt(task.threadId, 'task_stop').pipe(Effect.ignore)
            yield* sessions.untilIdle(task.threadId, TURN_ENDS_WITHIN)
          }
          const connected = enrolledNow()?.connected === true
          if (!connected && !fromLastTurn) return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'offline', name })
          const waitedBefore = (yield* placingOf(task.taskId)) !== undefined
          const placing = yield* runs
            .place({
              envelope: yield* envelope('task.place', { taskId: task.taskId, to: 'workspace' }, undefined, actorId),
              taskId: task.taskId,
              to: 'workspace',
              ...(connected ? {} : { fromLastTurn: true }),
            })
            .pipe(Effect.catch((error) => (error instanceof ApiError ? Effect.fail(refused(error.message)) : Effect.fail(error))))
          // Waits for a turn under way: a lead not stopped, or one that went on meanwhile.
          if (placing.kind !== 'waits') return void queued.delete(task.taskId)
          if (!waitedBefore) queued.add(task.taskId)
        }
        return yield* refusedAtWork(1)
      })

    return yield* busy
      .whileLeaving(
        workerId,
        Effect.gen(function* () {
          // Closed first, so no lead starts there once its tasks are looked at; and what was on its way there written, so it is
          // found among them.
          for (let waited = 0; busy.arrivingAt(workerId) > 0; waited += 100) {
            if (waited >= Duration.toMillis(ARRIVALS_WITHIN))
              return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'arriving', name })
            yield* Effect.sleep(Duration.millis(100))
          }
          let tasks = yield* tasksOnWorker(workerId)
          const busyNow = (yield* working(tasks)).length
          if (busyNow > 0 && !stopWork) return yield* refusedAtWork(busyNow)
          for (let round = 0; tasks.length > 0; round++) {
            // Still on it after every round: what keeps coming back is said, and the worker stays.
            if (round === ROUNDS) {
              const [left] = tasks
              return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'kept', name, task: left?.title ?? '' })
            }
            for (const task of tasks) yield* task.on === 'planned' ? plannedHome(task) : placedHome(task)
            // Its tasks home, what ran there for them stopped: it has a while to say it runs nothing more.
            const busyThere = () => enrolledNow()?.connected === true && enrolledNow()?.busy === true
            const moved = tasks.some((task) => task.on === 'placed')
            for (let waited = 0; moved && busyThere() && waited < Duration.toMillis(SETTLES_WITHIN); waited += 200)
              yield* Effect.sleep(Duration.millis(200))
            // Looked at again: what was put on it meanwhile, before it was closed, moves too.
            tasks = yield* tasksOnWorker(workerId)
          }
          return yield* revoke(workerId).pipe(
            Effect.mapError((said) => codedError({ _tag: 'WorkerRefused', why: 'not_removed' }, { reason: 'WorkerNotRemoved', said })),
          )
        }),
      )
      .pipe(
        // Refused, or the call given up: what it left waiting to come home stays where it is, with the worker.
        Effect.onError(() => Effect.ignore(callOff)),
      )
  })
