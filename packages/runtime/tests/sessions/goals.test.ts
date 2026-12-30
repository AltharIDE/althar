import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { holds } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Projects } from '../../src/workspace/projects/projects'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { controlGoal, goalLine, pauseGoal, readGoal } from '../../src/sessions/threadGoals'
import { callTool, repository, runtime, turns, until } from '../support/support'

const newTask = (scratch = false) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Verify the migration',
      draft: true,
      plain: true,
      ...(scratch ? { shelf: 'scratch' as const } : {}),
    })
    return { ...task, projectId: project.projectId }
  })

const objective = 'Verify the migration [lead:slowly]'
const lead = { agentId: 'codex' }
const setGoal = (threadId: string) => controlGoal(threadId, { action: 'set', objective }, 'window', lead)

const liveGoal = (threadId: string, except: string | null = null) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [turn] = yield* until(
      sql<{ id: string; sessionId: string; prompt: string; model: string | null }>`
        SELECT id, provider_session_id AS session_id, prompt, model FROM turn_deliveries
        WHERE thread_id = ${threadId} AND goal_round = 1 AND state = 'delivered'
          AND (provider_session_id <> ${except} OR ${except} IS NULL)`,
      (found) => found.length > 0,
    )
    return turn
  })

describe('thread goals', () => {
  it.live('keeps a goal as the socket’s once a socket changes it in any way, and as it was after the person’s pause or resume', () =>
    Effect.gen(function* () {
      const { threadId } = yield* newTask()
      const sql = yield* SqlClient.SqlClient
      const setBy = Effect.map(
        sql<{ setBy: string | null }>`SELECT set_by FROM thread_goals WHERE thread_id = ${threadId}`,
        ([row]) => row?.setBy,
      )
      yield* controlGoal(threadId, { action: 'set', objective: 'Verify the migration' }, 'window')
      assert.strictEqual(yield* setBy, 'window')
      // The person's own pause and resume leave it theirs.
      yield* controlGoal(threadId, { action: 'pause' }, 'window')
      yield* controlGoal(threadId, { action: 'resume' }, 'window')
      assert.strictEqual(yield* setBy, 'window')
      // A goal the person paused that a socket resumes goes on as the socket's, never as theirs, and stays so.
      yield* controlGoal(threadId, { action: 'pause' }, 'window')
      yield* controlGoal(threadId, { action: 'resume' }, 'socket')
      assert.strictEqual(yield* setBy, 'socket')
      yield* controlGoal(threadId, { action: 'pause' }, 'window')
      yield* controlGoal(threadId, { action: 'resume' }, 'window')
      assert.strictEqual(yield* setBy, 'socket')
      // The person's own words make it theirs again; a socket's pause makes it the socket's.
      yield* controlGoal(threadId, { action: 'edit', objective: 'Verify the migration on staging' }, 'paired_device')
      assert.strictEqual(yield* setBy, 'paired_device')
      yield* controlGoal(threadId, { action: 'pause' }, 'socket')
      assert.strictEqual(yield* setBy, 'socket')
    }).pipe(Effect.provide(runtime()), Effect.scoped),
  )

  it.live('reads a socket’s goal as another connection’s, and the window’s, a paired device’s and an older one as the person’s', () =>
    Effect.gen(function* () {
      const { threadId } = yield* newTask()
      const sql = yield* SqlClient.SqlClient
      const setBy = Effect.map(readGoal(threadId), (goal) => goal?.setBy)
      yield* controlGoal(threadId, { action: 'set', objective: 'Verify the migration' }, 'socket')
      assert.strictEqual(yield* setBy, 'anotherConnection')
      // What the person's own change gives back reads so too, as the window shows it.
      const { goal } = yield* controlGoal(threadId, { action: 'edit', objective: 'Verify the migration on staging' }, 'window')
      assert.strictEqual(goal?.setBy, 'person')
      assert.strictEqual(yield* setBy, 'person')
      yield* controlGoal(threadId, { action: 'edit', objective: 'Verify the migration everywhere' }, 'paired_device')
      assert.strictEqual(yield* setBy, 'person')
      // One set before who set it was kept is the person's.
      yield* sql`UPDATE thread_goals SET set_by = NULL WHERE thread_id = ${threadId}`
      assert.strictEqual(yield* setBy, 'person')
    }).pipe(Effect.provide(runtime()), Effect.scoped),
  )

  it.live('starts the next goal round on a full lead without compacting first', () => {
    const gate = holds()
    return Effect.gen(function* () {
      const { threadId } = yield* newTask()
      const sessions = yield* Sessions
      yield* sessions.start({ threadId, ...lead })
      const [first] = yield* until(turns(threadId), (rows) => rows[0]?.state === 'completed')
      const body = 'What has passed so far? [context:85]'
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body })
      yield* until(turns(threadId), (rows) => rows[1]?.state === 'completed')

      const { goal } = yield* setGoal(threadId)
      yield* sessions.kickGoal(threadId, goal?.revision ?? 0, lead)
      const round = yield* liveGoal(threadId)
      const log = yield* turns(threadId)
      assert.lengthOf(log, 3)
      assert.strictEqual(round?.sessionId, first?.providerSessionId)
      assert.include(round?.prompt ?? '', objective)
      assert.strictEqual((yield* readGoal(threadId))?.rounds, 1)
      yield* controlGoal(threadId, { action: 'pause' }, 'window')
      gate.open('[lead:slowly]')
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate })), Effect.scoped)
  })

  it.live('recovers a goal accepted before its first lead could start', () => {
    const database = join(mkdtempSync(join(tmpdir(), 'althar-cold-goal-')), 'home.sqlite')
    const gate = holds()
    return Effect.gen(function* () {
      const threadId = yield* Effect.gen(function* () {
        const task = yield* newTask()
        yield* setGoal(task.threadId)
        return task.threadId
      }).pipe(Effect.provide(runtime(database, { holds: gate })), Effect.scoped)
      yield* Effect.gen(function* () {
        const turn = yield* liveGoal(threadId)
        assert.include(turn?.prompt ?? '', objective)
        assert.strictEqual((yield* readGoal(threadId))?.rounds, 1)
        yield* controlGoal(threadId, { action: 'pause' }, 'window')
        gate.open('[lead:slowly]')
      }).pipe(Effect.provide(runtime(database, { holds: gate })), Effect.scoped)
    })
  })

  it.live('carries its objective, progress and used rounds across runtime shutdown and restart', () => {
    const database = join(mkdtempSync(join(tmpdir(), 'althar-goal-restart-')), 'home.sqlite')
    const gate = holds()
    return Effect.gen(function* () {
      const { task, sessionId } = yield* Effect.gen(function* () {
        const task = yield* newTask()
        const { goal } = yield* setGoal(task.threadId)
        yield* (yield* Sessions).kickGoal(task.threadId, goal?.revision ?? 0, lead)
        const before = yield* liveGoal(task.threadId)
        const sessionId = before?.sessionId ?? ''
        assert.include(
          yield* callTool(
            { role: 'lead', projectId: task.projectId, taskId: task.taskId, threadId: task.threadId, sessionId },
            'report_goal',
            { turn: before?.id, status: 'progress', detail: 'The local migration passed. Staging remains.' },
          ),
          'Goal progress recorded',
        )
        return { task, sessionId }
      }).pipe(Effect.provide(runtime(database, { holds: gate })), Effect.scoped)
      yield* Effect.gen(function* () {
        const after = yield* liveGoal(task.threadId, sessionId)
        const goal = yield* readGoal(task.threadId)
        assert.strictEqual(goal?.status, 'active')
        assert.strictEqual(goal?.progress, 'The local migration passed. Staging remains.')
        assert.strictEqual(goal?.rounds, 2)
        assert.include(after?.prompt ?? '', goal?.progress ?? 'missing progress')
        assert.include(
          yield* callTool(
            { role: 'lead', projectId: task.projectId, taskId: task.taskId, threadId: task.threadId, sessionId: after?.sessionId ?? '' },
            'report_goal',
            { turn: after?.id, status: 'complete', detail: 'Both local and staging migrations passed.' },
          ),
          'evidence recorded',
        )
        gate.open('[lead:slowly]')
        assert.strictEqual((yield* readGoal(task.threadId))?.status, 'complete')
      }).pipe(Effect.provide(runtime(database, { holds: gate })), Effect.scoped)
    })
  })

  it.live('treats a goal as the first instruction in an aside and can report a blocker', () => {
    const gate = holds()
    return Effect.gen(function* () {
      const task = yield* newTask(true)
      const sessions = yield* Sessions
      yield* sessions.start({ threadId: task.threadId, ...lead })
      const chosen = { ...lead, model: 'small' }
      const { goal } = yield* controlGoal(task.threadId, { action: 'set', objective }, 'window', chosen)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, chosen)
      const live = yield* liveGoal(task.threadId)
      assert.include(live?.prompt ?? '', objective)
      assert.strictEqual(live?.model, 'small')
      const report = (input: Record<string, unknown>) =>
        callTool(
          {
            role: 'lead',
            projectId: task.projectId,
            taskId: task.taskId,
            threadId: task.threadId,
            sessionId: live?.sessionId ?? '',
          },
          'report_goal',
          input,
        )
      assert.include(yield* report({ turn: live?.id, status: 'blocked', detail: ' ' }), 'short report')
      assert.include(yield* report({ turn: 'old-turn', status: 'blocked', detail: 'Need staging access.' }), 'no longer holds')
      assert.include(yield* report({ turn: live?.id, status: 'blocked', detail: 'Need staging access.' }), 'Goal blocker recorded')
      gate.open('[lead:slowly]')
      assert.include(yield* readGoal(task.threadId), { status: 'blocked', detail: 'Need staging access.', rounds: 1 })
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate })), Effect.scoped)
  })

  it.live('starts only the replacement goal after the previous revision changed during first launch', () => {
    let asked: () => void = () => undefined
    const starting = new Promise<void>((resolve) => (asked = resolve))
    let finishStartup: () => void = () => undefined
    const launch = new Promise<void>((resolve) => (finishStartup = resolve))
    const gate = holds()
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const first = yield* setGoal(task.threadId)
      yield* sessions.kickGoal(task.threadId, first.goal?.revision ?? 0, lead)
      yield* Effect.promise(() => starting)
      const newer = yield* controlGoal(task.threadId, { action: 'edit', objective: 'Verify production [lead:slowly]' }, 'window')
      yield* sessions.kickGoal(task.threadId, newer.goal?.revision ?? 0)
      finishStartup()

      const live = yield* liveGoal(task.threadId)
      assert.include(live?.prompt ?? '', 'Verify production')
      assert.notInclude(live?.prompt ?? '', objective)
      assert.include(yield* readGoal(task.threadId), { status: 'active', rounds: 1 })
      gate.open('[lead:slowly]')
    }).pipe(
      Effect.ensuring(Effect.sync(finishStartup)),
      Effect.provide(
        runtime(
          ':memory:',
          { holds: gate },
          {
            each: {
              codex: {
                beforeNewSession: () => {
                  asked()
                  return launch
                },
              },
            },
          },
        ),
      ),
      Effect.scoped,
    )
  })

  it.live('shows a disconnected goal as blocked and resumes it on a new session', () => {
    const gate = holds()
    const connections: Array<{ readonly close: () => void }> = []
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const { goal } = yield* setGoal(task.threadId)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, lead)
      const before = yield* liveGoal(task.threadId)
      connections[0]?.close()
      const blocked = yield* until(readGoal(task.threadId), (goal) => goal?.status === 'blocked')
      assert.include(blocked, { rounds: 1 })
      const resumed = yield* controlGoal(task.threadId, { action: 'resume' }, 'window')
      yield* sessions.kickGoal(task.threadId, resumed.goal?.revision ?? 0)
      const after = yield* liveGoal(task.threadId, before?.sessionId)
      assert.notStrictEqual(before?.sessionId, after?.sessionId)
      assert.include(yield* readGoal(task.threadId), { status: 'active', rounds: 2 })
      gate.open('[lead:slowly]')
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate, sessionControls: (controls) => connections.push(controls) })), Effect.scoped)
  })

  it.live('goes on with a goal resumed as its lead stops, once that has gone', () => {
    const gate = holds()
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      // Its turn is claimed and yet to go out, so the stop waits on it.
      const [ready, go] = [yield* Deferred.make<void>(), yield* Deferred.make<void>()]
      yield* sessions.gateTurns((_lead, work) =>
        Effect.as(work(Effect.andThen(Deferred.succeed(ready, undefined), Deferred.await(go))), true),
      )
      const { goal } = yield* setGoal(task.threadId)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, lead)
      yield* Deferred.await(ready)
      // As Stop in the window does (api/sessions.ts).
      yield* pauseGoal(task.threadId)
      const stop = yield* Effect.forkChild(sessions.stop(task.threadId))
      const [asked] = yield* until(
        sql<{ sessionId: string }>`SELECT aggregate_id AS session_id FROM record_events WHERE type = 'provider_session.stop_requested'`,
        (rows) => rows.length === 1,
      )
      const resumed = yield* controlGoal(task.threadId, { action: 'resume' }, 'window')
      yield* sessions.kickGoal(task.threadId, resumed.goal?.revision ?? 0)
      // Read behind what the lead's waking reads, so it has looked at the goal and at who is there by then.
      for (let read = 0; read < 5; read++) yield* readGoal(task.threadId)
      assert.isTrue(Option.isSome(yield* sessions.running(task.threadId)), 'it still stops')
      yield* Deferred.succeed(go, undefined)
      yield* Fiber.join(stop)
      yield* liveGoal(task.threadId, asked?.sessionId)
      assert.include(yield* readGoal(task.threadId), { status: 'active' })
      gate.open('[lead:slowly]')
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate }, { stopGrace: Duration.seconds(30) })), Effect.scoped)
  })

  it.live('resumes after a transient provider failure on an automatic turn', () => {
    const service: { down: 'offline' | undefined } = { down: 'offline' }
    const gate = holds()
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const { goal } = yield* setGoal(task.threadId)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, lead)
      const blocked = yield* until(readGoal(task.threadId), (goal) => goal?.status === 'blocked')
      assert.include(blocked, { rounds: 1, detail: 'The agent could not continue. Resume the goal to try again.' })
      const [failed] = yield* turns(task.threadId)
      assert.strictEqual(failed?.errorClass, 'transient')

      service.down = undefined
      const resumed = yield* controlGoal(task.threadId, { action: 'resume' }, 'window')
      yield* sessions.kickGoal(task.threadId, resumed.goal?.revision ?? 0)
      const live = yield* liveGoal(task.threadId)
      assert.strictEqual(live?.sessionId, failed?.providerSessionId)
      assert.include(yield* readGoal(task.threadId), { status: 'active', rounds: 2 })
      yield* controlGoal(task.threadId, { action: 'pause' }, 'window')
      gate.open('[lead:slowly]')
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate, connection: () => service.down })), Effect.scoped)
  })

  it.live('gives a queued message priority and rejects its goal report after an edit', () => {
    const gate = holds()
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const body = 'Check the local result first. [lead:slowly]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { body }),
        threadId: task.threadId,
        body,
        sender: { kind: 'window' },
        disposition: 'after_current',
      })
      const { goal } = yield* setGoal(task.threadId)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, lead)
      const [turn] = yield* until(turns(task.threadId), ([turn]) => turn?.state === 'delivered')
      assert.include(turn?.prompt ?? '', body)
      assert.include(turn?.prompt ?? '', 'Prioritize the person’s latest message')
      assert.strictEqual((yield* readGoal(task.threadId))?.rounds, 0)

      const updated = yield* controlGoal(task.threadId, { action: 'edit', objective: 'Verify production instead' }, 'window')
      assert.isUndefined(updated.stopping)
      assert.include(
        yield* callTool(
          {
            role: 'lead',
            projectId: task.projectId,
            taskId: task.taskId,
            threadId: task.threadId,
            sessionId: turn?.providerSessionId ?? '',
          },
          'report_goal',
          { turn: turn?.id, status: 'complete', detail: 'Local verification passed.' },
        ),
        'no longer holds',
      )
      assert.include(yield* readGoal(task.threadId), { objective: 'Verify production instead', status: 'active', rounds: 0, detail: null })
      yield* controlGoal(task.threadId, { action: 'pause' }, 'window')
      gate.open('[lead:slowly]')
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate })), Effect.scoped)
  })

  it.live('says the latest message is the person’s only where they sent it, and a socket’s goal as none of theirs', () => {
    const gate = holds()
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const body = 'Check the local result first. [lead:slowly]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { body }),
        threadId: task.threadId,
        body,
        sender: { kind: 'socket' },
        disposition: 'after_current',
      })
      const { goal } = yield* controlGoal(task.threadId, { action: 'set', objective }, 'socket', lead)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, lead)
      const [turn] = yield* until(turns(task.threadId), ([turn]) => turn?.state === 'delivered')
      assert.include(turn?.prompt ?? '', 'Prioritize the latest message and keep this goal in view.')
      assert.include(turn?.prompt ?? '', 'An Althar goal was set through the local socket')
      assert.notInclude(turn?.prompt ?? '', 'person’s latest message')
      assert.notInclude(turn?.prompt ?? '', 'The person set')
      yield* controlGoal(task.threadId, { action: 'pause' }, 'window')
      gate.open('[lead:slowly]')
    }).pipe(Effect.provide(runtime(':memory:', { holds: gate })), Effect.scoped)
  })

  it.live('takes back a prepared goal turn before dispatch when the goal is cleared', () => {
    const prompts: string[] = []
    return Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const prepared = yield* Deferred.make<void>()
      const release = yield* Deferred.make<void>()
      yield* sessions.gateTurns((_lead, work) =>
        Effect.as(work(Effect.andThen(Deferred.succeed(prepared, undefined), Deferred.await(release))), true),
      )
      const { goal } = yield* setGoal(task.threadId)
      yield* sessions.kickGoal(task.threadId, goal?.revision ?? 0, lead)
      yield* Deferred.await(prepared)
      const [pending] = yield* turns(task.threadId)
      assert.strictEqual(pending?.state, 'pending')
      assert.strictEqual((yield* readGoal(task.threadId))?.rounds, 0)

      const cleared = yield* controlGoal(task.threadId, { action: 'clear' }, 'window')
      assert.strictEqual(cleared.stopping, pending?.id)
      const turnId = pending?.id ?? ''
      assert.isNotEmpty(turnId)
      yield* sessions.cancelGoalRound(task.threadId, turnId)
      yield* Deferred.succeed(release, undefined)
      yield* until(turns(task.threadId), ([turn]) => turn?.state === 'interrupted')
      assert.isEmpty(prompts)
      assert.isNull(yield* readGoal(task.threadId))
    }).pipe(Effect.provide(runtime(':memory:', { promptAsked: (prompt) => void prompts.push(prompt) })), Effect.scoped)
  })

  it.live('explains why an unstarted goal needs a lead and why a chosen lead failed to start', () =>
    Effect.gen(function* () {
      const task = yield* newTask()
      const sessions = yield* Sessions
      const state = readGoal(task.threadId)
      const first = yield* controlGoal(task.threadId, { action: 'set', objective }, 'window')
      yield* sessions.kickGoal(task.threadId, first.goal?.revision ?? 0)
      assert.include(yield* until(state, (goal) => goal?.status === 'blocked'), {
        rounds: 0,
        detail: 'Choose a lead, then resume the goal.',
      })

      const resumed = yield* controlGoal(task.threadId, { action: 'resume' }, 'window', lead)
      yield* sessions.kickGoal(task.threadId, resumed.goal?.revision ?? 0, lead)
      assert.include(yield* until(state, (goal) => goal?.status === 'blocked'), {
        rounds: 0,
        detail: 'The lead could not start. Check its connection and resume the goal.',
      })
    }).pipe(
      Effect.provide(
        runtime(':memory:', {}, { each: { codex: { beforeNewSession: () => Promise.reject(new Error('Startup failed.')) } } }),
      ),
      Effect.scoped,
    ),
  )
})

