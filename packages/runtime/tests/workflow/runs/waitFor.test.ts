import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { holds } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Deferred, Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Busy } from '../../../src/workflow/busy/busy'
import { Connections } from '../../../src/connections/connections'
import { externalWaitOf } from '../../../src/workflow/runs/externalWaits'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { controlGoal, readGoal } from '../../../src/sessions/threadGoals'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import {
  callTool,
  fakeConnectors,
  hosted,
  HOST,
  notices,
  onTestClock,
  repository,
  runtime,
  turns,
  settle,
  until,
  withWork,
} from '../../support/support'

const withQueries = (...args: Parameters<typeof runtime>) => Queries.layer.pipe(Layer.provideMerge(runtime(...args)))
const held = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; output: string; state: string }>`
    SELECT a.id, a.output, a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id
    JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
    WHERE r.task_id = ${taskId} AND a.state = 'held' AND a.hold_reason = 'external'`
  })

/** Hold the first lead turn so the test can declare its wait through the real MCP boundary. */
const planned = (path: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Watch the backlog',
      description: withWork('Wait for the backlog. [lead:slowly] [lead:finish]', false),
      draft: true,
      plain: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      held: true,
      end: 'none',
      here: true,
    })
    yield* plans.start(planId, instance.personId)
    const sql = yield* SqlClient.SqlClient
    const [attempt] = yield* until(
      sql<{ id: string; sessionId: string }>`
    SELECT a.id, a.provider_session_id AS session_id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
    JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
    WHERE r.task_id = ${task.taskId} AND a.state = 'running' AND a.provider_session_id IS NOT NULL`,
      (rows) => rows.length === 1,
    )
    const access: ToolAccess = {
      role: 'lead',
      taskId: task.taskId,
      threadId: task.threadId,
      projectId: project.projectId,
      sessionId: attempt?.sessionId ?? '',
    }
    return { ...task, projectId: project.projectId as ProjectId, access }
  })

const idle = (threadId: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    yield* until(sessions.running(threadId), (one) => Option.isSome(one) && !one.value.turnRunning)
  })

/** Lets the lead at rest go, as for its worker's update (`Busy.letGoForUpdate`). */
const letGo = (threadId: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const lead = yield* sessions.running(threadId)
    assert.isTrue(Option.isSome(lead) && (yield* sessions.retireIdle(threadId, lead.value.sessionId)))
  })

const ready = (projectId: ProjectId, taskId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const card = yield* until(
      Effect.map(queries.board(projectId), (board) => board.tasks.find((one) => one.taskId === taskId)),
      (card) => card?.phase === 'ready' || card?.phase === 'waiting',
    )
    const sql = yield* SqlClient.SqlClient
    assert.strictEqual(
      card?.phase,
      'ready',
      JSON.stringify(yield* sql`SELECT kind, payload FROM attention_requests WHERE task_id = ${taskId} AND state = 'open'`),
    )
    return card
  })

