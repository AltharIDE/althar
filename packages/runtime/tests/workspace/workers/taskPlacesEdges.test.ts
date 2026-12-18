import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { makeTaskPlaces, placesWaiting, placingOf } from '../../../src/workspace/workers/taskPlaces'
import { items, repository, runtime, until } from '../../support/support'

/*
 * What a move between the workspace and its workers refuses (taskPlaces.ts), and
 * what it keeps of a move that waits.
 */

/** A task, planned and started here, once its plan is accepted; `draft` leaves it unstarted. */
const planned = (draft = false) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId as ProjectId,
      title: 'Retry [lead:finish]',
      description: 'Retry [lead:finish]',
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      held: true,
    })
    if (!draft) {
      yield* plans.start(planId, instance.personId)
      yield* until(sql<{ state: string }>`SELECT state FROM task_plans WHERE id = ${planId}`, (rows) => rows[0]?.state === 'accepted')
    }
    const places = makeTaskPlaces({ sessions: yield* Sessions })
    return { ...task, planId, actorId: instance.personId, place: places.place }
  })

describe('moving a task to another place', () => {
  it.live('refuses a task that isn’t there, and one not under way', () =>
    Effect.gen(function* () {
      const task = yield* planned(true)
      const missing = yield* Effect.flip(task.place({ taskId: 'tsk_none', to: 'workspace', actorId: task.actorId }))
      assert.deepInclude(missing, { _tag: 'NotFound', kind: 'task' })
      const unstarted = yield* Effect.flip(task.place({ taskId: task.taskId, to: 'wrk_none', actorId: task.actorId }))
      assert.include(String((unstarted as { message?: string }).message), 'Only a task under way moves')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('leaves a task where it already runs, and calls off a move that waited', () =>
    Effect.gen(function* () {
      const task = yield* planned()
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo', json(${JSON.stringify({ to: 'wrk_away' })}))
        WHERE id = ${task.planId}`
      assert.deepStrictEqual(yield* placingOf(task.taskId), { to: 'wrk_away', why: 'Moves once its lead’s turn ends.' })
      assert.deepStrictEqual(yield* placesWaiting, [{ taskId: task.taskId, movingTo: { to: 'wrk_away' } }])
      assert.deepStrictEqual(yield* task.place({ taskId: task.taskId, to: 'workspace', actorId: task.actorId }), { kind: 'same' })
      assert.isUndefined(yield* placingOf(task.taskId))
      assert.deepStrictEqual(yield* placesWaiting, [])
      // Nothing waits now: asked again, there is nothing to call off.
      assert.deepStrictEqual(yield* task.place({ taskId: task.taskId, to: 'workspace', actorId: task.actorId }), { kind: 'same' })
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reads a kept move it can’t make sense of as none', () =>
    Effect.gen(function* () {
      const task = yield* planned()
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo', 'not a move') WHERE id = ${task.planId}`
      assert.isUndefined(yield* placingOf(task.taskId))
      assert.deepStrictEqual(yield* placesWaiting, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('refuses a worker that isn’t there, saying so in the thread only when it was tried again by itself', () =>
    Effect.gen(function* () {
      const task = yield* planned()
      const moves = Effect.map(items(task.threadId), (all) =>
        all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])).filter((line) => line.startsWith('Didn’t')),
      )
      const ask = (retry: boolean) => Effect.flip(task.place({ taskId: task.taskId, to: 'wrk_gone', retry, actorId: task.actorId }))
      yield* ask(false)
      assert.lengthOf(yield* moves, 0)
      // Tried again as a move to it waits, as the checkouts' look tries only one that waits: one called off is left be.
      const sql = yield* SqlClient.SqlClient
      const waiting = JSON.stringify({ to: 'wrk_gone', why: 'Moves to wrk_gone once its lead’s turn ends.' })
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.movingTo', json(${waiting}))
        WHERE task_id = ${task.taskId} AND state = 'accepted'`
      yield* ask(true)
      assert.match((yield* moves)[0] ?? '', /^Didn’t move to .+: /)
      assert.isUndefined(yield* placingOf(task.taskId))
    }).pipe(Effect.provide(runtime())),
  )
})