describe('what the thread says of a goal changed', () => {
  const goal = {
    revision: 1,
    objective: 'Ship it',
    status: 'active' as const,
    rounds: 0,
    roundLimit: 12,
    progress: null,
    detail: null,
    waiting: false,
  }
  it('says a goal set, replaced, changed, paused, resumed and cleared, as the person’s', () => {
    for (const by of ['window', 'paired_device'] as const) {
      assert.strictEqual(goalLine({ action: 'set', objective: ' Ship it ' }, null, goal, by), 'You set a goal: Ship it')
      assert.strictEqual(goalLine({ action: 'set', objective: 'Ship it' }, goal, goal, by), 'You replaced the goal: Ship it')
      assert.strictEqual(goalLine({ action: 'edit', objective: 'Ship it today' }, goal, null, by), 'You changed the goal: Ship it today')
      assert.strictEqual(goalLine({ action: 'pause' }, goal, goal, by), 'You paused the goal.')
      assert.strictEqual(goalLine({ action: 'resume' }, goal, goal, by), 'You resumed the goal.')
      assert.strictEqual(goalLine({ action: 'clear' }, goal, null, by), 'You cleared the goal.')
    }
  })

  it('says one a socket changed as another connection’s, which nothing here tells from an agent’s', () => {
    const by = 'socket'
    assert.strictEqual(
      goalLine({ action: 'set', objective: ' Ship it ' }, null, goal, by),
      'A goal was set from another connection: Ship it',
    )
    assert.strictEqual(
      goalLine({ action: 'set', objective: 'Ship it' }, goal, goal, by),
      'The goal was replaced from another connection: Ship it',
    )
    assert.strictEqual(
      goalLine({ action: 'edit', objective: 'Ship it today' }, goal, null, by),
      'The goal was changed from another connection: Ship it today',
    )
    assert.strictEqual(goalLine({ action: 'pause' }, goal, goal, by), 'The goal was paused from another connection.')
    assert.strictEqual(goalLine({ action: 'resume' }, goal, goal, by), 'The goal was resumed from another connection.')
    assert.strictEqual(goalLine({ action: 'clear' }, goal, null, by), 'The goal was cleared from another connection.')
  })
})
