import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { IssueChangesCard } from '@althar/contracts'
import { ConnectorFailed } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { migrations } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { coordinatorNews, modelNamer } from '../../../src/sessions/briefs/coordinatorNews'
import { NotFound } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { ChangesClosed, IssueChanges } from '../../../src/workflow/tasks/issueChanges'
import { Issues } from '../../../src/connections/issues/issues'
import { notesOf } from '../../../src/store/threads/notes'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { transcript } from '../../../src/store/threads/threads'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, items, listTools, repository, runtime, settle, turns, until } from '../../support/support'

/*
 * Changes to issues on the person's trackers (docs/architecture/06,
 * "Changing issues"): the coordinator's on any issue, several on one card;
 * a lead's on its own task's issue; Althar's as a task's pull request opens
 * and merges. A card the person applies, or at once where the project lets
 * changes through; a comment and a link at once, as a line.
 */

type Services = { readonly github?: FakeService; readonly linear?: FakeService }

const withQueries = (services: Services, database = ':memory:') =>
  Queries.layer.pipe(Layer.provideMerge(runtime(database, {}, { connectors: fakeConnectors(services) })))

const linear = () => {
  const service = makeFakeService({ product: 'linear' })
  service.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds like charges' })
  service.addIssue({ ref: 'MER-232', title: 'Webhooks retry forever', status: { name: 'In Progress', category: 'started' } })
  return service
}

const connect = (product: 'github' | 'linear') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    return yield* connections.connectToken({ product, token: 't', actorId: instance.personId })
  })

/** A project, and the coordinator as its tools see it. */
const project = () =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const threadId = yield* (yield* Coordinator).thread(opened.projectId)
    const access: ToolAccess = {
      role: 'coordinator',
      projectId: opened.projectId,
      threadId,
      sessionId: 'coordinator-session',
      taskId: null,
    }
    return { projectId: opened.projectId as ProjectId, threadId, access }
  })

/** The issue change cards in a thread, as the store has them. */
const cardsIn = (threadId: string) =>
  Effect.map(items(threadId), (all) =>
    all.flatMap((item) => (item.kind === 'issue_changes' ? [item.content as unknown as IssueChangesCard] : [])),
  )

/** A task started with a lead at work, from MER-231 where it says, and the lead's tools as it is given them. */
const led = (projectId: ProjectId, access: ToolAccess, title: string, issue?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    assert.match(yield* callTool(access, 'start_task', { title, description: 'Wait.', lead: { agent: 'claude-code' } }), /^Started /)
    const [task] = yield* sql<{ id: string; threadId: string }>`
      SELECT k.id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.title = ${title}`
    if (task === undefined) return assert.fail('no task')
    // Its lead has started, so Althar has already looked for the issue its task came from to move it to In Progress: a
    // task with none attaches its issue after, and one attached before that look is the one a task starts to move.
    yield* until(
      sql<{ n: number }>`SELECT count(*) AS n FROM turn_deliveries WHERE thread_id = ${task.threadId}`,
      (rows) => (rows[0]?.n ?? 0) > 0,
    )
    if (issue !== undefined) yield* (yield* Issues).attach({ projectId, taskId: task.id, issue })
    const lead: ToolAccess = { role: 'lead', projectId, threadId: task.threadId, sessionId: 'lead-session', taskId: task.id }
    return { task, lead }
  })

/** What Althar has told a thread of its cards, oldest first. */
const toldOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const told = yield* sql<{ body: string }>`
      SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE '%your change to the issue%' COLLATE NOCASE ORDER BY sequence`
    return told.map((one) => one.body)
  })

