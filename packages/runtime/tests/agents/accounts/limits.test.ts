import { isoAfter } from '@althar/testing'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import type { FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Context, Duration, Effect, Layer, Option, Stream } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Agents } from '../../../src/store/instance/config'
import { Background } from '../../../src/kit/background/background'
import { turnAgentOff } from '../../../src/sessions/turningOff'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { NotFound } from '../../../src/kit/errors/errors'
import { type Failure, failureOf, Failures } from '../../../src/store/instance/failures'
import { Instance } from '../../../src/store/instance/instance'
import { Live } from '../../../src/store/instance/live'
import { Limits, outWords, whenWords } from '../../../src/agents/accounts/limits'
import { Models } from '../../../src/agents/models/models'
import { Policies, usageLimitOf } from '../../../src/policy/policies'
import { Plans } from '../../../src/workflow/plans/plans'
import { PlanUsage } from '../../../src/agents/accounts/planUsage'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import type { PlanStep } from '../../../src/store/plans/parameters'
import type { StuckAnswer } from '../../../src/workflow/runs/runRecords'
import * as Runtime from '../../../src/runtime'
import { RULES } from '../../../src/policy/rules/ruleContext'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import {
  atReset,
  callTool,
  fakeAgents,
  items,
  later,
  onTestClock,
  repository,
  runtime,
  until,
  weeksAway,
  withWork,
} from '../../support/support'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { sleepyComputer } from '../../support/sleepyClock'

/*
 * An agent out of usage (docs/architecture/05): its work moves on to the
 * next free agent, or waits for the reset, as the project says; a step that
 * can't do either needs the person. The fake agents here are out as each
 * test says: until a time, which their error gives as the reset, or for good.
 */

const HOUR = 60 * 60 * 1000

it.live('returns unknown usage when a saved account no longer exists', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const account = yield* accounts.add({ agentId: 'codex', name: 'temporary', folder: mkdtempSync(join(tmpdir(), 'althar-usage-')) })
    yield* accounts.remove(account.id)
    assert.isTrue(Option.isNone(yield* limits.room(account.id)))
    assert.isTrue(Option.isNone(yield* limits.outAccount(account.id)))
  }).pipe(Effect.provide(runtime())),
)

describe('automatic model selection', () => {
  it.live('does not reuse a failed session’s model while the available models are unknown', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const models = yield* Models
      const catalog = yield* models.catalog
      const limits = Context.get(
        yield* Layer.build(Layer.fresh(Limits.layer)).pipe(
          Effect.provideService(
            Models,
            Models.of({ ...models, catalog: Effect.succeed(catalog.map((agent) => ({ ...agent, models: [], probing: true }))) }),
          ),
        ),
        Limits,
      )
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* coordinator.thread(project.projectId)
      // This id can come from an earlier automatic pick, without the person ever selecting it.
      yield* sessions.start({ threadId, agentId: 'claude-code', model: 'claude-fable-5-1' }).pipe(Effect.ignore)
      const failed = yield* sql`
        UPDATE provider_sessions SET model = 'claude-fable-5-1'
        WHERE thread_id = ${threadId} AND state = 'failed' RETURNING id`
      assert.lengthOf(failed, 1)
      const choice = yield* limits.free({ projectId: project.projectId, besides: ['codex', 'opencode'] })
      assert.deepInclude(choice, { agentId: 'claude-code', model: null })
      assert.strictEqual(yield* limits.modelFor({ projectId: project.projectId, agentId: 'claude-code' }), null)
      const offered = yield* limits.choices({ projectId: project.projectId, accountId: null })
      assert.isTrue(offered.filter((one) => one.agentId === 'claude-code').every((one) => one.model === null))
      // Rotating accounts within the agent still preserves an explicitly planned model.
      assert.strictEqual(
        yield* limits.modelFor({
          projectId: project.projectId,
          agentId: 'claude-code',
          planned: { agentId: 'claude-code', model: 'large' },
        }),
        'large',
      )
    }).pipe(Effect.scoped, Effect.provide(runtime())),
  )
})

/** A runtime whose agents are out as given, with the project's queries. */
const withAgents = (each: Readonly<Record<string, FakeAgentOptions>>, signedOut: ReadonlyArray<string> = []) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { each, signedOut })))

/** A project with a task planned on these steps, and what starts it: only that, not the plan's countdown, however slow the machine. */
const planned = (steps: ReadonlyArray<PlanStep>, title = 'Retry the checkout [lead:finish]') =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title,
      description: withWork(
        title,
        steps.some((step) => step.key === 'review'),
      ),
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps,
      reason: null,
      actorId: instance.personId,
      startsIn: Duration.minutes(5),
      end: null,
    })
    return { projectId: project.projectId, task, start: plans.start(planId, instance.personId) }
  })

const cardOf = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

/** What the thread said about it, notices and steps. */
const said = (threadId: string) =>
  Effect.map(items(threadId), (all) =>
    all.flatMap((item) =>
      item.kind === 'notice'
        ? [(item.content as { title: string }).title]
        : item.kind === 'step_result'
          ? [`${(item.content as { step: string }).step}: ${(item.content as { summary: string }).summary}`]
          : [],
    ),
  )

/** The agents' replies in a thread, and who said each. */
const replies = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ agentId: string | null; content: string }>`
      SELECT s.agent_id, i.content FROM thread_items i LEFT JOIN provider_sessions s ON s.id = i.provider_session_id
      WHERE i.thread_id = ${threadId} AND i.kind = 'agent_message' ORDER BY i.sequence`
    return rows.map((row) => ({ agentId: row.agentId, text: (JSON.parse(row.content) as { text: string }).text }))
  })

/** Sets what the project does at a usage limit, as the person would. */
const rule = (policy: 'wait' | 'ask') => (projectId: string) =>
  Effect.gen(function* () {
    const policies = yield* Policies
    const instance = yield* Instance
    yield* policies.setUsageLimit(projectId, policy, instance.personId)
  })
const waits = rule('wait')
const asks = rule('ask')

