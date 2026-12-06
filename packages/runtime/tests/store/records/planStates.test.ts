import type { ProjectId } from '@althar/domain'
import { takeRefused } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Effect, Exit } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { ForbiddenMove } from '../../../src/store/records/records'
import { movePlanFrom } from '../../../src/store/records/planStates'
import { Plans } from '../../../src/workflow/plans/plans'
import { runtime, task } from '../../support/support'

/*
 * A plan's state is written by store/records/planStates.ts alone: made proposed, and moved only from where its
 * caller read it stand, with the fact that says it, each edge checked against its lifecycle (docs/plans/refactor.md,
 * 2.3).
 */

describe('a plan’s state', () => {
  it.live(
    'is made proposed and moves from where it stands with its fact; from elsewhere, or along an edge its lifecycle forbids, it doesn’t',
    () =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const plans = yield* Plans
        const { personId } = yield* Instance
        const { project, task: created } = yield* task()
        const projectId = project.projectId as ProjectId
        const planId = yield* plans.propose({
          projectId,
          taskId: created.taskId,
          steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
          reason: null,
          actorId: personId,
          held: true,
        })
        const said = { projectId, type: 'task_plan.declined', actorId: personId }
        const facts = sql<{ type: string; revision: number }>`
        SELECT type, aggregate_revision AS revision FROM record_events WHERE aggregate_id = ${planId} ORDER BY sequence`
        assert.deepStrictEqual(yield* facts, [{ type: 'task_plan.proposed', revision: 1 }])
        // Read accepted where it stands proposed: nothing moves, and nothing is said.
        assert.isUndefined(yield* movePlanFrom(planId, { from: 'accepted', to: 'declined', by: 'planStates.test' }, said))
        assert.strictEqual(yield* movePlanFrom(planId, { from: 'proposed', to: 'declined', by: 'planStates.test' }, said), 2)
        assert.deepStrictEqual(yield* facts, [
          { type: 'task_plan.proposed', revision: 1 },
          { type: 'task_plan.declined', revision: 2 },
        ])
        // Declined stays so: nothing draws an edge out of it.
        const exit = yield* Effect.exit(
          movePlanFrom(planId, { from: 'declined', to: 'proposed', by: 'planStates.test' }, { ...said, type: 'task_plan.held' }),
        )
        assert.isTrue(Exit.isFailure(exit) && Cause.squash(exit.cause) instanceof ForbiddenMove)
        assert.deepStrictEqual(takeRefused(), [
          `A plan may not move from declined to proposed, which its lifecycle doesn't draw: by planStates.test (${planId})`,
        ])
        assert.deepStrictEqual(yield* sql`SELECT state, revision FROM task_plans WHERE id = ${planId}`, [
          { state: 'declined', revision: 2 },
        ])
        assert.lengthOf(yield* facts, 2)
      }).pipe(Effect.provide(runtime())),
  )
})
