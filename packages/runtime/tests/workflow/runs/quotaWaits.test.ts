import { Ids, newId, type ProjectId } from '@althar/domain'
import type { FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Layer, Option } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Limits } from '../../../src/agents/accounts/limits'
import { keepRanOut } from '../../../src/agents/accounts/quotaBlocks'
import { Models } from '../../../src/agents/models/models'
import { Policies } from '../../../src/policy/policies'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Instance } from '../../../src/store/instance/instance'
import type { PlanStep } from '../../../src/store/plans/parameters'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { atReset, later, onTestClock, repository, runtime, until, withWork } from '../../support/support'

/*
 * Work whose quota is known to be out (docs/architecture/05): it isn't started to find that out again, it goes to another
 * model where the project moves on, or waits, giving up its place, and goes on by itself: at the reset, or, where none is
 * known, at tries that grow apart, one at a time however many wait.
 */

const HOUR = Duration.hours(1)

type Each = Readonly<Record<string, FakeAgentOptions>>

const withAgents = (each: Each, signedOut: ReadonlyArray<string> = []) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { each, signedOut })))

const step = (key: 'implement' | 'review', agentId: string): PlanStep => ({ key, agentId, model: null, skipped: false })

const planned = (steps: ReadonlyArray<PlanStep>, title = 'Retry the checkout [lead:finish] [review:pass]') =>
  Effect.gen(function* () {
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    const projects = yield* Projects
    const plans = yield* Plans
    const { personId } = yield* Instance
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const { taskId, threadId } = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title,
      description: withWork(
        title,
        steps.some((one) => one.key === 'review'),
      ),
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId,
      steps,
      reason: null,
      actorId: personId,
      startsIn: Duration.minutes(5),
      end: null,
    })
    return { projectId, taskId, threadId, start: plans.start(planId, personId) }
  })

const accountOf = (agentId: string) =>
  Effect.map(
    Effect.flatMap(Accounts, (all) => all.of(agentId)),
    ([first]) => first!,
  )

/** The agent's account ran out in some other project, as a turn there found. */
const ranOut = (agentId: string, resetsAt: number | null) =>
  Effect.gen(function* () {
    const account = yield* accountOf(agentId)
    yield* keepRanOut({
      agentId,
      agentName: agentId,
      accountId: account.id,
      quota: {
        provider: null,
        pool: null,
        workerId: null,
        resetsAt: resetsAt === null ? null : new Date(resetsAt).toISOString(),
        refused: true,
      },
    })
  })

const cardOf = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))[0]
  })

const calls = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const open = yield* sql<{ id: string; payload: string }>`
    SELECT id, payload FROM attention_requests WHERE kind = 'stuck' AND state = 'open' ORDER BY created_at, rowid`
  return open.map((one) => ({
    id: one.id,
    ...(JSON.parse(one.payload) as { why: string; limit?: { resetsAt: string | null; triesAt?: string } }),
  }))
})

/** The agents started, in order. */
const started = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return (yield* sql<{ agentId: string }>`SELECT agent_id FROM provider_sessions ORDER BY started_at, rowid`).map((one) => one.agentId)
})

/** The turns that reached a limit. */
const refused = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return (yield* sql`SELECT id FROM turn_deliveries WHERE error_class = 'usage_limit'`).length
})