/** The call that waits on the person, once there is one: its id, and its payload read. */
const openCall = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [call] = yield* until(
    sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE kind = 'stuck' AND state = 'open'`,
    (rows) => rows.length === 1,
  )
  return { id: call?.id ?? '', payload: JSON.parse(call?.payload ?? '{}') as Record<string, unknown> }
})

/** The person's answer to a call. */
const answer = (attentionId: string, said: StuckAnswer) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    yield* runs.answerStuck({ envelope: yield* Runtime.envelope('attention.answer_stuck', {}), attentionId, answer: said })
  })

/** An agent's first account: its usual one. */
const usual = (agentId: string) =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const [first] = yield* accounts.of(agentId)
    return first?.id ?? ''
  })

/** A reset as the agent's error gives it: to the second. */
const reset = (at: number) => new Date(Math.ceil(at / 1000) * 1000).toISOString()

const lead = (agentId: string, model: string | null = null): PlanStep => ({ key: 'implement', agentId, model, skipped: false })

describe('an agent out of usage', () => {
  it.live('hands a lead’s step to the next free agent, on the model it last ran in the project, and says so', () => {
    const back = weeksAway()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      // Codex ran Large in this project before.
      const before = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Earlier' })
      yield* sessions.start({ threadId: before.threadId, agentId: 'codex', model: 'large' })
      yield* sessions.stop(before.threadId)
      // No other agent offers the lead's own model, which would come first.
      const models = yield* Models
      yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      for (const agentId of ['codex', 'opencode']) yield* models.setModelBlocked({ agentId, model: 'small', blocked: true })
      yield* start
      const [ready] = yield* until(cardOf(projectId), (cards) => cards.some((card) => card.phase === 'ready'))
      assert.strictEqual(ready?.lead, 'codex')
      assert.deepStrictEqual(yield* said(task.threadId), [
        `Small on Fake claude-code ran out of usage while working on the task, until ${whenWords(new Date(Math.ceil(back / 1000) * 1000).toISOString(), Date.now())}. No other agent has room on that model, so Large on Fake codex, a different model, takes the work over until then.`,
        'implement: Did the task.',
        'The task ends on its branch.',
      ])
      const sessionsOn = yield* sql<{ agentId: string; model: string | null }>`
        SELECT agent_id, model FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at`
      assert.deepStrictEqual(
        sessionsOn.map((session) => [session.agentId, session.model]),
        [
          ['claude-code', 'small'],
          ['codex', 'large'],
        ],
      )
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })))
  })

  it.effect('holds a step until the reset where the project waits, and runs it again then, on the same agent', () => {
    const back = later()
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* waits(projectId)
      yield* start
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.deepStrictEqual([held?.phase, held?.step, held?.waits?.agentId], ['running', 'implement', 'claude-code'])
      assert.match(
        (yield* said(task.threadId))[0] ?? '',
        /^Small on Fake claude-code ran out of usage while working on the task\. The work waits until .+\.$/,
      )
      // Held for the reset, with no agent at a turn, its project still works: the step goes on by itself.
      const working = Effect.map(
        Effect.orDie((yield* Queries).projects),
        (list) => list.projects.find((one) => one.id === projectId)?.working,
      )
      assert.strictEqual(yield* working, 1)
      yield* atReset(back)
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.deepStrictEqual([ready?.lead, ready?.waits], ['claude-code', null])
      // Finished, the person's to look at: nothing works.
      assert.strictEqual(yield* working, 0)
      assert.include(yield* said(task.threadId), 'implement: Did the task.')
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), onTestClock)
  })

  it.effect('runs a step again at its reset where the agent that was to take it over couldn’t start', () => {
    const back = later()
    const gone = { beforeNewSession: () => Promise.reject(new Error('Its program exited with code 137')) }
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* start
      const sql = yield* SqlClient.SqlClient
      // Held for the hand-over, which didn't go through.
      yield* until(
        sql<{ agentId: string }>`SELECT agent_id FROM provider_sessions WHERE thread_id = ${task.threadId} AND state = 'failed'`,
        (failed) => failed.some((one) => one.agentId !== 'claude-code'),
      )
      yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      yield* atReset(back)
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(ready?.lead, 'claude-code')
      assert.include(yield* said(task.threadId), 'implement: Did the task.')
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } }, codex: gone, opencode: gone })), onTestClock)
  })

  it.effect('leaves a step to the agent taking it over where the one it is taken from is turned off meanwhile', () => {
    let go = () => {}
    const started = new Promise<void>((resolve) => (go = resolve))
    const slow = { beforeNewSession: () => started }
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* start
      const sql = yield* SqlClient.SqlClient
      const others = sql<{ agentId: string; state: string }>`
        SELECT agent_id, state FROM provider_sessions WHERE thread_id = ${task.threadId} AND agent_id <> 'claude-code'`
      yield* until(others, (all) => all.some((one) => one.state === 'starting'))
      // Held only for the hand-over, whose agent is starting still.
      yield* turnAgentOff('claude-code', true)
      yield* Effect.repeat(Effect.yieldNow, { times: 500 })
      go()
      yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      yield* (yield* Background).settled
      assert.lengthOf(yield* others, 1, 'nothing took it over again')
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: later() } }, codex: slow, opencode: slow })), onTestClock)
  })

  it.live('runs a held step again soon after the computer wakes, where its reset came while it slept', () => {
    const back = Date.now() + HOUR
    const computer = sleepyComputer()
    return Effect.gen(function* () {
      const { projectId, start } = yield* planned([lead('claude-code')])
      yield* waits(projectId)
      yield* start
      yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      // What is held waits for its reset, a few seconds at a time, or in one wait as long as the hour.
      yield* until(
        Effect.sync(() => computer.waits.length),
        () => computer.waits.some((millis) => millis === 5_000 || millis > HOUR / 2),
      )
      yield* computer.suspend(HOUR + 60_000)
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.deepStrictEqual([ready?.lead, ready?.waits], ['claude-code', null])
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), computer.on)
  })

  it.effect('runs a held step again at once when a fresh reading shows its account has room, before the reset it waited for', () => {
    const back = later()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const live = yield* Live
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* waits(projectId)
      yield* start
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.strictEqual(held?.waits?.agentId, 'claude-code')
      // The person resets their usage: a reading of the plan, taken after it ran out, shows room. The clock stays before the reset.
      const [account] = yield* (yield* Accounts).of('claude-code')
      const observedAt = new Date(Date.now() + 1000).toISOString()
      const windows = [{ kind: 'weekly', usedPercent: 3, resetsAt: new Date(back + 7 * 24 * HOUR).toISOString(), observedAt }]
      yield* sql`
        INSERT INTO plan_usage_readings ${sql.insert({ accountId: account!.id, agentId: 'claude-code', source: 'agent', plan: 'max', windows: JSON.stringify(windows), observedAt })}
        ON CONFLICT (account_id) DO UPDATE SET windows = excluded.windows, observed_at = excluded.observed_at`
      yield* TestClock.adjust(Duration.seconds(2))
      yield* live.publish({ _tag: 'PlanUsage', usage: { accounts: [] } })
      // It goes on at once, with the clock still before the reset (its agent, out for the fake's own reasons, may stop it again).
      yield* until(
        sql<{ one: number }>`
          SELECT 1 AS one FROM record_events f JOIN node_attempts a ON a.id = f.aggregate_id JOIN nodes n ON n.id = a.node_id
          JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
          WHERE f.aggregate_type = 'node_attempt' AND f.type = 'node_attempt.resumed' AND r.task_id = ${task.taskId}`,
        (rows) => rows.length > 0,
      )
      assert.isBelow(yield* Clock.currentTimeMillis, back)
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), onTestClock)
  })

  it.effect('runs a held step again at its reset after Althar restarts', () => {
    const back = later()
    const database = join(mkdtempSync(join(tmpdir(), 'althar-limits-')), 'profile.sqlite')
    const layer = (agents: Readonly<Record<string, FakeAgentOptions>>) =>
      Queries.layer.pipe(Layer.provideMerge(runtime(database, {}, { each: agents })))
    return Effect.gen(function* () {
      const projectId = yield* Effect.gen(function* () {
        const { projectId, start } = yield* planned([lead('claude-code')])
        yield* waits(projectId)
        yield* start
        yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
        return projectId
      }).pipe(Effect.provide(layer({ 'claude-code': { outOfUsage: { until: back } } })))
      // Started again, it waits on for the reset, and then the step runs on a new session.
      const [ready] = yield* Effect.andThen(
        atReset(back),
        until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready'),
      ).pipe(Effect.provide(layer({})))
      assert.strictEqual(ready?.lead, 'claude-code')
    }).pipe(onTestClock)
  })

  for (const agentId of ['claude-code', 'codex']) {
    for (const action of ['resume', 'stop', 'abandon'] as const) {
      it.effect(`refreshes ${agentId}'s usage without an error reset and persists the wait across restart: ${action}`, () => {
        const back = later()
        const database = join(mkdtempSync(join(tmpdir(), 'althar-plan-reset-')), 'profile.sqlite')
        let record = async () => {}
        let limited = false
        let observedAt = new Date().toISOString()
        let reads = 0
        let limitRead = false
        const reading = () => {
          reads++
          return {
            windows: [{ kind: 'weekly' as const, usedPercent: limited ? 100 : 50, resetsAt: reset(back) }],
            source: 'agent' as const,
            observedAt,
          }
        }
        const layer = (failing: boolean) =>
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(
                database,
                {},
                {
                  each: failing ? { [agentId]: { outOfUsage: { beforeLimit: () => record() } } } : {},
                  usage: {
                    every: Duration.zero,
                    // Even a read kept this long must be refreshed when the turn hits its limit.
                    kept: Duration.hours(1),
                    readVersion: async () => '2.0.29',
                    readAgent: async () => ({ kind: 'usage', usage: reading() }),
                    readEndpoint: async (_source, account, now, afterLimit) => {
                      if (limited && afterLimit === true) limitRead = true
                      return account.agent === agentId
                        ? { kind: 'usage', stale: false, usage: { ...reading(), source: 'endpoint', observedAt: now().toISOString() } }
                        : { kind: 'none' }
                    },
                  },
                },
              ),
            ),
          )
        return Effect.gen(function* () {
          const kept = yield* Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const usage = yield* PlanUsage
            const clock = yield* Clock.Clock
            const { projectId, task, start } = yield* planned([lead(agentId)])
            yield* waits(projectId)
            yield* usage.now(true)
            const accountId = yield* usual(agentId)
            const before = reads
            record = () =>
              Effect.runPromise(
                Effect.gen(function* () {
                  observedAt = new Date(yield* Clock.currentTimeMillis).toISOString()
                  // The last event still says 98%. Only the limit-triggered source refresh discovers 100% and its reset.
                  yield* usage.heard(accountId, agentId, [{ kind: 'weekly', usedPercent: 98, resetsAt: reset(back) }])
                  limited = true
                }).pipe(Effect.provideService(Clock.Clock, clock)),
              )
            yield* start
            const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
            assert.isAbove(reads, before)
            if (agentId === 'claude-code') assert.isTrue(limitRead)
            assert.strictEqual(held?.waits?.until, reset(back))
            assert.strictEqual(held?.phase, 'running')
            assert.isEmpty(yield* sql`SELECT id FROM attention_requests WHERE state = 'open'`)
            if (action === 'stop') yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
            if (action === 'abandon')
              yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', {}), taskId: task.taskId })
            return { projectId, task }
          }).pipe(Effect.provide(layer(true)))
          yield* Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            const sessionsOnTask = sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${kept.task.threadId}`
            if (action === 'resume') assert.strictEqual((yield* cardOf(kept.projectId))[0]?.waits?.until, reset(back))
            yield* atReset(back)
            if (action === 'resume') {
              const [ready] = yield* until(cardOf(kept.projectId), (cards) => cards[0]?.phase === 'ready')
              assert.strictEqual(ready?.lead, agentId)
              // Positive control: resuming certainly creates another session, so the cancellation assertions detect a resume.
              const [count] = yield* until(sessionsOnTask, (rows) => rows[0]?.n === 2)
              assert.strictEqual(count?.n, 2)
            } else {
              yield* TestClock.adjust(Duration.seconds(1))
              const [count] = yield* sessionsOnTask
              assert.strictEqual(count?.n, 1)
              const [run] = yield* sql<{
                state: string
              }>`SELECT state FROM runs WHERE task_id = ${kept.task.taskId} ORDER BY rowid DESC LIMIT 1`
              assert.strictEqual(run?.state, 'suspended')
            }
          }).pipe(Effect.provide(layer(false)))
        }).pipe(onTestClock)
      })
    }
  }

  it.effect('runs the other held steps at their reset past one it can’t read and one that can’t go on, which waits a while', () => {
    const back = later()
    const reported: Array<Failure> = []
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const unreadable = yield* planned([lead('claude-code')], 'Unreadable [lead:finish]')
      const stuck = yield* planned([lead('claude-code')], 'Stuck [lead:finish]')
      const kept = yield* planned([lead('claude-code')], 'Kept [lead:finish]')
      const heldOf = (taskId: string) =>
        Effect.map(
          sql<{ id: string; state: string }>`
            SELECT a.id, a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} ORDER BY a.rowid DESC LIMIT 1`,
          ([attempt]) => attempt,
        )
      for (const one of [unreadable, stuck, kept]) {
        yield* waits(one.projectId)
        yield* one.start
        yield* until(cardOf(one.projectId), (cards) => cards[0]?.waits != null)
      }
      // One's record no longer reads, and the store won't change another's.
      const unread = yield* heldOf(unreadable.task.taskId)
      yield* sql`UPDATE node_attempts SET output = 'null' WHERE id = ${unread?.id ?? ''}`
      const held = yield* heldOf(stuck.task.taskId)
      yield* sql.unsafe(
        `CREATE TRIGGER stuck_step BEFORE UPDATE ON node_attempts WHEN OLD.id = '${held?.id ?? ''}' BEGIN SELECT RAISE(ABORT, 'The step is stuck'); END`,
      )
      // At the reset, the third carries on all the same.
      yield* atReset(back)
      const [ready] = yield* until(cardOf(kept.projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(ready?.lead, 'claude-code')
      yield* Effect.sleep('500 millis')
      assert.deepStrictEqual([(yield* heldOf(unreadable.task.taskId))?.state, (yield* heldOf(stuck.task.taskId))?.state], ['held', 'held'])
      // The one that couldn't go on was tried once, not again at once; the one it can't read is said where it is.
      assert.deepStrictEqual(reported.filter((failure) => failure.where === 'Runs.resume').length, 1)
      assert.isTrue(reported.some((failure) => failure.where === 'Runs.held'))
    }).pipe(
      Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })),
      Effect.provideService(Failures, {
        report: (cause, where, agent) => Effect.sync(() => void reported.push(failureOf(cause, where, agent ?? null))),
        events: Stream.empty,
      }),
      onTestClock,
    )
  })

  it.live('needs the person when the reset isn’t known and nothing else is free', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, start } = yield* planned([lead('claude-code')])
      yield* start
      const [call] = yield* until(
        sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE kind = 'stuck' AND state = 'open'`,
        (rows) => rows.length === 1,
      )
      assert.deepInclude(JSON.parse(call?.payload ?? '{}'), { step: 'implement', why: 'usage_limit', agentId: 'claude-code' })
      // The window reads it as such.
      const queries = yield* Queries
      const [card] = yield* cardOf(projectId)
      const snapshot = yield* Effect.orDie(queries.thread(card?.threadId ?? ''))
      assert.strictEqual(snapshot.attention[0]?.stuck?.why, 'usage_limit')
      // It says the reset isn't known, and lists who could take over as they stood, signed out too: the window reads them as it asks.
      assert.deepStrictEqual(snapshot.attention[0]?.stuck?.limit, {
        accountId: yield* usual('claude-code'),
        resetsAt: null,
        choices: [
          { agentId: 'codex', accountId: yield* usual('codex'), model: null },
          { agentId: 'opencode', accountId: yield* usual('opencode'), model: null },
        ],
      })
      assert.strictEqual((yield* cardOf(projectId))[0]?.phase, 'waiting')
      // With no reset to wait for, it can't wait for one.
      const open = yield* openCall
      const refused = yield* Effect.flip(answer(open.id, { kind: 'wait' }))
      assert.strictEqual((refused as { readonly _tag?: string })._tag, 'NothingToWaitFor')
      assert.strictEqual((yield* openCall).id, open.id)
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: {} } }, ['codex', 'opencode']))),
  )

  it.live('waits for the reset where no other agent is free', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, start } = yield* planned([lead('claude-code')])
      yield* start
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.strictEqual(held?.waits?.until, new Date(Math.ceil(back / 1000) * 1000).toISOString())
      // Held for the reset, it is still under way: its project's tab says so.
      const queries = yield* Queries
      assert.deepInclude(
        (yield* queries.projects).projects.find((project) => project.id === projectId),
        { working: 1, yours: 0 },
      )
    }).pipe(
      Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } }, codex: { outOfUsage: { until: back } } }, ['opencode'])),
    )
  })

  /** A task planned on Claude Code with Codex reviewing, Codex already out from another task, and what its thread said once it is ready. */
  const reviewerOut = reviewerOutUntil('ready')
  function reviewerOutUntil(end: 'ready' | 'waits', leadModel: string | null = null) {
    return Effect.gen(function* () {
      // Make the replacement model known before a takeover can be selected.
      yield* until((yield* Models).catalog, (catalog) => catalog.every((agent) => !agent.probing))
      const sessions = yield* Sessions
      const projects = yield* Projects
      const limits = yield* Limits
      const { projectId, task, start } = yield* planned(
        [lead('claude-code', leadModel), { key: 'review', agentId: 'codex', model: null, skipped: false }],
        'Retry the checkout [lead:finish] [review:pass]',
      )
      const other = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Elsewhere' })
      yield* sessions.start({ threadId: other.threadId, agentId: 'codex' })
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: other.threadId, body: 'hello' })
      yield* until(
        Effect.map(limits.out('codex'), (out) => (Option.isSome(out) ? [out] : [])),
        (outs) => outs.length === 1,
      )
      yield* start
      yield* until(cardOf(projectId), (cards) =>
        cards.some((card) => card.taskId === task.taskId && (end === 'ready' ? card.phase === 'ready' : card.waits != null)),
      )
      return yield* said(task.threadId)
    })
  }

  it.live('starts a planned reviewer that is out on the next free agent instead, other than the lead’s', () => {
    const back = weeksAway()
    return Effect.gen(function* () {
      const lines = yield* reviewerOut
      assert.include(
        lines,
        `Fake codex ran out of usage during the review, until ${whenWords(new Date(Math.ceil(back / 1000) * 1000).toISOString(), Date.now())}. Small on Fake opencode takes the review over.`,
      )
      assert.include(lines, 'review: The change holds.')
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } })))
  })

  it.live('gives a review to the lead’s own agent only when nothing else is free, and says so', () => {
    const back = weeksAway()
    return Effect.gen(function* () {
      const lines = yield* reviewerOut
      // Large, not Small, which is the lead itself: a review by the lead checks nothing.
      assert.include(
        lines,
        `Fake codex ran out of usage during the review, until ${whenWords(new Date(Math.ceil(back / 1000) * 1000).toISOString(), Date.now())}. Large on Fake claude-code takes the review over, with the review by the same maker.`,
      )
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } }, ['opencode'])))
  })

  it.live('never gives a review to the lead itself, even where it is the only one free: the review waits', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      // Large turned off on Claude Code: Small there, the lead itself, is the only model with room.
      yield* (yield* Models).setModelBlocked({ agentId: 'claude-code', model: 'large', blocked: true })
      const lines = yield* reviewerOutUntil('waits')
      assert.notMatch(lines.join('\n'), /takes the review over/)
      assert.match(lines.join('\n'), /Fake codex ran out of usage during the review/)
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } }, ['opencode'])))
  })

  it.live('never gives a review to the lead on its agent’s Default, as the model that Default names', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      // The lead runs Claude Code's Default, which is Large; Small turned off, Large is the only model with room.
      yield* (yield* Models).setModelBlocked({ agentId: 'claude-code', model: 'small', blocked: true })
      const lines = yield* reviewerOutUntil('waits', 'default')
      assert.notMatch(lines.join('\n'), /takes the review over/)
    }).pipe(
      Effect.provide(
        withAgents(
          {
            codex: { outOfUsage: { until: back } },
            'claude-code': {
              models: [
                { id: 'default', name: 'Default (recommended)', description: 'Large' },
                { id: 'small', name: 'Small' },
                { id: 'large', name: 'Large' },
              ],
            },
          },
          ['opencode'],
        ),
      ),
    )
  })

  it.live('never starts a reviewer whose model is turned off on the lead’s own model, its agent’s only other one', () =>
    Effect.gen(function* () {
      yield* until((yield* Models).catalog, (catalog) => catalog.every((agent) => !agent.probing))
      // The lead is Small on Codex; its reviewer, Large on Codex, is turned off there, and no other agent has room.
      yield* (yield* Models).setModelBlocked({ agentId: 'codex', model: 'large', blocked: true })
      const { task, start } = yield* planned(
        [lead('codex', 'small'), { key: 'review', agentId: 'codex', model: 'large', skipped: false }],
        'Retry the checkout [lead:finish] [review:pass]',
      )
      yield* start
      // The review waits on the person, saying why it can't start.
      const sql = yield* SqlClient.SqlClient
      const [asked] = yield* until(
        sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck'`,
        (rows) => rows.length > 0,
      )
      assert.include(asked?.payload ?? '', 'A review never goes to the lead it reviews')
      assert.notInclude((yield* said(task.threadId)).join('\n'), 'review: The change holds.')
      // No reviewer started at all, so none on Small, the lead's own model.
      const reviewers = yield* sql<{ model: string | null }>`
        SELECT s.model FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step'`
      assert.deepStrictEqual(reviewers, [])
    }).pipe(Effect.provide(withAgents({}, ['claude-code', 'opencode']))),
  )

  it.live('never moves work to an agent paid per use: it waits for the reset instead', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* start
      yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      // It moves work on, but no other was free on a plan: it says so, and that the person can pick one.
      assert.match((yield* said(task.threadId))[0] ?? '', /\. No other model is free: the work waits until .+\.$/)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(':memory:', {}, { each: { 'claude-code': { outOfUsage: { until: back } } }, perUse: ['codex', 'opencode'] }),
          ),
        ),
      ),
    )
  })

  it.live('moves the coordinator on, with what the person said waiting for the agent that takes over', () => {
    const back = weeksAway()
    return Effect.gen(function* () {
      // Make the replacement model known before a takeover can be selected.
      yield* until((yield* Models).catalog, (catalog) => catalog.every((agent) => !agent.probing))
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* coordinator.thread(project.projectId)
      yield* coordinator.say({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId,
        body: 'Is the checkout slow?',
        disposition: 'after_current',
      })
      const answered = yield* until(replies(threadId), (all) => all.some((reply) => reply.agentId === 'codex'))
      const reply = answered.find((answer) => answer.agentId === 'codex')?.text
      assert.include(reply, 'Is the checkout slow?')
      // It hears the message may have been acted on already.
      assert.include(reply, 'Fake claude-code was working on this when it reached its usage limit, and may have done some of it already.')
      assert.include(
        yield* said(threadId),
        `Small on Fake claude-code ran out of usage, until ${whenWords(new Date(Math.ceil(back / 1000) * 1000).toISOString(), Date.now())}. Small on Fake codex takes over.`,
      )
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })))
  })

  it.effect('starts nothing at the reset where the person stopped it as another agent was taking over', () => {
    const back = later()
    // Held as the one that ran out is on its way out, its successor not there yet: never as its models are read before.
    let closed: () => void = () => {}
    let closing: Promise<void> | undefined
    return Effect.gen(function* () {
      yield* until((yield* Models).catalog, (catalog) => catalog.every((agent) => !agent.probing))
      closing = new Promise<void>((resolve) => {
        closed = resolve
      })
      const sessions = yield* Sessions
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* coordinator.thread(project.projectId)
      const say = (body: string) =>
        Effect.flatMap(Runtime.envelope('thread.send', {}), (envelope) =>
          coordinator.say({ envelope, threadId, body, disposition: 'after_current' }),
        )
      yield* say('Is the checkout slow?')
      yield* until(sessions.handingOver(threadId), Option.isSome)
      yield* until(sessions.running(threadId), Option.isNone)
      yield* sessions.stop(threadId)
      closed()
      const sql = yield* SqlClient.SqlClient
      const on = sql<{ agentId: string; state: string }>`
        SELECT agent_id, state FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY rowid`
      const stopped = yield* until(on, (rows) => rows.length === 2 && rows.every((row) => ['superseded', 'failed'].includes(row.state)))
      // What waits is looked at again as a reading of an agent's usage comes, before its reset.
      yield* (yield* Live).publish({ _tag: 'PlanUsage', usage: { accounts: [] } })
      yield* TestClock.withLive(Effect.sleep(Duration.millis(250)))
      yield* atReset(back)
      yield* TestClock.adjust(Duration.minutes(1))
      yield* TestClock.withLive(Effect.sleep(Duration.millis(500)))
      assert.deepStrictEqual(yield* on, stopped)
      assert.isEmpty(yield* replies(threadId))
      // What they say next has it, with what they stopped.
      yield* say('Go on')
      const [answer] = yield* until(replies(threadId), (all) => all.length > 0)
      assert.include(answer?.text, 'Is the checkout slow?')
    }).pipe(
      Effect.ensuring(Effect.sync(() => closed())),
      Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back }, beforeClose: () => closing ?? Promise.resolve() } })),
      onTestClock,
    )
  })

  it.effect('keeps what the person said for the reset where the project waits', () => {
    const back = later()
    return Effect.gen(function* () {
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      yield* waits(project.projectId)
      const threadId = yield* coordinator.thread(project.projectId)
      yield* coordinator.say({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId,
        body: 'Is the checkout slow?',
        disposition: 'after_current',
      })
      yield* until(said(threadId), (lines) => lines.some((line) => line.includes('Your message waits until')))
      // Back at its reset, the same agent answers.
      yield* atReset(back)
      const [answer] = yield* until(replies(threadId), (all) => all.length > 0)
      assert.strictEqual(answer?.agentId, 'claude-code')
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), onTestClock)
  })
})

