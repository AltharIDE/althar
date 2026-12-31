import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import * as Runtime from '../../../src/runtime'
import { Instance } from '../../../src/store/instance/instance'
import { moveAttention } from '../../../src/store/records/attentionRequests'
import { moveAttempt } from '../../../src/store/records/nodeAttempts'
import { FollowUps } from '../../../src/store/records/followUps'
import { fact } from '../../../src/store/records/records'
import { Plans } from '../../../src/workflow/plans/plans'
import { Shelves } from '../../../src/workflow/tasks/shelves'
import { Projects } from '../../../src/workspace/projects/projects'
import { buildsAs, shelve } from '../../../src/workspace/tasks/scratch'
import { callTool, repository, runtime, settle, until, withWork } from '../../support/support'

/*
 * An aside made a task while its lead waits only for that (docs/decisions/tasks.md, "Asides"): the press answers exactly that
 * wait, whenever it lands, and a restart between the two loses nothing.
 */

const MADE = 'This is a task now, which is all'

/** A task on Scratch whose lead is in its first turn, and that lead's tools. */
const aside = (title: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const projectId = project.projectId as ProjectId
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description: withWork('Look. [lead:wait]', false),
      draft: true,
      shelf: 'scratch',
    })
    const planId = yield* plans.propose({
      projectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: null,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    yield* until(attempt(task.taskId), (rows) => rows[0]?.state === 'running')
    const [session] = yield* until(
      sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}`,
      (rows) => rows.length > 0,
    )
    const lead: ToolAccess = { role: 'lead', projectId, threadId: task.threadId, sessionId: session?.id ?? '', taskId: task.taskId }
    return { projectId, taskId: task.taskId, threadId: task.threadId, lead }
  })

const attempt = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ state: string }>`
      SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${taskId} AND n.node_key = 'implement'`,
  )

const calls = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ id: string; state: string }>`
      SELECT id, state FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' ORDER BY created_at, rowid`,
  )

/** How often its lead was told it is a task now. */
const told = (threadId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE ${`${MADE}%`}`,
  )

const press = (taskId: string, shelf: 'scratch' | null) =>
  Effect.gen(function* () {
    yield* (yield* Shelves).shelve({ taskId, shelf, envelope: yield* Runtime.envelope('task.shelve', { taskId, shelf }) })
  })

const waitToBeTask = (lead: ToolAccess) => callTool(lead, 'wait_for_person', { question: 'Make it a task?', make_it_a_task: true })

describe('an aside made a task while its lead waits for that', () => {
  it.live('answers that wait alone: back on Scratch, a question asked since is still the person’s', () =>
    Effect.gen(function* () {
      const { taskId, threadId, lead } = yield* aside('Take the screenshots')
      yield* waitToBeTask(lead)
      yield* press(taskId, null)
      yield* until(told(threadId), (rows) => rows.length === 1)
      yield* until(attempt(taskId), (rows) => rows[0]?.state === 'running')
      yield* press(taskId, 'scratch')
      yield* callTool(lead, 'wait_for_person', { question: 'Which screens?' })
      yield* press(taskId, null)
      yield* settle()
      assert.deepStrictEqual(
        (yield* calls(taskId)).map((call) => call.state),
        ['answered', 'open'],
      )
      assert.lengthOf(yield* told(threadId), 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('pressed as its lead asks, never leaves it asking for a button that is gone', () =>
    Effect.gen(function* () {
      const { taskId, threadId, lead } = yield* aside('Run the checks')
      const [said] = yield* Effect.all([waitToBeTask(lead), press(taskId, null)], { concurrency: 'unbounded' })
      yield* settle()
      // Either the press came first, and it was told there is nothing to wait for, or it found the wait and answered it.
      const open = (yield* calls(taskId)).filter((call) => call.state === 'open')
      assert.isEmpty(open)
      assert.isTrue(said.includes('This is a task already') || (yield* told(threadId)).length === 1, said)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('closes a question from before questions said what they wait for, and one asked still says otherwise', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { taskId, threadId, lead } = yield* aside('Take the screenshots')
      yield* callTool(lead, 'wait_for_person', { question: 'Can you press Make it a task over the composer, so I can run Althar?' })
      // As one kept before: nothing said whether it waits only for that.
      yield* sql`UPDATE attention_requests SET payload = json_remove(payload, '$.toBeTask') WHERE task_id = ${taskId}`
      yield* press(taskId, null)
      yield* until(told(threadId), (rows) => rows.length === 1)
      assert.deepStrictEqual(
        (yield* calls(taskId)).map((call) => call.state),
        ['answered'],
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('lets its lead finish where the task left Scratch some other way, its question withdrawn with the report', () =>
    Effect.gen(function* () {
      const instance = yield* Instance
      const { taskId, lead } = yield* aside('Take the screenshots')
      yield* waitToBeTask(lead)
      // As its own work moves it (`offScratch`), with no press.
      yield* shelve(taskId, null, instance.systemId)
      const said = yield* callTool(lead, 'finish_step', { summary: 'Took them.', built: 'Four screenshots.' })
      assert.notInclude(said, 'waiting on the person')
      yield* settle()
      assert.isEmpty((yield* calls(taskId)).filter((call) => call.state === 'open'))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('carries on at launch where the task was made one before, its question left open', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-shelves-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const made = yield* aside('Take the screenshots')
        yield* callTool(made.lead, 'wait_for_person', { question: 'Can you press Make it a task over the composer?' })
        yield* sql`UPDATE attention_requests SET payload = json_remove(payload, '$.toBeTask') WHERE task_id = ${made.taskId}`
        yield* shelve(made.taskId, null, (yield* Instance).coordinatorId)
        return made
      }).pipe(Effect.provide(runtime(file)))
      yield* Effect.gen(function* () {
        yield* until(told(threadId), (rows) => rows.length === 1)
        yield* until(attempt(taskId), (rows) => rows[0]?.state !== 'waiting_attention')
        assert.deepStrictEqual(
          (yield* calls(taskId)).map((call) => call.state),
          ['answered'],
        )
      }).pipe(Effect.provide(runtime(file)))
    })
  })

  it.live('knows work start_task began before it was marked so, and not one put back on Scratch since', () =>
    Effect.gen(function* () {
      const instance = yield* Instance
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const made = (actorId: typeof instance.personId, title: string) =>
        Effect.gen(function* () {
          const envelope = yield* Runtime.envelope('task.create', { title }, undefined, actorId)
          return yield* projects.createTask({ envelope, projectId: project.projectId, title, draft: true, plain: true, shelf: 'scratch' })
        })
      const started = yield* made(instance.coordinatorId, 'Take the screenshots')
      const chat = yield* made(instance.personId, 'Which file holds the retry?')
      assert.strictEqual(yield* buildsAs(started.taskId), 'becomes')
      assert.strictEqual(yield* buildsAs(chat.taskId), 'never')
      yield* shelve(started.taskId, null, instance.personId)
      yield* shelve(started.taskId, 'scratch', instance.coordinatorId)
      assert.strictEqual(yield* buildsAs(started.taskId), 'never')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('closes by the coordinator’s change_part as by the press', () =>
    Effect.gen(function* () {
      const { projectId, taskId, threadId, lead } = yield* aside('Take the screenshots')
      const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId: 'none', sessionId: 'none', taskId: null }
      yield* waitToBeTask(lead)
      yield* callTool(coordinator, 'change_part', { task: taskId, part: 'shelf', shelf: 'board' })
      yield* until(told(threadId), (rows) => rows.length === 1)
      yield* until(attempt(taskId), (rows) => rows[0]?.state === 'running')
      assert.deepStrictEqual(
        (yield* calls(taskId)).map((call) => call.state),
        ['answered'],
      )
    }).pipe(Effect.provide(runtime())),
  )

  for (const stopped of ['as the task was made', 'with the call answered', 'with its step going on, before it was told'] as const)
    it.live(`carries on, told once, after a restart where Althar stopped ${stopped}`, () => {
      const file = join(mkdtempSync(join(tmpdir(), 'althar-shelves-')), 'althar.sqlite')
      return Effect.gen(function* () {
        const { taskId, threadId } = yield* Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const followUps = yield* FollowUps
          const instance = yield* Instance
          const made = yield* aside('Take the screenshots')
          yield* waitToBeTask(made.lead)
          const [call] = yield* calls(made.taskId)
          const { commandId } = yield* Runtime.envelope('task.shelve', {})
          const owed = yield* sql.withTransaction(
            Effect.gen(function* () {
              yield* shelve(made.taskId, null, instance.personId)
              return yield* followUps.owe(made.projectId, {
                _tag: 'AsideMade',
                threadId: made.threadId,
                commandId,
                attentionId: call?.id ?? null,
              })
            }),
          )
          yield* followUps.drop(owed)
          if (stopped !== 'as the task was made') {
            const revision = yield* moveAttention(call?.id ?? '', {
              to: 'answered',
              set: { answeredAt: new Date().toISOString() },
              by: 'shelves.test',
            })
            yield* fact({
              projectId: made.projectId,
              aggregateType: 'attention_request',
              aggregateId: call?.id ?? '',
              revision,
              type: 'attention_request.answered',
              actorId: instance.personId,
              commandId,
            })
          }
          if (stopped === 'with its step going on, before it was told') {
            const [step] = yield* sql<{ id: string }>`SELECT node_attempt_id AS id FROM attention_requests WHERE task_id = ${made.taskId}`
            yield* moveAttempt(step?.id ?? '', { to: 'running', by: 'shelves.test', under: 'workspace' })
          }
          return made
        }).pipe(Effect.provide(runtime(file)))
        yield* Effect.gen(function* () {
          yield* until(told(threadId), (rows) => rows.length === 1)
          yield* until(attempt(taskId), (rows) => rows[0]?.state !== 'waiting_attention')
          assert.deepStrictEqual(
            (yield* calls(taskId)).map((call) => call.state),
            ['answered'],
          )
        }).pipe(Effect.provide(runtime(file)))
      })
    })
})
