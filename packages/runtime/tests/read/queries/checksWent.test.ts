import { Ids, newId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { checksWentOf, type ChecksHeard, heardOf } from '../../../src/read/queries/checksWent'
import { Queries } from '../../../src/read/queries/queries'
import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { repository, runtime } from '../../support/support'

/*
 * How a pull request's checks went, on its Change card (DEV-200): passed on the push that opened it, on every push since,
 * or after so many fixes, counted by head from what Althar heard of them finishing; said only while they pass on its head.
 */

const passed = (sha: string): ChecksHeard => ({ sha, outcome: 'passed', failed: 0 })
const failed = (sha: string, n = 1): ChecksHeard => ({ sha, outcome: 'failed', failed: n })
/** Failed only as cancelled checks did, which say nothing of the change. */
const cancelled = (sha: string): ChecksHeard => ({ sha, outcome: 'failed', failed: 0 })

describe('how a pull request’s checks went', () => {
  it('passed on the push that opened it', () => {
    assert.deepStrictEqual(checksWentOf([passed('a')], 'a'), { pushes: 1, fixes: 0 })
  })

  it('passed after a fix, and after several', () => {
    assert.deepStrictEqual(checksWentOf([failed('a'), passed('b')], 'b'), { pushes: 2, fixes: 1 })
    assert.deepStrictEqual(checksWentOf([failed('a'), failed('b', 2), failed('c'), passed('d')], 'd'), { pushes: 4, fixes: 3 })
  })

  it('passed on every push, none of them failing', () => {
    assert.deepStrictEqual(checksWentOf([passed('a'), passed('b'), passed('c')], 'c'), { pushes: 3, fixes: 0 })
  })

  it('counts a failure after it had passed, as a later push broke it and another fixed it', () => {
    assert.deepStrictEqual(checksWentOf([passed('a'), failed('b'), passed('c')], 'c'), { pushes: 3, fixes: 1 })
  })

  it('counts no fix for a failure that passed when run again on the same commit', () => {
    assert.deepStrictEqual(checksWentOf([failed('a'), passed('a')], 'a'), { pushes: 1, fixes: 0 })
    assert.deepStrictEqual(checksWentOf([failed('a'), failed('a'), passed('a'), passed('b')], 'b'), { pushes: 2, fixes: 0 })
  })

  it('counts a head whose only failures were cancelled checks as no push', () => {
    assert.deepStrictEqual(checksWentOf([cancelled('a'), passed('b')], 'b'), { pushes: 1, fixes: 0 })
    assert.deepStrictEqual(checksWentOf([cancelled('a'), passed('a')], 'a'), { pushes: 1, fixes: 0 })
  })

  it('says nothing while its checks fail on its head, or ran again there and failed', () => {
    assert.isUndefined(checksWentOf([failed('a')], 'a'))
    assert.isUndefined(checksWentOf([passed('a'), failed('b')], 'b'))
    assert.isUndefined(checksWentOf([passed('a'), failed('a')], 'a'))
    assert.isUndefined(checksWentOf([cancelled('a')], 'a'))
  })

  it('says nothing while its head’s checks haven’t finished, nor of one that never had any', () => {
    // Pushed over after its checks passed, the new head's still run: how they end isn't heard yet.
    assert.isUndefined(checksWentOf([passed('a')], 'b'))
    assert.isUndefined(checksWentOf([], 'a'))
    assert.isUndefined(checksWentOf([passed('a')], null))
  })

  it('reads what a checks observation keeps, one kept before it counted its failures as failed', () => {
    assert.deepStrictEqual(heardOf(JSON.stringify({ sha: 'a', outcome: 'passed', failed: 0, id: 'checks:a:passed:1' })), passed('a'))
    assert.deepStrictEqual(heardOf(JSON.stringify({ sha: 'a', outcome: 'failed' })), failed('a'))
    assert.isUndefined(heardOf(JSON.stringify({ sha: 'a', outcome: 'running' })))
    assert.isUndefined(heardOf('{'))
  })
})

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime(':memory:')))

describe('a task’s thread', () => {
  it.live('gives each pull request Althar opened how its checks went, and none to one it was attached to', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const projects = yield* Projects
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      /** A pull request of a task of its own, at `head`, with its checks heard to end as `heard` says, in order. */
      const task = (number: number, head: string, heard: ReadonlyArray<ChecksHeard>, more: object = {}) =>
        Effect.gen(function* () {
          const made = yield* projects.createTask({
            envelope: yield* Runtime.envelope('task.create', {}),
            projectId: opened.projectId,
            title: `Task ${number}`,
            draft: true,
          })
          const linkId = yield* newId(Ids.externalLink)
          const url = `https://github.com/meridian/api/pull/${number}`
          const at = '2026-11-02T09:00:00.000Z'
          yield* sql`INSERT INTO external_links ${sql.insert({
            id: linkId,
            projectId: opened.projectId,
            taskId: made.taskId,
            product: 'github',
            kind: 'change',
            externalId: String(number),
            ref: String(number),
            key: `#${number}`,
            url,
            ...snapshotColumns({
              number,
              title: `Task ${number}`,
              url,
              state: 'open',
              draft: false,
              headSha: head,
              checks: { sha: head, outcome: 'passed', passed: 1, failed: 0, running: 0, total: 1, failing: [] },
              words: { noun: 'pull request', short: 'PR', prefix: '#' },
              repository: ['meridian', 'api'],
              ...more,
            }),
            listening: 1,
            createdAt: at,
            updatedAt: at,
          })}`
          for (const [i, one] of heard.entries())
            yield* sql`INSERT INTO observations ${sql.insert({
              id: yield* newId(Ids.observation),
              projectId: opened.projectId,
              subjectType: 'external_link',
              subjectId: linkId,
              kind: 'checks',
              payload: JSON.stringify({ ...one, id: `checks:${one.sha}:${one.outcome}:${i + 1}` }),
              source: 'github',
              observedAt: `2026-11-02T09:${String(10 + i).padStart(2, '0')}:00.000Z`,
            })}`
          const { task: shown } = yield* queries.thread(made.threadId, { limit: 0 })
          return shown.changes[0]?.checksWent
        })
      assert.deepStrictEqual(yield* task(1, 'b', [failed('a'), passed('b')]), { pushes: 2, fixes: 1 })
      assert.deepStrictEqual(yield* task(2, 'a', [passed('a')]), { pushes: 1, fixes: 0 })
      // Attached, Althar didn't see the push that opened it.
      assert.isUndefined(yield* task(3, 'a', [passed('a')], { attached: true }))
      // No checks heard: nothing to say.
      assert.isUndefined(yield* task(4, 'a', []))
    }).pipe(Effect.provide(withQueries())),
  )
})