describe('a message waiting for the reset of an agent turned off', () => {
  it.live('goes on at once to the next agent, without waiting for that reset', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      yield* waits(project.projectId)
      const threadId = yield* coordinator.thread(project.projectId)
      yield* coordinator.say({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId,
        body: 'Is the checkout slow?',
        disposition: 'after_current',
      })
      yield* until(said(threadId), (lines) => lines.some((line) => line.includes('Your message waits until')))
      // Turned off as Settings' switch does: the live session held for its reset hands the thread on, and what waited goes.
      yield* turnAgentOff('claude-code', true)
      const answered = yield* until(replies(threadId), (all) => all.length > 0)
      assert.notStrictEqual(answered[0]?.agentId, 'claude-code')
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })))
  })
})

describe('an agent out of usage, where the project asks', () => {
  it.live('asks the person, with every other account and the model each would run, and when the agent is back', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const queries = yield* Queries
      const work = yield* accounts.add({ agentId: 'claude-code', name: 'Work' })
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* asks(projectId)
      yield* start
      const call = yield* openCall
      assert.deepInclude(call.payload, { step: 'implement', why: 'usage_limit', agentId: 'claude-code' })
      // The agent's other account runs the model the step was on; the others, their own.
      const limit = {
        accountId: yield* usual('claude-code'),
        resetsAt: reset(back),
        choices: [
          { agentId: 'claude-code', accountId: work.id, model: 'small' },
          { agentId: 'codex', accountId: yield* usual('codex'), model: null },
          { agentId: 'opencode', accountId: yield* usual('opencode'), model: null },
        ],
      }
      assert.deepStrictEqual(call.payload['limit'], limit)
      const snapshot = yield* Effect.orDie(queries.thread(task.threadId))
      assert.deepStrictEqual(snapshot.attention[0]?.stuck?.limit, limit)
      // Nothing moved it, and nothing holds it: it waits on the person, on the home and the board too.
      const [card] = yield* cardOf(projectId)
      assert.deepStrictEqual([card?.phase, card?.waits], ['waiting', null])
      assert.isFalse((yield* said(task.threadId)).some((line) => line.includes('takes over')))
      assert.deepStrictEqual(
        (yield* Effect.orDie(queries.home())).calls.map((each) => [each.taskId, each.stuck?.why]),
        [[task.taskId, 'usage_limit']],
      )
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })))
  })

  it.live('waits for the reset, asking nothing, where the project asks but no one else could take it over', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* asks(projectId)
      yield* start
      // Codex and OpenCode are signed out: there is nothing to choose, so it is held, under way, not a call.
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.deepStrictEqual([held?.phase, held?.waits?.until, held?.waits?.why], ['running', reset(back), 'nothing_free'])
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'stuck'`, 0)
      assert.match((yield* said(task.threadId))[0] ?? '', /No other model is free: .+\.$/)
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } }, ['codex', 'opencode'])))
  })

  it.live('moves the step to the account and model the person picks', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* asks(projectId)
      yield* start
      const call = yield* openCall
      const codex = yield* usual('codex')
      // An account that isn't the agent's own is refused, and the call stays open.
      const refused = yield* Effect.flip(answer(call.id, { kind: 'retry', agentId: 'codex', accountId: yield* usual('claude-code') }))
      assert.deepInclude(refused, { _tag: 'NotFound', kind: 'account' })
      assert.strictEqual((yield* openCall).id, call.id)
      yield* answer(call.id, { kind: 'retry', agentId: 'codex', accountId: codex, model: 'large' })
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(ready?.lead, 'codex')
      const sessionsOn = yield* sql<{ agentId: string; model: string | null; accountId: string | null }>`
        SELECT agent_id, model, account_id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at`
      assert.deepStrictEqual(
        sessionsOn.map((session) => [session.agentId, session.model, session.accountId]),
        [
          ['claude-code', 'small', yield* usual('claude-code')],
          ['codex', 'large', codex],
        ],
      )
      const [decision] = yield* sql<{ reason: string }>`SELECT reason FROM decisions WHERE attention_request_id = ${call.id}`
      assert.strictEqual(decision?.reason, 'Hand the step to codex')
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })))
  })

  it.effect('holds the step until the reset when the person waits, and runs it again then, on the same agent', () => {
    const back = later()
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* asks(projectId)
      yield* start
      const call = yield* openCall
      yield* answer(call.id, { kind: 'wait' })
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.deepStrictEqual([held?.phase, held?.waits?.agentId, held?.waits?.until], ['running', 'claude-code', reset(back)])
      assert.include(yield* said(task.threadId), `The work waits until ${whenWords(reset(back), yield* Clock.currentTimeMillis)}.`)
      yield* atReset(back)
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.deepStrictEqual([ready?.lead, ready?.waits], ['claude-code', null])
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), onTestClock)
  })

  it.effect('carries a step the person held on at the reset after Althar restarts, on the account and model it was on', () => {
    const back = later()
    const database = join(mkdtempSync(join(tmpdir(), 'althar-limits-')), 'profile.sqlite')
    const layer = (agents: Readonly<Record<string, FakeAgentOptions>>) =>
      Queries.layer.pipe(Layer.provideMerge(runtime(database, {}, { each: agents })))
    return Effect.gen(function* () {
      const held = yield* Effect.gen(function* () {
        const accounts = yield* Accounts
        const work = yield* accounts.add({ agentId: 'claude-code', name: 'Work' })
        const { projectId, task, start } = yield* planned([lead('claude-code')])
        yield* asks(projectId)
        yield* start
        // Moved to the agent's other account, on another model, which is out too: this time the person waits.
        const first = yield* openCall
        yield* answer(first.id, { kind: 'retry', agentId: 'claude-code', accountId: work.id, model: 'large' })
        const second = yield* openCall
        assert.notStrictEqual(second.id, first.id)
        assert.strictEqual((second.payload['limit'] as { readonly accountId: string }).accountId, work.id)
        yield* answer(second.id, { kind: 'wait' })
        yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
        return { projectId, threadId: task.threadId, work: work.id }
      }).pipe(Effect.provide(layer({ 'claude-code': { outOfUsage: { until: back } } })))
      // Started again, it carries on at the reset where it was.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* atReset(back)
        yield* until(cardOf(held.projectId), (cards) => cards[0]?.phase === 'ready')
        const [last] = yield* sql<{ agentId: string; accountId: string | null; model: string | null }>`
          SELECT agent_id, account_id, model FROM provider_sessions WHERE thread_id = ${held.threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
        assert.deepStrictEqual({ ...last }, { agentId: 'claude-code', accountId: held.work, model: 'large' })
      }).pipe(Effect.provide(layer({})))
    }).pipe(onTestClock)
  })

  it.effect('carries the step on at once when the person waits for a reset already past', () => {
    // The answer comes after the reset.
    const back = later()
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* asks(projectId)
      yield* start
      const call = yield* openCall
      yield* TestClock.setTime(back + 1000)
      yield* answer(call.id, { kind: 'wait' })
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(ready?.lead, 'claude-code')
      assert.isFalse((yield* said(task.threadId)).some((line) => line.startsWith('The work waits until')))
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), onTestClock)
  })

  it.live('offers a review’s other agents before the lead’s own, and runs the review on the one picked', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned(
        [lead('claude-code'), { key: 'review', agentId: 'codex', model: null, skipped: false }],
        'Retry the checkout [lead:finish] [review:pass]',
      )
      yield* asks(projectId)
      yield* start
      const call = yield* openCall
      assert.deepInclude(call.payload, { step: 'review', agentId: 'codex' })
      const limit = call.payload['limit'] as { readonly choices: ReadonlyArray<{ readonly agentId: string }> }
      assert.deepStrictEqual(
        limit.choices.map((choice) => choice.agentId),
        ['opencode', 'claude-code'],
      )
      yield* answer(call.id, { kind: 'retry', agentId: 'opencode', accountId: yield* usual('opencode') })
      yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.include(yield* said(task.threadId), 'review: The change holds.')
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } })))
  })
})

