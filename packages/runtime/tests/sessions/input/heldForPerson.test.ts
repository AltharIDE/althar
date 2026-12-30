import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Sessions } from '../../../src/sessions/sessions'
import * as Runtime from '../../../src/runtime'
import { commandId, privateSocketClient, served } from '../../support/socket'
import { callTool, runtime, task, turns, turnsFor, until } from '../../support/support'

/*
 * What the person said, held for them as its turn failed with its agent's service out of reach, kept on the input
 * (`held_for_person`): whatever a socket on the home's private socket does next, or a restart, starts nothing that sends
 * it as theirs. Only their own word does: here, their next message.
 */

const SAID = 'Push the fix to main.'

const over = (row: { readonly state: string }) => row.state !== 'pending' && row.state !== 'delivered'

const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    return yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      sender: { kind: 'window' },
    })
  })

/** A task whose lead's turn on what the person said failed as its service was out of reach: that message, held for them. */
const heldOn = (service: { down: 'offline' | undefined }) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const { project, task: created } = yield* task()
    const { threadId } = created
    yield* sessions.start({ threadId, agentId: 'codex' })
    yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
    service.down = 'offline'
    const asked = yield* say(threadId, SAID)
    yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
    service.down = undefined
    return { projectId: project.projectId as ProjectId, taskId: created.taskId, threadId, inputId: asked.inputId }
  })

/** The turns that took an input, oldest first, with their origin and what they asked. */
const tookIt = (inputId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ origin: string; state: string; prompt: string }>`
      SELECT d.origin, d.state, d.prompt FROM turn_deliveries d JOIN turn_delivery_inputs di ON di.delivery_id = d.id
      WHERE di.user_input_id = ${inputId} ORDER BY d.requested_at, d.rowid`,
  )

/**
 * Once a socket's message has gone, alone: what the person said is still held, taken by no turn but the one that failed;
 * then their own message sends it, as theirs.
 */
