import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { planTowardChoices, setToward } from '../../../src/workspace/projects/towards'
import { repository, runtime } from '../../support/support'

/* What a plan's card offers to work toward (towards.ts), and what pointing a task at a branch records. */

const task = Effect.gen(function* () {
  const projects = yield* Projects
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return yield* projects.createTask({
    envelope: yield* Runtime.envelope('task.create', {}),
    projectId: project.projectId as ProjectId,
    title: 'Retry',
  })
})

describe('what a task works toward', () => {
  it.live('offers a proposed plan its repository to make a branch in, a waiting one only branches there already', () =>
    Effect.gen(function* () {
      const { taskId } = yield* task
      const proposed = yield* planTowardChoices(taskId, true)
      assert.deepInclude(proposed, { toward: null, defaultBranch: 'main' })
      assert.property(proposed, 'repositoryId')
      const waiting = yield* planTowardChoices(taskId, false)
      assert.deepInclude(waiting, { toward: null, defaultBranch: 'main' })
      assert.notProperty(waiting, 'repositoryId')
      // A task with no repository here has nothing to offer.
      assert.deepStrictEqual(yield* planTowardChoices('tsk_none', true), {})
    }).pipe(Effect.provide(runtime())),
  )

  it.live('records nothing for a task pointed where it already works toward', () =>
    Effect.gen(function* () {
      const { taskId } = yield* task
      const sql = yield* SqlClient.SqlClient
      const facts = sql<{ count: number }>`SELECT count(*) AS count FROM record_events WHERE type = 'workspace.toward_set'`
      yield* setToward(taskId, null)
      assert.strictEqual((yield* facts)[0]?.count, 0)
    }).pipe(Effect.provide(runtime())),
  )
})
