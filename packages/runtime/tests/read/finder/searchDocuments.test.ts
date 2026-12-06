import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { searchDocuments } from '../../../src/read/finder/searchDocuments'
import { addItem } from '../../../src/store/threads/threads'
import { repository, runtime } from '../../support/support'

describe('search documents', () => {
  it.effect('finds a task’s latest item by date without scanning its history', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plan = yield* sql<{ detail: string }>`EXPLAIN QUERY PLAN
        SELECT max(created_at) FROM thread_items WHERE thread_id = ${'thread'} AND created_at > ${'2026-01-01'}`
      assert.isTrue(plan.some((row) => row.detail.includes('thread_items_by_thread_date')))
      const passages = yield* sql<{ detail: string }>`EXPLAIN QUERY PLAN
        SELECT id FROM thread_items WHERE kind IN ('user_message', 'agent_message', 'step_result', 'arrival') ORDER BY id DESC LIMIT 5000`
      assert.isTrue(passages.some((row) => row.detail.includes('thread_items_search_passages')))
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('pages every public local message, excludes thoughts and archived projects, and removes dropped notes', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const projectId = (yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })).projectId
      const made = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Retry payments',
        description: 'A task about checkout',
      })
      const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${made.taskId} AND kind = 'task'`
      assert.isDefined(thread)
      const at = '2026-01-01T00:00:00.000Z'
      const actor = (yield* Instance).personId
      yield* sql`INSERT INTO project_notes ${sql.insert({ id: yield* newId(Ids.projectNote), projectId, body: 'Keep the retries small', createdByActorId: actor, createdAt: at })}`
      yield* sql`INSERT INTO project_notes ${sql.insert({ id: yield* newId(Ids.projectNote), projectId, body: 'Dropped note', createdByActorId: actor, createdAt: at, droppedAt: at, droppedByActorId: actor })}`
      yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId, taskId: made.taskId, product: 'github', kind: 'change', externalId: '42', ref: 'api#42', key: '#42', url: 'https://example.test/42', ...snapshotColumns({ title: 'Retry PR', body: 'PR body', state: 'open', draft: true }), createdAt: at, updatedAt: at })}`
      yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId, taskId: made.taskId, product: 'github', kind: 'issue', externalId: '43', ref: 'api#43', key: '#43', url: 'https://example.test/43', snapshot: JSON.stringify({ title: 'Retry issue', status: { name: 'Open' } }), createdAt: at, updatedAt: at })}`
      yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId, taskId: made.taskId, product: 'github', kind: 'issue', externalId: '44', ref: 'api#44', key: '#44', url: 'https://example.test/44', snapshot: JSON.stringify({ title: '' }), createdAt: at, updatedAt: at })}`
      // The first passage batch can be entirely blank. A later batch still fills the page.
      for (let i = 0; i < 128; i++)
        yield* addItem({ projectId: projectId as ProjectId, threadId: thread!.id }, 'agent_message', { text: '', pictures: [], files: [] })
      for (let i = 0; i < 205; i++)
        yield* addItem({ projectId: projectId as ProjectId, threadId: thread!.id }, 'agent_message', {
          text: `Decision ${i}: use retries`,
          pictures: [],
          files: [],
        })
      yield* addItem({ projectId: projectId as ProjectId, threadId: thread!.id }, 'agent_thought', {
        text: 'Private chain',
        pictures: [],
        files: [],
      })
      yield* addItem({ projectId: projectId as ProjectId, threadId: thread!.id }, 'agent_message', { text: '', pictures: [], files: [] })
      const first = yield* searchDocuments()
      assert.strictEqual(first.documents.length, 200)
      assert.isNotNull(first.next)
      const next = yield* searchDocuments(first.next!)
      const all = [...first.documents, ...next.documents]
      assert.strictEqual(new Set(all.map((one) => one.id)).size, all.length)
      assert.strictEqual(all.filter((one) => one.kind === 'said').length, 205)
      assert.isFalse(all.some((one) => one.title.includes('Private chain')))
      assert.isFalse(all.some((one) => one.title === 'Dropped note'))
      assert.isTrue(all.some((one) => one.kind === 'note' && one.title === 'Keep the retries small'))
      assert.isTrue(all.some((one) => one.kind === 'pull' && one.title === 'Retry PR' && one.state === 'draft'))
      assert.isTrue(all.some((one) => one.kind === 'issue' && one.title === 'Retry issue' && one.state === 'Open'))
      assert.isFalse(all.some((one) => one.ref === '#44' || one.title === ''))
      assert.isTrue(all.some((one) => one.kind === 'task' && one.title === 'Retry payments'))
      assert.deepStrictEqual(
        all.map((one) => one.id),
        all.map((one) => one.id).toSorted((a, b) => (a < b ? -1 : a > b ? 1 : 0)),
      )
      assert.isNull(next.next)
      yield* sql`UPDATE projects SET archived_at = '2026-11-13T00:00:00.000Z' WHERE id = ${projectId}`
      assert.deepStrictEqual((yield* searchDocuments()).documents, [])
    }).pipe(Effect.provide(runtime())),
  )

  it.effect('finds what a review found and what arrived, keeps only the latest passages, and dates a task by its last word', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const sql = yield* SqlClient.SqlClient
      const projectId = (yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })).projectId
      const made = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Ship checkout' })
      const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${made.taskId} AND kind = 'task'`
      const where = { projectId: projectId as ProjectId, threadId: thread!.id }
      yield* addItem(where, 'step_result', {
        step: 'review',
        round: 0,
        summary: 'Reviewed',
        change: null,
        verdict: 'changes_requested',
        findings: [{ severity: 'major', file: null, line: null, claim: 'Charges twice when retried', title: 'Double charge' }],
        built: null,
        evidence: [],
        unverified: null,
        agentId: null,
      } as never)
      yield* addItem(where, 'arrival', {
        source: 'github',
        kind: 'comment',
        from: 'ada',
        where: 'PR #3',
        text: 'We chose idempotency keys',
        verdict: null,
        path: null,
        line: null,
        passed: null,
        failed: null,
        failing: [],
        logs: [],
        url: null,
        outsider: false,
      } as never)
      const all = (yield* searchDocuments()).documents
      assert.isTrue(all.some((one) => one.kind === 'said' && one.title.includes('Double charge Charges twice when retried')))
      assert.isTrue(all.some((one) => one.kind === 'said' && one.title === 'We chose idempotency keys'))
      const task = all.find((one) => one.kind === 'task')!
      const [last] = yield* sql<{
        createdAt: string
      }>`SELECT max(created_at) AS created_at FROM thread_items WHERE thread_id = ${thread!.id}`
      assert.strictEqual(task.changedAt, last!.createdAt)
      const latest = (yield* searchDocuments('', new Set(), 1)).documents.filter((one) => one.kind === 'said')
      assert.strictEqual(latest.length, 1)
    }).pipe(Effect.provide(runtime())),
  )
})