describe('changes to issues', () => {
  it.live('refuses an empty comment and reports an unreadable batch without creating a card or writing to the tracker', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { threadId, access } = yield* project()
      assert.include(
        yield* callTool(access, 'comment_on_issue', { issues: ['MER-231', 'MER-232'], body: '  ' }),
        'the comment: it is empty',
      )
      const unreadable = yield* callTool(access, 'comment_on_issue', { issues: ['MER-901', 'MER-902'], body: 'Checked the retry.' })
      assert.include(unreadable, 'MER-901')
      assert.include(unreadable, 'MER-902')
      assert.notInclude(unreadable, 'Commented on')
      assert.deepStrictEqual(yield* cardsIn(threadId), [])
      assert.deepStrictEqual(tracker.issueComments('MER-231'), [])
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('are one card for several issues, which change nothing until the person applies it', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { threadId, access } = yield* project()
      const changes = yield* IssueChanges
      const instance = yield* Instance

      const said = yield* callTool(access, 'change_issues', {
        changes: [
          { issue: 'mer-231', status: 'done' },
          { issue: 'MER-232', priority: 'Low', add_labels: ['Bug'], assignee: 'sam' },
        ],
        note: 'Shipped in 0.5.0.',
      })
      assert.match(
        said,
        /^Proposed MER-231: status to Done; MER-232: priority to Low, assigned to Sam Rivera, labels \+bug\. Nothing changes until the person applies it/,
      )
      // Nothing reached the tracker.
      assert.lengthOf(tracker.issueChanges, 0)
      const [card] = yield* cardsIn(threadId)
      assert.deepStrictEqual(card && { ...card, changesId: '' }, {
        changesId: '',
        note: 'Shipped in 0.5.0.',
        state: 'pending',
        error: null,
        direct: false,
        issues: [
          {
            product: 'linear',
            tracker: 'Linear',
            key: 'MER-231',
            url: 'https://linear.app/fake/issue/MER-231/rate-limit-refunds-like-charges',
            title: 'Rate-limit refunds like charges',
            from: 'Todo',
            became: null,
            changes: [{ field: 'status', to: 'Done' }],
            applied: null,
            error: null,
          },
          {
            product: 'linear',
            tracker: 'Linear',
            key: 'MER-232',
            url: 'https://linear.app/fake/issue/MER-232/webhooks-retry-forever',
            title: 'Webhooks retry forever',
            from: 'In Progress',
            became: null,
            changes: [
              { field: 'priority', to: 'Low' },
              { field: 'assignee', to: 'Sam Rivera' },
              { field: 'labels', add: ['bug'], remove: [] },
            ],
            applied: null,
            error: null,
          },
        ],
      })

      // Applied, each issue changes on the tracker by its own ids, and the card says so.
      const applied = yield* changes.apply(card?.changesId ?? '', instance.personId)
      assert.strictEqual(applied.state, 'applied')
      assert.deepStrictEqual(
        tracker.issueChanges.map((one) => [one.ref, one.change]),
        [
          ['MER-231', { status: { id: 'done', name: 'Done' } }],
          [
            'MER-232',
            {
              priority: 'low',
              assignee: { add: [{ id: 'user-sam', name: 'Sam Rivera', also: ['sam'] }], remove: [] },
              labels: { add: [{ id: 'label-bug', name: 'bug' }], remove: [] },
            },
          ],
        ],
      )
      assert.deepStrictEqual((yield* tracker.issue('MER-231')).status, { name: 'Done', category: 'done' })
      assert.deepStrictEqual(
        (yield* cardsIn(threadId))[0]?.issues.map((issue) => issue.applied),
        [true, true],
      )
      // Applied once: pressing again changes nothing more.
      assert.instanceOf(yield* Effect.flip(changes.apply(card?.changesId ?? '', instance.personId)), ChangesClosed)
      assert.lengthOf(tracker.issueChanges, 2)
      // Whoever takes the thread over reads what was applied.
      assert.include((yield* transcript(threadId, 10_000)).text, '[issue changes] MER-231: status to Done; MER-232: priority to Low')
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('read each name against the tracker, change what they can, and say what they couldn’t or was so already', () => {
    const tracker = linear()
    const github = makeFakeService({ product: 'github' })
    github.addRepository(['meridian', 'api'])
    github.addIssue({ ref: 'meridian/api#12', title: 'Docs are stale' })
    return Effect.gen(function* () {
      yield* connect('linear')
      yield* connect('github')
      const { threadId, access } = yield* project()
      const change = (one: Record<string, unknown>) => callTool(access, 'change_issues', { changes: [one] })
      assert.strictEqual(
        yield* change({ issue: 'MER-231', status: 'Shipped' }),
        'Nothing changed. no status called “Shipped”. It has: Backlog, Todo, In Progress, In Review, Done, Canceled.'.replace(
          'Nothing changed. ',
          'Nothing changed. MER-231: ',
        ),
      )
      // A name it begins is enough, where only one begins so.
      assert.match(yield* change({ issue: 'MER-231', status: 'in rev' }), /^Proposed MER-231: status to In Review\./)
      assert.strictEqual(
        yield* change({ issue: 'MER-231', priority: 'soonish' }),
        'A priority is one of urgent, high, medium, low or none, not “soonish”.',
      )
      // What is so already is left off and said: nothing to change is no card.
      assert.strictEqual(
        yield* change({ issue: 'MER-231', status: 'Todo', priority: 'high' }),
        'Nothing changed. Already so: MER-231: status Todo; MER-231: High priority.',
      )
      assert.strictEqual(
        yield* change({ issue: 'https://github.com/meridian/api/issues/12', priority: 'low' }),
        "Nothing changed. #12: Althar can’t set its priority on GitHub: GitHub's issues have no priority.",
      )
      assert.strictEqual(
        yield* change({ issue: 'NOPE-1', status: 'Done' }),
        'Nothing changed. Althar can’t find NOPE-1 on a connected tracker, or in the project’s repository.',
      )
      assert.strictEqual(
        yield* callTool(access, 'change_issues', {
          changes: [
            { issue: 'MER-231', close: true },
            { issue: 'mer-231', priority: 'low' },
          ],
        }),
        'Name each issue once, with everything that changes on it.',
      )
      // Never all or nothing: a label it hasn't and an issue it can't find leave what reads right to go ahead, and are said.
      assert.strictEqual(
        yield* callTool(access, 'change_issues', {
          changes: [
            { issue: 'MER-231', priority: 'low', add_labels: ['nonesuch'] },
            { issue: 'NOPE-1', status: 'Done' },
          ],
        }),
        "Proposed MER-231: priority to Low. Nothing changes until the person applies it from its card in this thread, or discards it; they see it there, so there's no need to repeat it. You'll hear what they decide. Not changed: MER-231: no label called “nonesuch”. It has: bug, docs, payments. Althar can’t find NOPE-1 on a connected tracker, or in the project’s repository.",
      )
      // Only those that read right are cards.
      assert.lengthOf(yield* cardsIn(threadId), 2)
      assert.lengthOf(tracker.issueChanges, 0)
    }).pipe(Effect.provide(withQueries({ linear: tracker, github })))
  })

  it.live('kept the person’s “Change issues without asking” as a note, once the switch went', () => {
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* project()
      const other = yield* project()
      yield* (yield* Policies).current(other.projectId)
      // The switch, on, as a revision before it went kept it.
      yield* (yield* Policies).current(projectId)
      yield* sql`UPDATE policies SET rules = json_set(rules, '$.changeIssues', json('true')) WHERE project_id = ${projectId}`
      // A revision that has the switch still reads: it is nothing now.
      assert.notProperty((yield* (yield* Policies).current(projectId)).rules, 'changeIssues')
      const fields = migrations.find((migration) => migration.key === '0057_issue_fields') ?? assert.fail('no migration')
      for (const statement of fields.statements.filter((each) => each.startsWith('INSERT INTO project_notes'))) yield* sql.unsafe(statement)
      const notes = yield* notesOf(projectId)
      assert.deepStrictEqual(
        notes.map((note) => [note.body, note.keptBy]),
        [['Change issues at once, without a card to apply first.', 'person']],
      )
      assert.lengthOf(yield* notesOf(other.projectId), 0)
    }).pipe(Effect.provide(withQueries({})))
  })

  it.live('add and take off people without replacing the others, and set a milestone and a description', () => {
    const github = makeFakeService({ product: 'github' })
    github.addRepository(['meridian', 'api'])
    github.addIssue({ ref: 'meridian/api#12', title: 'Docs are stale' })
    return Effect.gen(function* () {
      yield* connect('github')
      const { access } = yield* project()
      const said = yield* callTool(access, 'change_issues', {
        changes: [
          { issue: 'https://github.com/meridian/api/issues/12', assignee: 'sam', milestone: 'Beta', description: 'Now with steps.' },
        ],
        at_once: true,
      })
      assert.strictEqual(
        said,
        'Done: #12: assignees +Sam Rivera, milestone to Beta, its description rewritten. The thread shows it as a line.',
      )
      const issue = yield* github.issue('meridian/api#12')
      // The person had it already: Sam is added beside them, not in their place.
      assert.deepStrictEqual(
        issue.assignees.map((person) => person.login),
        ['you', 'sam'],
      )
      assert.deepStrictEqual([issue.milestone?.name, issue.body], ['Beta', 'Now with steps.'])
      assert.strictEqual(
        yield* callTool(access, 'change_issues', {
          changes: [{ issue: 'https://github.com/meridian/api/issues/12', unassign: ['me'] }],
          at_once: true,
        }),
        'Done: #12: assignees −You. The thread shows it as a line.',
      )
      assert.deepStrictEqual(
        (yield* github.issue('meridian/api#12')).assignees.map((person) => person.login),
        ['sam'],
      )
    }).pipe(Effect.provide(withQueries({ github })))
  })

  it.live('take a Linear milestone only from the project it goes in, never moving it to another', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { access } = yield* project()
      const said = yield* callTool(access, 'change_issues', {
        changes: [{ issue: 'MER-231', project: 'Payments v2', milestone: 'Beta' }],
        at_once: true,
      })
      assert.include(said, 'MER-231: no milestone called “Beta” in its project. It has: Design')
      assert.deepStrictEqual(
        tracker.issueChanges.map((one) => one.change.milestone),
        [undefined],
      )
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('apply and discard a card kept before every field: its one assignee is added, a code host’s project is its milestone', () => {
    const github = makeFakeService({ product: 'github' })
    github.addRepository(['meridian', 'api'])
    github.addIssue({ ref: 'meridian/api#12', title: 'Docs are stale' })
    github.addIssue({ ref: 'meridian/api#13', title: 'Logs are noisy' })
    return Effect.gen(function* () {
      yield* connect('github')
      const { threadId, access } = yield* project()
      const changes = yield* IssueChanges
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const propose = (issue: string) =>
        callTool(access, 'change_issues', { changes: [{ issue: `https://github.com/meridian/api/issues/${issue}`, title: 'Renamed' }] })
      yield* propose('12')
      yield* propose('13')
      // As an earlier version kept them: an assignee in place of the others, a milestone said as project, no assignees kind.
      const rows = yield* sql<{ id: string; changes: string }>`SELECT id, changes FROM issue_changes ORDER BY created_at, id`
      for (const row of rows) {
        const old = (JSON.parse(row.changes) as ReadonlyArray<Record<string, unknown>>).map((entry) => ({
          ...entry,
          assignees: undefined,
          change: { assignee: { id: 'user-sam', name: 'Sam Rivera' }, project: { id: 'milestone-beta', name: 'Beta' } },
        }))
        yield* sql`UPDATE issue_changes SET changes = ${JSON.stringify(old)} WHERE id = ${row.id}`
      }
      const [first, second] = yield* cardsIn(threadId)
      const applied = yield* changes.apply(first?.changesId ?? '', instance.personId)
      assert.strictEqual(applied.state, 'applied')
      assert.deepStrictEqual(applied.issues[0]?.changes, [
        { field: 'assignees', add: ['Sam Rivera'], remove: [] },
        { field: 'milestone', to: 'Beta' },
      ])
      const issue = yield* github.issue('meridian/api#12')
      assert.deepStrictEqual([issue.assignees.map((person) => person.login), issue.milestone?.name], [['you', 'sam'], 'Beta'])
      yield* changes.discard(second?.changesId ?? '', instance.personId)
      const [discarded] = yield* sql<{ state: string }>`SELECT state FROM issue_changes WHERE id = ${second?.changesId ?? ''}`
      assert.strictEqual(discarded?.state, 'discarded')
    }).pipe(Effect.provide(withQueries({ github })))
  })

  it.live('apply at once, as a line, where the agent says so by the person’s note; and a comment always does', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { threadId, access } = yield* project()
      const instance = yield* Instance
      assert.strictEqual(
        yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-231', close: true }], at_once: true }),
        'Done: MER-231: closed. The thread shows it as a line.',
      )
      assert.deepStrictEqual((yield* tracker.issue('MER-231')).status.name, 'Done')
      assert.strictEqual(
        yield* callTool(access, 'comment_on_issue', { issue: 'MER-232', body: 'Fixed in #12.' }),
        'Commented on MER-232. The thread shows it as a line.',
      )
      assert.deepStrictEqual(tracker.issueComments('MER-232'), ['Fixed in #12.'])
      assert.deepStrictEqual(
        (yield* cardsIn(threadId)).map((card) => [card.state, card.direct, card.issues[0]?.changes]),
        [
          ['applied', true, [{ field: 'close', to: null }]],
          ['applied', true, [{ field: 'comment', to: 'Fixed in #12.' }]],
        ],
      )
      // A failure says why, and the card can be applied again: a change made twice changes nothing more.
      tracker.failNext('update', 'forbidden')
      assert.match(
        yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-232', priority: 'urgent' }], at_once: true }),
        /^Tried MER-232: priority to Urgent, and not all of it applied: MER-232: Linear says this account may not change it: The fake update failed/,
      )
      const failed = (yield* cardsIn(threadId))[2]
      assert.strictEqual(failed?.state, 'failed')
      const again = yield* (yield* IssueChanges).apply(failed?.changesId ?? '', instance.personId)
      assert.strictEqual(again.state, 'applied')
      assert.strictEqual((yield* tracker.issue('MER-232')).priority?.level, 'urgent')
      // What can't be asked: no issue, one named twice, an empty comment, or a comment on no issue.
      assert.include(yield* callTool(access, 'change_issues', { changes: [], at_once: true }), 'Name at least one issue to change.')
      assert.include(
        yield* callTool(access, 'change_issues', {
          changes: [
            { issue: 'MER-232', priority: 'low' },
            { issue: 'MER-232', close: true },
          ],
          at_once: true,
        }),
        'Name each issue once',
      )
      assert.include(yield* callTool(access, 'comment_on_issue', { issue: 'MER-232', body: '  ' }), 'Write the comment: it is empty.')
      assert.include(yield* callTool(access, 'comment_on_issue', { body: 'Fixed.' }), 'Say which issue, by its key or link, as issue.')
      // Each way a tracker refuses is said in words the person can act on.
      for (const [reason, said] of [
        ['not_found', 'Linear doesn’t have it any more, or this account can’t see it.'],
        ['rate_limited', 'Linear asks Althar to wait before trying again.'],
        ['rejected', 'The fake update failed (rejected)'],
        ['unreachable', 'Its answer was lost, so it may have changed on Linear. Applying again is safe.'],
      ] as const) {
        tracker.failNext('update', reason)
        // A priority it hasn't, so there is always something to change.
        const priority = (yield* tracker.issue('MER-232')).priority?.level === 'low' ? 'high' : 'low'
        assert.include(yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-232', priority }], at_once: true }), said, reason)
      }
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('go without an agent’s credit lines or what looks like a credential, what the description said before kept as it was', () => {
    const github = makeFakeService({ product: 'github' })
    github.addRepository(['meridian', 'api'])
    github.addIssue({ ref: 'meridian/api#12', title: 'Docs are stale', body: 'Authorization: Basic made-up-by-a-person\n\nOld steps.' })
    const issue = 'https://github.com/meridian/api/issues/12'
    const signed = 'Now with steps: Authorization: Basic made-up-for-a-test\n\nCo-Authored-By: Claude <noreply@anthropic.com>'
    return Effect.gen(function* () {
      yield* connect('github')
      const { threadId, access } = yield* project()
      yield* callTool(access, 'comment_on_issue', { issue, body: signed })
      assert.deepStrictEqual(github.issueComments('meridian/api#12'), ['Now with steps: Authorization: Basic [REDACTED]'])
      // Its line in the thread says what is there.
      assert.deepStrictEqual((yield* cardsIn(threadId))[0]?.issues[0]?.changes, [
        { field: 'comment', to: 'Now with steps: Authorization: Basic [REDACTED]' },
      ])
      yield* callTool(access, 'change_issues', {
        changes: [{ issue, description: `Authorization: Basic made-up-by-a-person\n\n${signed}` }],
        at_once: true,
      })
      assert.strictEqual(
        (yield* github.issue('meridian/api#12')).body,
        'Authorization: Basic made-up-by-a-person\n\nNow with steps: Authorization: Basic [REDACTED]',
      )
    }).pipe(Effect.provide(withQueries({ github })))
  })

  it.live('leave a teammate’s own footer where it was as another paragraph is written anew', () => {
    const github = makeFakeService({ product: 'github' })
    github.addRepository(['meridian', 'api'])
    const footer = '🤖 Generated with [Claude Code](https://claude.com/claude-code)'
    github.addIssue({ ref: 'meridian/api#12', title: 'Docs are stale', body: `Old steps.\n\n${footer}\n\nSee the wiki.` })
    const issue = 'https://github.com/meridian/api/issues/12'
    return Effect.gen(function* () {
      yield* connect('github')
      const { access } = yield* project()
      const description = `New steps.\n\n${footer}\n\nSee the guide.\n\nCo-Authored-By: Claude <noreply@anthropic.com>`
      yield* callTool(access, 'change_issues', { changes: [{ issue, description }], at_once: true })
      assert.strictEqual((yield* github.issue('meridian/api#12')).body, `New steps.\n\n${footer}\n\nSee the guide.`)
    }).pipe(Effect.provide(withQueries({ github })))
  })

  it.live(
    'never post a comment twice by themselves whose answer couldn’t be read: the person looks on the tracker, then presses again',
    () => {
      const tracker = linear()
      let calls = 0
      // Linear takes the comment, then answers with what Althar can't read.
      const unreadable: FakeService = {
        ...tracker,
        comment: (issue, body) =>
          Effect.andThen(tracker.comment(issue, body), () =>
            calls++ === 0
              ? Effect.fail(new ConnectorFailed({ product: 'linear', reason: 'invalid_response', message: 'Unexpected token <' }))
              : Effect.void,
          ),
      }
      return Effect.gen(function* () {
        yield* connect('linear')
        const { threadId, access } = yield* project()
        const instance = yield* Instance
        assert.strictEqual(
          yield* callTool(access, 'comment_on_issue', { issue: 'MER-231', body: 'Fixed in #12.' }),
          "The comment on MER-231 wasn't posted: Its answer was lost, so Althar can’t tell whether Linear took the comment. Look on Linear before you try again.",
        )
        const [card] = yield* cardsIn(threadId)
        assert.strictEqual(card?.state, 'failed')
        assert.deepStrictEqual(tracker.issueComments('MER-231'), ['Fixed in #12.'])
        // The person looked, didn't find it, as where someone took it away, and presses Apply again: it goes, once.
        const again = yield* (yield* IssueChanges).apply(card?.changesId ?? '', instance.personId)
        assert.strictEqual(again.state, 'applied')
        assert.strictEqual(calls, 2)
        assert.instanceOf(yield* Effect.flip((yield* IssueChanges).apply(card?.changesId ?? '', instance.personId)), ChangesClosed)
        assert.strictEqual(calls, 2)
      }).pipe(Effect.provide(withQueries({ linear: unreadable })))
    },
  )

  it.live('are told to the coordinator as the person decides them', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId, access } = yield* project()
      const changes = yield* IssueChanges
      const instance = yield* Instance
      const coordinator = yield* Coordinator
      yield* coordinator.say({
        envelope: yield* Runtime.envelope('thread.send', { body: 'Hello.' }),
        threadId,
        body: 'Hello.',
        disposition: 'after_current',
      })
      yield* until(
        sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`,
        (rows) => rows.length > 0 && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
      )
      yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-231', status: 'Done' }] })
      yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-232', priority: 'low' }] })
      const [done, low] = yield* cardsIn(threadId)
      yield* changes.apply(done?.changesId ?? '', instance.personId)
      // One Althar offered, with why, as it does of a pull request merged.
      yield* sql`UPDATE issue_changes SET proposed_by = 'althar', note = 'its pull request merged' WHERE id = ${low?.changesId ?? ''}`
      yield* changes.discard(low?.changesId ?? '', instance.personId)
      // One the tracker turns down.
      yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-232', status: 'Done' }] })
      const failing = (yield* cardsIn(threadId)).at(-1)
      tracker.failNext('update', 'rejected')
      yield* changes.apply(failing?.changesId ?? '', instance.personId)
      const news = (yield* coordinatorNews(threadId, projectId, yield* modelNamer)) ?? ''
      assert.include(news, '- Your change to issues is applied: MER-231: status to Done.')
      assert.include(
        news,
        "- The person discarded Althar's change (its pull request merged) to issues: MER-232: priority to Low. Nothing changed.",
      )
      assert.match(news, /- Your change to issues didn't all apply: .* The person can apply it again from its card\./)
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('that Althar closed while applying say to look for a comment first, and that some may be there once discarded', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-issue-changes-')), 'althar.sqlite')
    const tracker = linear()
    return Effect.gen(function* () {
      const entered = yield* Deferred.make<void>()
      let closing = true
      // The first is posted; the second's answer never comes before Althar closes.
      const cut: FakeService = {
        ...tracker,
        comment: (issue, body) =>
          closing && issue.key === 'MER-232'
            ? Effect.andThen(Deferred.succeed(entered, undefined), Effect.never)
            : tracker.comment(issue, body),
      }
      const { threadId, projectId, changesId } = yield* Effect.gen(function* () {
        yield* connect('linear')
        const own = yield* project()
        const { coordinatorId, personId } = yield* Instance
        const sql = yield* SqlClient.SqlClient
        yield* (yield* Coordinator).say({
          envelope: yield* Runtime.envelope('thread.send', { body: 'Hello.' }),
          threadId: own.threadId,
          body: 'Hello.',
          disposition: 'after_current',
        })
        yield* until(
          sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${own.threadId}`,
          (rows) => rows.length > 0 && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
        )
        const changes = yield* IssueChanges
        const { card } = yield* changes.commentOnEach({
          projectId: own.projectId,
          threadId: own.threadId,
          targets: [{ issue: 'MER-231' }, { issue: 'MER-232' }],
          body: 'Fixed in #12.',
          direct: false,
          by: 'coordinator',
          actorId: coordinatorId,
        })
        yield* Effect.forkChild(changes.apply(card?.changesId ?? '', personId))
        yield* Deferred.await(entered)
        return { ...own, changesId: card?.changesId ?? '' }
      }).pipe(Effect.provide(withQueries({ linear: cut }, file)))
      closing = false
      yield* Effect.gen(function* () {
        const [card] = yield* cardsIn(threadId)
        assert.strictEqual(card?.state, 'failed')
        assert.strictEqual(
          card?.error,
          'Althar closed while applying these, so it can’t tell whether the comment on MER-232 went through. Look on Linear before you apply them again.',
        )
        const { personId } = yield* Instance
        yield* (yield* IssueChanges).discard(changesId, personId)
        const news = (yield* coordinatorNews(threadId, projectId, yield* modelNamer)) ?? ''
        assert.include(
          news,
          '- The person discarded your change to issues: MER-231: a comment; MER-232: a comment. This went through before, and stays: MER-231: a comment. Althar can’t tell whether this went through: MER-232: a comment. Look on Linear before you say it didn’t.',
        )
      }).pipe(Effect.provide(withQueries({ linear: cut }, file)))
      assert.deepStrictEqual(tracker.issueComments('MER-231'), ['Fixed in #12.'])
    })
  })

  describe('of a task’s lead', () => {
    it.live('discarded after some applied say what stays, and what may', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, access } = yield* project()
        const { task, lead } = yield* led(projectId, access, 'Rate-limit refunds')
        const changes = yield* IssueChanges
        const { personId } = yield* Instance
        yield* callTool(lead, 'change_issue', {
          changes: [
            { issue: 'MER-231', priority: 'low' },
            { issue: 'MER-232', priority: 'medium' },
          ],
        })
        const [card] = yield* cardsIn(task.threadId)
        const id = card?.changesId ?? ''
        tracker.failNext('update', 'forbidden')
        assert.strictEqual((yield* changes.apply(id, personId)).error, 'MER-231 didn’t change.')
        tracker.failNext('update', 'invalid_response')
        const lost = yield* changes.apply(id, personId)
        assert.strictEqual(lost.error, 'Althar can’t tell whether MER-231 changed.')
        yield* changes.discard(id, personId)
        yield* settle()
        assert.strictEqual(
          (yield* toldOf(task.threadId)).at(-1),
          "The person discarded your change to the issue (MER-231: priority to Low; MER-232: priority to Medium). This went through before, and stays: MER-232: priority to Medium. Althar can’t tell whether this went through: MER-231: priority to Low. Look on Linear before you say it didn’t. Don't propose it again unless they ask.",
        )
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    for (const stopped of ['before its lead was told', 'just after'] as const)
      it.live(`tell its lead once what became of them, though Althar stopped ${stopped}`, () => {
        const file = join(mkdtempSync(join(tmpdir(), 'althar-issue-changes-')), 'althar.sqlite')
        const services = { linear: linear() }
        return Effect.gen(function* () {
          const threadId = yield* Effect.gen(function* () {
            const sql = yield* SqlClient.SqlClient
            yield* connect('linear')
            const { projectId, access } = yield* project()
            const { task, lead } = yield* led(projectId, access, 'Rate-limit refunds')
            yield* callTool(lead, 'change_issue', { issue: 'MER-231', priority: 'low' })
            const [card] = yield* cardsIn(task.threadId)
            if (stopped === 'before its lead was told')
              yield* sql`CREATE TRIGGER stopped BEFORE INSERT ON user_inputs BEGIN SELECT raise(ABORT, 'Althar stopped'); END`
            yield* (yield* IssueChanges).discard(card?.changesId ?? '', (yield* Instance).personId)
            yield* settle()
            yield* sql`DROP TRIGGER IF EXISTS stopped`
            assert.lengthOf(yield* toldOf(task.threadId), stopped === 'just after' ? 1 : 0)
            // As it left it, stopped there: owed still.
            yield* sql`UPDATE work_items SET state = 'claimed', claimed_by_instance_id = ${(yield* Instance).id}, lease_expires_at = updated_at
              WHERE kind = 'draft_told'`
            return task.threadId
          }).pipe(Effect.provide(withQueries(services, file)))
          yield* Effect.gen(function* () {
            yield* settle()
            assert.deepStrictEqual(yield* toldOf(threadId), [
              "The person discarded your change to the issue (MER-231: priority to Low): nothing changed on the tracker. Don't propose it again unless they ask.",
            ])
          }).pipe(Effect.provide(withQueries(services, file)))
        })
      })

    it.live('comment on its own issue, link its pull request, and propose a move on a card it hears the outcome of', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        const connection = yield* connect('linear')
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        const { projectId, access } = yield* project()
        const { task, lead } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        assert.includeMembers(yield* listTools(lead), ['change_issue', 'comment_on_issue', 'link_pull_request', 'draft_issue'])
        const reviewer = yield* listTools({ ...lead, role: 'reviewer' })
        assert.notInclude(reviewer, 'change_issue')
        assert.notInclude(reviewer, 'comment_on_issue')

        assert.strictEqual(
          yield* callTool(lead, 'comment_on_issue', { body: 'The limiter now covers refunds.' }),
          'Commented on MER-231. The thread shows it as a line.',
        )
        assert.deepStrictEqual(tracker.issueComments('MER-231'), ['The limiter now covers refunds.'])
        // Before its pull request opens, there is nothing to link: Althar links it as it opens.
        assert.strictEqual(
          yield* callTool(lead, 'link_pull_request'),
          'This task has no pull request yet. Althar links it to MER-231 itself as it opens it.',
        )
        // Its pull request, as Althar keeps one it opened.
        const at = new Date().toISOString()
        yield* sql`INSERT INTO external_links ${sql.insert({
          id: yield* newId(Ids.externalLink),
          projectId,
          taskId: task.id,
          connectionId: connection.id,
          product: 'linear',
          kind: 'change',
          externalId: 'pr-12',
          ref: 'meridian/api#12',
          key: '#12',
          url: 'https://github.com/meridian/api/pull/12',
          ...snapshotColumns({ title: 'Rate-limit refunds' }),
          createdAt: at,
          updatedAt: at,
        })}`
        assert.strictEqual(yield* callTool(lead, 'link_pull_request'), 'Linked #12 to MER-231.')
        assert.deepStrictEqual(tracker.linksOn('MER-231'), [
          { url: 'https://github.com/meridian/api/pull/12', title: '#12: Rate-limit refunds' },
        ])
        // Linking again links nothing more: the receipt is the one Althar's own link of it as it opened would have.
        yield* callTool(lead, 'link_pull_request')
        assert.lengthOf(tracker.linksOn('MER-231'), 1)

        assert.match(
          yield* callTool(lead, 'change_issue', { status: 'In Review', priority: 'medium' }),
          /^Proposed MER-231: status to In Review, priority to Medium\. Nothing changes until the person applies it/,
        )
        const cards = yield* cardsIn(task.threadId)
        assert.deepStrictEqual(
          cards.map((card) => [card.state, card.issues[0]?.changes.map((line) => line.field)]),
          [
            ['applied', ['comment']],
            ['applied', ['link']],
            ['applied', ['link']],
            ['pending', ['status', 'priority']],
          ],
        )
        // The card waits on the person: the task is in their Needs you.
        assert.strictEqual((yield* (yield* Queries).card(task.id)).phase, 'waiting')
        yield* (yield* IssueChanges).apply(cards[3]?.changesId ?? '', instance.personId)
        assert.deepStrictEqual((yield* tracker.issue('MER-231')).status.name, 'In Review')
        // The task's issue shows as it now stands, and the lead hears the person applied it.
        assert.strictEqual((yield* (yield* Issues).ofTask(task.id))?.status.name, 'In Review')
        const heard = yield* until(turns(task.threadId), (all) => all.some((turn) => turn.prompt?.includes('applied your change') === true))
        assert.include(
          heard.map((turn) => turn.prompt ?? '').join('\n'),
          'The person applied your change to the issue: MER-231: status to In Review, priority to Medium.',
        )
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('change and comment on its own issue, those its task filed, and any other, as the coordinator does', () => {
      const tracker = linear()
      tracker.addContainer({ id: 'team-1', key: 'MER', name: 'Meridian' })
      tracker.addIssue({ ref: 'MER-240', title: 'Refund emails' })
      tracker.addIssue({ ref: 'MER-241', title: 'Someone else’s' })
      return Effect.gen(function* () {
        yield* connect('linear')
        const sql = yield* SqlClient.SqlClient
        const instance = yield* Instance
        const { projectId, access } = yield* project()
        const { task, lead } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        // One it files, at once as the person's note says: its card is the record, and the issue is the task's to keep up to date.
        assert.match(
          yield* callTool(lead, 'draft_issue', { title: 'Refund receipts', file_now: true }),
          /^Filed the issue “Refund receipts” on Linear, in Meridian, as MER-1: /,
        )
        assert.match(yield* callTool(lead, 'change_issue', { issue: 'MER-1', priority: 'low' }), /^Proposed MER-1: priority to Low\./)
        // One the person named to it, in its thread: past any the lead's brief takes as it starts meanwhile.
        yield* sql`INSERT INTO user_inputs ${sql.insert({
          id: yield* newId(Ids.userInput),
          projectId,
          threadId: task.threadId,
          sequence: 1000,
          commandId: `cmd_${'a'.repeat(32)}`,
          disposition: 'after_current',
          body: 'While you are there, MER-240 needs the same fix.',
          authorActorId: instance.personId,
          state: 'delivered',
          acceptedAt: new Date().toISOString(),
        })}`
        assert.match(
          yield* callTool(lead, 'change_issue', { issue: 'mer-240', status: 'In Progress', at_once: true }),
          /^Done: MER-240: status to In Progress\./,
        )
        assert.strictEqual(
          yield* callTool(lead, 'comment_on_issue', { issue: 'MER-240', body: 'Fixed alongside MER-231.' }),
          'Commented on MER-240. The thread shows it as a line.',
        )
        // Any other goes as its own would: whose issue it is holds nothing (11 Nov).
        assert.match(
          yield* callTool(lead, 'change_issue', { issue: 'MER-241', status: 'Done', at_once: true }),
          /^Done: MER-241: status to Done\./,
        )
        assert.strictEqual(
          yield* callTool(lead, 'comment_on_issue', { issue: 'MER-241', body: 'Hi.' }),
          'Commented on MER-241. The thread shows it as a line.',
        )
        assert.lengthOf(tracker.issueComments('MER-241'), 1)
        assert.strictEqual((yield* tracker.issue('MER-241')).status.name, 'Done')
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('have no issue to change where the task didn’t come from one', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, access } = yield* project()
        const { lead } = yield* led(projectId, access, 'Look around')
        assert.match(yield* callTool(lead, 'change_issue', { status: 'Done' }), /^This task didn’t come from an issue/)
        assert.match(yield* callTool(lead, 'comment_on_issue', { body: 'Hi.' }), /^This task didn’t come from an issue/)
        assert.lengthOf(tracker.issueChanges, 0)
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })
  })

  describe('as a task’s pull request opens and merges', () => {
    const pr = (number: number) => ({ key: `PR #${number}`, url: `https://github.com/meridian/api/pull/${number}` })

    it.live('move its issue at once, to In Review in the task’s thread and to Done in the coordinator’s, without changeIssues', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, threadId, access } = yield* project()
        const changes = yield* IssueChanges
        const { task } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        yield* changes.followPullRequest(task.id, 'opened', pr(12))
        const [review] = yield* cardsIn(task.threadId)
        assert.deepStrictEqual(
          [review?.state, review?.direct, review?.note, review?.noteUrl, review?.task, review?.issues[0]?.from, review?.issues[0]?.changes],
          [
            'applied',
            true,
            'PR #12 opened',
            'https://github.com/meridian/api/pull/12',
            'Rate-limit refunds',
            'Todo',
            [{ field: 'status', to: 'In Review' }],
          ],
        )
        assert.strictEqual((yield* tracker.issue('MER-231')).status.name, 'In Review')

        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        const [done] = yield* cardsIn(threadId)
        assert.deepStrictEqual(
          [done?.state, done?.note, done?.issues[0]?.from, done?.issues[0]?.became, done?.issues[0]?.changes],
          ['applied', 'PR #12 merged', 'In Review', 'Done', [{ field: 'close', to: null }]],
        )
        assert.deepStrictEqual((yield* tracker.issue('MER-231')).status, { name: 'Done', category: 'done' })
        // Done already, it is left alone.
        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        assert.lengthOf(yield* cardsIn(threadId), 1)
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('move nothing where the project doesn’t move issues along with its tasks', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, threadId, access } = yield* project()
        const changes = yield* IssueChanges
        const instance = yield* Instance
        const { task } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        yield* (yield* Policies).set(projectId, { moveIssues: false }, instance.personId)
        yield* changes.followPullRequest(task.id, 'opened', pr(12))
        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        assert.lengthOf(yield* cardsIn(task.threadId), 0)
        assert.lengthOf(yield* cardsIn(threadId), 0)
        assert.strictEqual((yield* tracker.issue('MER-231')).status.name, 'Todo')
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('make a card with the reason where the tracker refuses, and apply it again from there', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, threadId, access } = yield* project()
        const changes = yield* IssueChanges
        const instance = yield* Instance
        const { task } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        // Where the issue stands before the move: a plain task starting may have moved it to In Progress already, as it does
        // once its issue is attached, and the refused move must leave it exactly there.
        const before = (yield* tracker.issue('MER-231')).status.name
        tracker.failNext('update', 'forbidden')
        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        const [card] = yield* cardsIn(threadId)
        assert.strictEqual(card?.state, 'failed')
        assert.match(card?.issues[0]?.error ?? '', /may not change it/)
        assert.strictEqual((yield* tracker.issue('MER-231')).status.name, before)
        yield* changes.apply(card?.changesId ?? '', instance.personId)
        assert.strictEqual((yield* tracker.issue('MER-231')).status.category, 'done')
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('comment with what landed, and leave the issue open, where the task did only part of it', () => {
      const tracker = linear()
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, threadId, access } = yield* project()
        const changes = yield* IssueChanges
        const { task } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        yield* (yield* Issues).setPart(task.id, true)
        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        assert.deepStrictEqual(tracker.issueComments('MER-231'), [
          'Part of this landed in [PR #12](https://github.com/meridian/api/pull/12), merged:\n\nRate-limit refunds',
        ])
        assert.notStrictEqual((yield* tracker.issue('MER-231')).status.category, 'done')
        assert.deepStrictEqual(
          (yield* cardsIn(threadId)).map((card) => [card.state, card.issues[0]?.changes[0]?.field]),
          [['applied', 'comment']],
        )
        // Taken back, its next merge closes it, as one the task did whole.
        yield* (yield* Issues).setPart(task.id, false)
        yield* changes.followPullRequest(task.id, 'merged', pr(13))
        assert.strictEqual((yield* tracker.issue('MER-231')).status.category, 'done')
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('close each issue of several, and comment on the one the task did only part of', () => {
      const tracker = linear()
      tracker.addIssue({ ref: 'MER-235', title: 'Charge limits too' })
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, access } = yield* project()
        const changes = yield* IssueChanges
        const issues = yield* Issues
        const { task, lead } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-231')
        yield* issues.attach({ projectId, taskId: task.id, issue: 'MER-235' })
        // Only part of the second, by its key: the first stays one the task does whole.
        yield* issues.setPart(task.id, true, 'mer-235')
        assert.deepStrictEqual(
          (yield* issues.allOfTask(task.id)).map((one) => [one.key, one.partOf]),
          [
            ['MER-231', false],
            ['MER-235', true],
          ],
        )
        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        assert.strictEqual((yield* tracker.issue('MER-231')).status.category, 'done')
        assert.notStrictEqual((yield* tracker.issue('MER-235')).status.category, 'done')
        assert.deepStrictEqual(tracker.issueComments('MER-235'), [
          'Part of this landed in [PR #12](https://github.com/meridian/api/pull/12), merged:\n\nRate-limit refunds',
        ])
        assert.deepStrictEqual(tracker.issueComments('MER-231'), [])
        // Its lead names which of them it means, where it names none.
        assert.match(yield* callTool(lead, 'comment_on_issue', { body: 'Hi' }), /came from MER-231, MER-235\. Name the one you mean/)
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })

    it.live('leave an issue done or cancelled as it is', () => {
      const tracker = linear()
      tracker.addIssue({ ref: 'MER-233', title: 'Shipped', status: { name: 'Done', category: 'done' } })
      tracker.addIssue({ ref: 'MER-234', title: 'Dropped', status: { name: 'Canceled', category: 'cancelled' } })
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, threadId, access } = yield* project()
        const changes = yield* IssueChanges
        const { task } = yield* led(projectId, access, 'Rate-limit refunds', 'MER-233')
        yield* changes.followPullRequest(task.id, 'opened', pr(12))
        yield* changes.followPullRequest(task.id, 'merged', pr(12))
        assert.lengthOf(yield* cardsIn(task.threadId), 0)
        assert.lengthOf(yield* cardsIn(threadId), 0)
        assert.strictEqual((yield* tracker.issue('MER-233')).status.name, 'Done')
        const { task: dropped } = yield* led(projectId, access, 'Dropped work', 'MER-234')
        yield* changes.followPullRequest(dropped.id, 'merged', pr(13))
        assert.lengthOf(yield* cardsIn(threadId), 0)
        assert.strictEqual((yield* tracker.issue('MER-234')).status.name, 'Canceled')
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    })
  })
})