describe('work whose quota is known to be out', () => {
  it.effect('goes to another model at once, never started on the one another project found out', () =>
    Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* ranOut('opencode', null)
      yield* task.start
      yield* until(cardOf(task.projectId), (card) => card?.phase === 'ready')
      assert.notInclude(yield* started, 'opencode')
    }).pipe(Effect.provide(withAgents({})), onTestClock),
  )

  it.effect('waits for its reset without starting, where nothing else is free, and goes on then', () => {
    const back = later()
    return Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* ranOut('opencode', back)
      yield* task.start
      const card = yield* until(cardOf(task.projectId), (one) => one?.waits != null)
      assert.deepInclude(card?.waits, { agentId: 'opencode', until: new Date(back).toISOString(), why: 'nothing_free' })
      assert.isEmpty(yield* started)
      yield* atReset(back)
      yield* until(cardOf(task.projectId), (one) => one?.phase === 'ready')
      assert.deepStrictEqual(yield* started, ['opencode'])
    }).pipe(Effect.provide(withAgents({}, ['claude-code', 'codex'])), onTestClock)
  })

  it.effect('waits where the project waits for resets, though another model is free', () => {
    const back = later()
    return Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* (yield* Policies).setUsageLimit(task.projectId, 'wait', (yield* Instance).personId)
      yield* ranOut('opencode', back)
      yield* task.start
      const card = yield* until(cardOf(task.projectId), (one) => one?.waits != null)
      assert.strictEqual(card?.waits?.why, 'waits')
      assert.isEmpty(yield* started)
    }).pipe(Effect.provide(withAgents({})), onTestClock)
  })

  it.effect('leaves a reviewer that ran out while the lead worked, for another', () => {
    let lead: (() => void) | undefined
    const working = new Promise<void>((done) => (lead = done))
    return Effect.gen(function* () {
      const task = yield* planned([step('implement', 'claude-code'), step('review', 'opencode')])
      yield* Effect.forkChild(task.start)
      yield* until(started, (all) => all.length === 1)
      yield* ranOut('opencode', null)
      lead?.()
      yield* until(cardOf(task.projectId), (card) => card?.phase === 'ready')
      assert.deepStrictEqual(yield* started, ['claude-code', 'codex'])
    }).pipe(Effect.provide(withAgents({ 'claude-code': { beforeNewSession: () => working } })), onTestClock)
  })
})

/** The agent's plan has nothing left by its reading, though no turn was refused; when it resets isn't said. */
const usedUp = (agentId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const account = yield* accountOf(agentId)
    const observedAt = new Date(yield* Clock.currentTimeMillis).toISOString()
    const windows = JSON.stringify([{ kind: 'weekly', usedPercent: 100 }])
    yield* sql`INSERT INTO plan_usage_readings ${sql.insert({ accountId: account.id, agentId, source: 'agent', plan: 'Plan', windows, observedAt })}`
  })

describe('work whose plan has nothing left by its reading', () => {
  it.effect('isn’t started to be refused, where nothing else is free, and says when it is tried', () =>
    Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* usedUp('opencode')
      yield* task.start
      const [call] = yield* until(calls, (all) => all.length === 1)
      assert.strictEqual(call?.why, 'usage_limit')
      assert.isNull(call?.limit?.resetsAt)
      assert.isString(call?.limit?.triesAt)
      assert.isEmpty(yield* started)
    }).pipe(Effect.provide(withAgents({}, ['claude-code', 'codex'])), onTestClock),
  )

  it.effect('goes to another model where one is free', () =>
    Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* usedUp('opencode')
      yield* task.start
      yield* until(cardOf(task.projectId), (card) => card?.phase === 'ready')
      assert.notInclude(yield* started, 'opencode')
    }).pipe(Effect.provide(withAgents({})), onTestClock),
  )
})

