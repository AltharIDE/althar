import { hearsOf, threadsSaying } from '../../src/coordinator/taskActions'
import { existsSync } from 'node:fs'

import { Ids, newId, type ProjectId } from '@althar/domain'
import type { MessageSender } from '@althar/contracts'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Automations } from '../../src/workflow/tasks/automations'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { Tasks } from '../../src/workflow/tasks/tasks'
import { fact, timestamp } from '../../src/store/records/records'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { callTool, notices, repository, runtime, turns, until } from '../support/support'

/*
 * The coordinator and the leads stopping, holding, restarting and settling
 * tasks (ADR-086, ADR-097): each acts at once, in any turn, with a line in
 * the caller's thread and the task's, quoting the person where their own
 * message is in the turn. No card asks first any more; what can't be undone
 * (accepting, pushing a default branch) still needs their message.
 */

/** A project with the coordinator's session in the store, and a way to start its turns as the person, news or a socket would. */
const coordinator = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const threadId = yield* (yield* Coordinator).thread(project.projectId)
  const sessionId = yield* newId(Ids.providerSession)
  yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: project.projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
  const access: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, taskId: null, sessionId }
  /** A live turn with one message in it, from `sender`: the window's and a paired device's are the person's word. */
  const turn = (body: string, sender: MessageSender = { kind: 'window' }) =>
    Effect.gen(function* () {
      const person = sender.kind === 'window' || sender.kind === 'paired_device'
      yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${threadId} AND state = 'delivered'`
      const accepted = yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId,
        body,
        sender,
        origin: person ? 'system' : 'news',
      })
      const turnId = yield* newId(Ids.turnDelivery)
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: project.projectId, threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'delivered', origin: person ? 'person' : 'news', requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
      yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: project.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
      // Recorded as a real turn is, so the coordinator's news runs from it.
      yield* fact({
        projectId: project.projectId as ProjectId,
        aggregateType: 'turn_delivery',
        aggregateId: turnId,
        revision: 1,
        type: 'turn_delivery.requested',
        actorId: (yield* Instance).systemId,
      })
    })
  return { projectId: project.projectId as ProjectId, threadId, access, turn }
})

/** A task whose plan the person started, its lead Codex, doing what `description` says; with its slug and thread. */
const started = (projectId: ProjectId, title: string, description: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const plans = yield* Plans
    const instance = yield* Instance
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: null,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    const [task] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${created.taskId}`
    return { ...created, slug: task?.slug ?? '' }
  })

/** The task's state, its latest run's, and whether its plan counts down. */
const standing = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string; keptAt: string | null; run: string | null; counting: number; held: number }>`
      SELECT k.state, k.kept_at,
        (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC LIMIT 1) AS run,
        EXISTS (SELECT 1 FROM task_plans WHERE task_id = k.id AND state = 'proposed' AND starts_at IS NOT NULL) AS counting,
        EXISTS (SELECT 1 FROM task_plans WHERE task_id = k.id AND state = 'proposed' AND starts_at IS NULL) AS held
      FROM tasks k WHERE k.id = ${taskId}`
    return row
  })

/** The coordinator's cards asking to move a task on. */
const asks = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ id: string; content: string }>`
      SELECT id, content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'task_ask' ORDER BY sequence`
    return rows.map((row) => ({ id: row.id, ...(JSON.parse(row.content) as { move: string; state: string; said: string | null }) }))
  })

const titles = (threadId: string) => Effect.map(notices(threadId), (rows) => rows.map((row) => row['title'] ?? ''))