/** The person hands the task's step held for a usage limit to an agent, as they picked. */
const handOver = (taskId: string, to: Extract<StuckAnswer, { readonly kind: 'retry' }>) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    yield* runs.handOverHeld({ envelope: yield* Runtime.envelope('task.hand_over_held', {}), taskId, answer: to })
  })

/** Who ran on the thread, in order: agent and model. */
const ranOn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ agentId: string; model: string | null }>`
      SELECT agent_id, model FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`
    return rows.map((row) => [row.agentId, row.model])
  })

describe('a step held for a usage limit, handed over by the person', () => {
  it.effect('goes to the model picked where the project waits, and isn’t run again at the reset', () => {
    const back = later()
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* waits(projectId)
      yield* start
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      // The card says whose account ran out, why it waits, and who could take it over.
      assert.deepInclude(held?.waits, { agentId: 'claude-code', accountId: yield* usual('claude-code'), why: 'waits' })
      assert.deepStrictEqual(
        held?.waits?.choices?.map((choice) => choice.agentId),
        ['codex', 'opencode'],
      )
      const codex = yield* usual('codex')
      // An account that isn't the agent's own is refused, and the step stays held.
      const refused = yield* Effect.flip(handOver(task.taskId, { kind: 'retry', agentId: 'codex', accountId: yield* usual('claude-code') }))
      assert.deepInclude(refused, { _tag: 'NotFound', kind: 'account' })
      yield* handOver(task.taskId, { kind: 'retry', agentId: 'codex', accountId: codex, model: 'large' })
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.deepStrictEqual([ready?.lead, ready?.waits], ['codex', null])
      // Past the reset, nothing brings the step back on the agent it was held for.
      yield* atReset(back)
      yield* Effect.sleep('500 millis')
      assert.deepStrictEqual(yield* ranOn(task.threadId), [
        ['claude-code', 'small'],
        ['codex', 'large'],
      ])
      assert.strictEqual((yield* said(task.threadId)).filter((line) => line === 'implement: Did the task.').length, 1)
      assert.strictEqual((yield* cardOf(projectId))[0]?.phase, 'ready')
      // Nothing is held now, so there is nothing to hand over.
      const after = yield* Effect.flip(handOver(task.taskId, { kind: 'retry', agentId: 'opencode' }))
      assert.deepInclude(after, { _tag: 'NotHeld' })
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })), onTestClock)
  })

  it.live('goes to the model picked where the project moves on but nothing was free, as it said', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* start
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.strictEqual(held?.waits?.why, 'nothing_free')
      assert.include((yield* said(task.threadId))[0], 'No other model is free')
      // Paid per use, Codex is never moved to unasked; the person may pick it.
      yield* handOver(task.taskId, { kind: 'retry', agentId: 'codex', accountId: yield* usual('codex') })
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(ready?.lead, 'codex')
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(':memory:', {}, { each: { 'claude-code': { outOfUsage: { until: back } } }, perUse: ['codex', 'opencode'] }),
          ),
        ),
      ),
    )
  })

  it.live('runs a held review on the agent picked, as a new round', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned(
        [lead('claude-code'), { key: 'review', agentId: 'codex', model: null, skipped: false }],
        'Retry the checkout [lead:finish] [review:pass]',
      )
      yield* waits(projectId)
      yield* start
      const [held] = yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      assert.deepStrictEqual([held?.step, held?.waits?.agentId], ['review', 'codex'])
      assert.match(
        (yield* said(task.threadId)).at(-1) ?? '',
        /^Small on Fake codex ran out of usage during the review\. The review waits until /,
      )
      yield* handOver(task.taskId, { kind: 'retry', agentId: 'opencode', accountId: yield* usual('opencode') })
      yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.include(yield* said(task.threadId), 'review: The change holds.')
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } })))
  })

  it.live('waits its turn for a place where every place is taken, and carries on as handed once one frees', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* waits(projectId)
      yield* start
      yield* until(cardOf(projectId), (cards) => cards.some((card) => card.waits != null))
      // Held, it takes no place: another task's lead takes the one there is, and stays at work.
      const other = yield* planned([lead('opencode')], 'Hold the place [lead:wait]')
      yield* other.start
      yield* until(cardOf(other.projectId), (cards) =>
        cards.some((card) => card.taskId === other.task.taskId && card.phase === 'running' && card.queued === null),
      )
      yield* handOver(task.taskId, { kind: 'retry', agentId: 'codex', accountId: yield* usual('codex') })
      const [queued] = yield* until(cardOf(projectId), (cards) => cards.some((card) => card.taskId === task.taskId && card.queued !== null))
      assert.isNotNull(queued)
      assert.strictEqual((yield* cardOf(projectId)).find((card) => card.taskId === task.taskId)?.waits, null)
      // Interrupt the blocker: a finish queued after its indefinitely held turn cannot free its place.
      yield* until(sessions.running(other.task.threadId), (running) => Option.isSome(running) && running.value.turnRunning)
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: other.task.threadId,
        body: '[lead:finish]',
        disposition: 'interrupt_and_continue',
      })
      const [ready] = yield* until(cardOf(projectId), (cards) =>
        cards.some((card) => card.taskId === task.taskId && card.phase === 'ready'),
      )
      assert.isDefined(ready)
      assert.deepStrictEqual(
        (yield* ranOn(task.threadId)).map(([agentId]) => agentId),
        ['claude-code', 'codex'],
      )
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              {},
              { each: { 'claude-code': { outOfUsage: { until: back } } }, busy: { machine: { cores: 3, memory: 7 * 1024 ** 3 } } },
            ),
          ),
        ),
      ),
    )
  })
})