describe('a lead waiting for an external condition', () => {
  it.effect('keeps an active goal waiting without spending a round while a step watches an external condition', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        assert.include(
          yield* callTool(task.access, 'wait_for', {
            reason: 'Check the deployment before verifying it',
            conditions: [{ kind: 'time', at: new Date(now + 30_000).toISOString() }],
          }),
          'Althar is watching',
        )
        const { goal } = yield* controlGoal(task.threadId, { action: 'set', objective: 'Confirm the deployment is healthy' }, 'window')
        assert.include(goal, { status: 'active', waiting: true, rounds: 0 })
        yield* (yield* Sessions).kickGoal(task.threadId, goal?.revision ?? 0)
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(10))
        assert.lengthOf(yield* turns(task.threadId), 1)
        assert.include(yield* readGoal(task.threadId), { status: 'active', waiting: true, rounds: 0 })
        yield* controlGoal(task.threadId, { action: 'pause' }, 'window')
        yield* TestClock.adjust(Duration.seconds(30))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
        assert.include(yield* readGoal(task.threadId), { status: 'paused', waiting: false, rounds: 0 })
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('yields its agent place, stays Running without reminders, and resumes once at the requested time', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        assert.include(
          yield* callTool(task.access, 'wait_for', {
            reason: 'Check the deployment',
            conditions: [{ kind: 'time', at: new Date(now + 30_000).toISOString() }],
          }),
          'Althar is watching',
        )
        assert.include(yield* callTool(task.access, 'finish_step', { summary: 'Still waiting.' }), 'waiting on an external condition')
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        const [waiting] = yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        assert.isDefined(waiting)
        const board = yield* (yield* Queries).board(task.projectId)
        const card = board.tasks.find((one) => one.taskId === task.taskId)
        assert.strictEqual(card?.phase, 'running')
        assert.strictEqual(card?.externalWait?.reason, 'Check the deployment')
        assert.isFalse((yield* (yield* Busy).now).holders.some((one) => one.taskId === task.taskId))
        assert.lengthOf(yield* turns(task.threadId), 1)
        yield* TestClock.adjust(Duration.seconds(10))
        assert.lengthOf(yield* turns(task.threadId), 1)
        assert.isFalse((yield* notices(task.threadId)).some((one) => /report|remind/i.test(one.title ?? '')))
        yield* TestClock.adjust(Duration.seconds(30))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
        assert.lengthOf(yield* held(task.taskId), 0)
        // The thread says the wait is over in a line; what Althar tells the lead isn't shown as the person's message.
        assert.isTrue((yield* notices(task.threadId)).some((one) => one.title === 'Done waiting: Check the deployment'))
        const sql = yield* SqlClient.SqlClient
        const said = yield* sql<{
          content: string
        }>`SELECT content FROM thread_items WHERE thread_id = ${task.threadId} AND kind IN ('user_message', 'notice')`
        assert.isFalse(said.some((row) => row.content.includes('external wait resolved')))
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('watches several other PRs, and all mode resumes only after every scoped PR is confirmed merged', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        for (const source of ['first', 'second', 'outside'])
          github.addPullRequest({ path: ['meridian', 'api'], title: source, author: 'ada', source })
        const task = yield* planned(working)
        assert.include(
          yield* callTool(task.access, 'wait_for', {
            reason: 'Merge PRs #1 and #2',
            mode: 'all',
            conditions: [1, 2].map((number) => ({ kind: 'pull_request', repository: 'meridian/api', number, until: 'merged' })),
          }),
          'Althar is watching',
        )
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        github.mergeByHand(1)
        yield* TestClock.adjust(Duration.seconds(31))
        const [oneLeft] = yield* until(
          held(task.taskId),
          (rows) => externalWaitOf(rows[0]?.output ?? null)?.conditions[0]?.seen === 'merged',
        )
        assert.isDefined(oneLeft)
        assert.lengthOf(yield* turns(task.threadId), 1)
        github.mergeByHand(2)
        yield* TestClock.adjust(Duration.seconds(31))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
        assert.lengthOf(github.merged, 0)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('does not wake after Stop, even when its wake-up time passes', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait briefly',
          conditions: [{ kind: 'time', at: new Date(now + 10_000).toISOString() }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
        yield* TestClock.adjust(Duration.seconds(20))
        assert.lengthOf(yield* held(task.taskId), 0)
        assert.lengthOf(yield* turns(task.threadId), 1)
        const card = (yield* (yield* Queries).board(task.projectId)).tasks.find((one) => one.taskId === task.taskId)
        assert.strictEqual(card?.phase, 'stopped')
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('a person’s new instruction cancels the wait before the lead uses its step tools', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait briefly',
          conditions: [{ kind: 'time', at: new Date(now + 60_000).toISOString() }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: task.threadId,
          body: 'Carry on with the task now; there is no need to wait.',
          sender: { kind: 'window' },
        })
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* held(task.taskId), 0)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('stopping the lead directly cancels its wait instead of waking it later', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait briefly',
          conditions: [{ kind: 'time', at: new Date(now + 30_000).toISOString() }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* (yield* Sessions).stop(task.threadId, 'person')
        yield* until(held(task.taskId), (rows) => rows.length === 0)
        yield* TestClock.adjust(Duration.seconds(31))
        assert.lengthOf(yield* turns(task.threadId), 1)
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('a lead at rest let go for its worker to update still waits, and starts again once its wait is over', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait briefly',
          conditions: [{ kind: 'time', at: new Date(now + 60_000).toISOString() }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* letGo(task.threadId)
        const sql = yield* SqlClient.SqlClient
        yield* until(
          sql<{ state: string }>`SELECT state FROM work_items WHERE kind = 'session_ended'`,
          (rows) => rows.length === 1 && rows[0]?.state === 'done',
        )
        assert.lengthOf(yield* held(task.taskId), 1)
        yield* TestClock.adjust(Duration.seconds(61))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('a lead whose session Althar stops, gone quiet twice, still waits; once the person stops it, its wait is over', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait briefly',
          conditions: [{ kind: 'time', at: new Date(now + 60_000).toISOString() }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        const sessions = yield* Sessions
        const sql = yield* SqlClient.SqlClient
        const ends = (count: number) =>
          until(
            sql<{ state: string }>`SELECT state FROM work_items WHERE kind = 'session_ended'`,
            (rows) => rows.length === count && rows.every((row) => row.state === 'done'),
          )
        yield* sessions.stop(task.threadId, 'stall')
        yield* ends(1)
        assert.lengthOf(yield* held(task.taskId), 1)
        yield* sessions.start({ threadId: task.threadId, agentId: 'claude-code' })
        yield* sessions.stop(task.threadId, 'person')
        yield* ends(2)
        assert.lengthOf(yield* held(task.taskId), 0)
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('a socket client’s words leave the wait as it is, though its lead reads them at once', () => {
    const gate = holds()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* planned(repository())
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait briefly',
          conditions: [{ kind: 'time', at: new Date(now + 60_000).toISOString() }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* letGo(task.threadId)
        yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: task.threadId,
          body: 'The backlog is down to three.',
          sender: { kind: 'socket' },
        })
        yield* until(turns(task.threadId), (all) => all[1]?.state === 'completed')
        assert.lengthOf(yield* held(task.taskId), 1)
        yield* TestClock.adjust(Duration.seconds(61))
        yield* ready(task.projectId, task.taskId)
        const said = yield* turns(task.threadId)
        assert.lengthOf(said, 3)
        assert.include(said[1]?.prompt ?? '', 'The backlog is down to three.')
        assert.include(said[2]?.prompt ?? '', 'The external wait resolved: Wait briefly')
      }).pipe(Effect.provide(withQueries(':memory:', { holds: gate }))),
    )
  })

  it.effect('a wait newer words fence, which nothing releases yet, is looked at now and then, never back to back', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    const reads = () => github.calls.filter((one) => one === 'change').length
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Merge PR #1',
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        yield* letGo(task.threadId)
        // Their words, whose taking the wait back never came: noted, which starts nothing, and counted as theirs after.
        yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: task.threadId,
          body: 'Merge it whenever you like.',
          quiet: true,
          note: true,
        })
        const theirs = (yield* Instance).personId
        const sql = yield* SqlClient.SqlClient
        yield* sql`UPDATE user_inputs SET sender_kind = 'window', author_actor_id = ${theirs} WHERE thread_id = ${task.threadId}`
        const before = yield* held(task.taskId)
        for (const looked of [1, 2]) {
          const read = reads()
          yield* TestClock.adjust(Duration.seconds(31))
          yield* until(Effect.sync(reads), (count) => count > read)
          yield* TestClock.adjust(Duration.seconds(5))
          assert.strictEqual(reads(), read + 1, `look ${looked}`)
        }
        assert.deepStrictEqual(yield* held(task.taskId), before)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('a host response arriving after Stop cannot restart the task', () => {
    const gate = holds()
    const { working, bare } = hosted()
    let waitForRead = Effect.void
    const github = makeFakeService({ pushUrl: () => bare, waitsFor: (method) => (method === 'change' ? waitForRead : Effect.void) })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        const entered = yield* Deferred.make<void>()
        const release = yield* Deferred.make<void>()
        waitForRead = Effect.andThen(Deferred.succeed(entered, undefined), Deferred.await(release))
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Merge PR #1',
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* Deferred.await(entered)
        yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
        github.mergeByHand(1)
        yield* Deferred.succeed(release, undefined)
        const sql = yield* SqlClient.SqlClient
        yield* until(
          sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${task.taskId}`,
          (rows) => rows[0]?.state === 'suspended',
        )
        assert.lengthOf(yield* turns(task.threadId), 1)
        assert.lengthOf(yield* held(task.taskId), 0)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('a new instruction during registration prevents the old turn from installing its wait', () => {
    const gate = holds()
    const { working, bare } = hosted()
    let waitForRead = Effect.void
    const github = makeFakeService({ pushUrl: () => bare, waitsFor: (method) => (method === 'change' ? waitForRead : Effect.void) })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        const entered = yield* Deferred.make<void>()
        const release = yield* Deferred.make<void>()
        waitForRead = Effect.andThen(Deferred.succeed(entered, undefined), Deferred.await(release))
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        const result = yield* Deferred.make<string>()
        yield* callTool(task.access, 'wait_for', {
          reason: 'Wait for a review',
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'changed' }],
        }).pipe(
          Effect.flatMap((answer) => Deferred.succeed(result, answer)),
          Effect.forkChild,
        )
        yield* Deferred.await(entered)
        yield* (yield* Sessions).send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: task.threadId,
          body: 'Carry on now; do not wait for the review.',
          sender: { kind: 'window' },
        })
        yield* Deferred.succeed(release, undefined)
        assert.include(yield* Deferred.await(result), 'instruction changed')
        assert.lengthOf(yield* held(task.taskId), 0)
        gate.open('[lead:slowly]')
        yield* ready(task.projectId, task.taskId)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('a removed connection asks for action without treating the target as satisfied', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        const connections = yield* Connections
        const person = (yield* Instance).personId
        const connection = yield* connections.connectToken({ product: 'github', token: 't', actorId: person, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Merge PR #1',
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* connections.remove(connection.id, person)
        yield* TestClock.adjust(Duration.seconds(2))
        const queries = yield* Queries
        const card = yield* until(
          Effect.map(queries.board(task.projectId), (board) => board.tasks.find((one) => one.taskId === task.taskId)),
          (one) => one?.phase === 'waiting',
        )
        assert.strictEqual(card?.phase, 'waiting')
        assert.lengthOf(yield* turns(task.threadId), 1)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('retains a review change in all mode while a second condition is still pending', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        const now = yield* Clock.currentTimeMillis
        yield* callTool(task.access, 'wait_for', {
          reason: 'A review and its time',
          mode: 'all',
          conditions: [
            { kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'changed' },
            { kind: 'time', at: new Date(now + 60_000).toISOString() },
          ],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        github.reviewAs(1, 'dana', 'approved', 'Looks right.')
        yield* TestClock.adjust(Duration.seconds(31))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.conditions[0]?.met === true)
        assert.lengthOf(yield* turns(task.threadId), 1)
        yield* TestClock.adjust(Duration.seconds(31))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('treats absent checks and rate limits as unknown, respects retry time, then wakes on completed checks', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Checks on PR #1',
          timeout_seconds: 300,
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'checks_complete' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        assert.lengthOf(yield* turns(task.threadId), 1)
        const retryAt = new Date((yield* Clock.currentTimeMillis) + 90_000).toISOString()
        github.failNext('checks', 'rate_limited', retryAt)
        yield* TestClock.adjust(Duration.seconds(31))
        const [failed] = yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.error != null)
        assert.isAtLeast(Date.parse(externalWaitOf(failed?.output ?? null)?.nextCheck ?? ''), Date.parse(retryAt))
        const reads = github.calls.filter((one) => one === 'checks').length
        yield* TestClock.adjust(Duration.seconds(30))
        assert.strictEqual(github.calls.filter((one) => one === 'checks').length, reads)
        assert.lengthOf(yield* turns(task.threadId), 1)
        github.setChecks(1, [{ name: 'test', state: 'failed' }])
        yield* TestClock.adjust(Duration.seconds(61))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  for (const outcome of ['merged', 'checks_complete', 'checks_passed'] as const)
    it.effect(`a closed unmerged PR asks the person rather than satisfying ${outcome}`, () => {
      const gate = holds()
      const { working, bare } = hosted()
      const github = makeFakeService({ pushUrl: () => bare })
      github.addRepository(['meridian', 'api'])
      github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada', state: 'closed' })
      return onTestClock(
        Effect.gen(function* () {
          yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
          const task = yield* planned(working)
          yield* callTool(task.access, 'wait_for', {
            reason: 'Merge the backlog',
            conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: outcome }],
          })
          gate.open('[lead:slowly]')
          yield* idle(task.threadId)
          yield* TestClock.adjust(Duration.seconds(2))
          const sql = yield* SqlClient.SqlClient
          const [call] = yield* until(
            sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE task_id = ${task.taskId} AND state = 'open'`,
            (rows) => rows.length === 1,
          )
          assert.include(call?.payload ?? '', 'closed without merging')
          assert.lengthOf(yield* turns(task.threadId), 1)
          assert.lengthOf(yield* held(task.taskId), 0)
        }).pipe(
          Effect.provide(
            withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
          ),
        ),
      )
    })

  it.effect('a merged PR with failed checks does not satisfy a checks-passed wait', () => {
    const gate = holds()
    const { working, bare } = hosted()
    let passing = false
    const github = makeFakeService({ pushUrl: () => bare, checksFor: () => [{ name: 'build', state: passing ? 'passed' : 'failed' }] })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada', state: 'merged', headSha: 'head' })
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Checks to pass',
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'checks_passed' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        const queries = yield* Queries
        const card = yield* until(
          Effect.map(queries.board(task.projectId), (board) => board.tasks.find((one) => one.taskId === task.taskId)),
          (one) => one?.phase === 'ready' || one?.externalWait?.lastCheck != null,
        )
        assert.strictEqual(card?.phase, 'running')
        assert.lengthOf(yield* turns(task.threadId), 1)
        passing = true
        yield* TestClock.adjust(Duration.seconds(31))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('watches checks on the default branch without needing a task-owned PR', () => {
    const gate = holds()
    const { working, bare } = hosted()
    let passing = false
    const github = makeFakeService({
      pushUrl: () => bare,
      checksOn: (ref) => (ref === 'main' ? [{ name: 'build', state: passing ? 'passed' : 'running' }] : []),
    })
    github.addRepository(['meridian', 'api'])
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Main to go green',
          conditions: [{ kind: 'checks', repository: 'meridian/api', ref: 'main', until: 'checks_passed' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        assert.lengthOf(yield* turns(task.threadId), 1)
        passing = true
        yield* TestClock.adjust(Duration.seconds(31))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('an alternative timer wakes on time without reading a rate-limited host early', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        const now = yield* Clock.currentTimeMillis
        github.failNext('change', 'rate_limited', new Date(now + 90_000).toISOString())
        yield* callTool(task.access, 'wait_for', {
          reason: 'The PR or a reminder',
          mode: 'any',
          conditions: [
            { kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' },
            { kind: 'time', at: new Date(now + 10_000).toISOString() },
          ],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.error != null)
        const reads = github.calls.filter((one) => one === 'change').length
        yield* TestClock.adjust(Duration.seconds(10))
        yield* ready(task.projectId, task.taskId)
        assert.strictEqual(github.calls.filter((one) => one === 'change').length, reads)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('an unmet wait reaches its deadline without starting another model turn', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Merge the backlog',
          timeout_seconds: 5,
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(6))
        const sql = yield* SqlClient.SqlClient
        const [call] = yield* until(
          sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE task_id = ${task.taskId} AND state = 'open'`,
          (rows) => rows.length === 1,
        )
        assert.include(call?.payload ?? '', 'Wait expired: Merge the backlog')
        assert.lengthOf(yield* turns(task.threadId), 1)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  it.effect('a wait whose condition came to be by its deadline is met, not expired, though nothing looked meanwhile', () => {
    const gate = holds()
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    return onTestClock(
      Effect.gen(function* () {
        yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
        const task = yield* planned(working)
        yield* callTool(task.access, 'wait_for', {
          reason: 'Merge the backlog',
          timeout_seconds: 5,
          conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' }],
        })
        gate.open('[lead:slowly]')
        yield* idle(task.threadId)
        yield* TestClock.adjust(Duration.seconds(2))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
        github.mergeByHand(1)
        yield* TestClock.adjust(Duration.minutes(3))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(
        Effect.provide(
          withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
        ),
      ),
    )
  })

  /** A lead that waits for a merge for five seconds, on a host that can't be reached while `away` says so. */
  const cutOff = (gate: ReturnType<typeof holds>) => {
    const { working, bare } = hosted()
    const host = { away: false }
    const github = makeFakeService({
      pushUrl: () => bare,
      waitsFor: (method) => {
        if (host.away && method === 'change') github.failNext('change', 'unreachable')
        return Effect.void
      },
    })
    github.addRepository(['meridian', 'api'])
    github.addPullRequest({ path: ['meridian', 'api'], title: 'A change', author: 'ada' })
    const waits = Effect.gen(function* () {
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: (yield* Instance).personId, webUrl: HOST })
      const task = yield* planned(working)
      yield* callTool(task.access, 'wait_for', {
        reason: 'Merge the backlog',
        timeout_seconds: 5,
        conditions: [{ kind: 'pull_request', repository: 'meridian/api', number: 1, until: 'merged' }],
      })
      gate.open('[lead:slowly]')
      yield* idle(task.threadId)
      yield* TestClock.adjust(Duration.seconds(2))
      yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.lastCheck != null)
      host.away = true
      return task
    })
    const layer = withQueries(':memory:', { holds: gate }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })
    return { github, host, layer, waits }
  }
  const asked = (taskId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE task_id = ${taskId} AND state = 'open'`,
    )

  it.effect('a wait past its deadline isn’t over while its host can’t be reached: it is met once it can', () => {
    const gate = holds()
    const { github, host, layer, waits } = cutOff(gate)
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* waits
        github.mergeByHand(1)
        yield* TestClock.adjust(Duration.minutes(30))
        yield* until(held(task.taskId), (rows) => externalWaitOf(rows[0]?.output ?? null)?.unreadSince !== undefined)
        assert.lengthOf(yield* asked(task.taskId), 0)
        host.away = false
        yield* TestClock.adjust(Duration.minutes(15))
        yield* ready(task.projectId, task.taskId)
        assert.lengthOf(yield* turns(task.threadId), 2)
      }).pipe(Effect.provide(layer)),
    )
  })

  it.effect('a wait past its deadline that can’t be read for an hour asks the person, saying so', () => {
    const gate = holds()
    const { layer, waits } = cutOff(gate)
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* waits
        const from = yield* Clock.currentTimeMillis
        while ((yield* asked(task.taskId)).length === 0) {
          const now = yield* Clock.currentTimeMillis
          assert.isBelow(now - from, 70 * 60_000)
          const [step] = yield* held(task.taskId)
          const next = Date.parse(externalWaitOf(step?.output ?? null)?.nextCheck ?? '')
          if (next > now) yield* TestClock.adjust(Duration.millis(next - now))
          else yield* settle()
        }
        assert.isAtLeast((yield* Clock.currentTimeMillis) - from, 60 * 60_000)
        const payload = (yield* asked(task.taskId))[0]?.payload ?? ''
        assert.include(payload, 'Wait over, but Althar couldn’t read whether it was met: Merge the backlog.')
        assert.include(payload, 'Last check: The fake change failed (unreachable)')
        assert.lengthOf(yield* turns(task.threadId), 1)
      }).pipe(Effect.provide(layer)),
    )
  })

  it.effect('keeps a wait and its deadline across a clean restart, then reconciles a condition met while offline', () => {
    const gate = holds()
    const database = join(mkdtempSync(join(tmpdir(), 'althar-wait-')), 'profile.sqlite')
    const keychain = new Map<string, string>()
    return onTestClock(
      Effect.gen(function* () {
        const task = yield* Effect.scoped(
          Effect.gen(function* () {
            const task = yield* planned(repository())
            const at = new Date((yield* Clock.currentTimeMillis) + 10_000).toISOString()
            yield* callTool(task.access, 'wait_for', {
              reason: 'Continue after restart',
              timeout_seconds: 60,
              conditions: [{ kind: 'time', at }],
            })
            gate.open('[lead:slowly]')
            yield* idle(task.threadId)
            const [wait] = yield* held(task.taskId)
            return { ...task, deadline: externalWaitOf(wait?.output ?? null)?.deadline }
          }).pipe(Effect.provide(withQueries(database, { holds: gate }, { keychain }))),
        )
        yield* TestClock.adjust(Duration.seconds(15))
        yield* Effect.scoped(
          Effect.gen(function* () {
            yield* ready(task.projectId, task.taskId)
            assert.lengthOf(yield* held(task.taskId), 0)
            assert.lengthOf(yield* turns(task.threadId), 2)
          }).pipe(Effect.provide(withQueries(database, { holds: gate }, { keychain }))),
        )
      }),
    )
  })
})
