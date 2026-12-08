import { makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, now, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { coordinatorNews } from '../../../src/sessions/briefs/coordinatorNews'
import { Instance } from '../../../src/store/instance/instance'
import { IssueChanges } from '../../../src/workflow/tasks/issueChanges'
import { Projects } from '../../../src/workspace/projects/projects'
import { fact } from '../../../src/store/records/records'
import * as Runtime from '../../../src/runtime'
import { fakeConnectors, repository, runtime, turns, until } from '../../support/support'

const afterHello = Effect.gen(function* () {
  const projects = yield* Projects
  const coordinator = yield* Coordinator
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  const projectId = project.projectId as ProjectId
  const threadId = yield* coordinator.thread(projectId)
  const body = 'Hello.'
  yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
  yield* until(turns(threadId), (rows) => rows[0]?.state === 'completed')
  return { projectId, threadId, read: coordinatorNews(threadId, projectId, (step) => step.model ?? step.agentId) }
})

describe('recorded outcomes in the coordinator’s news', () => {
  it.live('reads accepted, moot and declined task cards without duplicating what the coordinator already heard', () =>
    Effect.gen(function* () {
      const { projectId, read } = yield* afterHello
      const projects = yield* Projects
      const instance = yield* Instance
      const { taskId } = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Review the packaging',
        draft: true,
      })
      const outcomes = [
        { move: 'hold', state: 'done', said: 'Its plan is held.' },
        { move: 'restart', state: 'done', said: null },
        { move: 'stop_turn', state: 'moot', said: 'Its turn had finished.' },
        { move: 'skip_review', state: 'moot', said: null },
        { move: 'discard', state: 'declined', said: null },
        // An old runtime can read a future task-card type even when it has no preferred wording for it yet.
        { move: 'archive', state: 'declined', said: null },
      ]
      for (const payload of outcomes)
        yield* fact({
          projectId,
          aggregateType: 'task',
          aggregateId: taskId,
          revision: 1,
          type: 'task.ask_answered',
          payload,
          actorId: instance.personId,
        })
      const lines = (yield* read)?.split('\n') ?? []
      assert.deepEqual(lines, [
        'Since you last spoke, in Althar:',
        '- The person pressed your card to hold review-the-packaging: Its plan is held.',
        '- The person pressed your card to restart review-the-packaging: done',
        '- The person pressed your card to stop the lead’s turn on review-the-packaging, but there was nothing to do: Its turn had finished.',
        '- The person pressed your card to skip the review of review-the-packaging, but there was nothing to do: ',
        '- The person said not now to your card to discard review-the-packaging: it stays as it was.',
        '- The person said not now to your card to archive review-the-packaging: it stays as it was.',
      ])
    }).pipe(Effect.provide(runtime())),
  )

  it.live('names an unnamed failed job and passes on terminal pull request states while omitting incomplete updates', () =>
    Effect.gen(function* () {
      const { projectId, read } = yield* afterHello
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const { taskId } = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Revise the release checklist',
        draft: true,
      })
      const id = yield* newId(Ids.externalLink)
      const at = yield* now
      yield* sql`INSERT INTO external_links ${sql.insert({
        id,
        projectId,
        taskId,
        product: 'github',
        kind: 'change',
        externalId: '42',
        ref: 'api#42',
        key: '#42',
        url: 'https://github.test/org/api/pull/42',
        ...snapshotColumns({ number: 42 }),
        createdAt: at,
        updatedAt: at,
      })}`
      for (const payload of [
        { kind: 'queue_left', reason: 'checks', jobs: [{ url: 'https://github.test/org/api/actions/runs/1', tail: 'job output' }] },
        { kind: 'checks', outcome: 'running' },
        { kind: 'review', verdict: 'commented' },
        { kind: 'unknown' },
      ])
        yield* fact({
          projectId,
          aggregateType: 'external_link',
          aggregateId: id,
          revision: 1,
          type: 'external_link.news',
          payload,
          actorId: instance.systemId,
        })
      for (const payload of [
        { kind: 'opened', name: 'PR #7', repository: 'org/api' },
        { kind: 'merged', name: 'PR #7', repository: 'org/api' },
        { kind: 'closed', name: 'PR #8', repository: 'org/api' },
        { kind: 'checks', outcome: 'failed', name: 'PR #9', repository: 'org/api', sha: 'not a revision' },
        { kind: 'checks', outcome: 'in_progress', name: 'PR #10', repository: 'org/api' },
        { kind: 'opened', name: 'PR #11' },
      ])
        yield* fact({
          projectId,
          aggregateType: 'followed_pull',
          aggregateId: 'followed-for-news',
          revision: 1,
          type: 'followed_pull.news',
          payload,
          actorId: instance.systemId,
        })
      const said = (yield* read) ?? assert.fail('Expected coordinator news.')
      assert.include(said, 'Pull request #42: Sent back by the queue: checks failed.')
      assert.include(said, '  - a job: https://github.test/org/api/actions/runs/1')
      assert.notInclude(said, 'job output')
      assert.deepEqual(
        said.split('\n').filter((line) => line.startsWith('- PR #')),
        ['- PR #7 in org/api: Opened.', '- PR #7 in org/api: Merged.', '- PR #8 in org/api: Closed.', '- PR #9 in org/api: Checks failed.'],
      )
    }).pipe(Effect.provide(runtime())),
  )

  it.live('reports an offered issue change without a note and tells the coordinator when the person discards it', () => {
    const linear = makeFakeService({ product: 'linear' })
    linear.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
    linear.addIssue({ ref: 'MER-21', title: 'Retry a failed checkout', status: { name: 'Todo', category: 'todo' } })
    return Effect.gen(function* () {
      const { projectId, threadId, read } = yield* afterHello
      const instance = yield* Instance
      yield* (yield* Connections).connectToken({ product: 'linear', token: 't', actorId: instance.personId })
      const changes = yield* IssueChanges
      const proposed = yield* changes.propose({
        projectId,
        threadId,
        issues: [{ target: { issue: 'MER-21' }, change: { priority: 'urgent' } }],
        by: 'althar',
        actorId: instance.systemId,
      })
      const card = proposed.card ?? assert.fail('Expected an issue change card.')
      const offered = yield* read
      assert.include(offered, 'Althar offers, on a card in your thread: MER-21')
      assert.include(offered, 'It waits on the person')
      yield* changes.discard(card.changesId, instance.personId)
      const discarded = yield* read
      assert.include(discarded, "The person discarded Althar's change to issues: MER-21")
      assert.include(discarded, 'Nothing changed.')
      assert.notInclude(discarded, 'It waits on the person')
    }).pipe(Effect.provide(runtime(':memory:', {}, { connectors: fakeConnectors({ linear }) })))
  })
})
