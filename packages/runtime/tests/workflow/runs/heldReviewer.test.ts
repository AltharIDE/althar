import { identify } from '@althar/testing'

import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import type { FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import type { PlanStep } from '../../../src/store/plans/parameters'
import { Plans } from '../../../src/workflow/plans/plans'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import {
  atReset,
  callTool,
  fakeConnectors,
  HOST,
  hosted,
  items,
  later,
  notices,
  onTestClock,
  runtime,
  until,
  withWork,
} from '../../support/support'

/*
 * A review round held for its reviewer's usage limit has no reviewer at it: changing the reviewer, by any way in, gives the
 * round to the one named at once (docs/architecture/05), as the held card's Hand over does. One review only, whatever comes at
 * the same moment, and no pull request before it. A reviewer at work is rounds.test.ts's: the change waits for the next round.
 */

const HOUR = 60 * 60 * 1000

/** A repository on the fake GitHub, and a runtime on it whose agents are out as given. */
const onGitHub = (each: Readonly<Record<string, FakeAgentOptions>>) => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  const layer = Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', {}, { each, connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )
  return { working, github, layer }
}

const step = (key: 'implement' | 'review', agentId: string, model: string | null = null): PlanStep => ({
  key,
  agentId,
  model,
  skipped: false,
})

const cardOf = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** A task led by Claude Code whose review, planned on Codex, is held for Codex's usage limit, in a project that waits for resets. */
const heldReview = (working: string) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    const projects = yield* Projects
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    yield* (yield* Policies).setUsageLimit(projectId, 'wait', instance.personId)
    const title = 'Retry the checkout [lead:finish] [review:pass]'
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title,
      description: withWork(title, true),
      draft: true,
    })
    const plans = yield* Plans
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId: task.taskId,
      steps: [step('implement', 'claude-code'), step('review', 'codex')],
      reason: null,
      actorId: instance.personId,
      startsIn: Duration.minutes(5),
      end: 'draft',
    })
    yield* plans.start(planId, instance.personId)
    const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
    assert.deepStrictEqual([held?.step, held?.waits?.agentId, held?.reviewerChange], ['review', 'codex', 'now'])
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
    const access: ToolAccess = {
      role: 'coordinator',
      projectId,
      threadId: yield* (yield* Coordinator).thread(projectId),
      sessionId: 'none',
      taskId: null,
    }
    return { projectId, taskId: task.taskId, threadId: task.threadId, slug: row?.slug ?? '', access }
  })

const changeReviewer = (taskId: string, reviewer: PlanStep) =>
  Effect.gen(function* () {
    return yield* (yield* Runs).changeTeam({ taskId, steps: [reviewer], actorId: (yield* Instance).personId })
  })

/** The review's rounds as they went, in order: the state each ended in. */
const rounds = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; holdReason: string | null }>`
      SELECT a.state, a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} AND n.node_key = 'review' ORDER BY a.rowid`
  })

/** What the reviews found, in order: whose each was. */
const reviewers = (threadId: string) =>
  Effect.map(items(threadId), (all) =>
    all.flatMap((item) => {
      const content = item.content as { readonly step?: string; readonly agentId?: string }
      return item.kind === 'step_result' && content.step === 'review' ? [content.agentId] : []
    }),
  )

const readyWithItsPullRequest = (projectId: string) =>
  until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready' && cards[0].change !== null)

