import { isoAfter } from '@althar/testing'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { ApiError, type IssueDraftCard } from '@althar/contracts'
import { ConnectorFailed, makeLinear, products } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { migrations } from '@althar/persistence-sqlite'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Deferred, Duration, Effect, Fiber, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Connectors } from '../../src/store/instance/config'
import { Connections } from '../../src/connections/connections'
import { Coordinator } from '../../src/coordinator/coordinator'
import { coordinatorNews, modelNamer } from '../../src/sessions/briefs/coordinatorNews'
import { NotFound } from '../../src/kit/errors/errors'
import { Instance } from '../../src/store/instance/instance'
import { DraftClosed, DraftUntitled, IssueDrafts, labelsLeftOff, refusedDraft } from '../../src/coordinator/issueDrafts'
import { issuePace, IssuePacing } from '../../src/connections/issues/pace'
import { Issues } from '../../src/connections/issues/issues'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { transcript } from '../../src/store/threads/threads'
import { type ToolAccess } from '../../src/agents/tools/toolServer'
import { commandId, served, socketClient, windowClient } from '../support/socket'
import {
  callTool,
  fakeConnectors,
  HOST,
  hosted,
  items,
  listTools,
  onTestClock,
  repository,
  runtime,
  settle,
  turns,
  until,
} from '../support/support'

/*
 * Issues the coordinator drafts (docs/architecture/06, "Drafting issues"):
 * a card in its thread, filed only when the person says, changed or
 * discarded before that, and what became of it told to the coordinator.
 */

type Services = { readonly github?: FakeService; readonly linear?: FakeService; readonly trello?: FakeService }

/** Filings unpaced, each asked of its tracker at once and never again, but where a test paces them as Althar does. */
const unpaced = { gap: 0, longest: 0, tries: 1, backoff: 0 }

const withQueries = (services: Services, database = ':memory:', pacing = unpaced, more: Parameters<typeof runtime>[2] = {}) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(database, {}, { connectors: fakeConnectors(services), ...more })),
    Layer.provide(Layer.succeed(IssuePacing, pacing)),
  )

const connect = (product: 'github' | 'linear' | 'trello', webUrl?: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    return yield* connections.connectToken({
      product,
      token: 't',
      actorId: instance.personId,
      ...(product === 'trello' ? { key: 'k'.repeat(32) } : {}),
      ...(webUrl === undefined ? {} : { webUrl }),
    })
  })

/** A project, at a folder of its own or one given, and the coordinator as its tools see it. */
const project = (path = repository()) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const threadId = yield* coordinator.thread(opened.projectId)
    const access: ToolAccess = {
      role: 'coordinator',
      projectId: opened.projectId,
      threadId,
      sessionId: 'coordinator-session',
      taskId: null,
    }
    return { projectId: opened.projectId as ProjectId, threadId, access }
  })

/** The issue drafts' cards in a project's coordinator thread, as its screen reads them. */
const cardsOf = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item): ReadonlyArray<IssueDraftCard> => (item.kind === 'issue_draft' ? [item.content] : []))
  })

const linearWith = (...teams: ReadonlyArray<{ readonly id: string; readonly key: string; readonly name: string }>) => {
  const linear = makeFakeService({ product: 'linear' })
  for (const team of teams) linear.addContainer(team)
  return linear
}

const MERIDIAN = { id: 'team-1', key: 'MER', name: 'Meridian' }
const PLATFORM = { id: 'team-2', key: 'PLT', name: 'Platform' }

