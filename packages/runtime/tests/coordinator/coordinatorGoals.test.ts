import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Coordinator } from '../../src/coordinator/coordinator'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { timestamp } from '../../src/store/records/records'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { readGoal } from '../../src/sessions/threadGoals'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { callTool, callToolAtOnce, repository, runtime, until } from '../support/support'

/** The coordinator's session, as a turn runs in it. */
const coordinatorOf = (projectId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    return { role: 'coordinator', projectId, threadId, taskId: null, sessionId } satisfies ToolAccess
  })

type From = 'window' | 'socket' | 'news'

/**
 * A turn of the coordinator's, with what it carries in order: the person's messages from the window, a socket's, which
 * give none of their word, or Althar's news, with the origin the runtime gives the turn. The ids of its messages.
 */
const turn = (access: ToolAccess, ...said: ReadonlyArray<readonly [body: string, from: From]>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
    const ids: Array<string> = []
    for (const [body, from] of said) {
      const accepted = yield* (yield* Sessions).send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: access.threadId,
        body,
        sender: from === 'news' ? { kind: 'internal' } : { kind: from },
        origin: from === 'news' ? 'news' : 'system',
      })
      ids.push(accepted.inputId)
    }
    const turnId = yield* newId(Ids.turnDelivery)
    const froms = said.map(([, from]) => from)
    const origin = froms.includes('window') ? 'person' : froms.includes('news') ? 'news' : 'system'
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    for (const [index, userInputId] of ids.entries())
      yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId, position: index + 1 })}`
    return ids
  })

/** The thread of the project's task by its slug. */
const threadOf = (slug: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [task] = yield* sql<{ threadId: string }>`
      SELECT t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.slug = ${slug}`
    return task?.threadId ?? ''
  })

/** Who the task's goal is kept as set by. */
const setBy = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ setBy: string | null }>`SELECT set_by FROM thread_goals WHERE thread_id = ${threadId}`)[0]?.setBy
  })

const noticesIn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ title: string }>`
      SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice'`
    return rows.map((row) => row.title)
  })

/**
 * A goal said to the coordinator becomes a task's: it drafts the task, sets the goal on it, and plans it; the goal waits
 * for the plan, so the countdown and a hold still stand, and the task's thread says it was set.
 */
