import { Effect, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import type { Instance } from '../../store/instance/instance'

/**
 * A task's plan that is the person's now, held for them or as they changed
 * it, which a proposal wasn't to replace (`Plans.propose`, `sparesTheirs`)
 * nor a tool to start (`Plans.startUnlessTheirs`).
 */
export class PlanIsTheirs extends Schema.TaggedError<PlanIsTheirs>()('PlanIsTheirs', { planId: Schema.String, held: Schema.Boolean }) {}

type Althar = Pick<Instance['Service'], 'coordinatorId' | 'systemId'>

/**
 * Whether a plan, over a row called `p`, was held by anyone but Althar itself, or changed by anyone but Althar's own, since
 * it was proposed: what Althar holds, as one whose run couldn't be made, is no one's word.
 */
const touched = (instance: Althar) =>
  Effect.map(
    SqlClient.SqlClient,
    (sql) => sql`EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id
      AND (e.type = 'task_plan.changed' AND e.actor_id NOT IN (${instance.coordinatorId}, ${instance.systemId})
        OR e.type = 'task_plan.held' AND e.actor_id <> ${instance.systemId}))`,
  )

/**
 * Whether a plan waiting to start, over a row called `p`, is held for the person: but for one a tool proposed to start at
 * once (`atOnce`) and never did, as where Althar stopped in between, which nobody holds.
 */
export const heldForThem = (instance: Althar) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return sql`(p.starts_at IS NULL AND (${yield* touched(instance)} OR NOT EXISTS (
      SELECT 1 FROM record_events o WHERE o.aggregate_type = 'task_plan' AND o.aggregate_id = p.id
        AND o.type = 'task_plan.proposed' AND json_extract(o.payload, '$.atOnce') = 1)))`
  })

/** A plan waiting to start, a task's or the one named, that is the person's now: held for them, or changed by them. */
export const theirsIn = (which: { readonly taskId: string } | { readonly planId: string }, instance: Althar) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [plan] = yield* sql<{ planId: string; held: number }>`
      SELECT p.id AS plan_id, p.starts_at IS NULL AS held FROM task_plans p
      WHERE ${'taskId' in which ? sql`p.task_id = ${which.taskId}` : sql`p.id = ${which.planId}`} AND p.state = 'proposed'
        AND (${yield* heldForThem(instance)} OR ${yield* touched(instance)})
      LIMIT 1`
    return plan === undefined ? undefined : { planId: plan.planId, held: plan.held === 1 }
  })
