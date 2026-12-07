import { assert, describe, it } from '@effect/vitest'
import { blockerAbandoned } from '@althar/contracts'
import { Ids, newId } from '@althar/domain'
import { scenarios } from '@althar/provider-adapters/testing'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { addItem } from '../../../src/store/threads/threads'
import { repository, runtime, turns, until } from '../../support/support'

/*
 * The home: every project with its ink, and across them what runs, what
 * waits on the person, and what the loop did since they last left it.
 */

// Codex, the leads' agent, alone is free, so a step that ends without its report needs the person rather than going to another agent.
const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { perUse: ['claude-code', 'opencode'] })))

const open = Effect.gen(function* () {
  const projects = yield* Projects
  return yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
})

/** A task in the project, started on a plan of one step for the fake agent, as its description says. */
const planned = (projectId: string, title: string, description: string) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const projects = yield* Projects
    const instance = yield* Instance
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title,
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
    })
    yield* plans.start(planId, instance.personId)
    return task
  })

describe("a project's ink", () => {
  it.live('is chosen when the project is made, apart from the others, and kept', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      for (let made = 0; made < 3; made++) yield* open
      const { projects } = yield* queries.projects
      assert.strictEqual(new Set(projects.map((project) => project.ink)).size, 3)
      assert.isTrue(projects.every((project) => project.lastWorkAt === null))
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('the home', () => {
  it.live('keeps Home and the board in agreement when settled tasks need attention again', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const projects = yield* Projects
      const plans = yield* Plans
      const instance = yield* Instance
      const { projectId } = yield* open
      const at = new Date().toISOString()
      const create = (title: string, draft = false) =>
        Effect.gen(function* () {
          return yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title, draft })
        })
      const settle = (taskId: string, state: 'done' | 'abandoned' = 'done') =>
        sql`UPDATE tasks SET state = ${state}, settled_at = ${at} WHERE id = ${taskId}`

      const quiet = yield* create('Settled')
      const call = yield* create('Open call')
      const issue = yield* create('Issue change')
      const review = yield* create('Review found something')
      const conflict = yield* create('Conflict round')
      const queued = yield* create('Waiting for a place')
      const starting = yield* create('Session starting')
      const blocked = yield* create('Plan with an abandoned blocker', true)
      const blocker = yield* create('Abandoned')
      yield* plans.propose({
        projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
        taskId: blocked.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
      })
      for (const one of [quiet, call, issue, review, conflict, queued, starting, blocked]) yield* settle(one.taskId)
      yield* settle(blocker.taskId, 'abandoned')
      yield* sql`INSERT INTO task_waits (task_id, on_task_id, created_at) VALUES (${blocked.taskId}, ${blocker.taskId}, ${at})`
      yield* sql`INSERT INTO attention_requests ${sql.insert({
        id: yield* newId(Ids.attentionRequest),
        projectId,
        taskId: call.taskId,
        kind: 'question',
        state: 'open',
        createdAt: at,
      })}`
      yield* sql`INSERT INTO issue_changes ${sql.insert({
        id: yield* newId(Ids.issueChange),
        projectId,
        threadId: issue.threadId,
        changes: '[]',
        state: 'pending',
        proposedBy: 'lead',
        proposedByActorId: instance.personId,
        createdAt: at,
        updatedAt: at,
      })}`
      yield* sql`INSERT INTO merge_reviews (url, task_id, project_id, state, created_at, updated_at)
        VALUES ('https://example.test/pull/1', ${review.taskId}, ${projectId}, 'found', ${at}, ${at})`
      yield* sql`INSERT INTO conflict_resolutions ${sql.insert({
        id: yield* newId(Ids.conflictResolution),
        projectId,
        taskId: conflict.taskId,
        conflicts: '[]',
        state: 'resolving',
        createdAt: at,
        updatedAt: at,
      })}`
      yield* sql`UPDATE threads SET waits_for_place = ${at} WHERE id = ${queued.threadId}`
      yield* sql`INSERT INTO provider_sessions ${sql.insert({
        id: yield* newId(Ids.providerSession),
        projectId,
        threadId: starting.threadId,
        agentId: 'codex',
        state: 'starting',
        startedAt: at,
      })}`

      const { tasks } = yield* queries.home()
      const board = (yield* queries.board(projectId)).tasks.filter(
        (one) => ['ready', 'waiting', 'running', 'stopped'].includes(one.phase) || blockerAbandoned(one),
      )
      assert.sameDeepMembers(
        tasks.map(({ taskId, phase }) => [taskId, phase]),
        board.map(({ taskId, phase }) => [taskId, phase]),
      )
      assert.sameMembers(
        tasks.map((one) => one.taskId),
        [call, issue, review, conflict, queued, starting].map((one) => one.taskId),
      )
      // A settled task's proposed plan no longer brings it back through a blocker.
      assert.isFalse(tasks.some((one) => one.taskId === blocked.taskId))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('finds a task setup by thread without scanning the transcript', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plan = yield* sql<{ detail: string }>`EXPLAIN QUERY PLAN
        SELECT json_extract(i.content, '$.kept') FROM thread_items i
        WHERE i.thread_id = ${'thread'} AND i.kind = 'setup' AND json_extract(i.content, '$.ended') IS NULL
        ORDER BY i.sequence DESC LIMIT 1`
      assert.isTrue(plan.some((row) => row.detail.includes('thread_items_setups_by_thread')))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('shows across projects what runs, what waits on the person, and what the loop did since they last left it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const sessions = yield* Sessions
      const instance = yield* Instance
      const before = yield* queries.home()
      assert.deepStrictEqual([before.looked, before.tasks, before.calls, before.events], [null, [], [], []])

      // One project works on a task; another has one ready, and one whose lead ended without reporting, which needs the person.
      const busy = yield* open
      const done = yield* open
      const working = yield* planned(busy.projectId, 'Retry the call', '[lead:wait]')
      const ready = yield* planned(done.projectId, 'Name it better', '[lead:finish] [lead:edit]')
      const quiet = yield* planned(done.projectId, 'Say nothing', 'Nothing to say.')
      const home = yield* until(
        Effect.map(queries.home(), (snapshot) => [snapshot]),
        ([snapshot]) =>
          snapshot !== undefined &&
          snapshot.tasks.some((task) => task.taskId === working.taskId && task.phase === 'running') &&
          snapshot.tasks.some((task) => task.taskId === ready.taskId && task.phase === 'ready') &&
          snapshot.calls.some((call) => call.taskId === quiet.taskId),
      )
      const [snapshot] = home
      assert.deepStrictEqual(
        snapshot?.tasks.map((task) => [task.title, task.projectId]).toSorted(([a], [b]) => String(a).localeCompare(String(b))),
        [
          ['Name it better', done.projectId],
          ['Retry the call', busy.projectId],
          ['Say nothing', done.projectId],
        ],
      )
      assert.deepStrictEqual(
        snapshot?.calls.map((call) => [call.kind, call.projectId]),
        [['stuck', done.projectId]],
      )
      // The step that ended is the loop's doing; it shows with its result.
      const step = snapshot?.events.find((event) => event.kind === 'step' && event.task.id === ready.taskId)
      assert.deepInclude(step?.kind === 'step' ? step.result : {}, { step: 'implement', summary: 'Did the task.' })
      assert.strictEqual(step?.kind === 'step' ? step.projectId : null, done.projectId)
      assert.deepStrictEqual(
        snapshot?.projects.map((project) => project.lastWorkAt !== null),
        [true, true],
      )

      // A quiet step the loop dealt with shows; quota and other thread notices don't.
      const place = { projectId: busy.projectId as Parameters<typeof addItem>[0]['projectId'], threadId: working.threadId }
      yield* addItem(place, 'notice', { source: 'runtime', severity: 'warning', title: 'Codex went quiet.', about: 'stall' })
      yield* addItem(place, 'notice', { source: 'runtime', severity: 'info', title: 'Merged into main here.' })
      const dealt = (yield* queries.home()).events.filter((event) => event.kind === 'dealt')
      assert.deepStrictEqual(
        dealt.map((event) => (event.kind === 'dealt' ? [event.about, event.title, event.task.slug] : [])),
        [['stall', 'Codex went quiet.', working.slug]],
      )

      // Asks the rules answered are counted, not listed; the person's own aren't the loop's.
      const asker = yield* planned(busy.projectId, 'Write it down', 'Nothing to say.')
      yield* until(turns(asker.threadId), (rows) => rows.length > 0)
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: asker.threadId,
        body: scenarios.tool,
        disposition: 'after_current',
      })
      yield* until(sql<{ n: number }>`SELECT count(*) AS n FROM decisions`, ([row]) => (row?.n ?? 0) > 0)
      const answered = (yield* queries.home()).events.find((event) => event.kind === 'answered')
      assert.strictEqual(answered?.kind === 'answered' ? answered.count : 0, 1)
      const [{ decidedBy } = { decidedBy: '' }] = yield* sql<{
        decidedBy: string
      }>`SELECT decided_by_actor_id AS decided_by FROM decisions`
      assert.strictEqual(decidedBy, instance.systemId)

      // Read from a moment the window names, only what came after shows; left, the home starts from then.
      const later = new Date(Date.now() + 60_000).toISOString()
      assert.deepStrictEqual((yield* queries.home(later)).events, [])
      yield* sql`UPDATE devices SET home_looked_at = ${later} WHERE id = ${instance.deviceId}`
      const after = yield* queries.home()
      assert.deepStrictEqual([after.looked, after.since, after.events], [later, later, []])
    }).pipe(Effect.provide(withQueries())),
  )
})