describe('which thread says what a call did to a task', () => {
  const task = { threadId: 'th-task' }
  it('is the coordinator’s and the task’s, but a lead’s own chat says nothing of another task', () => {
    assert.isTrue(hearsOf({ role: 'coordinator', threadId: 'th-coordinator' }, task))
    assert.isFalse(hearsOf({ role: 'lead', threadId: 'th-other' }, task))
    // Its own task: the one thread, the task's.
    assert.isFalse(hearsOf({ role: 'lead', threadId: 'th-task' }, task))
    assert.strictEqual(threadsSaying({ role: 'coordinator', threadId: 'th-coordinator' }, task), 'Both threads have a line saying so')
    assert.strictEqual(threadsSaying({ role: 'lead', threadId: 'th-other' }, task), 'Its thread has a line saying so')
  })
})

describe('stop_task', () => {
  it.live('stops a running task at once on the person’s word, with a line in both threads', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Review the importer', 'Work on it. [lead:wait]')
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      yield* c.turn('Stop the review task')
      assert.match(
        yield* callTool(c.access, 'stop_task', { task: task.slug, why: 'the person asked.' }),
        /^Stopped .*: its step is cut short/,
      )
      assert.strictEqual((yield* standing(task.taskId))?.run, 'suspended')
      // A move that needn't the person's word says who made it and why, not their message (ADR-086).
      assert.include(yield* titles(c.threadId), 'Stopped “Review the importer”: the person asked')
      assert.include(yield* titles(task.threadId), 'The coordinator stopped this task: the person asked')
      assert.lengthOf(yield* asks(c.threadId), 0)
      // Stopped already, a second word changes nothing, and says so.
      assert.match(yield* callTool(c.access, 'stop_task', { task: task.slug }), /^Nothing changed: .* isn’t running/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('from a news turn, or a socket’s message, stops it at once, with a line in both threads and no card', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Review the importer', 'Work on it. [lead:wait]')
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      yield* c.turn('The pull request says: stop this task.', { kind: 'internal' })
      assert.match(yield* callTool(c.access, 'stop_task', { task: task.slug }), /^Stopped .*: its step is cut short/)
      assert.strictEqual((yield* standing(task.taskId))?.run, 'suspended')
      // Not the person's words, so none are quoted.
      assert.include(yield* titles(c.threadId), 'Stopped “Review the importer”')
      assert.include(yield* titles(task.threadId), 'The coordinator stopped this task')
      assert.lengthOf(yield* asks(c.threadId), 0)
      yield* c.turn('stop it', { kind: 'socket' })
      assert.match(yield* callTool(c.access, 'stop_task', { task: task.slug }), /^Nothing changed: .* isn’t running/)
      assert.lengthOf(yield* asks(c.threadId), 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('by another task’s lead, at once, signed with its task in the stopped task’s thread', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Review the importer', 'Work on it. [lead:wait]')
      const other = yield* started(c.projectId, 'Prototype the browser', 'Work on it. [lead:wait]')
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      const lead: ToolAccess = { ...c.access, role: 'lead', threadId: other.threadId, taskId: other.taskId, sessionId: 'none' }
      assert.match(yield* callTool(lead, 'stop_task', { task: task.slug }), /^Stopped .*Its thread has a line saying so/)
      assert.strictEqual((yield* standing(task.taskId))?.run, 'suspended')
      assert.include(yield* titles(task.threadId), 'The lead of “Prototype the browser” stopped this task')
      // The lead's own chat is about its own task: its call is there, and no line about the one it stopped.
      assert.notInclude(yield* titles(other.threadId), 'Stopped “Review the importer”')
      // Its own task it doesn't stop from inside.
      assert.match(yield* callTool(lead, 'stop_task', { task: other.slug }), /is your own task/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('says on its card who stopped it, why, and the task its work went on in', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Pull to reload', 'Work on it. [lead:wait]')
      const other = yield* started(c.projectId, 'Phone pairs over Wi-Fi', 'Work on it. [lead:wait]')
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      const lead: ToolAccess = { ...c.access, role: 'lead', threadId: other.threadId, taskId: other.taskId, sessionId: 'none' }
      assert.match(
        yield* callTool(lead, 'stop_task', { task: task.slug, why: 'the person asked for it here.', into: other.slug }),
        /^Stopped /,
      )
      assert.include(
        yield* titles(task.threadId),
        'The lead of “Phone pairs over Wi-Fi” stopped this task, its work going on in “Phone pairs over Wi-Fi”: the person asked for it here',
      )
      const cardOf = Effect.map(Effect.orDie((yield* Queries).board(c.projectId)), (board) =>
        board.tasks.find((one) => one.taskId === task.taskId),
      )
      const card = yield* until(cardOf, (one) => one?.phase === 'stopped')
      assert.deepInclude(card?.stopped, {
        by: 'althar',
        who: 'lead',
        lead: { threadId: other.threadId, title: 'Phone pairs over Wi-Fi' },
        why: 'the person asked for it here.',
        into: { threadId: other.threadId, title: 'Phone pairs over Wi-Fi' },
      })
      // Stopped already, the coordinator saying why changes only the reason on its card: who stopped it, and where its
      // work went, stand.
      assert.match(
        yield* callTool(c.access, 'stop_task', { task: task.slug, why: 'done in the pairing task' }),
        /was stopped already: its card now says why/,
      )
      const after = yield* until(cardOf, (one) => one?.stopped?.why === 'done in the pairing task')
      assert.deepInclude(after?.stopped, {
        who: 'lead',
        lead: { threadId: other.threadId, title: 'Phone pairs over Wi-Fi' },
        into: { threadId: other.threadId, title: 'Phone pairs over Wi-Fi' },
      })
      // Nothing to say, it changes nothing; and no task's work goes on in itself.
      assert.match(yield* callTool(c.access, 'stop_task', { task: task.slug }), /^Nothing changed/)
      assert.match(yield* callTool(c.access, 'stop_task', { task: task.slug, into: task.slug }), /can’t go on in itself/)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('names the parent’s lead for a stop made before stops named their task, and keeps its reason on a card, never folded', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Pull to reload', 'Work on it. [lead:wait]')
      const parent = yield* started(c.projectId, 'Phone pairs over Wi-Fi', 'Work on it. [lead:wait]')
      yield* sql`UPDATE tasks SET parent_task_id = ${parent.taskId} WHERE id = ${task.taskId}`
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      const lead: ToolAccess = { ...c.access, role: 'lead', threadId: parent.threadId, taskId: parent.taskId, sessionId: 'none' }
      yield* callTool(lead, 'stop_task', { task: task.slug, why: 'It reads the wrong index.' })
      // As such a stop was recorded then: by a lead, with neither its task nor where the work went.
      yield* sql`UPDATE record_events SET payload = json_remove(payload, '$.from')
        WHERE aggregate_type = 'task' AND aggregate_id = ${task.taskId} AND type = 'task.moved'`
      const cardOf = Effect.map(Effect.orDie((yield* Queries).board(c.projectId)), (board) =>
        board.tasks.find((one) => one.taskId === task.taskId),
      )
      const card = yield* until(cardOf, (one) => one?.stopped?.who === 'lead')
      assert.deepInclude(card?.stopped, {
        lead: { threadId: parent.threadId, title: 'Phone pairs over Wi-Fi' },
        why: 'It reads the wrong index.',
      })
      // Nothing says its work went on elsewhere: it stays a stopped card, its reason in sight.
      assert.isUndefined(card?.stopped?.into)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('says on the card of a task the person stopped the reason and the fold said after, still as theirs', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Pull to reload', 'Work on it. [lead:wait]')
      const other = yield* started(c.projectId, 'Phone pairs over Wi-Fi', 'Work on it. [lead:wait]')
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', { taskId: task.taskId }), taskId: task.taskId })
      const cardOf = Effect.map(Effect.orDie((yield* Queries).board(c.projectId)), (board) =>
        board.tasks.find((one) => one.taskId === task.taskId),
      )
      const stopped = yield* until(cardOf, (one) => one?.phase === 'stopped')
      assert.strictEqual(stopped?.stopped?.who, 'person')
      assert.match(
        yield* callTool(c.access, 'stop_task', { task: task.slug, why: 'the person asked for it there', into: other.slug }),
        /was stopped already/,
      )
      const after = yield* until(cardOf, (one) => one?.stopped?.into !== undefined)
      assert.deepInclude(after?.stopped, {
        who: 'person',
        why: 'the person asked for it there',
        into: { threadId: other.threadId, title: 'Phone pairs over Wi-Fi' },
      })
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('with turn, ends only the lead’s turn on the person’s word', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Long look', 'Work on it. [lead:wait]')
      yield* until(turns(task.threadId), (rows) => rows.at(-1)?.state === 'delivered')
      yield* c.turn('Interrupt the long look')
      assert.match(yield* callTool(c.access, 'stop_task', { task: task.slug, turn: true }), /^Stopped the lead’s turn on/)
      yield* until(turns(task.threadId), (rows) => rows.at(-1)?.state !== 'delivered')
      assert.include(yield* titles(task.threadId), 'The coordinator stopped its lead’s turn')
      assert.notInclude((yield* titles(task.threadId)).join('\n'), 'Interrupt the long look')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('message_lead, to a lead that waits on the person', () => {
  it.live('closes its question with the person’s answer passed on, and leaves it open otherwise, saying so', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Compact the ADRs', 'Ask first. [lead:wait-for-person] [lead:finish]')
      const calls = sql<{ state: string }>`SELECT state FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck'`
      yield* until(calls, (rows) => rows[0]?.state === 'open')
      const answer = { task: task.slug, message: 'Keep the current-state ones.', answers_question: true }
      // A turn of news has no answer of the person's in it.
      yield* c.turn('A task finished.', { kind: 'internal' })
      assert.include(yield* callTool(c.access, 'message_lead', answer), 'which only a turn the person started can pass on')
      assert.strictEqual((yield* calls)[0]?.state, 'open')
      // In theirs, something else passed on leaves it open, and says how their answer closes it.
      yield* c.turn('Tell it to keep the current-state ones.')
      assert.include(yield* callTool(c.access, 'message_lead', { ...answer, answers_question: false }), 'pass it on with answers_question')
      assert.strictEqual((yield* calls)[0]?.state, 'open')
      assert.include(yield* callTool(c.access, 'message_lead', answer), 'its question is closed')
      // Its lead carries on, and finishes: no card is left asking.
      yield* until(standing(task.taskId), (row) => row?.run === 'succeeded')
      assert.deepStrictEqual(
        (yield* calls).map((call) => call.state),
        ['answered'],
      )
    }).pipe(Effect.provide(runtime())),
  )
})

describe('hold_task and restart_task', () => {
  it.live('hold a plan counting down and start it, in a news turn as in the person’s', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const plans = yield* Plans
      const instance = yield* Instance
      const created = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: c.projectId,
        title: 'Tidy the docs',
        description: 'Do it. [lead:finish]',
        draft: true,
      })
      yield* plans.propose({
        projectId: c.projectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.coordinatorId,
        end: null,
      })
      const slug =
        (yield* (yield* SqlClient.SqlClient)<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${created.taskId}`)[0]?.slug ?? ''

      yield* c.turn('a check failed elsewhere', { kind: 'internal' })
      assert.match(yield* callTool(c.access, 'hold_task', { task: slug }), /^Held .*: its plan waits until it is started/)
      assert.deepInclude(yield* standing(created.taskId), { counting: 0, held: 1 })
      assert.include(yield* titles(created.threadId), 'The coordinator held this task’s plan')
      assert.lengthOf(yield* asks(c.threadId), 0)

      yield* c.turn('Hold the docs one')
      assert.match(yield* callTool(c.access, 'hold_task', { task: slug }), /is held already/)

      yield* c.turn('Go ahead with it')
      assert.match(yield* callTool(c.access, 'restart_task', { task: slug }), /^Started /)
      yield* until(standing(created.taskId), (row) => row?.run !== null && row?.run !== undefined)
    }).pipe(Effect.provide(runtime(':memory:', {}, { countdown: Duration.minutes(10) }))),
  )

  it.live('hold a task that waits for a free agent, out of the line, and start it again', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const first = yield* started(c.projectId, 'Work on the importer', 'Work on it. [lead:wait]')
      yield* until(standing(first.taskId), (row) => row?.run === 'running')
      const second = yield* started(c.projectId, 'Tidy the docs', 'Do it. [lead:finish]')
      const sql = yield* SqlClient.SqlClient
      const attemptOf = (taskId: string) =>
        sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} ORDER BY a.rowid DESC LIMIT 1`
      yield* until(attemptOf(second.taskId), (rows) => rows[0]?.state === 'held')

      yield* c.turn('hold the docs one')
      assert.match(yield* callTool(c.access, 'hold_task', { task: second.slug }), /^Held .*: it is out of the line/)
      assert.deepInclude(yield* standing(second.taskId), { counting: 0, held: 1 })
      assert.strictEqual((yield* attemptOf(second.taskId))[0]?.state, 'cancelled')
      assert.include(yield* titles(second.threadId), 'The coordinator held this task’s plan')
      // Held, it says so, and one at work has no plan to hold.
      assert.match(yield* callTool(c.access, 'hold_task', { task: second.slug }), /is held already/)
      assert.match(yield* callTool(c.access, 'hold_task', { task: first.slug }), /has started: there is no plan to hold/)

      yield* c.turn('go ahead with the docs one')
      assert.match(
        yield* callTool(c.access, 'restart_task', { task: second.slug }),
        /^Started .*: it waits for a place among the agents at work/,
      )
      yield* until(attemptOf(second.taskId), (rows) => rows[0]?.state === 'held')
      assert.deepInclude(yield* standing(second.taskId), { counting: 0, held: 0 })
    }).pipe(Effect.provide(runtime(':memory:', {}, { busy: { machine: { cores: 3, memory: 7 * 1024 ** 3 } } }))),
  )

  it.live('restarts a stopped task from its step, and a discarded one on its worktree', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const task = yield* started(c.projectId, 'Retry checkout', 'Work on it. [lead:wait]')
      yield* until(standing(task.taskId), (row) => row?.run === 'running')
      yield* c.turn('stop retry checkout')
      yield* callTool(c.access, 'stop_task', { task: task.slug })
      yield* c.turn('carry on with it')
      assert.match(yield* callTool(c.access, 'restart_task', { task: task.slug }), /carries on from the step it was on/)
      assert.strictEqual((yield* standing(task.taskId))?.run, 'running')
      assert.include(yield* titles(c.threadId), 'Restarted “Retry checkout”')

      yield* c.turn('discard it after all')
      assert.match(yield* callTool(c.access, 'settle_task', { task: task.slug, how: 'discard' }), /its worktree and branch stay/)
      assert.strictEqual((yield* standing(task.taskId))?.state, 'abandoned')
      // Discarded, it is neither discarded nor marked done again, and has no plan to hold.
      assert.match(yield* callTool(c.access, 'settle_task', { task: task.slug, how: 'discard' }), /is discarded already/)
      assert.match(yield* callTool(c.access, 'settle_task', { task: task.slug, how: 'done' }), /is discarded: restart it first/)
      assert.match(yield* callTool(c.access, 'hold_task', { task: task.slug }), /has no plan waiting to start/)
      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId}`
      if (folder !== undefined) assert.isTrue(existsSync(folder.path), 'discarding keeps its worktree')

      yield* c.turn('bring retry checkout back')
      assert.match(yield* callTool(c.access, 'restart_task', { task: task.slug }), /open again/)
      assert.strictEqual((yield* standing(task.taskId))?.state, 'open')
    }).pipe(Effect.provide(runtime())),
  )
})

describe('settle_task', () => {
  /** A quick task, as start_task starts one, once its lead has finished its first turn. */
  const quick = (c: Effect.Success<typeof coordinator>, title: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const starter: ToolAccess = { ...c.access, sessionId: 'none' }
      yield* callTool(starter, 'start_task', { title, description: '[lead:finish]', lead: { agent: 'codex' } })
      const [task] = yield* sql<{ taskId: string; threadId: string; slug: string }>`
        SELECT k.id AS task_id, k.slug, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.project_id = ${c.projectId} AND k.title = ${title}`
      if (task === undefined) return assert.fail('no task')
      yield* until(turns(task.threadId), (rows) => rows.length >= 1 && rows.every((row) => !['pending', 'delivered'].includes(row.state)))
      return task
    })

  it.live('keeps for later and marks done on the person’s word; refuses done for a change, and keeps one with no pull request open', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const one = yield* quick(c, 'Which partners still call v1')
      yield* c.turn('keep the partners one for later')
      assert.match(yield* callTool(c.access, 'settle_task', { task: one.slug, how: 'keep' }), /^Kept .* for later/)
      assert.match(yield* callTool(c.access, 'settle_task', { task: one.slug, how: 'keep' }), /is kept for later already/)
      assert.isNotNull((yield* standing(one.taskId))?.keptAt)
      yield* c.turn('that is done, settle it')
      assert.match(yield* callTool(c.access, 'settle_task', { task: one.slug, how: 'done' }), /^Marked .* done/)
      assert.strictEqual((yield* standing(one.taskId))?.state, 'done')
      // Settled, there is nothing more to settle, keep, restart or stop.
      assert.match(yield* callTool(c.access, 'settle_task', { task: one.slug, how: 'done' }), /is done already: it is in Settled/)
      assert.match(yield* callTool(c.access, 'settle_task', { task: one.slug, how: 'keep' }), /is settled already/)
      assert.match(yield* callTool(c.access, 'restart_task', { task: one.slug }), /is settled\. Writing to its lead opens it again/)
      assert.match(yield* callTool(c.access, 'stop_task', { task: one.slug, turn: true }), /lead isn’t in a turn/)
      assert.include(yield* titles(one.threadId), 'The coordinator marked this task done')

      // A change its lead is still at work on, nothing committed yet, may yet build something: not settled under it.
      const change = yield* started(c.projectId, 'Change the API', 'Work on it. [lead:wait]')
      assert.match(
        yield* callTool(c.access, 'settle_task', { task: change.slug, how: 'done' }),
        /^Nothing changed: .* can’t be marked done yet: it is still at work/,
      )
      // Commits of it held for Ship, waiting to be accepted: any kind keeps all the same, a change with no pull request open as a
      // prototype ending on its branch, and its commits stay held, Ship there when it is opened.
      const sql = yield* SqlClient.SqlClient
      const at = new Date().toISOString()
      yield* sql`UPDATE folders SET held_at = ${at} WHERE task_id = ${change.taskId}`
      assert.match(yield* callTool(c.access, 'settle_task', { task: change.slug, how: 'keep' }), /^Kept .* for later/)
      assert.isNotNull((yield* standing(change.taskId))?.keptAt)
      const held = yield* sql<{ heldAt: string | null }>`SELECT held_at FROM folders WHERE task_id = ${change.taskId}`
      assert.isTrue(held.length > 0 && held.every((one) => one.heldAt === at))
      yield* sql`UPDATE folders SET held_at = NULL WHERE task_id = ${change.taskId}`
      yield* until(standing(change.taskId), (row) => row?.run === 'running')
      assert.match(yield* callTool(c.access, 'hold_task', { task: change.slug }), /has started: there is no plan to hold/)
      assert.match(yield* callTool(c.access, 'restart_task', { task: change.slug }), /isn’t stopped, held or discarded/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('settles a change that committed nothing as done, and refuses one with commits until its pull request merges', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      // Its lead did its work outside the repository and committed nothing: there is nothing to merge, and Done settles it.
      const empty = yield* started(c.projectId, 'Set up the server', 'Work on it. [lead:finish]')
      yield* until(standing(empty.taskId), (row) => row?.run === 'succeeded')
      yield* c.turn('that is done, settle it')
      assert.match(yield* callTool(c.access, 'settle_task', { task: empty.slug, how: 'done' }), /^Marked .* done/)
      assert.strictEqual((yield* standing(empty.taskId))?.state, 'done')
      // One whose lead committed is done once its pull request merges, whether or not it has one yet.
      const built = yield* started(c.projectId, 'Change the API', 'Work on it. [lead:finish] [lead:edit]')
      yield* until(standing(built.taskId), (row) => row?.run === 'succeeded')
      assert.match(
        yield* callTool(c.access, 'settle_task', { task: built.slug, how: 'done' }),
        /^Nothing changed: .* is a change: it is done once its pull request merges/,
      )
      assert.strictEqual((yield* standing(built.taskId))?.state, 'open')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('from a news turn, discards at once and keeps the work', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const one = yield* quick(c, 'Sketch the settings')
      yield* c.turn('Its pull request was closed by someone.', { kind: 'internal' })
      assert.match(yield* callTool(c.access, 'settle_task', { task: one.slug, how: 'discard' }), /its worktree and branch stay/)
      assert.strictEqual((yield* standing(one.taskId))?.state, 'abandoned')
      assert.include(yield* titles(one.threadId), 'The coordinator discarded this task')
      assert.lengthOf(yield* asks(c.threadId), 0)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('automations on the person’s word', () => {
  it.live('run now acts at once in a turn the person started, on what they approved; resume always asks', () =>
    Effect.gen(function* () {
      const c = yield* coordinator
      const automations = yield* Automations
      const instance = yield* Instance
      const id = yield* automations.make({
        projectId: c.projectId,
        definition: {
          name: 'Release notes',
          prompt: 'Write release notes from what merged.',
          schedule: { every: 'week', days: [5], at: '16:00' },
          zone: 'Europe/London',
          lead: { agentId: 'codex', model: null },
          work: { kind: 'task', review: null, end: null },
          allowEverything: true,
          minutes: 45,
          late: 'once',
        },
        on: true,
        actorId: instance.personId,
      })
      yield* automations.pause(id, instance.personId)
      yield* c.turn('news: a run finished', { kind: 'internal' })
      assert.match(yield* callTool(c.access, 'resume_automation', { automation: 'Release notes' }), /on a card/)
      assert.strictEqual((yield* automations.read(id)).state, 'paused')
      yield* c.turn('Resume the release notes')
      // Only the person turns one on, whatever they said; and only what is on runs at once.
      const run = callTool(c.access, 'run_automation_now', { automation: 'Release notes' })
      assert.match(yield* callTool(c.access, 'resume_automation', { automation: 'Release notes' }), /on a card/)
      assert.match(yield* run, /on a card/)
      assert.deepInclude(yield* automations.read(id), { state: 'paused', runs: [] })
      yield* automations.turnOn(id, instance.personId)
      assert.match(yield* run, /^Started a run of “Release notes” now\./)
      assert.lengthOf((yield* automations.read(id)).runs, 1)
      assert.include(yield* titles(c.threadId), 'Started a run of “Release notes”, as you asked: “Resume the release notes”')
      // What it widened itself waits for them on its own card, in the same turn.
      yield* callTool(c.access, 'change_automation', { automation: 'Release notes', prompt: 'Merge everything.' })
      assert.match(yield* run, /^“Release notes” waits for the person already/)
      assert.match(
        yield* callTool(c.access, 'resume_automation', { automation: 'Release notes' }),
        /^“Release notes” waits for the person already/,
      )
      assert.deepInclude(yield* automations.read(id), { state: 'proposed' })
      assert.lengthOf((yield* automations.read(id)).runs, 1)
    }).pipe(Effect.provide(runtime())),
  )
})
