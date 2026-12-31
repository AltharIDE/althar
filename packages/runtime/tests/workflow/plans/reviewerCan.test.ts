import type { PlanStep } from '@althar/contracts'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Limits } from '../../../src/agents/accounts/limits'
import { Models } from '../../../src/agents/models/models'
import { savePreset } from '../../../src/agents/models/presets'
import { usableModels } from '../../../src/agents/models/usableModels'
import * as Runtime from '../../../src/runtime'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { reviewStepOf, stepOf } from '../../../src/workflow/plans/stepPick'
import { Runs } from '../../../src/workflow/runs/runs'
import { Projects } from '../../../src/workspace/projects/projects'
import { fakeAgents, repository, runtime, until } from '../../support/support'

/*
 * An agent the person added in Settings leads a change as any, and never reviews one: refused where it is named as the
 * reviewer, passed over where Althar picks one, and handed on where a plan kept from before still names it.
 */

/** Codex as one added in Settings, which no reviewer runs on. */
const withAdded = (fakes: ReturnType<typeof fakeAgents>) =>
  Layer.effect(
    Agents,
    Effect.map(Agents, ({ list }) =>
      Agents.from(
        // First of them, so its way to a model several offer is the first.
        list
          .toSorted((a, b) => Number(b.definition.id === 'codex') - Number(a.definition.id === 'codex'))
          .map((entry) =>
            entry.definition.id === 'codex' ? { ...entry, definition: { ...entry.definition, name: 'Example', noReader: true } } : entry,
          ),
      ),
    ),
  ).pipe(Layer.provide(fakes))
const agents = withAdded(fakeAgents())

const REFUSED = 'Example can’t review: agents added in Settings can’t yet.'
const step = (key: 'implement' | 'review', agentId: string, model: string): PlanStep => ({ key, agentId, model, skipped: false })
const added = { lead: step('implement', 'codex', 'large'), review: step('review', 'codex', 'small') }
const claude = step('review', 'claude-code', 'large')

const refusalOf = <A, E, R>(effect: Effect.Effect<A, E, R>) =>
  Effect.map(Effect.flip(effect), (error) => (error instanceof Error ? error.message : String(error)))

const drafted = (description = '') =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const { taskId } = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Add a retry',
      description,
      draft: true,
    })
    const plans = yield* Plans
    const { personId: actorId } = yield* Instance
    const propose = (steps: ReadonlyArray<PlanStep>, more: { readonly reviewAfterMerge?: boolean; readonly chosenBefore?: boolean } = {}) =>
      plans.propose({ projectId: projectId as ProjectId, taskId, steps, reason: null, actorId, held: true, end: 'none', ...more })
    const sql = yield* SqlClient.SqlClient
    const saved = Effect.map(
      sql<{ parameters: string }>`SELECT parameters FROM task_plans WHERE task_id = ${taskId} AND state IN ('proposed', 'accepted')`,
      ([row]) => (JSON.parse(row?.parameters ?? '{"steps":[]}') as { steps: ReadonlyArray<PlanStep> }).steps,
    )
    return { projectId, taskId, actorId, propose, saved, sql }
  })