/** The ways the reviewer changes, each to OpenCode, and what each says. */
const ways: ReadonlyArray<{
  readonly name: string
  readonly change: (task: Effect.Success<ReturnType<typeof heldReview>>) => Effect.Effect<void, unknown, any>
}> = [
  {
    name: 'the Change the team dialog',
    change: (task) =>
      Effect.gen(function* () {
        const changed = yield* changeReviewer(task.taskId, step('review', 'opencode', 'large'))
        assert.deepInclude(changed.review, { when: 'now', handed: true })
      }),
  },
  {
    name: 'change_lead',
    change: (task) =>
      Effect.gen(function* () {
        const said = yield* callTool(task.access, 'change_lead', { task: task.slug, review: { agent: 'opencode', model: 'large' } })
        assert.include(said, 'The review was held for a usage limit, and starts now on the new model.')
      }),
  },
  {
    name: 'change_part',
    change: (task) =>
      Effect.gen(function* () {
        const said = yield* callTool(task.access, 'change_part', {
          task: task.slug,
          part: 'checked_by',
          review: { agent: 'opencode', model: 'large' },
          why: 'the person asked',
        })
        assert.include(said, 'the review was held for a usage limit, and starts now on the new model')
      }),
  },
  {
    name: 'answer_stuck_step’s hand_on',
    change: (task) =>
      Effect.gen(function* () {
        // Nothing asks the person, so its other answers have nothing to answer: it says which one does, and which tool skips it.
        for (const answer of ['again', 'skip_review'])
          assert.match(
            yield* callTool(task.access, 'answer_stuck_step', { task: task.slug, answer, why: 'the person asked' }),
            /held for a usage limit, not stuck: answer it with hand_on, .* or call the skip_review tool/,
          )
        const said = yield* callTool(task.access, 'answer_stuck_step', {
          task: task.slug,
          answer: 'hand_on',
          agent: 'opencode',
          model: 'large',
          why: 'the person asked',
        })
        assert.match(said, /held for a usage limit, goes to .* now\./)
        // Its line, in the task's thread and the coordinator's, says what it handed on.
        assert.isTrue((yield* notices(task.threadId)).some((line) => line.title?.includes('handed the held step on') === true))
        assert.isTrue((yield* notices(task.access.threadId)).some((line) => line.title?.startsWith('Handed on the held step of') === true))
      }),
  },
]

