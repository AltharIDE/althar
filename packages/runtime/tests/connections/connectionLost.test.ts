import type { ProjectId } from '@althar/domain'
import { isoAfter } from '@althar/testing'
import { type FakeAgentOptions, holds, recorded, scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connectivity } from '../../src/connections/connectivity'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { Runs } from '../../src/workflow/runs/runs'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { items, repository, runtime, until } from '../support/support'

/*
 * A step whose connection fails (ADR-060), from what the agents really said
 * when theirs did (provider-adapters/src/testing/recorded.ts): it isn't a
 * missing report, so it is never reminded. Offline, or its service out of
 * reach, the step waits for the connection and carries on by itself once the
 * computer is back and the service answers; a service that answers and keeps
 * failing is tried again after growing pauses, and then the step needs the
 * person. While the computer is offline, new work waits rather than start.
 */

/** Where the fake agents' connection, and their services, stand: as each test sets them. */
const connection = () => {
  const state: { down: 'offline' | 'server' | 'waits' | undefined; answers: boolean } = { down: undefined, answers: true }
  const layer = Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        { connection: () => state.down },
        {
          connectivity: {
            answers: () => Effect.sync(() => state.answers),
            pauses: [Duration.millis(30), Duration.millis(60), Duration.millis(90)],
            every: Duration.millis(50),
          },
        },
      ),
    ),
  )
  return { state, layer }
}

/** A task planned on its lead alone, which finishes its step whenever it is told to, started now. */
const planned = (agentId: string) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const projects = yield* Projects
    const instance = yield* Instance
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Retry the checkout',
      description: 'Fix the heading. [lead:finish]',
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId, model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    return { projectId: project.projectId, ...task }
  })

/** The task's Implement attempt, once it stands as asked: where it stands, why it is held, and what it keeps. */
const implementOf = (taskId: string, stands: (attempt: { state: string; holdReason: string | null }) => boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [attempt] = yield* until(
      sql<{ state: string; holdReason: string | null; output: string | null }>`
        SELECT a.state, a.hold_reason, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${taskId} AND n.node_key = 'implement' ORDER BY a.admitted_at DESC LIMIT 1`,
      (rows) => rows[0] !== undefined && stands(rows[0]),
    )
    return attempt ?? { state: '', holdReason: null, output: null }
  })

const heldForConnection = (attempt: { state: string; holdReason: string | null }) =>
  attempt.state === 'held' && attempt.holdReason === 'agent_unavailable'

/** The task's card, as the coordinator's thread shows it. */
const cardOf = (projectId: string, taskId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' && item.content.taskId === taskId ? [item.content] : []))[0]
  })

/** The thread's turns, oldest first: how each ended, and what it was told. */
const turnsOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; errorClass: string | null; prompt: string | null }>`
      SELECT state, error_class, prompt FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at, rowid`
  })

const stuckCalls = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{
      id: string
      payload: string
    }>`SELECT id, payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck'`
  })

const notices = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [(item.content as { title: string }).title] : [])))