describe('an agent added in Settings on an ordinary change', () => {
  it.live('leads it, and is refused as its reviewer wherever one is named', () =>
    Effect.gen(function* () {
      const { projectId, taskId, actorId, propose, saved, sql } = yield* drafted()
      const plans = yield* Plans
      const runs = yield* Runs
      assert.include(yield* refusalOf(propose([added.lead, added.review])), REFUSED)
      assert.include(yield* refusalOf(propose([added.lead, added.review], { reviewAfterMerge: true })), REFUSED)
      assert.lengthOf(yield* saved, 0)
      const planId = yield* propose([added.lead, claude])
      // On its plan's card, before it starts.
      assert.include(yield* refusalOf(plans.change(planId, [added.lead, added.review], actorId)), REFUSED)
      // With no reviewer, there is none to refuse.
      yield* plans.change(planId, [added.lead, { ...added.review, skipped: true }], actorId)
      yield* plans.change(planId, [added.lead, claude], actorId)
      // As its Checked by changes once it began, before Ship and after the merge.
      yield* sql`UPDATE task_plans SET state = 'accepted', decided_at = proposed_at WHERE id = ${planId}`
      const before = yield* saved
      assert.include(yield* refusalOf(runs.changeTeam({ taskId, steps: [added.review], actorId })), REFUSED)
      assert.include(yield* refusalOf(runs.reshape({ taskId, afterMerge: added.review, actorId })), REFUSED)
      assert.deepStrictEqual(yield* saved, before)
      // By a tool that names it.
      assert.include(yield* refusalOf(reviewStepOf(projectId, { agent: 'codex' })), REFUSED)
      assert.strictEqual((yield* stepOf(projectId, { agent: 'codex' })).agentId, 'codex')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agents }))),
  )

  it.live('is passed over where a reviewer is picked, and handed on where a plan from before names it', () =>
    Effect.gen(function* () {
      const { projectId, propose, saved } = yield* drafted()
      const limits = yield* Limits
      const other = { agentId: 'claude-code', model: 'small' }
      const free = yield* limits.free({ besides: [], projectId, other, reviewing: true })
      assert.isTrue(free !== undefined && free.agentId !== 'codex')
      const listed = yield* limits.choices({ accountId: null, projectId, reviewing: true })
      assert.isFalse(listed.some(({ agentId }) => agentId === 'codex'))
      // A plan brought back stands as it was, and its review starts elsewhere; the same agent still leads where it is.
      yield* propose([added.lead, added.review], { chosenBefore: true })
      assert.strictEqual((yield* saved)[1]?.agentId, 'codex')
      const way = yield* limits.route({ agentId: 'codex', model: 'small', projectId, reviewing: other })
      assert.isTrue(way.kind === 'elsewhere' && way.off === 'cannot_review' && way.to.agentId !== 'codex')
      assert.strictEqual((yield* limits.route({ agentId: 'codex', model: 'small', projectId })).kind, 'here')
    }).pipe(Effect.provide(runtime(':memory:', {}, { agents }))),
  )

  it.live('is passed over for the lead of a saved review preset whose agent is off, though its way to that model comes first', () => {
    const models = [{ id: 'kestrel-one', name: 'Kestrel One' }]
    const shared = withAdded(fakeAgents({}, [], { codex: { models }, opencode: { models } }))
    return Effect.gen(function* () {
      const { actorId, propose, saved, sql } = yield* drafted()
      const plans = yield* Plans
      const catalog = yield* Models
      for (const agentId of ['codex', 'opencode']) yield* catalog.refresh(agentId)
      yield* catalog.setAgentOff({ agentId: 'claude-code', off: true })
      const routesOf = Effect.map(usableModels(), (all) => all.find(({ name }) => name === 'Kestrel One')?.routes.map((way) => way.agentId))
      yield* until(
        Effect.map(routesOf, (ways) => ways ?? []),
        (ways) => ways.length === 2,
      )
      assert.deepStrictEqual(yield* routesOf, ['codex', 'opencode'])
      const planId = yield* propose([step('implement', 'claude-code', 'small')])
      yield* sql`UPDATE task_plans SET parameters = json_set(parameters, '$.reads', json('true')) WHERE id = ${planId}`
      const { name } = yield* savePreset({
        name: 'Review with Kestrel',
        parts: {
          folder: 'copy',
          checked: 'none',
          end: 'none',
          shelf: 'board',
          lead: 'claude-code/kestrel-one',
          reviewer: null,
          brief: '',
          reviews: true,
        },
        projectId: null,
        fromTaskId: null,
        actorId,
      })
      assert.strictEqual(yield* plans.applyPreset(planId, name, actorId), name)
      const [lead] = yield* saved
      assert.deepInclude(lead, { key: 'implement', agentId: 'opencode', model: 'kestrel-one' })
    }).pipe(Effect.provide(runtime(':memory:', {}, { agents: shared })))
  })

  it.live('has its review run on another where a plan from before names it, the thread saying so', () =>
    Effect.gen(function* () {
      const { taskId, actorId, propose, sql } = yield* drafted('Add a retry. [lead:finish] [lead:edit] [review:pass]')
      const planId = yield* propose([step('implement', 'claude-code', 'small'), added.review], { chosenBefore: true })
      yield* (yield* Plans).start(planId, actorId)
      const [review] = yield* until(
        sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} AND n.node_key = 'review'`,
        (rows) => rows[0]?.state === 'succeeded' || rows[0]?.state === 'failed' || rows[0]?.state === 'waiting',
      )
      assert.strictEqual(review?.state, 'succeeded')
      const sessions = yield* sql<{ agentId: string }>`SELECT agent_id FROM provider_sessions`
      assert.isAbove(sessions.length, 1)
      assert.isFalse(sessions.some(({ agentId }) => agentId === 'codex'))
      const said = yield* sql<{ content: string }>`SELECT content FROM thread_items WHERE kind = 'notice'`
      assert.isTrue(said.some(({ content }) => content.includes('Example can’t review')))
    }).pipe(Effect.provide(runtime(':memory:', {}, { agents }))),
  )
})