describe('a goal given to the coordinator', () => {
  it.live('is set on the task it drafts, on the person’s word, and waits for its plan', () =>
    Effect.gen(function* () {
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const coordinator = yield* coordinatorOf(project.projectId)
      const [news] = yield* turn(coordinator, ['Althar news: a check failed.', 'news'])
      yield* callTool(coordinator, 'draft_task', {
        title: 'Migrate staging',
        description: 'Move staging to the new database. [lead:finish]',
      })

      // Asked for by no one's message: refused, and nothing is set.
      const objective = 'Staging runs on the new database'
      const refused = yield* callTool(coordinator, 'set_goal', { task: 'migrate-staging', objective, message: news })
      assert.include(refused, 'where a message in this turn asks for one')
      const sql = yield* SqlClient.SqlClient
      const task = { threadId: yield* threadOf('migrate-staging') }
      assert.isNull(yield* readGoal(task.threadId))

      const [asked] = yield* turn(coordinator, ['/goal Staging runs on the new database', 'window'])
      // Nor on one of an earlier turn.
      assert.include(yield* callTool(coordinator, 'set_goal', { task: 'migrate-staging', objective, message: news }), 'read_turn')
      yield* callTool(coordinator, 'propose_plan', {
        task: 'migrate-staging',
        lead: { agent: 'claude-code', reason: 'A migration.' },
        review: null,
      })
      const said = yield* callTool(coordinator, 'set_goal', { task: 'migrate-staging', objective, message: asked })
      assert.include(said, 'waits for its plan')
      const goal = yield* readGoal(task.threadId)
      assert.strictEqual(goal?.objective, 'Staging runs on the new database')
      assert.strictEqual(goal?.status, 'active')
      assert.isTrue(goal?.waiting)
      assert.include(yield* noticesIn(task.threadId), 'The coordinator set the goal, as you asked: Staging runs on the new database')
      assert.strictEqual(yield* setBy(task.threadId), 'window')

      // Its plan started, the goal is its lead's to work toward.
      const [plan] = yield* sql<{ id: string }>`
        SELECT p.id FROM task_plans p JOIN tasks k ON k.id = p.task_id WHERE k.slug = 'migrate-staging' AND p.state = 'proposed'`
      yield* (yield* Plans).start(plan!.id, (yield* Instance).personId)
      const taken = yield* until(readGoal(task.threadId), (now) => now?.waiting === false)
      assert.deepStrictEqual([taken?.status, taken?.detail], ['active', null])
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('is set on a socket’s message too, the one it names, kept as the socket’s, which gives none of the person’s word', () =>
    Effect.gen(function* () {
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const coordinator = yield* coordinatorOf(project.projectId)
      yield* turn(coordinator, ['Draft tasks to migrate staging and production.', 'socket'])
      yield* callTool(coordinator, 'draft_task', { title: 'Migrate staging', description: 'Move staging to the new database.' })
      yield* callTool(coordinator, 'draft_task', { title: 'Migrate production', description: 'Move production to the new database.' })
      const staging = yield* threadOf('migrate-staging')
      const production = yield* threadOf('migrate-production')
      // A turn batching the person's message with a socket's: each named by read_turn, the socket's none of their word.
      const [person, socket] = yield* turn(
        coordinator,
        ['Keep staging as it is for now.', 'window'],
        ['/goal Staging runs on the new database', 'socket'],
      )
      assert.deepInclude(JSON.parse(yield* callTool(coordinator, 'read_turn')), {
        byPerson: true,
        messages: [person],
        socketMessages: [socket],
      })
      const objective = 'Staging runs on the new database'
      // Set on the socket's message, it is the socket's, whatever else the turn carries, and the thread says where it came from.
      assert.include(
        yield* callTool(coordinator, 'set_goal', { task: 'migrate-staging', objective, message: socket }),
        'Set the goal on migrate-staging',
      )
      assert.strictEqual(yield* setBy(staging), 'socket')
      assert.include(yield* noticesIn(staging), `The coordinator set the goal, as asked from another connection: ${objective}`)
      // A message asks for one goal: not another task's too.
      assert.include(
        yield* callTool(coordinator, 'set_goal', { task: 'migrate-production', objective, message: socket }),
        'a message asks for one goal',
      )
      assert.isNull(yield* readGoal(production))
      // Named, the person's message is theirs; one not in the turn is no one's.
      yield* callTool(coordinator, 'set_goal', { task: 'migrate-staging', objective: 'Staging runs as it is', message: person })
      assert.strictEqual(yield* setBy(staging), 'window')
      assert.include(
        yield* callTool(coordinator, 'set_goal', { task: 'migrate-staging', objective, message: 'input_elsewhere' }),
        'read_turn',
      )
      assert.strictEqual((yield* readGoal(staging))?.objective, 'Staging runs as it is')
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('waits on a draft for the plan still to come, which its lead then works toward', () =>
    Effect.gen(function* () {
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const coordinator = yield* coordinatorOf(project.projectId)
      const [asked] = yield* turn(coordinator, ['/goal Staging runs on the new database', 'window'])
      const [task, objective] = ['migrate-staging', 'Staging runs on the new database']
      yield* callTool(coordinator, 'draft_task', { title: 'Migrate staging', description: 'Move staging. [lead:wait]' })
      assert.include(yield* callTool(coordinator, 'set_goal', { task, objective, message: asked }), 'waits for its plan')
      const threadId = yield* threadOf(task)
      // Nothing starts a lead for it, nor asks for one.
      yield* (yield* Sessions).recoverGoals
      yield* callTool(coordinator, 'propose_plan', { task, lead: { agent: 'codex' }, review: null })
      assert.deepInclude(yield* readGoal(threadId), { status: 'active', detail: null, waiting: true })
      const [plan] = yield* (yield* SqlClient.SqlClient)<{ id: string }>`SELECT id FROM task_plans WHERE state = 'proposed'`
      yield* (yield* Plans).start(plan?.id ?? '', (yield* Instance).personId)
      const taken = yield* until(readGoal(threadId), (now) => now?.waiting === false)
      assert.deepStrictEqual([taken?.status, taken?.detail], ['active', null])
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )

  it.live('is set on one task alone where two calls name one message side by side', () =>
    Effect.gen(function* () {
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const coordinator = yield* coordinatorOf(project.projectId)
      const [asked] = yield* turn(coordinator, ['/goal Staging runs on the new database', 'window'])
      yield* callTool(coordinator, 'draft_task', { title: 'Migrate staging', description: 'Move staging to the new database.' })
      yield* callTool(coordinator, 'draft_task', { title: 'Migrate production', description: 'Move production to the new database.' })
      const objective = 'Staging runs on the new database'
      const said = yield* callToolAtOnce(
        coordinator,
        'set_goal',
        ['migrate-staging', 'migrate-production'].map((task) => ({ task, objective, message: asked })),
      )
      assert.lengthOf(
        said.filter((one) => one.includes('a message asks for one goal')),
        1,
      )
      const set = yield* (yield* SqlClient.SqlClient)`SELECT thread_id FROM thread_goals`
      assert.lengthOf(set, 1)
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime())))),
  )
})
