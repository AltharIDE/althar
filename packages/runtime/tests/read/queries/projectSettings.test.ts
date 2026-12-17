import { assert, describe, it } from '@effect/vitest'
import { Ids, newId } from '@althar/domain'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { repository, runtime } from '../../support/support'

/*
 * A project's pulse (read/queries/projectSettings.ts), the head of its settings: when it was made, and how many of its
 * tasks merged on each of the workspace's days of the last 26 weeks.
 */

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:')))

/** Noon of the workspace's day `ago` days before today, and that day as `YYYY-MM-DD`. */
const daysAgo = (ago: number) => {
  const at = new Date()
  at.setHours(12, 0, 0, 0)
  at.setDate(at.getDate() - ago)
  const day = `${at.getFullYear()}-${String(at.getMonth() + 1).padStart(2, '0')}-${String(at.getDate()).padStart(2, '0')}`
  return { at: at.toISOString(), day }
}

const open = Effect.gen(function* () {
  const projects = yield* Projects
  return yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
})

/** A task of the project done `ago` days ago, with a pull request in each of these states. */
const done = (projectId: string, ago: number, ...pulls: ReadonlyArray<'merged' | 'closed'>) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const sql = yield* SqlClient.SqlClient
    const { taskId } = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: `Done ${ago} days ago`,
      draft: true,
    })
    const { at } = daysAgo(ago)
    yield* sql`UPDATE tasks SET state = 'done', settled_at = ${at} WHERE id = ${taskId}`
    for (const [n, state] of pulls.entries()) {
      const url = `https://example.test/pull/${taskId}/${n + 1}`
      yield* sql`INSERT INTO external_links ${sql.insert({
        id: yield* newId(Ids.externalLink),
        projectId,
        taskId,
        product: 'github',
        kind: 'change',
        externalId: String(n + 1),
        ref: String(n + 1),
        key: String(n + 1),
        url,
        ...snapshotColumns({ number: n + 1, url, state }),
        createdAt: at,
        updatedAt: at,
      })}`
    }
  })

describe("a project's pulse", () => {
  it.live('counts its tasks merged on each day of the last 26 weeks, once each, and says when it was made', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const { projectId } = yield* open
      const other = yield* open

      yield* done(projectId, 1, 'merged')
      yield* done(projectId, 1, 'merged', 'merged')
      yield* done(projectId, 9, 'closed', 'merged')
      yield* done(projectId, 182, 'merged')
      // Outside the 26 weeks; closed without merging; done by hand with no pull request; and another project's.
      yield* done(projectId, 183, 'merged')
      yield* done(projectId, 3, 'closed')
      yield* done(projectId, 4)
      yield* done(other.projectId, 1, 'merged')

      const [made] = yield* sql<{ createdAt: string }>`SELECT created_at FROM projects WHERE id = ${projectId}`
      assert.deepStrictEqual(yield* queries.pulse(projectId), {
        since: made?.createdAt ?? '',
        days: [
          { day: daysAgo(182).day, merged: 1 },
          { day: daysAgo(9).day, merged: 1 },
          { day: daysAgo(1).day, merged: 2 },
        ],
      })
      assert.deepStrictEqual((yield* queries.pulse(other.projectId)).days, [{ day: daysAgo(1).day, merged: 1 }])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('is no project’s that is gone', () =>
    Effect.gen(function* () {
      const queries = yield* Queries
      const missing = yield* Effect.flip(queries.pulse('proj_missing'))
      assert.strictEqual(missing._tag, 'NotFound')
    }).pipe(Effect.provide(withQueries())),
  )
})