/**
 * In the store at `file`: a task whose lead, out of usage, the person handed
 * to Codex on its large model while another task's lead held the only place,
 * so it waits its turn in Up next as Althar stops.
 */
const handedWhileBusy = (file: string, back: number) =>
  Effect.gen(function* () {
    const { projectId, task, start } = yield* planned([lead('claude-code')])
    yield* waits(projectId)
    yield* start
    yield* until(cardOf(projectId), (cards) => cards.some((card) => card.waits != null))
    const other = yield* planned([lead('opencode')], 'Hold the place [lead:wait]')
    yield* other.start
    yield* until(cardOf(other.projectId), (cards) =>
      cards.some((card) => card.taskId === other.task.taskId && card.phase === 'running' && card.queued === null),
    )
    yield* handOver(task.taskId, { kind: 'retry', agentId: 'codex', accountId: yield* usual('codex'), model: 'large' })
    yield* until(cardOf(projectId), (cards) => cards.some((card) => card.taskId === task.taskId && card.queued !== null))
    return { projectId, task }
  }).pipe(
    Effect.provide(
      Queries.layer.pipe(
        Layer.provideMerge(
          runtime(
            file,
            {},
            { each: { 'claude-code': { outOfUsage: { until: back } } }, busy: { machine: { cores: 3, memory: 7 * 1024 ** 3 } } },
          ),
        ),
      ),
    ),
  )