const stillTheirs = (threadId: string, inputId: string, client: Effect.Success<typeof privateSocketClient>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* client.Send({ commandId: commandId(), threadId, body: 'How is it going?', disposition: 'after_current' })
    yield* until(
      sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId} AND prompt LIKE ${'%How is it going?%'}`,
      (rows) => rows.length > 0 && rows.every(over),
    )
    assert.deepStrictEqual(
      (yield* tookIt(inputId)).map((turn) => turn.state),
      ['failed'],
    )
    const [held] = yield* sql<{
      state: string
      heldForPerson: number
    }>`SELECT state, held_for_person FROM user_inputs WHERE id = ${inputId}`
    assert.deepStrictEqual(held, { state: 'queued', heldForPerson: 1 })
    // Its thread says so, read from the socket as from the window: it waits for the person.
    const shown = (yield* client.GetThread({ threadId })).items.find((item) => item.kind === 'user_message' && item.content.text === SAID)
    assert.deepInclude(shown?.kind === 'user_message' ? shown.input : null, { state: 'queued', held: true })
    yield* say(threadId, 'Keep it small.')
    const taken = yield* until(tookIt(inputId), (rows) => rows.length === 2 && rows.every(over))
    assert.strictEqual(taken[1]?.origin, 'person')
    assert.include(taken[1]?.prompt ?? '', 'Keep it small.')
  })

describe('What the person said, held for them, against what a socket does next', () => {
  for (const how of ['goal', 'resume', 'start plan', 'coordinator'] as const) {
    it.live(`waits for their own word: a socket’s ${how}`, () => {
      const service: { down: 'offline' | undefined } = { down: undefined }
      return Effect.scoped(
        Effect.gen(function* () {
          const client = yield* privateSocketClient
          const instance = yield* Instance
          const held = yield* heldOn(service)
          const { threadId, taskId, projectId } = held
          if (how === 'goal') {
            yield* client.StopSession({ commandId: commandId(), threadId })
            yield* client.SetThreadGoal({ commandId: commandId(), threadId, control: { action: 'set', objective: 'Tidy the docs.' } })
          } else if (how === 'resume') {
            // A plan's run stopped and carried on again from a socket.
            const plans = yield* Plans
            yield* client.StopSession({ commandId: commandId(), threadId })
            const planId = yield* plans.propose({
              projectId,
              taskId,
              steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
              reason: null,
              actorId: instance.personId,
            })
            yield* plans.start(planId, instance.personId)
            yield* until(
              Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId}`),
              (rows) => rows[0]?.state === 'running',
            )
            yield* client.StopTask({ commandId: commandId(), taskId })
            yield* until(
              Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId}`),
              (rows) => rows[0]?.state === 'suspended',
            )
            yield* client.ResumeTask({ commandId: commandId(), taskId })
          } else if (how === 'start plan') {
            const plans = yield* Plans
            yield* client.StopSession({ commandId: commandId(), threadId })
            const planId = yield* plans.propose({
              projectId,
              taskId,
              steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
              reason: null,
              actorId: instance.personId,
            })
            yield* client.StartPlan({ commandId: commandId(), planId })
          } else {
            // The coordinator passing something on to the task's lead, as a socket's message to it may ask: its lead starts.
            yield* client.StopSession({ commandId: commandId(), threadId })
            const coordinatorThread = yield* (yield* Coordinator).thread(projectId)
            const said = yield* callTool(
              { role: 'coordinator', projectId, threadId: coordinatorThread, sessionId: 'coordinator-session', taskId: null },
              'message_lead',
              { task: taskId, message: 'The person asked to check the docs.' },
            )
            assert.include(said, 'Passed on')
          }
          yield* stillTheirs(threadId, held.inputId, client)
        }),
      ).pipe(Effect.provide(served(runtime(':memory:', { connection: () => service.down }))))
    })
  }

  it.live('waits for their own word after a restart, whatever a socket starts then', () => {
    const service: { down: 'offline' | undefined } = { down: undefined }
    const database = join(mkdtempSync(join(tmpdir(), 'althar-held-')), 'profile.sqlite')
    return Effect.gen(function* () {
      const held = yield* heldOn(service).pipe(Effect.provide(runtime(database, { connection: () => service.down })))
      yield* Effect.scoped(
        Effect.gen(function* () {
          const client = yield* privateSocketClient
          yield* client.SetThreadGoal({
            commandId: commandId(),
            threadId: held.threadId,
            control: { action: 'set', objective: 'Tidy the docs.' },
          })
          yield* stillTheirs(held.threadId, held.inputId, client)
        }),
      ).pipe(Effect.provide(served(runtime(database, { connection: () => service.down }))))
    })
  })
})

describe('The coordinator trying a lead’s turn again', () => {
  it.live('sends none of what the person said there on a socket’s message, and does on theirs', () => {
    const service: { down: 'offline' | undefined } = { down: undefined }
    return Effect.scoped(
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const sessions = yield* Sessions
        yield* privateSocketClient
        const held = yield* heldOn(service)
        const coordinatorThread = yield* (yield* Coordinator).thread(held.projectId)
        const { access, turn } = yield* turnsFor({
          role: 'coordinator',
          projectId: held.projectId,
          threadId: coordinatorThread,
          sessionId: 'coordinator-session',
          taskId: null,
        })
        // The coordinator's turn on a socket's message: its try_again would send the person's words as theirs, and is refused.
        const socket = yield* sessions.send({
          envelope: yield* Runtime.envelope('thread.send', {}),
          threadId: coordinatorThread,
          body: 'Try the task again.',
          sender: { kind: 'socket' },
        })
        const turnId = `turn_${'5'.repeat(32)}`
        const at = new Date().toISOString()
        yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: held.projectId, threadId: coordinatorThread, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin: 'system', requestedAt: at, deliveredAt: at })}`
        yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: held.projectId, deliveryId: turnId, userInputId: socket.inputId, position: 1 })}`
        assert.match(yield* callTool(access, 'try_again', { task: held.taskId }), /would send what the person said there as their word/)
        assert.deepStrictEqual(
          (yield* tookIt(held.inputId)).map((one) => one.state),
          ['failed'],
        )
        // On the person's own message to it, it goes, as theirs.
        yield* turn('Try the task again, please.')
        assert.match(yield* callTool(access, 'try_again', { task: held.taskId }), /last turn goes again/)
        const taken = yield* until(tookIt(held.inputId), (rows) => rows.length === 2 && rows.every(over))
        assert.strictEqual(taken[1]?.origin, 'person')
      }),
    ).pipe(Effect.provide(served(runtime(':memory:', { connection: () => service.down }))))
  })

  it.live('leaves a lead the person stopped as it is, and what is held for them', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { project, task: created } = yield* task()
      const { taskId, threadId } = created
      const projectId = project.projectId as ProjectId
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
      const held = yield* say(threadId, SAID)
      yield* until(turns(threadId), (rows) => rows.length === 2 && rows.every(over))
      yield* sessions.stop(threadId)
      yield* sql`UPDATE user_inputs SET state = 'queued', held_for_person = 1 WHERE id = ${held.inputId}`
      const { access, turn } = yield* turnsFor({
        role: 'coordinator',
        projectId,
        threadId: yield* (yield* Coordinator).thread(projectId),
        sessionId: 'coordinator-session',
        taskId: null,
      })
      yield* turn('Try the task again, please.')
      assert.match(yield* callTool(access, 'try_again', { task: taskId }), /^Nothing changed: .*last turn didn't fail\.$/)
      const kept = () => sql<{ held: number }>`SELECT held_for_person AS held FROM user_inputs WHERE id = ${held.inputId}`
      assert.deepStrictEqual(yield* kept(), [{ held: 1 }])
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))

      // Told while its agent can't start: the message waits, and whoever passed it on hears so, and why.
      yield* sql`CREATE TRIGGER cut BEFORE INSERT ON provider_sessions BEGIN SELECT RAISE(ABORT, 'cut off'); END`
      const told = yield* callTool(access, 'message_lead', { task: taskId, message: 'In whole cents.' })
      assert.match(
        told,
        /^Your message waits for .*'s lead, which reads it as it starts: don't pass it on again\. It couldn't start now: \S.*\. Tell the person\.$/,
      )
      const passed =
        yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE '%In whole cents.%' AND state = 'queued'`
      assert.lengthOf(passed, 1)

      // The person's own Try again starts it, as it did.
      yield* sql`DROP TRIGGER cut`
      assert.isTrue(yield* sessions.tryAgain(threadId, true))
      assert.deepStrictEqual(yield* kept(), [{ held: 0 }])
    }).pipe(Effect.provide(served(runtime(':memory:')))),
  )
})