describe('a step whose connection is lost', () => {
  it.live("waits for the connection, unreminded, and carries on by itself once it's back (Claude Code, offline)", () => {
    const { state, layer } = connection()
    return Effect.gen(function* () {
      const connectivity = yield* Connectivity
      // The network goes as the step starts: its turn ends as Claude Code's did, and its service can't be reached.
      state.down = 'offline'
      state.answers = false
      const task = yield* planned('claude-code')
      const held = yield* implementOf(task.taskId, heldForConnection)
      assert.include(JSON.parse(held.output ?? '{}'), { heldFor: 'claude-code', offline: true, tries: 0, service: 'Anthropic' })
      yield* connectivity.set(false)
      // Under way with no agent at work, it continues by itself: up next, not running (ADR-065).
      const [card] = yield* until(
        Effect.map(cardOf(task.projectId, task.taskId), (one) => (one === undefined ? [] : [one])),
        ([one]) => one?.continues === true,
      )
      assert.strictEqual(card?.phase, 'running')
      // Held as soon as Claude Code warned it was reconnecting, or once its turn gave up: with what it said.
      const { failure, ...reconnects } = card?.reconnects ?? { failure: null }
      assert.deepStrictEqual(reconnects, { agentId: 'claude-code', service: 'Anthropic', offline: true, next: null })
      assert.include([recorded.claude.offline.title, 'Reconnecting to Claude, attempt 1 of 10.'], failure)
      assert.include(yield* notices(task.threadId), 'Lost the connection to Anthropic.')
      assert.notInclude(
        yield* notices(task.threadId),
        "Fake claude-code couldn't answer.",
        'the workflow owns this failure; Sessions must not add a second error notice',
      )
      // Waited out a while offline, it is still only waiting: no reminder, no call for the person.
      yield* Effect.sleep(Duration.millis(300))
      assert.lengthOf(yield* turnsOf(task.threadId), 1)
      assert.lengthOf(yield* stuckCalls(task.taskId), 0)
      // Back: the computer says so, and Anthropic answers. The step's turn goes again in the same session, and it finishes.
      state.down = undefined
      state.answers = true
      yield* connectivity.set(true)
      yield* implementOf(task.taskId, (attempt) => attempt.state === 'succeeded')
      const turns = yield* until(turnsOf(task.threadId), (all) => all[1]?.state === 'completed')
      assert.deepStrictEqual(
        turns.map((turn) => turn.state),
        [turns[0]?.state === 'interrupted' ? 'interrupted' : 'failed', 'completed'],
      )
      assert.include(turns[1]?.prompt ?? '', "Your last turn stopped because the connection to your model's service failed.")
      assert.include(yield* notices(task.threadId), 'The connection is back.')
      assert.lengthOf(yield* stuckCalls(task.taskId), 0)
    }).pipe(Effect.provide(layer))
  })

  it.live("stops a turn that waits on a dead connection, and carries on once it's back (Codex, offline)", () => {
    const { state, layer } = connection()
    return Effect.gen(function* () {
      // Codex, offline, says it waits for the network, and its turn never ends: OpenAI's service doesn't answer.
      state.down = 'waits'
      state.answers = false
      const task = yield* planned('codex')
      const held = yield* implementOf(task.taskId, heldForConnection)
      assert.include(JSON.parse(held.output ?? '{}'), { heldFor: 'codex', offline: true, service: 'OpenAI' })
      // The turn that waited is stopped, not left to the stall watch.
      const [first] = yield* until(turnsOf(task.threadId), (turns) => turns[0]?.state === 'interrupted')
      assert.strictEqual(first?.state, 'interrupted')
      state.down = undefined
      state.answers = true
      yield* implementOf(task.taskId, (attempt) => attempt.state === 'succeeded')
      assert.lengthOf(yield* stuckCalls(task.taskId), 0)
    }).pipe(Effect.provide(layer))
  })

  it.live('is tried again after growing pauses while its service answers but keeps failing, and then needs the person', () => {
    const { state, layer } = connection()
    return Effect.gen(function* () {
      // Anthropic answers, with errors: Claude Code's turn ends each time as it did given a 500.
      state.down = 'server'
      const task = yield* planned('claude-code')
      const sql = yield* SqlClient.SqlClient
      const [call] = yield* until(stuckCalls(task.taskId), (calls) => calls.length === 1)
      const stuck = JSON.parse(call?.payload ?? '{}') as { why: string; detail: string | null; service?: string; agentId: string }
      assert.deepStrictEqual(
        [stuck.why, stuck.detail, stuck.service, stuck.agentId],
        ['transient', recorded.claude.serverError.title, 'Anthropic', 'claude-code'],
      )
      // Its first turn and three tries again, after each pause; never reminded.
      assert.deepStrictEqual(
        (yield* turnsOf(task.threadId)).map((turn) => [turn.state, turn.errorClass]),
        Array.from({ length: 4 }, () => ['failed', 'transient']),
      )
      // Each pause said, the person's to read, none of them a call.
      assert.deepStrictEqual(
        (yield* notices(task.threadId)).filter((title) => title.startsWith('Anthropic failed.')),
        [
          'Anthropic failed. Trying again in 0 seconds.',
          'Anthropic failed. Trying again in 0 seconds.',
          'Anthropic failed. Trying again in 0 seconds.',
        ],
      )
      // Try again, once Anthropic is back: the step's turn runs again in the same session, and finishes.
      state.down = undefined
      const runs = yield* Runs
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'retry', agentId: 'claude-code' },
      })
      yield* implementOf(task.taskId, (attempt) => attempt.state === 'succeeded')
      const sessions = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}`
      assert.lengthOf(sessions, 1)
    }).pipe(Effect.provide(layer))
  })

  it.live('keeps new work waiting in Up next while the computer is offline, and starts it once it is back', () => {
    const { layer } = connection()
    return Effect.gen(function* () {
      const connectivity = yield* Connectivity
      yield* connectivity.set(false)
      const task = yield* planned('claude-code')
      const waiting = yield* implementOf(task.taskId, (attempt) => attempt.state === 'held')
      assert.strictEqual(waiting.holdReason, 'machine_busy')
      yield* Effect.sleep(Duration.millis(300))
      assert.lengthOf(yield* turnsOf(task.threadId), 0)
      assert.isTrue((yield* cardOf(task.projectId, task.taskId))?.inLine === true)
      yield* connectivity.set(true)
      yield* implementOf(task.taskId, (attempt) => attempt.state === 'succeeded')
    }).pipe(Effect.provide(layer))
  })
})

describe('a coordinator turn whose connection is lost', () => {
  it.live('ends in its error, keeps what the person said, and sends it again on Try again', () => {
    const { state, layer } = connection()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const sessions = yield* Sessions
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* coordinator.thread(project.projectId)
      // Offline, Claude Code ends the coordinator's turn as it did: the failure only on the prompt's response.
      state.down = 'offline'
      const body = 'What is left on the checkout?'
      yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
      yield* until(turnsOf(threadId), (turns) => turns[0]?.state === 'failed')
      assert.deepStrictEqual(
        (yield* turnsOf(threadId)).map((turn) => [turn.state, turn.errorClass]),
        [['failed', 'transient']],
      )
      // The turn ends in its error, as the chat shows it, with Try again under it.
      const [last] = (yield* items(threadId)).filter((item) => item.kind === 'notice').slice(-1)
      assert.deepInclude(last?.content, {
        severity: 'error',
        title: "Fake claude-code couldn't answer.",
        description: recorded.claude.offline.title,
        failure: 'transient',
      })
      // What the person said waits for it, rather than lost.
      const waiting = yield* sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued'`
      assert.deepStrictEqual(
        waiting.map((input) => input.body),
        [body],
      )
      assert.isTrue((yield* (yield* Queries).coordinator(project.projectId)).retryable)
      // Back, Try again sends it again, to the same session, and it is answered.
      state.down = undefined
      assert.isTrue(yield* sessions.tryAgain(threadId, true))
      const turns = yield* until(turnsOf(threadId), (all) => all[1]?.state === 'completed')
      assert.include(turns[1]?.prompt ?? '', body)
      const kept = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${threadId}`
      assert.lengthOf(kept, 1)
      // Its last turn answered, there is nothing to try again.
      assert.isFalse(yield* sessions.tryAgain(threadId, true))
    }).pipe(Effect.provide(layer))
  })
})

describe('a lead’s turn after its plan whose connection is lost', () => {
  it.live('ends failed with its Try again, its task never following up, and Try again sends it again', () => {
    const controls: Array<Parameters<NonNullable<FakeAgentOptions['sessionControls']>>[0]> = []
    const held = holds()
    const layer = Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { holds: held, sessionControls: (one) => controls.push(one) })))
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const queries = yield* Queries
      // Its plan done, its lead still on it: the person writes to it from the window, a turn outside any step.
      const task = yield* planned('claude-code')
      yield* until(sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${task.taskId}`, ([run]) => run?.state === 'succeeded')
      const [session] = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} AND state = 'active'`
      assert.isDefined(session, 'its lead stays on it after its plan')
      yield* until(
        Effect.map(queries.thread(task.threadId), (snapshot) => [snapshot.task?.phase]),
        ([phase]) => phase === 'ready',
      )
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: scenarios.slow,
        disposition: 'after_current',
        sender: { kind: 'window' },
      })
      yield* until(items(task.threadId), (all) => all.some((item) => item.kind === 'agent_message' && item.content.text === 'Starting'))
      assert.strictEqual((yield* queries.thread(task.threadId)).task?.phase, 'running')
      // Claude Code says the connection to Claude was lost, and ends the turn with it, as on the task this was found on.
      yield* Effect.promise(() => controls.at(-1)!.lose())
      held.open(scenarios.slow)
      const ended = yield* until(turnsOf(task.threadId), (all) => all.at(-1)?.state === 'failed')
      assert.strictEqual(ended.at(-1)?.errorClass, 'transient')
      const notice = yield* until(notices(task.threadId), (all) => all.includes("Fake claude-code couldn't answer."))
      assert.include(notice, "Fake claude-code couldn't answer.")
      // The turn is over, failed: its card and header are the person's again, not following up, and Try again is offered.
      const snapshot = yield* queries.thread(task.threadId)
      assert.isFalse(snapshot.task?.followUp, 'a failed turn is not its lead following up')
      assert.strictEqual(snapshot.task?.phase, 'ready')
      assert.isTrue(snapshot.retryable)
      // What the person said is kept for it, and Try again sends it again, in the same session.
      const count = ended.length
      assert.isTrue(yield* sessions.tryAgain(task.threadId, true))
      const retried = yield* until(turnsOf(task.threadId), (all) => all[count]?.state === 'completed')
      assert.include(retried[count]?.prompt ?? '', scenarios.slow)
      const kept = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}`
      assert.lengthOf(kept, 1)
    }).pipe(Effect.provide(layer))
  })

  it.live(
    'goes by the latest turn of the words kept: one that goes again by itself counts them as asked, a lost connection again doesn’t',
    () => {
      const controls: Array<Parameters<NonNullable<FakeAgentOptions['sessionControls']>>[0]> = []
      const held = holds()
      const layer = Queries.layer.pipe(
        Layer.provideMerge(runtime(':memory:', { holds: held, sessionControls: (one) => controls.push(one) })),
      )
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const sessions = yield* Sessions
        const queries = yield* Queries
        const task = yield* planned('claude-code')
        yield* until(sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${task.taskId}`, ([run]) => run?.state === 'succeeded')
        yield* until(
          Effect.map(queries.thread(task.threadId), (snapshot) => [snapshot.task?.phase]),
          ([phase]) => phase === 'ready',
        )
        yield* sessions.send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: task.threadId,
          body: scenarios.slow,
          disposition: 'after_current',
          sender: { kind: 'window' },
        })
        yield* until(items(task.threadId), (all) => all.some((item) => item.kind === 'agent_message' && item.content.text === 'Starting'))
        yield* Effect.promise(() => controls.at(-1)!.lose())
        held.open(scenarios.slow)
        yield* until(turnsOf(task.threadId), (all) => all.at(-1)?.errorClass === 'transient')
        yield* until(notices(task.threadId), (all) => all.includes("Fake claude-code couldn't answer."))
        assert.isFalse((yield* queries.thread(task.threadId)).task?.followUp)
        // The same words in a later turn that failed again: after it, they wait for whatever that failure waits for. A usage
        // limit's reset, a fresh session for a lost one and a refused prompt each send them again by themselves; a lost
        // connection outside any step waits for the person again.
        const [failed] = yield* sql<{ id: string }>`
        SELECT id FROM turn_deliveries WHERE thread_id = ${task.threadId} AND error_class = 'transient'`
        const followsUp = (errorClass: string, at: string) =>
          Effect.gen(function* () {
            const id = `turn_${crypto.randomUUID().replaceAll('-', '')}`
            yield* sql`INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, error_class,
              state, requested_at, delivered_at, ended_at, origin)
            SELECT ${id}, project_id, thread_id, provider_session_id, controller_generation, ${errorClass}, 'failed', ${at}, ${at}, ${at},
              origin FROM turn_deliveries WHERE id = ${failed?.id ?? ''}`
            yield* sql`INSERT INTO turn_delivery_inputs (project_id, delivery_id, user_input_id, position)
            SELECT project_id, ${id}, user_input_id, position FROM turn_delivery_inputs WHERE delivery_id = ${failed?.id ?? ''}`
            return (yield* queries.thread(task.threadId)).task?.followUp
          })
        assert.isTrue(yield* followsUp('usage_limit', isoAfter(1000)), 'a usage limit after a lost connection')
        assert.isTrue(yield* followsUp('session_lost', isoAfter(2000)), 'a lost session, started afresh')
        assert.isTrue(yield* followsUp('turn_in_progress', isoAfter(3000)), 'a refused prompt, tried again shortly')
        assert.isFalse(yield* followsUp('transient', isoAfter(4000)), 'a lost connection again')
      }).pipe(Effect.provide(layer))
    },
  )
})
