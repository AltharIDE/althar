import { ApiError, codedError } from '@althar/contracts'
import type { ActorId } from '@althar/domain'
import { Duration, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { RuntimeConfig } from '../../store/instance/config'
import { envelope } from '../../store/records/envelope'
import type { Sessions } from '../../sessions/sessions'
import { enrolledName } from '../../workspace/workers/homeWorkers'
import { rewritePlacement } from '../../workspace/workers/taskPlaces'
import { type TaskOnWorker, tasksOnWorker } from '../../workspace/workers/workerTasks'
import type { Plans } from '../plans/plans'
import type { Runs } from './runs'

/*
 * Removing a worker (ADR-103) brings its tasks home before it goes, so none is left pointing at a worker that is gone,
 * to wait at its next start and fail. Each moves as the person's own Move to the home moves it, and nothing here moves
 * one any other way: one planned there and not begun is placed on the home as its card's Runs on places it
 * (`Plans.place`); one placed there moves between its lead's turns with its work (`Runs.place`,
 * workspace/workers/taskPlaces.ts), which closes its folder there and stops what still runs in it. A lead at work there
 * is stopped first only where the person said to (`stopWork`); else the removal is refused before anything moves, and
 * says how many are at work. Only once every task is home is the worker taken out (`revoke`); one that can't come home
 * keeps the worker, and the refusal says which and why.
 */

/** How long a lead stopped for the removal has to end its turn before its task is moved, each time. */
const TURN_ENDS_WITHIN = Duration.seconds(30)
/** How many times a task whose lead started again meanwhile is stopped and moved before the removal gives up. */
const ROUNDS = 3
/** How long the worker has to say it runs nothing more, its tasks home, before it is taken out. */
const SETTLES_WITHIN = Duration.seconds(15)

export interface WorkerRemoval {
  readonly workerId: string
  /** Stop the turns of its tasks' leads at work there, rather than refuse. */
  readonly stopWork: boolean
  readonly actorId: ActorId
}

/** What a removal moves tasks with: the same services the person's own moves go through. */
export interface WorkerRemovalServices {
  readonly sessions: Sessions['Service']
  readonly runs: Runs['Service']
  readonly plans: Plans['Service']
}

export const removeWorker = ({ sessions, runs, plans }: WorkerRemovalServices, { workerId, stopWork, actorId }: WorkerRemoval) =>
  Effect.gen(function* () {
    const config = yield* RuntimeConfig
    const sql = yield* SqlClient.SqlClient
    const revoke = config.workers?.revoke
    if (revoke === undefined) return yield* codedError({ _tag: 'WorkersOff', why: 'none' })
    const name = enrolledName(config.workers, workerId)
    const enrolled = config.workers?.enrolled?.()?.find((one) => one.workerId === workerId)
    // Gone offline during a task, it holds that task's workspace until it is back and says the run stopped: taken out now,
    // it never could. Nothing moves.
    if (enrolled !== undefined && !enrolled.connected && enrolled.busy)
      return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'stranded', name })
    const tasks = yield* tasksOnWorker(workerId)
    const placed = tasks.filter((task) => task.on === 'placed')
    const atWork = (task: TaskOnWorker) =>
      Effect.map(sessions.running(task.threadId), (lead) => Option.isSome(lead) && lead.value.turnRunning)
    const working = yield* Effect.filter(placed, atWork)
    if (working.length > 0 && !stopWork)
      return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'working', name, count: working.length })
    // Not begun: placed on the home, as its card's Runs on would.
    for (const task of tasks)
      if (task.on === 'planned')
        yield* task.planState === 'proposed'
          ? plans.place(task.planId, null, actorId)
          : sql.withTransaction(rewritePlacement(task.taskId, ({ runsOn: _there, runsOnChosenAt: _then, ...rest }) => rest, actorId))
    // Begun, or waiting for room there: moved home with its work, its lead stopped first where it is at work and the
    // person said to. Off a worker that isn't connected, from what its last turn brought home: the worker is going.
    for (const task of placed) {
      const refused = (problem: string | undefined) =>
        codedError({ _tag: 'WorkerRemoveRefused', why: 'kept', name, task: task.title, ...(problem === undefined ? {} : { problem }) })
      let moved = false
      for (let round = 0; round < ROUNDS && !moved; round++) {
        if (yield* atWork(task)) {
          yield* sessions.interrupt(task.threadId, 'task_stop').pipe(Effect.ignore)
          yield* sessions.untilIdle(task.threadId, TURN_ENDS_WITHIN)
        }
        const connected = (config.workers?.enrolled?.() ?? []).some((one) => one.workerId === workerId && one.connected)
        const placing = yield* runs
          .place({
            envelope: yield* envelope('task.place', { taskId: task.taskId, to: 'home' }, undefined, actorId),
            taskId: task.taskId,
            to: 'home',
            ...(connected ? {} : { fromLastTurn: true }),
          })
          .pipe(Effect.catch((error) => (error instanceof ApiError ? Effect.fail(refused(error.message)) : Effect.fail(error))))
        // Waits for a turn under way: a lead not stopped, or started again meanwhile.
        moved = placing.kind !== 'waits'
      }
      if (!moved) return yield* codedError({ _tag: 'WorkerRemoveRefused', why: 'working', name, count: 1 })
    }
    // Its tasks home, what ran there for them stopped: once it says it runs nothing more, it is taken out.
    const busy = () => (config.workers?.enrolled?.() ?? []).some((one) => one.workerId === workerId && one.connected && one.busy)
    for (let waited = 0; placed.length > 0 && busy() && waited < Duration.toMillis(SETTLES_WITHIN); waited += 200)
      yield* Effect.sleep(Duration.millis(200))
    return yield* revoke(workerId).pipe(
      Effect.mapError((said) => codedError({ _tag: 'WorkerRefused', why: 'not_removed' }, { reason: 'WorkerNotRemoved', said })),
    )
  })
