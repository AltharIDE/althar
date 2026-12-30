import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Instance } from '../../store/instance/instance'

/**
 * A task's plan that is the person's now, held for them or as they changed
 * it, which a proposal wasn't to replace (`Plans.propose`, `sparesTheirs`).
 */
export class PlanIsTheirs extends Schema.TaggedError<PlanIsTheirs>()('PlanIsTheirs', { planId: Schema.String, held: Schema.Boolean }) {}

/** A task's plan waiting to start that is the person's now: held, whoever held it for them, or changed by anyone but Althar's own. */
export const theirsIn = (taskId: string, instance: Pick<Instance['Service'], 'coordinatorId' | 'systemId'>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ planId: string; held: number }>`
      SELECT p.id AS plan_id, p.starts_at IS NULL AS held FROM task_plans p
      WHERE p.task_id = ${taskId} AND p.state = 'proposed' AND (p.starts_at IS NULL OR EXISTS (
        SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id AND e.type = 'task_plan.changed'
          AND e.actor_id NOT IN (${instance.coordinatorId}, ${instance.systemId})))
      LIMIT 1`
    return plan === undefined ? undefined : { planId: plan.planId, held: plan.held === 1 }
  })