describe('issue drafts', () => {
  it.live('gives the coordinator actionable errors for an absent title, tracker, or issue container', () => {
    const linear = linearWith()
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      assert.include(yield* callTool(access, 'draft_issue', { title: '  ' }), 'Give the issue a title.')
      assert.include(
        yield* callTool(access, 'draft_issue', { title: 'Retry the webhook', tracker: 'GitHub' }),
        'No tracker called GitHub is connected. Connected: Linear.',
      )
      assert.include(
        yield* callTool(access, 'draft_issue', { title: 'Retry the webhook', tracker: 'Linear', container: 'Meridian' }),
        "This account can't file issues anywhere on Linear.",
      )
      assert.deepStrictEqual(yield* cardsOf(projectId), [])
      assert.deepStrictEqual(linear.created, [])
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('are drafted with every field their tracker has, read against where they go, and say what they left off', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const instance = yield* Instance
      const said = yield* callTool(access, 'draft_issue', {
        title: 'Refund receipts',
        labels: ['payments', 'nonesuch'],
        project: 'Q4 launch',
        milestone: 'Beta',
        cycle: 'current',
        assignee: 'sam',
        estimate: 3,
        due: '2025-11-30',
        type: 'Bug',
      })
      assert.strictEqual(
        said,
        "Drafted the issue “Refund receipts” on Linear, in Meridian. Left off: Althar can’t set its type on Linear: Linear has no issue types: a label says what kind it is. “nonesuch”: Linear makes no label it hasn’t. It has: bug, docs, payments. Nothing is filed until the person files it from its card, where they can change it or discard it; they see it there, so there's no need to repeat it. You'll hear what they decide.",
      )
      const [card] = yield* cardsOf(projectId)
      assert.deepStrictEqual(card?.labels, ['payments'])
      assert.deepStrictEqual(card?.fields, [
        { field: 'assignee', to: 'Sam Rivera' },
        { field: 'project', to: 'Q4 launch' },
        { field: 'milestone', to: 'Beta' },
        { field: 'cycle', to: 'Cycle 12' },
        { field: 'estimate', to: '3' },
        { field: 'due', to: '2025-11-30' },
      ])
      // Linear takes them all as it files one: nothing is left for after.
      yield* (yield* IssueDrafts).file(card?.draftId ?? '', instance.personId)
      const [filed] = linear.created
      assert.deepStrictEqual(
        filed && {
          project: filed.project?.name,
          milestone: filed.milestone?.name,
          cycle: filed.cycle,
          assignees: filed.assignees.map((person) => person.login),
          estimate: filed.estimate,
          due: filed.due,
        },
        { project: 'Q4 launch', milestone: 'Beta', cycle: 'Cycle 12', assignees: ['sam'], estimate: 3, due: '2025-11-30' },
      )
      assert.lengthOf(linear.issueChanges, 0)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('are filed at once where the agent says so, what create can’t take set right after, and its card the record', () => {
    // A tracker that files an issue with its assignee alone: its status and milestone are set as soon as it is filed.
    const linear = makeFakeService({ product: 'linear', creates: ['assignee'] })
    linear.addContainer(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const said = yield* callTool(access, 'draft_issue', {
        title: 'Refund receipts',
        status: 'In Progress',
        milestone: 'Beta',
        file_now: true,
      })
      assert.match(
        said,
        /^Filed the issue “Refund receipts” on Linear, in Meridian, as MER-1: \S+\. Its card in this thread is the record of it\.$/,
      )
      assert.deepStrictEqual(
        linear.issueChanges.map((one) => [one.ref, Object.keys(one.change)]),
        [['MER-1', ['status', 'milestone']]],
      )
      const now = yield* linear.issue('MER-1')
      assert.deepStrictEqual([now.status.name, now.milestone?.name], ['In Progress', 'Beta'])
      const [card] = yield* cardsOf(projectId)
      assert.deepStrictEqual([card?.state, card?.direct, card?.issue?.key, card?.leftOff], ['filed', true, 'MER-1', []])

      // What the tracker refuses after it has filed one leaves it filed, and is said.
      linear.failNext('update', 'forbidden')
      const again = yield* callTool(access, 'draft_issue', { title: 'Refund emails', status: 'Done', file_now: true })
      assert.include(again, 'as MER-2')
      assert.include(again, 'Linear left off: status not set: The fake update failed (forbidden)')
      const [, second] = yield* cardsOf(projectId)
      assert.deepStrictEqual([second?.state, second?.leftOff], ['filed', ['status not set: The fake update failed (forbidden)']])
      assert.strictEqual((yield* linear.issue('MER-2')).status.name, 'Todo')
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it('take a label Jira kept with hyphens for its spaces as the one asked for, not left off', () => {
    assert.deepStrictEqual(labelsLeftOff('jira_cloud', ['needs test', 'docs', 'gone'], ['needs-test', 'docs']), ['gone'])
    assert.deepStrictEqual(labelsLeftOff('github', ['needs test'], ['needs-test']), ['needs test'])
  })

  it.live('are a card the coordinator drafts, filed only when the person says, then told to the coordinator', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, threadId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance

      const said = yield* callTool(access, 'draft_issue', {
        title: 'Refunds skip the rate limiter',
        description: 'Charges go through it; refunds don’t.',
        labels: ['payments', ' payments ', ''],
      })
      assert.match(
        said,
        /^Drafted the issue “Refunds skip the rate limiter” on Linear, in Meridian\. Nothing is filed until the person files it/,
      )
      // Nothing reached the tracker.
      assert.lengthOf(linear.created, 0)
      const [card] = yield* cardsOf(projectId)
      assert.deepStrictEqual(card && { ...card, draftId: '' }, {
        draftId: '',
        product: 'linear',
        tracker: 'Linear',
        container: 'Meridian',
        title: 'Refunds skip the rate limiter',
        body: 'Charges go through it; refunds don’t.',
        labels: ['payments'],
        priority: null,
        state: 'pending',
        error: null,
        issue: null,
        fields: [],
        direct: false,
        leftOff: [],
        waitingUntil: null,
        revision: 1,
      })
      // Asked again with the same title, unsure the first worked, it is the same draft.
      yield* callTool(access, 'draft_issue', { title: 'refunds skip the rate limiter' })
      assert.lengthOf(yield* cardsOf(projectId), 1)

      // Filed, the issue is on the tracker, and the card shows its key and link.
      const filed = yield* drafts.file(card?.draftId ?? '', instance.personId)
      assert.strictEqual(filed.state, 'filed')
      assert.lengthOf(linear.created, 1)
      assert.deepStrictEqual(
        linear.created.map((issue) => ({ title: issue.title, body: issue.body, labels: issue.labels })),
        [{ title: 'Refunds skip the rate limiter', body: 'Charges go through it; refunds don’t.', labels: ['payments'] }],
      )
      const [shown] = yield* cardsOf(projectId)
      assert.strictEqual(shown?.state, 'filed')
      assert.strictEqual(shown?.issue?.key, 'MER-1')
      assert.strictEqual(shown?.issue?.url, linear.created[0]?.url)
      // Filed once: pressing again files nothing more, and it can't change.
      const again = yield* Effect.flip(drafts.file(card?.draftId ?? '', instance.personId))
      assert.instanceOf(again, DraftClosed)
      assert.lengthOf(linear.created, 1)
      assert.instanceOf(
        yield* Effect.flip(drafts.change(card?.draftId ?? '', { title: 'x', body: '', labels: [] }, instance.personId)),
        DraftClosed,
      )

      // A task drafted from it later reads it by its key, through the connection that filed it.
      const issues = yield* Issues
      assert.strictEqual((yield* issues.read('mer-1', projectId)).title, 'Refunds skip the rate limiter')
      assert.match(
        yield* callTool(access, 'draft_task', { title: 'Rate-limit refunds', issue: 'MER-1' }),
        /^Drafted rate-limit-refunds, from MER-1\./,
      )

      // Its thread, read as text, says where it stands.
      assert.match(
        (yield* transcript(threadId, 10_000)).text,
        /\[issue draft\] Refunds skip the rate limiter \(filed, MER-1 https:\/\/linear\.app\//,
      )
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('drafted before priorities still show, with none, once the store is migrated', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const sql = yield* SqlClient.SqlClient
      const { projectId, access } = yield* project()
      yield* callTool(access, 'draft_issue', { title: 'Refunds skip the rate limiter' })
      // Its card as a thread kept it before priorities: it reads as nothing, until the store is migrated.
      yield* sql`UPDATE thread_items SET content = json_remove(content, '$.priority') WHERE kind = 'issue_draft'`
      assert.lengthOf(yield* cardsOf(projectId), 0)
      const changes = migrations.find((migration) => migration.key === '0040_issue_changes') ?? assert.fail('no migration')
      for (const statement of changes.statements.filter((each) => each.startsWith('UPDATE thread_items'))) yield* sql.unsafe(statement)
      const [card] = yield* cardsOf(projectId)
      assert.deepInclude(card, { title: 'Refunds skip the rate limiter', priority: null, state: 'pending' })
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('can be changed before filing, and discarded, which files nothing', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance

      yield* callTool(access, 'draft_issue', { title: 'Flaky checkout test', description: 'Fails one run in ten.' })
      const [first] = yield* cardsOf(projectId)
      yield* drafts.change(
        first?.draftId ?? '',
        { title: ' Flaky checkout e2e ', body: 'Fails on CI.', labels: ['ci', 'ci'] },
        instance.personId,
      )
      const [changed] = yield* cardsOf(projectId)
      assert.deepStrictEqual(
        [changed?.title, changed?.body, changed?.labels, changed?.state],
        ['Flaky checkout e2e', 'Fails on CI.', ['ci'], 'pending'],
      )
      assert.instanceOf(
        yield* Effect.flip(drafts.change(first?.draftId ?? '', { title: '  ', body: '', labels: [] }, instance.personId)),
        DraftUntitled,
      )
      yield* drafts.file(first?.draftId ?? '', instance.personId)
      assert.deepStrictEqual(
        linear.created.map((issue) => [issue.title, issue.body, issue.labels]),
        [['Flaky checkout e2e', 'Fails on CI.', ['ci']]],
      )

      yield* callTool(access, 'draft_issue', { title: 'Rename the env var' })
      const second = (yield* cardsOf(projectId)).find((card) => card.title === 'Rename the env var')
      yield* drafts.discard(second?.draftId ?? '', instance.personId)
      assert.strictEqual((yield* cardsOf(projectId)).find((card) => card.title === 'Rename the env var')?.state, 'discarded')
      assert.lengthOf(linear.created, 1)
      assert.instanceOf(yield* Effect.flip(drafts.file(second?.draftId ?? '', instance.personId)), DraftClosed)
      assert.instanceOf(yield* Effect.flip(drafts.discard(second?.draftId ?? '', instance.personId)), DraftClosed)
      assert.lengthOf(linear.created, 1)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('go without an agent’s credit lines or what looks like a credential, but for the words the person typed', () => {
    const linear = linearWith(MERIDIAN)
    const signed = 'Fails on CI.\n\nAuthorization: Basic made-up-for-a-test\n\nCo-Authored-By: Claude <noreply@anthropic.com>'
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      const filed = (title: string, change?: { readonly title: string; readonly body: string }) =>
        Effect.gen(function* () {
          yield* callTool(access, 'draft_issue', { title, description: signed })
          const id = (yield* cardsOf(projectId)).find((card) => card.title === title)?.draftId ?? ''
          if (change !== undefined) {
            yield* drafts.change(id, { ...change, labels: [] }, instance.personId)
            // Changed again, in its labels alone, it is as much theirs as it was.
            yield* drafts.change(id, { ...change, labels: ['ci'] }, instance.personId)
          }
          yield* drafts.file(id, instance.personId)
          return linear.created.at(-1)?.body
        })
      assert.strictEqual(yield* filed('Flaky checkout'), 'Fails on CI.\n\nAuthorization: Basic [REDACTED]')
      // Its card says what is on the tracker.
      assert.strictEqual(
        (yield* cardsOf(projectId)).find((card) => card.title === 'Flaky checkout')?.body,
        'Fails on CI.\n\nAuthorization: Basic [REDACTED]',
      )
      // Only its title theirs, its description is cleaned all the same.
      assert.strictEqual(
        yield* filed('Flaky login', { title: 'Flaky sign-in', body: signed }),
        'Fails on CI.\n\nAuthorization: Basic [REDACTED]',
      )
      assert.strictEqual(yield* filed('Flaky search', { title: 'Flaky search', body: `${signed}\n\nMine.` }), `${signed}\n\nMine.`)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('say why one wasn’t filed, and file it when tried again', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      yield* callTool(access, 'draft_issue', { title: 'Retry webhooks' })
      const [card] = yield* cardsOf(projectId)

      linear.failNext('create', 'forbidden')
      assert.strictEqual((yield* drafts.file(card?.draftId ?? '', instance.personId)).state, 'failed')
      const [failed] = yield* cardsOf(projectId)
      assert.strictEqual(failed?.state, 'failed')
      assert.match(failed?.error ?? '', /^Linear says this account may not file issues there/)
      assert.lengthOf(linear.created, 0)

      linear.failNext('create', 'rate_limited')
      yield* drafts.file(card?.draftId ?? '', instance.personId)
      assert.match((yield* cardsOf(projectId))[0]?.error ?? '', /asks Althar to wait/)
      linear.failNext('create', 'rejected')
      yield* drafts.file(card?.draftId ?? '', instance.personId)
      assert.match((yield* cardsOf(projectId))[0]?.error ?? '', /fake create failed/i)

      // Changed while it stands failed, then tried again: filed as it now reads.
      yield* drafts.change(card?.draftId ?? '', { title: 'Retry webhooks with backoff', body: '', labels: [] }, instance.personId)
      assert.strictEqual((yield* drafts.file(card?.draftId ?? '', instance.personId)).state, 'filed')
      const [filed] = yield* cardsOf(projectId)
      assert.deepStrictEqual([filed?.state, filed?.error, filed?.issue?.key], ['filed', null, 'MER-1'])
      assert.deepStrictEqual(
        linear.created.map((issue) => issue.title),
        ['Retry webhooks with backoff'],
      )
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('are perhaps filed, not unfiled, when the tracker’s answer is lost or unreadable', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      yield* callTool(access, 'draft_issue', { title: 'Retry webhooks' })
      const [card] = yield* cardsOf(projectId)
      for (const reason of ['unreachable', 'invalid_response'] as const) {
        linear.failNext('create', reason)
        assert.strictEqual((yield* drafts.file(card?.draftId ?? '', instance.personId)).state, 'uncertain')
        const [shown] = yield* cardsOf(projectId)
        assert.strictEqual(shown?.state, 'uncertain')
        assert.strictEqual(
          shown?.error,
          'Its answer was lost, so Althar can’t tell whether Linear filed it. Look on Linear before you file it again.',
        )
      }
      // Once the person has looked, it can still be changed, discarded, or filed again; never on its own.
      assert.lengthOf(linear.created, 0)
      yield* drafts.change(card?.draftId ?? '', { title: 'Retry webhooks, again', body: '', labels: [] }, instance.personId)
      assert.strictEqual((yield* drafts.file(card?.draftId ?? '', instance.personId)).state, 'filed')
      assert.lengthOf(linear.created, 1)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('are perhaps filed when Linear itself says it filed one without saying which, or fails inside', () => {
    // Linear's own adapter, over a stand-in for its API: what it answers is each case's.
    let answer: { readonly status: number; readonly body: unknown } = { status: 200, body: {} }
    const fetch = (_url: string, init?: RequestInit) => {
      const { query } = JSON.parse(typeof init?.body === 'string' ? init.body : '{}') as { query?: string }
      const said = query?.includes('teams(')
        ? { status: 200, body: { data: { teams: { nodes: [MERIDIAN], pageInfo: { hasNextPage: false, endCursor: null } } } } }
        : query?.includes('viewer')
          ? {
              status: 200,
              body: {
                data: { viewer: { id: '1', name: 'You', displayName: 'you' }, organization: { name: 'Meridian', urlKey: 'meridian' } },
              },
            }
          : answer
      return Promise.resolve(
        new Response(JSON.stringify(said.body), { status: said.status, headers: { 'content-type': 'application/json' } }),
      )
    }
    const linear = linearWith(MERIDIAN)
    const connectors = Layer.succeed(
      Connectors,
      Connectors.of({
        products: [{ ...products.linear, make: (options) => ({ tracker: makeLinear({ ...options, fetch }) }), access: linear.access }],
        fetch: () => Promise.reject(new Error('No network in tests')),
        clientIds: {},
        callbackPort: 0,
        cliToken: () => Effect.succeed(null),
      }),
    )
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      yield* callTool(access, 'draft_issue', { title: 'Retry webhooks' })
      const [card] = yield* cardsOf(projectId)
      const stateAfter = (status: number, body: unknown) =>
        Effect.gen(function* () {
          answer = { status, body }
          return (yield* drafts.file(card?.draftId ?? '', instance.personId)).state
        })
      assert.strictEqual(yield* stateAfter(200, { data: { issueCreate: { success: true, issue: null } } }), 'uncertain')
      assert.strictEqual(yield* stateAfter(200, { data: { issueCreate: { success: true } } }), 'uncertain')
      assert.strictEqual(yield* stateAfter(500, { errors: [{ message: 'Internal error' }] }), 'uncertain')
      assert.strictEqual(
        yield* stateAfter(200, { errors: [{ message: 'Oops', extensions: { code: 'INTERNAL_SERVER_ERROR' } }] }),
        'uncertain',
      )
      // A refusal Linear answers with files nothing.
      assert.strictEqual(yield* stateAfter(200, { data: { issueCreate: { success: false, issue: null } } }), 'failed')
      assert.strictEqual(
        yield* stateAfter(400, { errors: [{ message: 'Title is too long', extensions: { code: 'INVALID_INPUT' } }] }),
        'failed',
      )
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(runtime(':memory:', {}, { connectors })),
          // Filed one after another, unpaced as in the tests above, not a second apart.
          Layer.provide(Layer.succeed(IssuePacing, unpaced)),
        ),
      ),
    )
  })

  it.live('fail to file while the tracker wants signing in again, or once its connection is gone', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      const connection = yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      yield* callTool(access, 'draft_issue', { title: 'Retry webhooks' })
      const [card] = yield* cardsOf(projectId)
      // Refused, and refused again on Althar's second look: the sign-in is no good.
      linear.failNext('create', 'unauthorized')
      linear.failNext('account', 'unauthorized')
      yield* drafts.file(card?.draftId ?? '', instance.personId)
      assert.match((yield* cardsOf(projectId))[0]?.error ?? '', /^Linear didn’t take Althar’s sign-in\. Sign in again in Settings/)
      // Until it is signed in again, Althar doesn't ask.
      yield* drafts.file(card?.draftId ?? '', instance.personId)
      assert.match((yield* cardsOf(projectId))[0]?.error ?? '', /^Linear didn’t take Althar’s sign-in/)
      yield* (yield* Connections).remove(connection.id, instance.personId)
      yield* drafts.file(card?.draftId ?? '', instance.personId)
      assert.match((yield* cardsOf(projectId))[0]?.error ?? '', /^The connection to Linear is gone/)
      assert.lengthOf(linear.created, 0)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('go where the project’s issues come from, or where the coordinator says', () => {
    const { working } = hosted()
    const github = makeFakeService({ pushUrl: () => '' })
    github.addRepository(['meridian', 'api'])
    github.addRepository(['meridian', 'web'])
    const linear = linearWith(MERIDIAN, PLATFORM)
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      yield* connect('linear')
      const { projectId, access } = yield* project(working)
      const named = (title: string) =>
        Effect.map(cardsOf(projectId), (cards) => {
          const card = cards.find((one) => one.title === title)
          return `${card?.tracker ?? ''} / ${card?.container ?? ''}`
        })

      // Nothing named, and no issue yet: the project's own repository.
      yield* callTool(access, 'draft_issue', { title: 'On the repository' })
      assert.strictEqual(yield* named('On the repository'), 'GitHub / meridian/api')
      // A tracker named with several places, none named: Althar says which it has.
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Somewhere on Linear', tracker: 'linear' }),
        'Say where on Linear it goes, as container: MER (Meridian), PLT (Platform).',
      )
      yield* callTool(access, 'draft_issue', { title: 'On Platform', tracker: 'Linear', container: 'plt' })
      assert.strictEqual(yield* named('On Platform'), 'Linear / Platform')
      yield* callTool(access, 'draft_issue', { title: 'On the web', tracker: 'github', container: 'meridian/web' })
      assert.strictEqual(yield* named('On the web'), 'GitHub / meridian/web')
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Nowhere', tracker: 'Linear', container: 'Payments' }),
        'Linear has nowhere called Payments for issues. It has: MER (Meridian), PLT (Platform).',
      )
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'On Jira', tracker: 'jira' }),
        'No tracker called jira is connected. Connected: GitHub, Linear.',
      )
      assert.strictEqual(yield* callTool(access, 'draft_issue', { title: '  ' }), 'Give the issue a title.')
      assert.match(yield* callTool(access, 'draft_issue', { title: 7 }), /couldn't read that/)
      github.failNext('containers', 'unreachable')
      assert.match(yield* callTool(access, 'draft_issue', { title: 'Unasked' }), /^Althar couldn't ask the tracker where issues go/)

      // Once one is filed on Linear, that is where the project's issues come from.
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      const platform = (yield* cardsOf(projectId)).find((card) => card.title === 'On Platform')
      yield* drafts.file(platform?.draftId ?? '', instance.personId)
      yield* callTool(access, 'draft_issue', { title: 'After one was filed' })
      assert.strictEqual(yield* named('After one was filed'), 'Linear / Platform')
    }).pipe(Effect.provide(withQueries({ github, linear })))
  })

  it.live('tell two connections of one tracker apart, by site, and keep a draft per place', () => {
    // Two GitHub servers, each its own service: one has acme/tools, both have meridian/api.
    const ours = makeFakeService({ pushUrl: () => '' })
    ours.addRepository(['meridian', 'api'])
    const theirs = makeFakeService({ pushUrl: () => '' })
    theirs.addRepository(['meridian', 'api'])
    theirs.addRepository(['acme', 'tools'])
    const connectors = Layer.succeed(
      Connectors,
      Connectors.of({
        products: [
          {
            ...products.github,
            make: (options) => {
              const service = options.webUrl.includes('ghe.test') ? theirs : ours
              return { host: service, tracker: service }
            },
            access: ours.access,
          },
        ],
        fetch: () => Promise.reject(new Error('No network in tests')),
        clientIds: {},
        callbackPort: 0,
        cliToken: () => Effect.succeed(null),
      }),
    )
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      yield* connect('github', 'https://ghe.test')
      const { projectId, access } = yield* project()
      const trackerOf = (title: string) =>
        Effect.map(cardsOf(projectId), (cards) => {
          const card = cards.find((one) => one.title === title)
          return `${card?.tracker ?? ''} / ${card?.container ?? ''}`
        })
      // Nothing to choose by: which is asked, by the names that tell them apart.
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Anywhere' }),
        'Say which tracker it goes on, as tracker: GitHub (ghe.test), GitHub (github.test).',
      )
      // A repository only one of them has goes there, and the card says which.
      yield* callTool(access, 'draft_issue', { title: 'Tools', tracker: 'GitHub', container: 'acme/tools' })
      assert.strictEqual(yield* trackerOf('Tools'), 'GitHub (ghe.test) / acme/tools')
      yield* callTool(access, 'draft_issue', { title: 'Tools elsewhere', container: 'acme/tools' })
      assert.strictEqual(yield* trackerOf('Tools elsewhere'), 'GitHub (ghe.test) / acme/tools')
      // One both have is asked about, never guessed; named by site, it is clear.
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Api', tracker: 'github', container: 'meridian/api' }),
        'Say which tracker it goes on, as tracker: GitHub (ghe.test), GitHub (github.test).',
      )
      yield* callTool(access, 'draft_issue', { title: 'Api', tracker: 'https://ghe.test/', container: 'meridian/api' })
      assert.strictEqual(yield* trackerOf('Api'), 'GitHub (ghe.test) / meridian/api')
      // The same title for another place is another draft, not the first one again.
      yield* callTool(access, 'draft_issue', { title: 'Api', tracker: 'GitHub (github.test)', container: 'meridian/api' })
      const apis = (yield* cardsOf(projectId)).filter((card) => card.title === 'Api').map((card) => card.tracker)
      assert.deepStrictEqual(apis, ['GitHub (ghe.test)', 'GitHub (github.test)'])
      // For the same place, it is the first again.
      yield* callTool(access, 'draft_issue', { title: 'api', tracker: 'ghe.test', container: 'meridian/api' })
      assert.lengthOf(
        (yield* cardsOf(projectId)).filter((card) => card.title.toLowerCase() === 'api'),
        2,
      )
      // Nowhere by that name on either: what each has.
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Lost', container: 'acme/lost' }),
        'No connected tracker has anywhere called acme/lost for issues. They have: GitHub (ghe.test): meridian/api, GitHub (ghe.test): acme/tools, GitHub (github.test): meridian/api.',
      )
      // Filed, it is on the server it was drafted for.
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      const tools = (yield* cardsOf(projectId)).find((card) => card.title === 'Tools')
      yield* drafts.file(tools?.draftId ?? '', instance.personId)
      assert.deepStrictEqual([theirs.created.map((issue) => issue.title), ours.created.length], [['Tools'], 0])
    }).pipe(Effect.provide(Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors })))))
  })

  it.live('say so when there is nowhere to draft one, or no single place to choose', () => {
    const linear = linearWith(MERIDIAN, PLATFORM)
    const trello = makeFakeService({ product: 'trello' })
    return Effect.gen(function* () {
      const { access } = yield* project()
      assert.match(yield* callTool(access, 'draft_issue', { title: 'Lost' }), /^The person has no tracker connected to Althar/)
      yield* connect('linear')
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Which team' }),
        'Say where on Linear it goes, as container: MER (Meridian), PLT (Platform).',
      )
      yield* connect('trello')
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'Which tracker' }),
        'Say which tracker it goes on, as tracker: Linear, Trello.',
      )
      // A tracker with nowhere this account can file.
      assert.strictEqual(
        yield* callTool(access, 'draft_issue', { title: 'On Trello', tracker: 'trello' }),
        "This account can't file issues anywhere on Trello.",
      )
    }).pipe(Effect.provide(withQueries({ linear, trello })))
  })

  it.live('go where the one tracker that has the place named is, though another couldn’t say where its issues go', () => {
    const linear = linearWith(MERIDIAN, PLATFORM)
    const trello = makeFakeService({ product: 'trello' })
    trello.addContainer({ id: 'board-1', name: 'Roadmap' })
    return Effect.gen(function* () {
      yield* connect('linear')
      yield* connect('trello')
      const { projectId, access } = yield* project()
      trello.failNext('containers', 'unreachable')
      assert.match(
        yield* callTool(access, 'draft_issue', { title: 'On Platform', container: 'PLT' }),
        /^Drafted the issue “On Platform” on Linear, in Platform\./,
      )
      // Asked of one tracker alone, its failure to say stands.
      trello.failNext('containers', 'unreachable')
      assert.match(
        yield* callTool(access, 'draft_issue', { title: 'On the roadmap', tracker: 'trello', container: 'Roadmap' }),
        /^Althar couldn't ask the tracker where issues go/,
      )
      const [card] = yield* cardsOf(projectId)
      assert.deepInclude(card, { tracker: 'Linear', container: 'Platform', title: 'On Platform' })
      assert.lengthOf(yield* cardsOf(projectId), 1)
    }).pipe(Effect.provide(withQueries({ linear, trello })))
  })

  it.live('take a tracker or a place named as nothing as not named, and list the first twenty places where there are more', () => {
    const many = Array.from({ length: 25 }, (_, index) => ({ id: `team-${index + 1}`, key: `T${index + 1}`, name: `Team ${index + 1}` }))
    const linear = linearWith(...many)
    return Effect.gen(function* () {
      yield* connect('linear')
      const { access } = yield* project()
      const asked = yield* callTool(access, 'draft_issue', { title: 'Somewhere', tracker: ' ', container: '' })
      assert.isTrue(asked.startsWith('Say where on Linear it goes, as container: T1 (Team 1), T2 (Team 2), '), asked)
      assert.isTrue(asked.endsWith('T20 (Team 20), and 5 more.'), asked)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('say a tracker’s refusal in Althar’s words where the tracker gave none of its own', () => {
    const fake = linearWith(MERIDIAN)
    const refusals: Array<ConnectorFailed['reason']> = ['forbidden', 'rejected']
    // A tracker that refuses without a word, as some answer a 403 or a 422.
    const linear: FakeService = {
      ...fake,
      create: () => Effect.fail(new ConnectorFailed({ product: 'linear', reason: refusals.shift() ?? 'rejected', message: '' })),
    }
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      yield* callTool(access, 'draft_issue', { title: 'Retry webhooks' })
      const [card] = yield* cardsOf(projectId)
      assert.deepInclude(yield* drafts.file(card?.draftId ?? '', instance.personId), {
        state: 'failed',
        error: 'Linear says this account may not file issues there',
      })
      assert.deepInclude(yield* drafts.file(card?.draftId ?? '', instance.personId), { state: 'failed', error: 'Linear refused it.' })
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('are filed once when the person presses File twice at once', () => {
    const fake = linearWith(MERIDIAN)
    // A tracker that takes a moment to file one, as a real one does.
    const linear: FakeService = {
      ...fake,
      create: (container, issue) => Effect.andThen(Effect.sleep('300 millis'), fake.create(container, issue)),
    }
    return Effect.gen(function* () {
      yield* connect('linear')
      const { projectId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      yield* callTool(access, 'draft_issue', { title: 'Retry webhooks' })
      const [card] = yield* cardsOf(projectId)
      const both = yield* Effect.all(
        [drafts.file(card?.draftId ?? '', instance.personId), drafts.file(card?.draftId ?? '', instance.personId)],
        { concurrency: 'unbounded' },
      )
      // The one pressed second sees the first under way: waiting its turn, or being filed.
      assert.sameMembers(
        both.map((one) => (one.state === 'waiting' ? 'filing' : one.state)),
        ['filing', 'filed'],
      )
      assert.lengthOf(fake.created, 1)
      assert.strictEqual((yield* cardsOf(projectId))[0]?.state, 'filed')
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('are filed only as the person saw them: one a socket changed since files nothing until they press again', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.scoped(
      Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, access } = yield* project()
        const socket = yield* socketClient
        const window = yield* windowClient
        yield* callTool(access, 'draft_issue', { title: 'Flaky checkout test', description: 'Fails one run in ten.' })
        const [seen] = yield* cardsOf(projectId)
        const draftId = seen?.draftId ?? ''
        assert.strictEqual(seen?.revision, 1)
        // Changed from a socket after the person's window showed it: their File, of what they saw, files nothing.
        yield* socket.ChangeIssueDraft({
          commandId: commandId(),
          draftId,
          title: 'Delete the checkout tests',
          body: 'They fail.',
          labels: [],
        })
        const refused = yield* Effect.flip(window.FileIssueDraft({ commandId: commandId(), draftId, revision: seen?.revision ?? 0 }))
        assert.instanceOf(refused, ApiError)
        assert.deepStrictEqual(
          [refused.reason, refused instanceof ApiError ? refused.code : undefined, refused.message],
          ['DraftChanged', { _tag: 'DraftChanged', what: 'issue' }, 'The issue draft changed since you looked. Look again, then file it.'],
        )
        assert.lengthOf(linear.created, 0)
        const [now] = yield* cardsOf(projectId)
        assert.deepStrictEqual([now?.title, now?.state, now?.revision], ['Delete the checkout tests', 'pending', 2])
        // Pressed again on the draft as it is now, it files that.
        yield* window.FileIssueDraft({ commandId: commandId(), draftId, revision: now?.revision ?? 0 })
        assert.deepStrictEqual(
          linear.created.map((issue) => issue.title),
          ['Delete the checkout tests'],
        )
        // A window from before, which says no revision, files the draft as it is now, as it always did.
        yield* callTool(access, 'draft_issue', { title: 'Rename the env var' })
        const other = (yield* cardsOf(projectId)).find((card) => card.title === 'Rename the env var')?.draftId ?? ''
        yield* socket.ChangeIssueDraft({ commandId: commandId(), draftId: other, title: 'Rename the env vars', body: '', labels: [] })
        yield* window.FileIssueDraft({ commandId: commandId(), draftId: other })
        assert.deepStrictEqual(
          linear.created.map((issue) => issue.title),
          ['Delete the checkout tests', 'Rename the env vars'],
        )
      }),
    ).pipe(
      Effect.provide(
        served(runtime(':memory:', {}, { connectors: fakeConnectors({ linear }) })).pipe(
          Layer.provide(Layer.succeed(IssuePacing, unpaced)),
        ),
      ),
    )
  })

  it.live('that aren’t there can’t be filed or discarded', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      assert.instanceOf(yield* Effect.flip(drafts.file('draft_none', instance.personId)), NotFound)
      assert.instanceOf(yield* Effect.flip(drafts.discard('draft_none', instance.personId)), NotFound)
      // A failure that isn't about where it goes reaches the tool as it is.
      const other = new Error('The store is busy')
      assert.strictEqual(refusedDraft(other), other)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('tell the coordinator what the person did with them', () => {
    const linear = linearWith(MERIDIAN)
    return Effect.gen(function* () {
      yield* connect('linear')
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId, access } = yield* project()
      const drafts = yield* IssueDrafts
      const instance = yield* Instance
      const coordinator = yield* Coordinator
      // It has spoken once: what it hears is what came after.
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
      const draftOf = (title: string) =>
        Effect.gen(function* () {
          yield* callTool(access, 'draft_issue', { title })
          return (yield* cardsOf(projectId)).find((card) => card.title === title)?.draftId ?? ''
        })
      const filed = yield* draftOf('Refunds skip the limiter')
      yield* drafts.change(filed, { title: 'Refunds skip the rate limiter', body: '', labels: [] }, instance.personId)
      yield* drafts.file(filed, instance.personId)
      yield* drafts.discard(yield* draftOf('Rename the env var'), instance.personId)
      yield* drafts.change(yield* draftOf('Flaky test'), { title: 'Flaky checkout test', body: '', labels: [] }, instance.personId)
      const failing = yield* draftOf('Retry webhooks')
      linear.failNext('create', 'unreachable')
      yield* drafts.file(failing, instance.personId)
      // Perhaps filed, then discarded: still perhaps on the tracker.
      const doubted = yield* draftOf('Doubted')
      linear.failNext('create', 'invalid_response')
      yield* drafts.file(doubted, instance.personId)
      yield* drafts.discard(doubted, instance.personId)
      const refused = yield* draftOf('Refused')
      linear.failNext('create', 'rejected')
      yield* drafts.file(refused, instance.personId)
      // Left alone, a draft says nothing.
      yield* draftOf('Untouched')

      const news = (yield* coordinatorNews(threadId, projectId, yield* modelNamer)) ?? ''
      assert.match(news, /^Since you last spoke, in Althar:\n/)
      assert.match(
        news,
        /- The issue “Refunds skip the rate limiter” \(you drafted it as “Refunds skip the limiter”\) is filed on Linear, in Meridian, as MER-1: https:\/\/linear\.app\/\S+\. The person changed it before filing it\./,
      )
      assert.include(news, '- The person discarded the issue “Rename the env var”: nothing was filed.')
      assert.include(
        news,
        '- The person discarded the issue “Doubted” without filing it again. An earlier try may have reached Linear before its answer was lost, so it may be there; Althar doesn’t know.',
      )
      assert.notInclude(news, '“Doubted”: nothing was filed')
      assert.include(
        news,
        '- The person changed the issue you drafted (you drafted it as “Flaky test”): it now reads “Flaky checkout test”, and waits on them to file it.',
      )
      assert.include(
        news,
        '- The issue “Retry webhooks” may or may not be on Linear: Its answer was lost, so Althar can’t tell whether Linear filed it. Look on Linear before you file it again. The person decides once they have looked.',
      )
      assert.include(
        news,
        '- The issue “Refused” couldn’t be filed on Linear: The fake create failed (rejected) The person can file it again from its card.',
      )
      assert.notInclude(news, 'Untouched')
      assert.match(news, /Speak of these issues as they are now, not as you drafted them\.$/)
    }).pipe(Effect.provide(withQueries({ linear })))
  })

  it.live('left being filed when Althar closed are each settled, though one can’t be', () => {
    const linear = linearWith(MERIDIAN)
    const database = join(mkdtempSync(join(tmpdir(), 'althar-drafts-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const projectId = yield* Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, access } = yield* project()
        for (const title of ['First', 'Second']) yield* callTool(access, 'draft_issue', { title })
        const sql = yield* SqlClient.SqlClient
        yield* sql`UPDATE issue_drafts SET state = 'filing'`
        yield* sql.unsafe(
          `CREATE TRIGGER held BEFORE UPDATE ON issue_drafts WHEN OLD.title = 'First' BEGIN SELECT RAISE(ABORT, 'held'); END`,
        )
        return projectId
      }).pipe(Effect.provide(withQueries({ linear }, database)))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        assert.deepStrictEqual(yield* sql`SELECT title, state FROM issue_drafts WHERE project_id = ${projectId} ORDER BY rowid`, [
          { title: 'First', state: 'filing' },
          { title: 'Second', state: 'uncertain' },
        ])
      }).pipe(Effect.provide(withQueries({ linear }, database)))
    })
  })

  it.live('left being filed when Althar closed are said to be uncertain, not filed again', () => {
    const linear = linearWith(MERIDIAN)
    const database = join(mkdtempSync(join(tmpdir(), 'althar-drafts-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const projectId = yield* Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, access } = yield* project()
        yield* callTool(access, 'draft_issue', { title: 'Half filed' })
        const sql = yield* SqlClient.SqlClient
        // As if Althar closed while the tracker was being asked.
        yield* sql`UPDATE issue_drafts SET state = 'filing'`
        return projectId
      }).pipe(Effect.provide(withQueries({ linear }, database)))
      yield* Effect.gen(function* () {
        const [card] = yield* cardsOf(projectId)
        assert.strictEqual(card?.state, 'uncertain')
        assert.strictEqual(card?.error, 'Althar closed while filing this. Look on Linear for it before you file it again.')
        assert.lengthOf(linear.created, 0)
      }).pipe(Effect.provide(withQueries({ linear }, database)))
    })
  })

  describe('paced on their tracker', () => {
    // Their search index looks for what changed once a minute, not every 300 milliseconds: these tests move their clock on,
    // by an hour at most, and each look in it would run.
    const paced = (services: Services, database?: string) =>
      withQueries(services, database, issuePace, { finderEvery: Duration.minutes(1) })
    const cardOf = (projectId: string, title: string) =>
      Effect.map(cardsOf(projectId), (cards) => cards.find((one) => one.title === title) ?? assert.fail(`no card ${title}`))
    /** Waits for the card of a title to be there and pass the check: one drafted as it is filed is there only once its call drafts it. */
    const cardWhen = (projectId: string, title: string, check: (card: IssueDraftCard) => boolean) =>
      Effect.map(
        until(cardsOf(projectId), (cards) => cards.some((one) => one.title === title && check(one)), `the card of ${title}`),
        (cards) => cards.find((one) => one.title === title && check(one)) ?? assert.fail(`no card ${title}`),
      )
    /** Drafts each title on Linear, as a card, filing none. */
    const drafted = (access: ToolAccess, projectId: string, ...titles: ReadonlyArray<string>) =>
      Effect.forEach(titles, (title) =>
        Effect.andThen(
          callTool(access, 'draft_issue', { title, tracker: 'linear' }),
          Effect.map(cardOf(projectId, title), (card) => card.draftId),
        ),
      )

    it.effect('wait their turn on the account, and for the reset its tracker says, saying until when, then are each filed once', () => {
      const linear = linearWith(MERIDIAN)
      return onTestClock(
        Effect.gen(function* () {
          yield* connect('linear')
          const { projectId, access } = yield* project()
          const drafts = yield* IssueDrafts
          const instance = yield* Instance
          const [first = '', second = ''] = yield* drafted(access, projectId, 'First', 'Second')
          const reset = new Date((yield* Clock.currentTimeMillis) + 20_000).toISOString()
          linear.failNext('create', 'rate_limited', reset, 429)
          const filing = yield* Effect.forkChild(drafts.file(first, instance.personId))
          // Refused for too many calls, it waits for the reset Linear said, and its card says so.
          assert.strictEqual((yield* cardWhen(projectId, 'First', (card) => card.waitingUntil != null)).waitingUntil, reset)
          const next = yield* Effect.forkChild(drafts.file(second, instance.personId))
          // The second waits its turn behind it, with no time of its own to say.
          assert.deepInclude(yield* cardWhen(projectId, 'Second', (card) => card.state === 'waiting'), { waitingUntil: null })
          assert.lengthOf(linear.created, 0)
          yield* TestClock.adjust('20 seconds')
          assert.strictEqual((yield* Fiber.join(filing)).state, 'filed')
          // A second after the first was asked again, the next on the account is asked.
          yield* TestClock.adjust('1 second')
          assert.strictEqual((yield* Fiber.join(next)).state, 'filed')
          assert.deepStrictEqual(
            linear.created.map((issue) => issue.title),
            ['First', 'Second'],
          )
          assert.deepInclude(yield* cardOf(projectId, 'First'), { state: 'filed', waitingUntil: null, error: null })
        }).pipe(Effect.provide(paced({ linear }))),
      )
    })

    it.effect('say a reset further off than Althar waits, ask nothing more of the account until it, and leave other accounts be', () => {
      const linear = linearWith(MERIDIAN)
      const trello = makeFakeService({ product: 'trello' })
      trello.addContainer({ id: 'board-1', name: 'Roadmap' })
      return onTestClock(
        Effect.gen(function* () {
          yield* connect('linear')
          yield* connect('trello')
          const { projectId, access } = yield* project()
          const drafts = yield* IssueDrafts
          const instance = yield* Instance
          const [first = '', second = ''] = yield* drafted(access, projectId, 'First', 'Second')
          linear.failNext('create', 'rate_limited', new Date((yield* Clock.currentTimeMillis) + 60 * 60_000).toISOString(), 429)
          const refused = yield* drafts.file(first, instance.personId)
          assert.deepInclude(refused, {
            state: 'failed',
            error: 'Linear asks Althar to wait about 60 minutes before it files more, so nothing was filed. File it again then.',
          })
          // Linear isn't asked again while it said to wait: a call now would be refused as this one says.
          linear.failNext('create', 'rejected', undefined, 400, { message: 'Asked while held' })
          assert.match((yield* drafts.file(second, instance.personId)).error ?? '', /^Linear asks Althar to wait about 60 minutes/)
          // Another account is not held by it.
          yield* callTool(access, 'draft_issue', { title: 'On the roadmap', tracker: 'trello', container: 'Roadmap' })
          assert.strictEqual((yield* drafts.file((yield* cardOf(projectId, 'On the roadmap')).draftId, instance.personId)).state, 'filed')
          assert.lengthOf(linear.created, 0)
          // Once the reset is past, Linear is asked again.
          yield* TestClock.adjust('1 hour')
          assert.strictEqual((yield* drafts.file(second, instance.personId)).error, 'Asked while held')
          const again = yield* Effect.forkChild(drafts.file(first, instance.personId))
          yield* TestClock.adjust('1 second')
          assert.strictEqual((yield* Fiber.join(again)).state, 'filed')
          assert.deepStrictEqual(
            linear.created.map((issue) => issue.title),
            ['First'],
          )
        }).pipe(Effect.provide(paced({ linear, trello }))),
      )
    })

    it.effect('take a usage limit Linear refuses with as its refusal, not a wait, and never ask again for it', () => {
      const linear = linearWith(MERIDIAN)
      return onTestClock(
        Effect.gen(function* () {
          yield* connect('linear')
          const { projectId, access } = yield* project()
          const drafts = yield* IssueDrafts
          const instance = yield* Instance
          const [first = '', second = ''] = yield* drafted(access, projectId, 'First', 'Second')
          linear.failNext('create', 'rejected', undefined, 400, { message: 'Usage limit exceeded' })
          assert.deepInclude(yield* drafts.file(first, instance.personId), { state: 'failed', error: 'Usage limit exceeded' })
          assert.lengthOf(linear.created, 0)
          // Nothing to wait for but the account's pace: the next is asked a second on.
          const next = yield* Effect.forkChild(drafts.file(second, instance.personId))
          yield* TestClock.adjust('1 second')
          assert.strictEqual((yield* Fiber.join(next)).state, 'filed')
          assert.deepStrictEqual(
            linear.created.map((issue) => issue.title),
            ['Second'],
          )
        }).pipe(Effect.provide(paced({ linear }))),
      )
    })

    it.effect('are never sent once discarded while they wait, nor when their filing stops while they do', () => {
      const linear = linearWith(MERIDIAN)
      return onTestClock(
        Effect.gen(function* () {
          yield* connect('linear')
          const { projectId, access } = yield* project()
          const drafts = yield* IssueDrafts
          const instance = yield* Instance
          const [first = '', second = ''] = yield* drafted(access, projectId, 'First', 'Second')
          linear.failNext('create', 'rate_limited', new Date((yield* Clock.currentTimeMillis) + 20_000).toISOString(), 429)
          const filing = yield* Effect.forkChild(drafts.file(first, instance.personId))
          yield* cardWhen(projectId, 'First', (card) => card.waitingUntil != null)
          // Waiting, it can't change, only be discarded.
          const changed = yield* Effect.flip(drafts.change(first, { title: 'First', body: 'More', labels: [] }, instance.personId))
          assert.instanceOf(changed, DraftClosed)
          yield* drafts.discard(first, instance.personId)
          yield* TestClock.adjust('20 seconds')
          assert.strictEqual((yield* Fiber.join(filing)).state, 'discarded')

          linear.failNext('create', 'rate_limited', new Date((yield* Clock.currentTimeMillis) + 20_000).toISOString(), 429)
          const stopped = yield* Effect.forkChild(drafts.file(second, instance.personId))
          yield* cardWhen(projectId, 'Second', (card) => card.waitingUntil != null)
          yield* Fiber.interrupt(stopped)
          assert.deepInclude(yield* cardOf(projectId, 'Second'), {
            state: 'failed',
            error: 'Althar stopped before it asked Linear, so nothing was filed. File it again.',
            waitingUntil: null,
          })
          yield* TestClock.adjust('20 seconds')
          assert.lengthOf(linear.created, 0)
        }).pipe(Effect.provide(paced({ linear }))),
      )
    })

    it.effect('filed at once, are said to the agent as they ended: discarded while they waited, or perhaps filed, never refused', () => {
      const linear = linearWith(MERIDIAN)
      return onTestClock(
        Effect.gen(function* () {
          yield* connect('linear')
          const { projectId, access } = yield* project()
          const drafts = yield* IssueDrafts
          const instance = yield* Instance
          linear.failNext('create', 'rate_limited', new Date((yield* Clock.currentTimeMillis) + 20_000).toISOString(), 429)
          const asking = yield* Effect.forkChild(callTool(access, 'draft_issue', { title: 'First', tracker: 'linear', file_now: true }))
          const waiting = yield* cardWhen(projectId, 'First', (card) => card.waitingUntil != null)
          yield* drafts.discard(waiting.draftId, instance.personId)
          yield* TestClock.adjust('20 seconds')
          assert.strictEqual(
            yield* Fiber.join(asking),
            "Drafted the issue “First”, but the person discarded it while it waited its turn on Linear, so nothing was sent. Don't draft it again unless they ask.",
          )
          assert.lengthOf(linear.created, 0)

          linear.failNext('create', 'unreachable')
          const lost = yield* Effect.forkChild(callTool(access, 'draft_issue', { title: 'Second', tracker: 'linear', file_now: true }))
          yield* TestClock.adjust('1 second')
          assert.strictEqual(
            yield* Fiber.join(lost),
            "Drafted the issue “Second” and asked Linear to file it, but Althar can't tell whether it did: Its answer was lost, so Althar can’t tell whether Linear filed it. Look on Linear before you file it again. Its card says so. Don't draft or file it again: the person looks on Linear first.",
          )
          assert.strictEqual((yield* cardOf(projectId, 'Second')).state, 'uncertain')
        }).pipe(Effect.provide(paced({ linear }))),
      )
    })

    it.effect('stopped while the tracker is asked, are perhaps filed, not filed again', () => {
      const fake = linearWith(MERIDIAN)
      const asked = Deferred.makeUnsafe<void>()
      const linear: FakeService = { ...fake, create: () => Effect.andThen(Deferred.succeed(asked, undefined), Effect.never) }
      return onTestClock(
        Effect.gen(function* () {
          yield* connect('linear')
          const { projectId, access } = yield* project()
          const drafts = yield* IssueDrafts
          const instance = yield* Instance
          const [first = ''] = yield* drafted(access, projectId, 'First')
          const filing = yield* Effect.forkChild(drafts.file(first, instance.personId))
          yield* Deferred.await(asked)
          yield* Fiber.interrupt(filing)
          assert.deepInclude(yield* cardOf(projectId, 'First'), {
            state: 'uncertain',
            error: 'Althar stopped while filing this. Look on Linear for it before you file it again.',
          })
        }).pipe(Effect.provide(paced({ linear }))),
      )
    })

    it.live('left waiting when Althar closed were never sent: not filed, to file again', () => {
      const linear = linearWith(MERIDIAN)
      const database = join(mkdtempSync(join(tmpdir(), 'althar-drafts-')), 'althar.sqlite')
      return Effect.gen(function* () {
        const projectId = yield* Effect.gen(function* () {
          yield* connect('linear')
          const { projectId, access } = yield* project()
          yield* callTool(access, 'draft_issue', { title: 'Queued' })
          const sql = yield* SqlClient.SqlClient
          // As if Althar closed while it waited for Linear's reset.
          yield* sql`UPDATE issue_drafts SET state = 'waiting', waiting_until = ${isoAfter(60 * 60_000)}`
          return projectId
        }).pipe(Effect.provide(paced({ linear }, database)))
        yield* Effect.gen(function* () {
          const [card] = yield* cardsOf(projectId)
          assert.deepInclude(card, {
            state: 'failed',
            error: 'Althar closed before it asked Linear, so nothing was filed. File it again.',
            waitingUntil: null,
          })
          assert.lengthOf(linear.created, 0)
        }).pipe(Effect.provide(paced({ linear }, database)))
      })
    })
  })

  describe('of a task’s lead', () => {
    /** A task started with a lead at work, and the lead's tools as it is given them. */
    const led = (title: string) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { projectId, access } = yield* project()
        assert.match(yield* callTool(access, 'start_task', { title, description: 'Wait.', lead: { agent: 'claude-code' } }), /^Started /)
        const [task] = yield* sql<{ id: string; threadId: string }>`
          SELECT k.id, t.id AS thread_id FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.title = ${title}`
        const [session] = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task?.threadId ?? ''}`
        const lead: ToolAccess = {
          role: 'lead',
          projectId,
          threadId: task?.threadId ?? '',
          sessionId: session?.id ?? '',
          taskId: task?.id ?? null,
        }
        return { projectId, task: task ?? assert.fail('no task'), lead }
      })

    /** The issue drafts' cards in a thread, as the store has them. */
    const cardsIn = (threadId: string) =>
      Effect.map(items(threadId), (all) =>
        all.flatMap((item) => (item.kind === 'issue_draft' ? [item.content as unknown as IssueDraftCard] : [])),
      )

    it.live('are a card in the task’s thread, put the task in Needs you, and tell the lead its key once filed', () => {
      const linear = linearWith(MERIDIAN)
      return Effect.gen(function* () {
        yield* connect('linear')
        const queries = yield* Queries
        const drafts = yield* IssueDrafts
        const instance = yield* Instance
        const { projectId, task, lead } = yield* led('Add a retry')
        // The lead can look for duplicates and draft; a reviewer only reads and finds.
        assert.includeMembers(yield* listTools(lead), ['draft_issue', 'find_issues', 'read_issue'])
        const reviewer = yield* listTools({ ...lead, role: 'reviewer' })
        assert.includeMembers(reviewer, ['read_issue', 'find_issues'])
        assert.notInclude(reviewer, 'draft_issue')

        // What the project says waits on the person: the task, once, whatever waits of it.
        const yours = Effect.map(queries.projects, (list) => list.projects.find((one) => one.id === projectId)?.yours ?? -1)
        assert.match(yield* callTool(lead, 'find_issues'), /^The person has no open issues/)
        const said = yield* callTool(lead, 'draft_issue', { title: 'Refunds skip the limiter', description: 'Found while here.' })
        assert.match(
          said,
          /^Drafted the issue “Refunds skip the limiter” on Linear, in Meridian\. Nothing is filed until the person files it/,
        )
        yield* callTool(lead, 'draft_issue', { title: 'Checkout logs no request ids' })

        // The cards are in the task's thread, not the coordinator's; nothing reached the tracker.
        const cards = yield* cardsIn(task.threadId)
        assert.deepStrictEqual(
          cards.map((card) => [card.title, card.state]),
          [
            ['Refunds skip the limiter', 'pending'],
            ['Checkout logs no request ids', 'pending'],
          ],
        )
        assert.lengthOf(yield* cardsOf(projectId), 0)
        assert.lengthOf(linear.created, 0)
        // The task waits on the person while drafts do, and the project counts it.
        assert.strictEqual((yield* queries.card(task.id)).phase, 'waiting')
        assert.deepStrictEqual((yield* queries.card(task.id)).issues, { drafts: 2, changes: 0 })
        yield* until(yours, (n) => n === 1)

        // The person files one, discards the other: the lead hears the key and link of the one filed.
        const [first, second] = cards
        const filed = yield* drafts.file(first?.draftId ?? '', instance.personId)
        assert.strictEqual(filed.issue?.key, 'MER-1')
        yield* drafts.discard(second?.draftId ?? '', instance.personId)
        // With its drafts dealt with, only a call open on the task (a CI run can have one the lead raised) keeps it waiting.
        const sql = yield* SqlClient.SqlClient
        const [open] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM attention_requests WHERE task_id = ${task.id} AND state = 'open'`
        if ((open?.n ?? 0) === 0) assert.notStrictEqual((yield* queries.card(task.id)).phase, 'waiting')
        assert.isUndefined((yield* queries.card(task.id)).issues)
        yield* until(yours, (n) => n === ((open?.n ?? 0) > 0 ? 1 : 0))
        const prompts = yield* until(
          turns(task.threadId),
          (all) =>
            all.some((turn) => turn.prompt?.includes('MER-1') === true) && all.some((turn) => turn.prompt?.includes('discarded') === true),
        )
        const heard = prompts.map((turn) => turn.prompt ?? '').join('\n')
        assert.include(
          heard,
          `The person filed your issue “Refunds skip the limiter” on Linear, in Meridian, as MER-1: ${filed.issue?.url}`,
        )
        assert.include(heard, 'The person discarded your issue “Checkout logs no request ids”: nothing was filed')
        // The coordinator doesn't hear of the lead's issues as if it had drafted them.
        assert.notInclude((yield* coordinatorNews(task.threadId, projectId, yield* modelNamer)) ?? '', 'Refunds skip the limiter')
        assert.notInclude(
          (yield* coordinatorNews((yield* project(repository())).threadId, projectId, yield* modelNamer)) ?? '',
          'Refunds skip the limiter',
        )
      }).pipe(Effect.provide(withQueries({ linear })))
    })

    /** What Althar has queued for a thread to read, quietly, as the lead will when it is resumed. */
    const queuedFor = (threadId: string) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const rows = yield* sql<{
          body: string
        }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND state = 'queued' ORDER BY sequence`
        return rows.map((row) => row.body).join('\n')
      })

    it.live('are told to a lead that isn’t running: its outcome waits in the queue for when it is resumed', () => {
      const linear = linearWith(MERIDIAN)
      return Effect.gen(function* () {
        yield* connect('linear')
        const drafts = yield* IssueDrafts
        const instance = yield* Instance
        const { task, lead } = yield* led('Add a retry')
        yield* callTool(lead, 'draft_issue', { title: 'Refunds skip the limiter' })
        // The person stops the lead, then files the card.
        yield* (yield* Sessions).stop(task.threadId)
        const [card] = yield* cardsIn(task.threadId)
        const filed = yield* drafts.file(card?.draftId ?? '', instance.personId)
        assert.strictEqual(filed.issue?.key, 'MER-1')
        yield* settle()
        assert.include(
          yield* queuedFor(task.threadId),
          `The person filed your issue “Refunds skip the limiter” on Linear, in Meridian, as MER-1: ${filed.issue?.url}`,
        )
      }).pipe(Effect.provide(withQueries({ linear })))
    })

    it.live('discarded after a filing ended unsure aren’t said to be nowhere: the issue may be on the tracker', () => {
      const linear = linearWith(MERIDIAN)
      return Effect.gen(function* () {
        yield* connect('linear')
        const drafts = yield* IssueDrafts
        const instance = yield* Instance
        const { task, lead } = yield* led('Add a retry')
        yield* callTool(lead, 'draft_issue', { title: 'Doubted' })
        yield* callTool(lead, 'draft_issue', { title: 'Refused' })
        const [doubted, refused] = yield* cardsIn(task.threadId)
        yield* (yield* Sessions).stop(task.threadId)
        // One whose answer was lost, one the tracker plainly refused.
        linear.failNext('create', 'invalid_response')
        yield* drafts.file(doubted?.draftId ?? '', instance.personId)
        linear.failNext('create', 'rejected')
        yield* drafts.file(refused?.draftId ?? '', instance.personId)
        yield* drafts.discard(doubted?.draftId ?? '', instance.personId)
        yield* drafts.discard(refused?.draftId ?? '', instance.personId)
        yield* settle()
        const heard = yield* queuedFor(task.threadId)
        assert.include(
          heard,
          'The person discarded your issue “Doubted” in Althar, but an attempt to file it ended unsure, so it may be on Linear, in Meridian, all the same.',
        )
        assert.include(heard, 'The person discarded your issue “Refused”: nothing was filed')
        assert.notInclude(heard, '“Doubted”: nothing was filed')
      }).pipe(Effect.provide(withQueries({ linear })))
    })

    it.live('go beside the issue the task came from, unless the lead names a place', () => {
      const linear = linearWith(MERIDIAN, PLATFORM)
      linear.addIssue({ ref: 'PLT-7', title: 'Queue stalls' })
      return Effect.gen(function* () {
        yield* connect('linear')
        const { projectId, task, lead } = yield* led('Unstall the queue')
        // With two teams and no issue behind the task, the lead is asked where.
        assert.match(yield* callTool(lead, 'draft_issue', { title: 'Too early' }), /^Say where on Linear it goes, as container: /)
        yield* (yield* Issues).attach({ projectId: projectId as ProjectId, taskId: task.id, issue: 'PLT-7' })
        assert.match(yield* callTool(lead, 'draft_issue', { title: 'Retries are unbounded' }), /in Platform\./)
        assert.match(yield* callTool(lead, 'draft_issue', { title: 'Dashboards are slow', container: 'MER' }), /in Meridian\./)
        // A lead on a review of someone else's pull request has no such tool.
        const reviewing = yield* callTool({ ...lead, role: 'reviewer' }, 'draft_issue', { title: 'Nope' })
        assert.notMatch(reviewing, /^Drafted/)
      }).pipe(Effect.provide(withQueries({ linear })))
    })
  })
})
