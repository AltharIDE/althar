import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Stream } from 'effect'
import { SqlClient } from 'effect/sql'

import { type Failure, failureOf, Failures } from '../../../src/store/instance/failures'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { repository, runtime, until } from '../../support/support'

/*
 * The plans' countdown: each plan starts when its time comes. One that
 * can't start is kept to itself (ADR-047): it waits a while before it is
 * tried again, and the plans after it start in their time meanwhile.
 */

/** The computer's clock, which goes on as it sleeps, and its timers, which don't. */
const sleepy = (computer: { readonly asleep: number; waits: boolean }) =>
  Effect.map(Clock.clockWith(Effect.succeed), (clock): Clock.Clock => {
    const now = () => clock.currentTimeMillisUnsafe() + computer.asleep
    return {
      currentTimeMillisUnsafe: now,
      currentTimeMillis: Effect.sync(now),
      currentTimeNanosUnsafe: () => BigInt(now()) * 1_000_000n,
      currentTimeNanos: Effect.sync(() => BigInt(now()) * 1_000_000n),
      monotonicTimeNanosUnsafe: () => clock.monotonicTimeNanosUnsafe(),
      monotonicTimeNanos: clock.monotonicTimeNanos,
      sleep: (duration) => {
        const millis = Duration.toMillis(duration)
        if (millis > 4_000 && millis < 5_000) computer.waits = true
        return clock.sleep(duration)
      },
    }
  })

describe('the countdown', () => {
  it.live('starts the plans after one that can’t start, which waits a while before it is tried again', () => {
    const reported: Array<Failure> = []
    return Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const planned = (title: string) =>
        Effect.gen(function* () {
          const task = yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', {}),
            projectId: project.projectId,
            title,
            draft: true,
          })
          return yield* plans.propose({
            projectId: project.projectId as ProjectId,
            taskId: task.taskId,
            steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
            reason: null,
            actorId: instance.personId,
          })
        })
      const stateOf = (planId: string) => sql<{ state: string }>`SELECT state FROM task_plans WHERE id = ${planId}`
      const stuck = yield* planned('Stuck')
      // The store won't change it, so it can't start.
      yield* sql.unsafe(
        `CREATE TRIGGER stuck_plan BEFORE UPDATE ON task_plans WHEN OLD.id = '${stuck}' BEGIN SELECT RAISE(ABORT, 'The plan is stuck'); END`,
      )
      const next = yield* planned('Next')
      yield* until(stateOf(next), (rows) => rows[0]?.state === 'accepted')
      yield* Effect.sleep('500 millis')
      assert.deepStrictEqual(yield* stateOf(stuck), [{ state: 'proposed' }])
      // Tried once, and not again at once: it waits.
      assert.deepStrictEqual(
        reported.map((failure) => failure.where),
        ['Plans.start'],
      )
    }).pipe(
      Effect.provide(runtime()),
      Effect.provideService(Failures, {
        report: (cause, where, agent) => Effect.sync(() => void reported.push(failureOf(cause, where, agent ?? null))),
        events: Stream.empty,
      }),
    )
  })

  it.live('holds a plan whose time went by while the computer slept, rather than starting it unannounced as it wakes', () => {
    /** How long it slept, and whether the countdown waits for the plan's time, the one wait of so many seconds. */
    const computer = { asleep: 0, waits: false }
    const slept = Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Overnight',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: task.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
      })
      const planOf = sql<{ state: string; startsAt: string | null }>`SELECT state, starts_at FROM task_plans WHERE id = ${planId}`
      assert.isNotNull((yield* planOf)[0]?.startsAt)
      yield* until(
        Effect.sync(() => computer.waits),
        (is) => is,
      )
      computer.asleep = Duration.toMillis(Duration.hours(8))
      yield* until(planOf, ([plan]) => plan?.startsAt === null)
      assert.deepStrictEqual(yield* planOf, [{ state: 'proposed', startsAt: null }])
      assert.deepStrictEqual(yield* sql`SELECT id FROM runs`, [])
    }).pipe(Effect.provide(runtime(':memory:', {}, { countdown: Duration.millis(4_900) })))
    return Effect.flatMap(sleepy(computer), (clock) => Effect.provideService(slept, Clock.Clock, clock))
  })
})