describe('a review held for a usage limit, its reviewer changed', () => {
  for (const { name, change } of ways)
    it.live(`starts now on the one named, through ${name}, and its pull request goes up reviewed`, () => {
      const { working, github, layer } = onGitHub({ codex: { outOfUsage: { until: Date.now() + HOUR } } })
      return Effect.gen(function* () {
        const task = yield* heldReview(working)
        assert.lengthOf(github.changes, 0)
        yield* change(task)
        yield* readyWithItsPullRequest(task.projectId)
        assert.deepStrictEqual(yield* reviewers(task.threadId), ['opencode'])
        assert.deepStrictEqual(
          (yield* rounds(task.taskId)).map((round) => round.state),
          ['failed', 'succeeded'],
        )
        assert.lengthOf(github.changes, 1)
      }).pipe(Effect.provide(layer))
    })

  it.live('stays held where the change names the agent and model it waits for', () => {
    const { working, github, layer } = onGitHub({ codex: { outOfUsage: { until: Date.now() + HOUR } } })
    return Effect.gen(function* () {
      const task = yield* heldReview(working)
      const sql = yield* SqlClient.SqlClient
      const [held] = yield* sql<{ output: string }>`SELECT output FROM node_attempts WHERE state = 'held'`
      const { heldFor, model } = JSON.parse(held?.output ?? '{}') as { heldFor: string; model: string | null }
      // Planned on the agent's default, which the hold names: the effort alone changed, and then the same model by its name.
      assert.isNotNull(model)
      for (const same of [
        { ...step('review', heldFor), effort: 'high' },
        { ...step('review', heldFor, model), effort: 'low' },
      ]) {
        const changed = yield* changeReviewer(task.taskId, same)
        assert.isDefined(changed.review)
        assert.isUndefined(changed.review?.handed)
        assert.deepStrictEqual(yield* rounds(task.taskId), [{ state: 'held', holdReason: 'usage_limit' }])
      }
      assert.lengthOf(github.changes, 0)
      // Another model of the same agent is another reviewer: handed over.
      assert.isTrue((yield* changeReviewer(task.taskId, step('review', heldFor, 'large'))).review?.handed)
    }).pipe(Effect.provide(layer))
  })

  it.live('goes on without a review through the skip_review tool, as the refusal says', () => {
    const { working, layer } = onGitHub({ codex: { outOfUsage: { until: Date.now() + HOUR } } })
    return Effect.gen(function* () {
      const task = yield* heldReview(working)
      yield* callTool(task.access, 'skip_review', { task: task.slug, why: 'the person asked' })
      yield* readyWithItsPullRequest(task.projectId)
      assert.deepStrictEqual(yield* reviewers(task.threadId), [])
    }).pipe(Effect.provide(layer))
  })

  it.live('is held for the new reviewer’s own limit where that one is out too, and says so', () => {
    const { working, github, layer } = onGitHub({
      codex: { outOfUsage: { until: Date.now() + HOUR } },
      opencode: { outOfUsage: { until: Date.now() + 2 * HOUR } },
    })
    return Effect.gen(function* () {
      const task = yield* heldReview(working)
      yield* changeReviewer(task.taskId, step('review', 'opencode'))
      const [held] = yield* until(cardOf(task.projectId), (cards) => cards[0]?.waits?.agentId === 'opencode')
      assert.strictEqual(held?.step, 'review')
      const told = (yield* items(task.threadId)).flatMap((item) =>
        item.kind === 'notice' ? [(item.content as { title: string }).title] : [],
      )
      assert.match(told.at(-1) ?? '', /Fake opencode ran out of usage during the review\. The review waits until /)
      assert.deepStrictEqual(yield* rounds(task.taskId), [
        { state: 'failed', holdReason: null },
        { state: 'held', holdReason: 'usage_limit' },
      ])
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(layer))
  })

  it.effect('is one review where the reset comes at the same moment', () => {
    const back = later()
    const { working, github, layer } = onGitHub({ codex: { outOfUsage: { until: back } } })
    return Effect.gen(function* () {
      const task = yield* heldReview(working)
      const [changed] = yield* Effect.all([changeReviewer(task.taskId, step('review', 'opencode')), atReset(back)], {
        concurrency: 'unbounded',
      })
      yield* readyWithItsPullRequest(task.projectId)
      // Whichever came first has the round: the one named now, or Codex, back, with the one named from the next round.
      const handed = changed.review?.handed === true
      assert.strictEqual(changed.review?.when, handed ? 'now' : 'next_round')
      assert.deepStrictEqual(yield* reviewers(task.threadId), [handed ? 'opencode' : 'codex'])
      assert.strictEqual((yield* rounds(task.taskId)).filter((round) => round.state === 'succeeded').length, 1)
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(layer), onTestClock)
  })

  it.live('is one review where the person presses Hand over at the same moment', () => {
    const { working, github, layer } = onGitHub({ codex: { outOfUsage: { until: Date.now() + HOUR } } })
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* heldReview(working)
      const envelope = yield* Runtime.envelope('task.hand_over_held', {})
      const [changed, pressed] = yield* Effect.all(
        [
          changeReviewer(task.taskId, step('review', 'opencode')),
          Effect.result(
            runs.handOverHeld({ envelope, taskId: task.taskId, answer: { kind: 'retry', agentId: 'claude-code', model: 'large' } }),
          ),
        ],
        { concurrency: 'unbounded' },
      )
      yield* readyWithItsPullRequest(task.projectId)
      const handed = changed.review?.handed === true
      assert.strictEqual(pressed._tag, handed ? 'Failure' : 'Success')
      assert.deepStrictEqual(yield* reviewers(task.threadId), [handed ? 'opencode' : 'claude-code'])
      assert.deepStrictEqual(
        (yield* rounds(task.taskId)).map((round) => round.state),
        ['failed', 'succeeded'],
      )
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(layer))
  })
})
