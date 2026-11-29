import { assert, describe, it } from '@effect/vitest'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { FastLane } from '../src/fastLane'
import { Instance } from '../src/Instance'
import { Plans } from '../src/Plans'
import { Projects } from '../src/Projects'
import { Queries } from '../src/Queries'
import * as Runtime from '../src/Runtime'
import { smallChangeSteps } from '../src/smallChange'
import { addItem } from '../src/threads'
import { repository, runtime } from './support'

/*
 * The fast lane's Make it a full task, as far as the review it starts, and Keep on a line Auto's move left, where
 * fastLane.test.ts doesn't go: the review of an open change is asked for before it merges, on the person's word, and
 * of a merged one after it, on Althar's; where the reviews refuse it (here: no host Althar is connected to), the fast
 * lane says why in their words. A line that names no task or no model to keep is refused, and a keep with no lead
 * running is the lead from its next turn.
 */

const layer = FastLane.layer.pipe(Layer.provideMerge(Queries.layer.pipe(Layer.provideMerge(runtime()))))
const reasonOf = (error: unknown) =>
  typeof error === 'object' && error !== null && 'message' in error ? String((error as { message: unknown }).message) : ''

/** A small change's task, its plan naming a reviewer (at the effort given, if any), and its pull request in the state given. */
const smallChange = (state: 'open' | 'merged', effort?: 'high') =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'The Run menu says Strat',
      draft: true,
    })
    yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: created.taskId,
      steps: smallChangeSteps({
        lead: { agentId: 'claude-code', model: null },
        review: { agentId: 'codex', model: 'gpt-6-sol', ...(effort === undefined ? {} : { effort }) },
      }),
      reason: null,
      actorId: instance.personId,
      reviewAfterMerge: true,
      smallChange: true,
      startsIn: Duration.hours(1),
    })
    const when = '2026-11-06T14:03:00.000Z'
    yield* sql`
      INSERT INTO external_links ${sql.insert({
        id: yield* newId(Ids.externalLink),
        projectId: project.projectId,
        taskId: created.taskId,
        product: 'github',
        kind: 'change',
        externalId: '641',
        ref: 'PR #641',
        key: '641',
        url: 'https://github.test/meridian/api/pull/641',
        snapshot: JSON.stringify({ state }),
        listening: 0,
        createdAt: when,
        updatedAt: when,
      })}`
    return { ...created, projectId: project.projectId as ProjectId }
  })

describe('making a small change a full task', () => {
  it.effect('asks for the review of an open change before it merges, and says the reviews’ refusal in their words', () =>
    Effect.gen(function* () {
      const fastLane = yield* FastLane
      const sql = yield* SqlClient.SqlClient
      const open = yield* smallChange('open', 'high')
      const refused = yield* Effect.flip(fastLane.makeFullTask(open.taskId))
      assert.strictEqual((refused as { _tag?: string })._tag, 'FastLaneRefused')
      assert.include(reasonOf(refused), 'connected')
      // Nothing started: no review task, and nothing owed after a merge.
      const [reviews] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM external_links WHERE kind = 'review'`
      assert.strictEqual(reviews?.n, 0)
    }).pipe(Effect.provide(layer)),
  )

  it.effect('asks for the review of a merged one after its merge, on Althar’s word, and is refused alike', () =>
    Effect.gen(function* () {
      const fastLane = yield* FastLane
      const merged = yield* smallChange('merged')
      const refused = yield* Effect.flip(fastLane.makeFullTask(merged.taskId))
      assert.strictEqual((refused as { _tag?: string })._tag, 'FastLaneRefused')
      assert.include(reasonOf(refused), 'connected')
    }).pipe(Effect.provide(layer)),
  )
})

describe('keeping the model on a line Auto’s move left', () => {
  it.effect('refuses a line of no task or whose model it moved from isn’t said', () =>
    Effect.gen(function* () {
      const fastLane = yield* FastLane
      const { threadId, projectId } = yield* smallChange('open')
      const why = { percent: 92, plan: 'Claude', window: 'the week', resetsAt: null }
      const noTask = yield* addItem({ projectId, threadId }, 'model_move', {
        from: { agentId: 'claude-code', model: 'large' },
        to: {},
        why,
        kept: false,
      })
      assert.include(reasonOf(yield* Effect.flip(fastLane.keepTheModel(noTask))), 'names no model to keep')
      const oddFrom = yield* addItem({ projectId, threadId }, 'model_move', { taskId: 'task_x', from: 'large', to: {}, why, kept: false })
      assert.include(reasonOf(yield* Effect.flip(fastLane.keepTheModel(oddFrom))), 'names no model to keep')
    }).pipe(Effect.provide(layer)),
  )

  it.effect('with no lead running, keeps it as the lead from the task’s next turn', () =>
    Effect.gen(function* () {
      const fastLane = yield* FastLane
      const sql = yield* SqlClient.SqlClient
      const { taskId, threadId, projectId } = yield* smallChange('open')
      const itemId = yield* addItem({ projectId, threadId }, 'model_move', {
        taskId,
        from: { agentId: 'claude-code', model: 'large' },
        to: { agentId: 'claude-code', model: 'small' },
        why: { percent: 92, plan: 'Claude', window: 'the week', resetsAt: null },
        kept: false,
      })
      yield* fastLane.keepTheModel(itemId)
      const [kept] = yield* sql<{ agentId: string; model: string }>`
        SELECT agent_id AS agentId, model FROM task_model_keeps WHERE task_id = ${taskId}`
      assert.deepStrictEqual(kept, { agentId: 'claude-code', model: 'large' })
      const [line] = yield* sql<{ kept: number }>`SELECT json_extract(content, '$.kept') AS kept FROM thread_items WHERE id = ${itemId}`
      assert.strictEqual(line?.kept, 1)
    }).pipe(Effect.provide(layer)),
  )
})
