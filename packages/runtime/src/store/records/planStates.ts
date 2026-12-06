import { type ActorId, type CommandId, type PlanState, planLifecycle, type ProjectId } from '@althar/domain'
import { Effect } from 'effect'

import { fact, make, type Move, move } from './records'

/*
 * A plan's state is written here and nowhere else (docs/plans/refactor.md, 2.3): it is made proposed, and each move
 * goes through `move`, checked against its lifecycle in `@althar/domain` (docs/architecture/05, "Task and run
 * lifecycle"), with the fact that says it. One the lifecycle forbids fails under the tests, and in a release is said in
 * the log, with whose move it was, and made all the same.
 */

/** What the record says of a plan's move: its kind, and who made it. */
export interface PlanFact {
  readonly projectId: ProjectId
  readonly type: string
  readonly actorId: ActorId
  readonly commandId?: CommandId
}

/** A plan, proposed, as every plan starts, with what else `plan` holds and its fact (`task_plan.proposed`). */
export const proposePlan = (
  plan: Readonly<Record<string, unknown>> & { readonly id: string; readonly state?: never },
  said: PlanFact & { readonly payload: unknown },
) =>
  Effect.gen(function* () {
    yield* make(planLifecycle, 'task_plans', { state: 'proposed', columns: plan, by: 'Plans.propose' })
    yield* fact({ ...said, aggregateType: 'task_plan', aggregateId: plan.id, revision: 1 })
  })

/**
 * Moves a plan to `to`, with what else `set` changes, only from where `from` says it stands, as its caller read it in
 * the transaction it moves in, and records `said` with its new revision. Its new revision, or none where it stands
 * elsewhere or isn't there, which records nothing. `by` names the move for the log: the module and function that make
 * it.
 */
export const movePlanFrom = (
  planId: string,
  plan: Move<PlanState> & { readonly from: PlanState | ReadonlyArray<PlanState> },
  said: PlanFact,
) =>
  Effect.gen(function* () {
    const revision = yield* move(planLifecycle, 'task_plans', planId, plan)
    if (revision !== undefined) yield* fact({ ...said, aggregateType: 'task_plan', aggregateId: planId, revision })
    return revision
  })