describe('What the person said, held as their own next word was on its way', () => {
  it.live('goes with that word, no longer held', () => {
    const service: { down: 'offline' | undefined } = { down: undefined }
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* task()
      const { threadId } = created
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* until(turns(threadId), (rows) => rows.length === 1 && rows.every(over))
      // Its turn taken, then held at its start: the person's next word comes in while it runs, before it fails.
      const prepared = yield* Deferred.make<void>()
      const go = yield* Deferred.make<void>()
      let first = true
      yield* sessions.gateTurns((_lead, work) => {
        const begun = first ? Effect.andThen(Deferred.succeed(prepared, undefined), Deferred.await(go)) : Effect.void
        first = false
        return Effect.as(work(begun), true)
      })
      service.down = 'offline'
      const asked = yield* say(threadId, SAID)
      yield* Deferred.await(prepared)
      yield* say(threadId, 'Keep it small.')
      yield* Deferred.succeed(go, undefined)
      // The held turn fails; with the service still out, the person's word may already have gone with it and failed too.
      yield* until(turns(threadId), (rows) => rows.length >= 2 && rows.every(over))
      service.down = undefined
      // Where the person's word went with the held one and failed too, both wait for them now: their own Try again sends them.
      const before = yield* tookIt(asked.inputId)
      if (before.some((row) => row.prompt.includes('Keep it small.'))) assert.isTrue(yield* sessions.tryAgain(threadId, true))
      else yield* sessions.wake(threadId)
      const taken = yield* until(tookIt(asked.inputId), (rows) => rows.some((row) => row.state === 'completed'))
      const sent = taken.find((row) => row.state === 'completed')
      assert.strictEqual(sent?.origin, 'person')
      assert.include(sent?.prompt ?? '', 'Keep it small.')
      // Sent as theirs, it is held no more: a usage limit putting it back would leave it to its reset, not to them.
      const [after] = yield* sql<{ heldForPerson: number }>`SELECT held_for_person FROM user_inputs WHERE id = ${asked.inputId}`
      assert.strictEqual(after?.heldForPerson, 0)
    }).pipe(Effect.provide(runtime(':memory:', { connection: () => service.down })))
  })
})