describe('issue changes that can only partly apply', () => {
  it.live('shows a card as applying on a second press and sends one tracker update', () =>
    Effect.gen(function* () {
      const entered = yield* Deferred.make<void>()
      const proceed = yield* Deferred.make<void>()
      const tracker = makeFakeService({
        product: 'linear',
        waitsFor: (method) =>
          method === 'update' ? Deferred.succeed(entered, undefined).pipe(Effect.andThen(Deferred.await(proceed))) : Effect.void,
      })
      tracker.addIssue({ ref: 'MER-231', title: 'Rate-limit refunds like charges' })
      yield* Effect.gen(function* () {
        yield* connect('linear')
        const { threadId, access } = yield* project()
        assert.match(yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-231', priority: 'low' }] }), /^Proposed /)
        const [card] = yield* cardsIn(threadId)
        const { personId } = yield* Instance
        const changes = yield* IssueChanges
        const first = yield* Effect.forkChild(changes.apply(card?.changesId ?? '', personId))
        yield* Deferred.await(entered)
        assert.strictEqual((yield* changes.apply(card?.changesId ?? '', personId)).state, 'applying')
        assert.instanceOf(yield* Effect.flip(changes.discard(card?.changesId ?? '', personId)), ChangesClosed)
        yield* Deferred.succeed(proceed, undefined)
        assert.strictEqual((yield* Fiber.join(first)).state, 'applied')
        assert.lengthOf(tracker.issueChanges, 1)
      }).pipe(Effect.provide(withQueries({ linear: tracker })))
    }),
  )

  it.live('keeps successful issues applied and retries only the issue the tracker refused', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { threadId, access } = yield* project()
      const changes = yield* IssueChanges
      const { personId } = yield* Instance
      tracker.failNext('update', 'forbidden', undefined, undefined, { message: 'Only a maintainer can change priority' })
      const said = yield* callTool(access, 'change_issues', {
        changes: [
          { issue: 'MER-231', priority: 'low' },
          { issue: 'MER-232', priority: 'medium' },
        ],
        note: '  ',
        at_once: true,
      })
      assert.include(said, 'MER-231: Linear says this account may not change it: Only a maintainer can change priority')
      assert.notInclude(said, 'MER-232: Linear says')
      const [card] = yield* cardsIn(threadId)
      assert.strictEqual(card?.state, 'failed')
      assert.isNull(card?.note)
      assert.strictEqual(card?.error, 'MER-231 didn’t change.')
      assert.deepStrictEqual(
        card?.issues.map((issue) => [issue.key, issue.applied]),
        [
          ['MER-231', false],
          ['MER-232', true],
        ],
      )
      const after = yield* changes.apply(card?.changesId ?? '', personId)
      assert.strictEqual(after.state, 'applied')
      assert.deepStrictEqual(
        tracker.issueChanges.map(({ ref }) => ref),
        ['MER-232', 'MER-231'],
      )
      assert.instanceOf(yield* Effect.flip(changes.discard(after.changesId, personId)), ChangesClosed)
      assert.instanceOf(yield* Effect.flip(changes.apply('missing', personId)), NotFound)
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('retries a short tracker slowdown and leaves a long or unreadable wait for the person', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { threadId, access } = yield* project()
      const change = () =>
        callTool(access, 'change_issues', {
          changes: [{ issue: 'MER-231', remove_labels: ['bug'], priority: 'low' }],
          at_once: true,
        })
      for (const retryAt of ['tomorrow-ish', new Date(Date.now() + 60 * 60_000).toISOString()]) {
        tracker.failNext('update', 'rate_limited', retryAt)
        assert.include(yield* change(), 'Linear asks Althar to wait before trying again.')
        assert.lengthOf(tracker.issueChanges, 0)
      }
      tracker.failNext('update', 'rate_limited', new Date(Date.now() - 1000).toISOString())
      assert.include(yield* change(), 'Done: MER-231:')
      assert.deepStrictEqual(
        (yield* cardsIn(threadId)).map(({ state }) => state),
        ['failed', 'failed', 'applied'],
      )
      assert.lengthOf(tracker.issueChanges, 1)
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('records why a pending change could not apply after its tracker lost sign-in', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      const connection = yield* connect('linear')
      const { threadId, access } = yield* project()
      const sql = yield* SqlClient.SqlClient
      const changes = yield* IssueChanges
      const { personId } = yield* Instance
      assert.match(yield* callTool(access, 'change_issues', { changes: [{ issue: 'MER-231', priority: 'low' }] }), /^Proposed /)
      const [card] = yield* cardsIn(threadId)
      yield* sql`UPDATE connections SET state = 'reauth_required' WHERE id = ${connection.id}`
      const result = yield* changes.apply(card?.changesId ?? '', personId)
      assert.strictEqual(result.state, 'failed')
      assert.include(result.issues[0]?.error, 'Sign in again in Settings')
      assert.lengthOf(tracker.issueChanges, 0)
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('posts a batch comment where it can and names each issue it could not comment on', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { threadId, access } = yield* project()
      const comment = (issues: ReadonlyArray<string>, body: string) => callTool(access, 'comment_on_issue', { issues, body })
      assert.include(yield* comment(['MER-231', 'MER-232'], '  '), 'comment: it is empty')
      assert.include(yield* comment(['MISSING-1', 'MISSING-2'], 'Ready.'), 'can’t find MISSING-2')
      assert.include(yield* comment(['MER-231', 'https://linear.app/meridian/issue/MER-231'], 'Ready.'), 'Name each issue once')
      assert.lengthOf(yield* cardsIn(threadId), 0)
      tracker.failNext('comment', 'forbidden', undefined, undefined, { message: '' })
      const said = yield* comment(['MER-231', 'MER-232', 'MISSING-1'], '  Ready.  ')
      assert.include(said, 'Commented on MER-232.')
      assert.include(said, 'MER-231: not posted: Linear says this account may not change it.')
      assert.include(said, 'can’t find MISSING-1')
      assert.deepStrictEqual(tracker.issueComments('MER-231'), [])
      assert.deepStrictEqual(tracker.issueComments('MER-232'), ['Ready.'])
      tracker.failNext('comment', 'rejected', undefined, undefined, { message: '' })
      assert.include(yield* callTool(access, 'comment_on_issue', { issue: 'MER-231', body: 'Retry' }), "wasn't posted: Linear refused it.")
      assert.deepStrictEqual(
        (yield* cardsIn(threadId)).map(({ state }) => state),
        ['failed', 'failed'],
      )
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('keeps a proposed batch comment off the tracker until the person applies it', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      const connection = yield* connect('linear')
      const { projectId, threadId } = yield* project()
      const changes = yield* IssueChanges
      const { personId } = yield* Instance
      const made = yield* changes.commentOnEach({
        projectId,
        threadId,
        targets: [
          { connectionId: connection.id, ref: 'MER-231' },
          { connectionId: 'gone', ref: 'MER-232' },
        ],
        body: 'Ready to review.',
        direct: false,
        by: 'coordinator',
        actorId: personId,
      })
      assert.include(made.left[0], 'isn’t connected to Althar any more')
      assert.strictEqual(made.card?.state, 'pending')
      assert.deepStrictEqual(tracker.issueComments('MER-231'), [])
      yield* changes.apply(made.card?.changesId ?? '', personId)
      assert.deepStrictEqual(tracker.issueComments('MER-231'), ['Ready to review.'])
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })
})

describe('issue changes from a lead', () => {
  it.live('tells a lead which names in its batch could be changed and refuses an oversized batch', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const { task, lead } = yield* led(projectId, access, 'Review multiple issue updates', 'MER-231')
      const unknown = { issues: ['MISSING-1', 'MISSING-2'] }
      assert.include(yield* callTool(lead, 'change_issue', { ...unknown, priority: 'low' }), 'can’t find MISSING-2')
      assert.include(yield* callTool(lead, 'comment_on_issue', { ...unknown, body: 'Update' }), 'can’t find MISSING-1')
      assert.include(yield* callTool(lead, 'comment_on_issue', { issues: ['MISSING-1'], body: 'Update' }), 'can’t find MISSING-1')
      assert.include(
        yield* callTool(lead, 'change_issue', {
          issues: Array.from({ length: 51 }, (_, i) => `MER-${i + 1}`),
          priority: 'low',
        }),
        'name at most 50',
      )
      assert.lengthOf(yield* cardsIn(task.threadId), 0)
      const said = yield* callTool(lead, 'change_issue', {
        changes: [
          { issue: 'MISSING-1', priority: 'low' },
          { issue: 'MER-232', priority: 'medium' },
        ],
      })
      assert.include(said, 'Proposed MER-232: priority to Medium.')
      assert.include(said, 'can’t find MISSING-1')
      assert.deepStrictEqual(
        (yield* cardsIn(task.threadId))[0]?.issues.map(({ key }) => key),
        ['MER-232'],
      )
      assert.lengthOf(tracker.issueChanges, 0)
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE external_links SET connection_id = NULL WHERE task_id = ${task.id} AND kind = 'issue'`
      assert.include(yield* callTool(lead, 'change_issue', { priority: 'low' }), 'The tracker MER-231 is on isn’t connected')
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })

  it.live('explains a link refusal and preserves the issue without a link', () => {
    const tracker = linear()
    return Effect.gen(function* () {
      const connection = yield* connect('linear')
      const { projectId, access } = yield* project()
      const { task, lead } = yield* led(projectId, access, 'Link the open pull request', 'MER-231')
      const sql = yield* SqlClient.SqlClient
      const at = new Date().toISOString()
      yield* sql`INSERT INTO external_links ${sql.insert({
        id: yield* newId(Ids.externalLink),
        projectId,
        taskId: task.id,
        connectionId: connection.id,
        product: 'linear',
        kind: 'change',
        externalId: 'pr-12',
        ref: 'meridian/api#12',
        key: '#12',
        url: 'https://github.com/meridian/api/pull/12',
        snapshot: '{}',
        createdAt: at,
        updatedAt: at,
      })}`
      tracker.failNext('link', 'not_found')
      assert.include(yield* callTool(lead, 'link_pull_request'), "Couldn't link #12 to MER-231: Linear doesn’t have it any more")
      assert.deepStrictEqual(tracker.linksOn('MER-231'), [])
      const [card] = yield* cardsIn(task.threadId)
      assert.strictEqual(card?.state, 'failed')
      assert.deepStrictEqual(card?.issues[0]?.changes, [{ field: 'link', to: 'https://github.com/meridian/api/pull/12' }])
      const [stored] = yield* sql<{ title: string }>`
        SELECT json_extract(changes, '$[0].link.title') AS title FROM issue_changes WHERE id = ${card?.changesId ?? ''}`
      assert.strictEqual(stored?.title, '#12: #12')
    }).pipe(Effect.provide(withQueries({ linear: tracker })))
  })
})