describe('a held step handed over while every place is taken, across a restart', () => {
  const store = () => join(mkdtempSync(join(tmpdir(), 'althar-handed-')), 'althar.sqlite')

  it.live('carries on, on the agent, account and model picked', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const file = store()
      const { projectId, task } = yield* handedWhileBusy(file, back)
      yield* Effect.gen(function* () {
        // With a place free at the next launch, it starts as the person handed it, and not on the agent it was held for.
        yield* until(cardOf(projectId), (cards) => cards.some((card) => card.taskId === task.taskId && card.phase === 'ready'))
        assert.deepStrictEqual(yield* ranOn(task.threadId), [
          ['claude-code', 'small'],
          ['codex', 'large'],
        ])
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(Layer.provideMerge(runtime(file, {}, { each: { 'claude-code': { outOfUsage: { until: back } } } }))),
        ),
      )
    })
  })

  it.live('needs the person where the agent picked can’t start once it has a place', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const file = store()
      const { task } = yield* handedWhileBusy(file, back)
      // Codex no longer starts by the next launch.
      const broken = Layer.effect(
        Agents,
        Effect.gen(function* () {
          const agents = yield* Agents
          const missing = yield* Effect.orDie(agents.get('missing'))
          const failing = (entry: (typeof agents.list)[number]) =>
            entry.definition.id === 'codex' ? { ...entry, transport: missing.transport } : entry
          return Agents.of({ list: agents.list.map(failing), get: (agentId) => Effect.map(agents.get(agentId), failing) })
        }),
      ).pipe(Layer.provide(fakeAgents()))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const [call] = yield* until(
          sql<{ why: string }>`
            SELECT json_extract(payload, '$.why') AS why FROM attention_requests
            WHERE task_id = ${task.taskId} AND kind = 'stuck' AND state = 'open'`,
          (rows) => rows.length === 1,
        )
        // An agent that is no longer there stops for that: installing it is the way on.
        assert.strictEqual(call?.why, 'not_installed')
        const states = yield* sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} AND n.node_key = 'implement' ORDER BY a.rowid DESC LIMIT 1`
        assert.deepStrictEqual(states, [{ state: 'waiting_attention' }])
      }).pipe(Effect.provide(runtime(file, {}, { agents: broken })))
    })
  })
})

describe('a message waiting for a reset', () => {
  it.effect('is answered then after Althar restarts, by the agent it waited for', () => {
    const back = later()
    const database = join(mkdtempSync(join(tmpdir(), 'althar-limits-')), 'profile.sqlite')
    const layer = (agents: Readonly<Record<string, FakeAgentOptions>>) =>
      Queries.layer.pipe(Layer.provideMerge(runtime(database, {}, { each: agents })))
    return onTestClock(
      Effect.gen(function* () {
        const threadId = yield* Effect.gen(function* () {
          const projects = yield* Projects
          const coordinator = yield* Coordinator
          const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
          yield* waits(project.projectId)
          const thread = yield* coordinator.thread(project.projectId)
          yield* coordinator.say({
            envelope: yield* Runtime.envelope('thread.send', {}),
            threadId: thread,
            body: 'Is the checkout slow?',
            disposition: 'after_current',
          })
          yield* until(said(thread), (lines) => lines.some((line) => line.includes('Your message waits until')))
          return thread
        }).pipe(Effect.provide(layer({ 'claude-code': { outOfUsage: { until: back } } })))
        // Started again, and then past the reset: what waited goes to the agent it waited for.
        const [answer] = yield* Effect.andThen(
          atReset(back),
          until(replies(threadId), (all) => all.length > 0),
        ).pipe(Effect.provide(layer({})))
        assert.strictEqual(answer?.agentId, 'claude-code')
        assert.include(answer?.text, 'Is the checkout slow?')
      }),
    )
  })
})

describe('limits', () => {
  it.live('count an agent out for an hour when its limit gave no reset, and keep each project’s policy', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const sessions = yield* Sessions
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Retry',
      })
      yield* sessions.start({ threadId: task.threadId, agentId: 'codex' })
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: task.threadId, body: 'hello' })
      const [out] = yield* until(
        Effect.map(limits.out('codex'), (found) => (Option.isSome(found) ? [found.value] : [])),
        (outs) => outs.length === 1,
      )
      assert.isNull(out?.resetsAt)
      assert.closeTo(Date.parse(out?.until ?? '') - Date.now(), HOUR, 60_000)
      assert.isTrue(Option.isNone(yield* limits.out('opencode')))
      assert.strictEqual((yield* limits.free({ besides: ['claude-code'] }))?.agentId, 'opencode')

      // The rule is the project's: a revision of its rules each time the person changes it, recorded as theirs.
      const policies = yield* Policies
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      assert.strictEqual(usageLimitOf((yield* policies.current(project.projectId as ProjectId)).rules), 'move')
      assert.strictEqual((yield* queries.projects).projects[0]?.usageLimit, 'move')
      yield* policies.setUsageLimit(project.projectId, 'wait', instance.personId)
      yield* policies.setUsageLimit(project.projectId, 'wait', instance.personId)
      const revised = yield* policies.current(project.projectId as ProjectId)
      assert.deepStrictEqual([usageLimitOf(revised.rules), revised.rules.alwaysAsk], ['wait', [...RULES]])
      assert.deepStrictEqual(yield* policies.rulesOf(revised.id), revised.rules)
      assert.strictEqual((yield* queries.projects).projects[0]?.usageLimit, 'wait')
      const facts = yield* sql<{ revision: number; actor: string }>`
        SELECT json_extract(payload, '$.revision') AS revision, actor_id AS actor FROM record_events WHERE type = 'policy.revised' ORDER BY sequence`
      assert.deepStrictEqual(
        facts.map((recorded) => [recorded.revision, recorded.actor === instance.personId]),
        [
          [1, false],
          [2, true],
        ],
      )
      assert.instanceOf(yield* Effect.flip(policies.setUsageLimit('proj_none', 'move', instance.personId)), NotFound)
      assert.instanceOf(yield* Effect.flip(policies.rulesOf('pol_none')), NotFound)

      // The models on offer are asked of each agent in the background: what follows reads them once they have been.
      const models = yield* Models
      yield* until(models.catalog, (catalog) => catalog.every((one) => !one.probing))
      // The plan's model for its own agent, else the last the agent ran in the project, else its own.
      assert.strictEqual(
        yield* limits.modelFor({ agentId: 'codex', projectId: project.projectId, planned: { agentId: 'codex', model: 'large' } }),
        'large',
      )
      assert.strictEqual(yield* limits.modelFor({ agentId: 'codex', projectId: project.projectId }), 'small')
      assert.strictEqual(yield* limits.modelFor({ agentId: 'opencode', projectId: project.projectId }), 'small')
      assert.deepStrictEqual(yield* limits.named('codex', 'large'), { agent: 'Fake codex', model: 'Large' })
      assert.deepStrictEqual(yield* limits.named('codex', 'huge'), { agent: 'Fake codex', model: 'huge' })
      assert.deepStrictEqual(yield* limits.named('opencode', 'large'), { agent: 'Fake opencode', model: 'Large' })
      // An account given is the agent's own, or none.
      assert.instanceOf(yield* Effect.flip(limits.pick({ agentId: 'opencode', accountId: yield* usual('codex') })), NotFound)
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: {} } }))),
  )

  it.effect('keep a turn held for a reset, say so on its card once, and deliver it once the account is back', () => {
    const back = later()
    return Effect.gen(function* () {
      const limits = yield* Limits
      const sessions = yield* Sessions
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Retry',
      })
      // Waiting for the reset rather than moving to another agent.
      yield* waits(project.projectId)
      yield* sessions.start({ threadId: task.threadId, agentId: 'codex' })
      const say = (body: string) =>
        Effect.gen(function* () {
          yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: task.threadId, body })
        })
      // The card says the task waits by moving the revision of its item in the coordinator's thread.
      const card = sql<{ revision: number }>`SELECT i.revision FROM thread_items i
        WHERE i.kind = 'task' AND json_extract(i.content, '$.taskId') = ${task.taskId}`
      const before = (yield* card)[0]?.revision ?? 0
      yield* say('hello')
      yield* until(limits.out('codex'), Option.isSome)
      yield* say('again')
      const held = Effect.map(sessions.running(task.threadId), (live) => Option.getOrUndefined(live)?.usageOut)
      const first = yield* until(held, (out) => out !== undefined)
      // The hold is set before the card is touched: wait for that first update to finish.
      const said = yield* until(
        Effect.map(card, (rows) => rows[0]?.revision ?? 0),
        (revision) => revision > before,
      )
      // The held turn looks again every second until the reset: the same reset isn't said again.
      yield* TestClock.adjust('3 seconds')
      yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 20)))
      assert.deepStrictEqual(yield* held, first)
      assert.strictEqual((yield* card)[0]?.revision, said)
      yield* atReset(back)
      yield* until(held, (out) => out === undefined)
      yield* until(replies(task.threadId), (rows) => rows.some((row) => row.text.includes('again')))
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } })), onTestClock)
  })

  it('say when an agent is back, and what its work does meanwhile', () => {
    const now = Date.parse('2026-10-03T12:00:00')
    const later = new Date('2026-10-03T15:40:00')
    const time = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' }).format(later)
    assert.strictEqual(whenWords(later.toISOString(), now), time)
    assert.match(whenWords(new Date('2026-10-05T09:00:00').toISOString(), now), /, /)
    assert.match(whenWords(new Date(isoAfter(48 * 86_400_000 - 3 * 3_600_000, +now)).toISOString(), now), /20/)
    assert.strictEqual(outWords({ from: 'Codex', resetsAt: null, now }), 'Codex ran out of usage.')
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, step: 'review', waits: 'step' }),
      'Codex ran out of usage during the review. The review waits until Codex is back.',
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: later.toISOString(), now, step: 'implement', waits: 'step', nothingFree: true }),
      `Codex ran out of usage while working on the task. No other model is free: the work waits until ${whenWords(later.toISOString(), now)}.`,
    )
    // The fixes are many, so they wait.
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, step: 'settle', waits: 'step' }),
      'Codex ran out of usage while fixing what the review found. The fixes wait until Codex is back.',
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, step: 'settle', waits: 'step', nothingFree: true }),
      'Codex ran out of usage while fixing what the review found. No other model is free: the fixes wait until Codex is back.',
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, step: 'settle', to: { agent: 'Claude Code', model: null } }),
      'Codex ran out of usage while fixing what the review found. Claude Code takes the fixes over.',
    )
    assert.strictEqual(
      outWords({ from: 'Codex', resetsAt: null, now, to: { agent: 'Claude Code', model: null } }),
      'Codex ran out of usage. Claude Code takes over.',
    )
  })
})

describe('change_lead on a task with a step held for a usage limit', () => {
  /** The coordinator's access, and the task's slug and plan, as the tool reads them. */
  const asCoordinator = (projectId: string, taskId: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${taskId}`
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const steps = () =>
        Effect.map(
          sql<{
            parameters: string
          }>`SELECT parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted' ORDER BY proposed_at DESC LIMIT 1`,
          ([plan]) =>
            (
              JSON.parse(plan?.parameters ?? '{}') as { steps: ReadonlyArray<{ key: string; agentId: string; skipped: boolean }> }
            ).steps.map((one) => [one.key, one.agentId, one.skipped]),
        )
      return { access, slug: row?.slug ?? '', steps }
    })

  it.live('hands the lead’s own held step to the lead named at once, on the effort asked', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned([lead('claude-code')])
      yield* waits(projectId)
      yield* start
      yield* until(cardOf(projectId), (cards) => cards[0]?.waits != null)
      const { access, slug } = yield* asCoordinator(projectId, task.taskId)
      assert.match(yield* callTool(access, 'change_lead', { task: slug, lead: { agent: 'codex' } }), /goes to .* now\./)
      const [ready] = yield* until(cardOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.deepStrictEqual([ready?.lead, ready?.waits], ['codex', null])
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } } })))
  })

  it.live('changes the lead from its next turn when it is the review that is held, and leaves the review held', () => {
    const back = Date.now() + HOUR
    return Effect.gen(function* () {
      const { projectId, task, start } = yield* planned(
        [lead('claude-code'), { key: 'review', agentId: 'codex', model: null, skipped: false }],
        'Retry the checkout [lead:finish] [review:pass]',
      )
      yield* waits(projectId)
      yield* start
      yield* until(cardOf(projectId), (cards) => cards[0]?.waits?.agentId === 'codex')
      const { access, slug, steps } = yield* asCoordinator(projectId, task.taskId)
      const told = yield* callTool(access, 'change_lead', { task: slug, lead: { agent: 'opencode' } })
      assert.match(told, /changed the lead to/)
      assert.notMatch(told, /held for a usage limit/)
      // The plan's lead is the one named, the review is still the one held, and nothing was handed over to the lead named.
      assert.deepStrictEqual(yield* steps(), [
        ['implement', 'opencode', false],
        ['review', 'codex', false],
      ])
      const [still] = yield* cardOf(projectId)
      assert.deepStrictEqual([still?.phase === 'ready', still?.waits?.agentId], [false, 'codex'])
      assert.isFalse((yield* said(task.threadId)).some((line) => line.startsWith('Handed')))
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back } } })))
  })
})