describe('work that waits for a quota with no known reset', () => {
  it.effect('stays the person’s to say where their project asks and another could take it, however long they are', () =>
    Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* (yield* Policies).setUsageLimit(task.projectId, 'ask', (yield* Instance).personId)
      yield* ranOut('opencode', null)
      yield* task.start
      const [call] = yield* until(calls, (all) => all.length === 1)
      assert.isNull(call?.limit?.resetsAt)
      assert.isUndefined(call?.limit?.triesAt)
      yield* TestClock.adjust(Duration.hours(3))
      assert.deepStrictEqual(
        (yield* calls).map((one) => one.id),
        [call?.id],
      )
      assert.isEmpty(yield* started)
    }).pipe(Effect.provide(withAgents({})), onTestClock),
  )

  it.effect('asks, saying when it is tried again, and tries by itself at pauses that grow until it works', () => {
    const usage: { until?: number } = {}
    return Effect.gen(function* () {
      const task = yield* planned([step('implement', 'opencode')])
      yield* task.start
      const [first] = yield* until(calls, (all) => all.length === 1)
      assert.strictEqual(first?.why, 'usage_limit')
      assert.isNull(first?.limit?.resetsAt)
      const tries = Date.parse(first?.limit?.triesAt ?? '')
      assert.strictEqual(yield* refused, 1)
      yield* TestClock.setTime(tries)
      const [second] = yield* until(calls, (all) => all.length === 1 && all[0]?.id !== first?.id)
      assert.strictEqual(yield* refused, 2)
      assert.closeTo(Date.parse(second?.limit?.triesAt ?? '') - tries, 2 * Duration.toMillis(HOUR), 60_000)
      usage.until = 0
      yield* TestClock.setTime(Date.parse(second?.limit?.triesAt ?? ''))
      yield* until(cardOf(task.projectId), (card) => card?.phase === 'ready')
      assert.strictEqual(yield* refused, 2)
      assert.isTrue(Option.isNone(yield* (yield* Limits).exhausted('opencode')))
    }).pipe(Effect.provide(withAgents({ opencode: { outOfUsage: usage } }, ['claude-code', 'codex'])), onTestClock)
  })

  it.effect('tries it once, however many wait, in every project, and lets them all go once it works', () => {
    const usage: { until?: number } = {}
    return Effect.gen(function* () {
      const tasks = [yield* planned([step('implement', 'opencode')]), yield* planned([step('implement', 'opencode')])]
      for (const task of tasks) yield* task.start
      const asked = yield* until(calls, (all) => all.length === 2)
      const before = yield* refused
      yield* TestClock.setTime(Math.max(...asked.map((one) => Date.parse(one.limit?.triesAt ?? ''))))
      yield* until(refused, (count) => count > before)
      yield* until(calls, (all) => all.length === 2)
      yield* TestClock.adjust(Duration.minutes(30))
      assert.strictEqual(yield* refused, before + 1)
      usage.until = 0
      yield* TestClock.adjust(Duration.hours(2))
      for (const task of tasks) yield* until(cardOf(task.projectId), (card) => card?.phase === 'ready')
      assert.strictEqual(yield* refused, before + 1)
    }).pipe(Effect.provide(withAgents({ opencode: { outOfUsage: usage } }, ['claude-code', 'codex'])), onTestClock)
  })
})

describe('a quota that ran out on a worker', () => {
  const workerId = `wrk_${'3'.repeat(32)}`

  it.effect('counts there alone, whatever this computer’s sign-in has left', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* planned([step('implement', 'opencode')])
      const limits = yield* Limits
      const sql = yield* SqlClient.SqlClient
      const account = yield* accountOf('opencode')
      const out = { provider: null, pool: null, workerId, resetsAt: null, refused: true }
      yield* keepRanOut({ agentId: 'opencode', agentName: 'OpenCode', accountId: account.id, quota: out })
      assert.isTrue(Option.isNone(yield* limits.exhausted('opencode', projectId)))
      assert.isTrue(Option.isSome(yield* limits.exhausted('opencode', projectId, { workerId })))
      const besides = ['claude-code', 'codex']
      assert.strictEqual((yield* limits.free({ besides, projectId }))?.agentId, 'opencode')
      assert.isUndefined(yield* limits.free({ besides, projectId, workerId }))
      const turn = (on: string | null) =>
        Effect.gen(function* () {
          yield* TestClock.adjust(Duration.minutes(1))
          const at = new Date(yield* Clock.currentTimeMillis).toISOString()
          const sessionId = yield* newId(Ids.providerSession)
          yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId, threadId, agentId: 'opencode', accountId: account.id, state: 'completed', startedAt: at, workerId: on })}`
          yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: yield* newId(Ids.turnDelivery), projectId, threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'completed', origin: 'person', requestedAt: at, deliveredAt: at, endedAt: at })}`
        })
      yield* turn(null)
      assert.isTrue(Option.isSome(yield* limits.exhausted('opencode', projectId, { workerId })))
      yield* turn(workerId)
      assert.isTrue(Option.isNone(yield* limits.exhausted('opencode', projectId, { workerId })))
    }).pipe(Effect.provide(withAgents({})), onTestClock),
  )
})
