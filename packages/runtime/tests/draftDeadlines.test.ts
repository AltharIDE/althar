import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { planMade, stillDraft, surfaceDraftAt } from '../src/draftDeadlines'
import { Instance } from '../src/Instance'
import { Plans } from '../src/Plans'
import { Projects } from '../src/Projects'
import * as Runtime from '../src/Runtime'
import { runtime, task } from './support'

/*
 * A task the coordinator drafts is the person's once its moment is over and
 * no plan came: the board and the home read it again only when the feed says
 * the task changed, so the runtime touches it then, and only then.
 */

/** A task drafted in a new project, with no plan yet. */
const drafted = (title = 'A drafted task') =>
  Effect.gen(function* () {
    const { project } = yield* task('Something else')
    const created = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId: project.projectId,
      title,
      draft: true,
    })
    return { projectId: project.projectId as ProjectId, taskId: created.taskId }
  })

const propose = (projectId: ProjectId, taskId: string) =>
  Effect.gen(function* () {
    return yield* (yield* Plans).propose({
      projectId,
      taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: (yield* Instance).personId,
      end: null,
      held: true,
    })
  })

/** How many times the feed has said the task changed. */
const told = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ count: number }>`
      SELECT count(*) AS count FROM change_log WHERE aggregate_type = 'task' AND aggregate_id = ${taskId}`
    return row?.count ?? 0
  })

/** Makes the draft as old as one whose moment went by long ago. */
const longAgo = (taskId: string) =>
  Effect.flatMap(SqlClient.SqlClient, (sql) => sql`UPDATE tasks SET created_at = '2026-01-01T00:00:00.000Z' WHERE id = ${taskId}`)

describe('a drafted task', () => {
  it.live('is a draft until its plan is proposed, and has a plan made from then on, whatever became of the task', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, taskId } = yield* drafted()
      assert.isTrue(yield* stillDraft(taskId))
      assert.isFalse(yield* planMade(taskId))
      yield* propose(projectId, taskId)
      assert.isFalse(yield* stillDraft(taskId))
      assert.isTrue(yield* planMade(taskId))
      // Discarded with its plan, it still had one.
      yield* sql`UPDATE tasks SET state = 'abandoned' WHERE id = ${taskId}`
      assert.isTrue(yield* planMade(taskId))
      // Discarded before its plan came, it never had one, and is no draft either.
      const other = yield* drafted('Another draft')
      yield* sql`UPDATE tasks SET state = 'abandoned' WHERE id = ${other.taskId}`
      assert.isFalse(yield* stillDraft(other.taskId))
      assert.isFalse(yield* planMade(other.taskId))
    }).pipe(Effect.provide(runtime())),
  )

  it.live('past its moment with no plan is touched at once, so every open board reads it as the person’s', () =>
    Effect.gen(function* () {
      const { taskId } = yield* drafted()
      yield* longAgo(taskId)
      const before = yield* told(taskId)
      yield* surfaceDraftAt(taskId)
      assert.strictEqual(yield* told(taskId), before + 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('whose plan came, or that is no draft, is left alone when its moment is over', () =>
    Effect.gen(function* () {
      const { projectId, taskId } = yield* drafted()
      yield* longAgo(taskId)
      yield* propose(projectId, taskId)
      const planned = yield* told(taskId)
      yield* surfaceDraftAt(taskId)
      assert.strictEqual(yield* told(taskId), planned)
      // A task made to start, never a draft, has no moment to wait for.
      const { task: started } = yield* task('Started at once')
      const before = yield* told(started.taskId)
      yield* surfaceDraftAt(started.taskId)
      assert.strictEqual(yield* told(started.taskId), before)
    }).pipe(Effect.provide(runtime())),
  )
})
