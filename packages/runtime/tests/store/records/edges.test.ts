import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { ConnectorFailed } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { OutwardUncertain } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { outward } from '../../../src/store/records/outward'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { callTool, fakeConnectors, HOST, hosted, items, onTestClock, runtime, settle, until } from '../../support/support'

/*
 * The edges of reaching code hosts and trackers: an outward action's receipt
 * across retries and lost answers; listening that is told to wait, or hears
 * a pull request closed or made ready by hand; and the tools as agents call
 * them, refusing in words what they can't do.
 */

const runtimeWith = (services: { readonly github?: FakeService; readonly linear?: FakeService }, listenEvery = Duration.millis(100)) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors(services), listenEvery })))

const connect = (product: 'github' | 'linear', webUrl?: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    return yield* connections.connectToken({ product, token: 't', actorId: instance.personId, ...(webUrl === undefined ? {} : { webUrl }) })
  })

/** A project on the hosted repository, with a task whose pull request is open and listened to. */
const withPullRequest = (github: FakeService, bare: string, working: string) =>
  Effect.gen(function* () {
    yield* connect('github', HOST)
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const queries = yield* Queries
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = 'Add a retry. [coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]'
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const cards = Effect.map(queries.coordinator(project.projectId), (snapshot) =>
      snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
    )
    const [ready] = yield* until(cards, (all) => all[0]?.phase === 'ready' && all[0].change !== null)
    void bare
    return { projectId: project.projectId as ProjectId, taskId: ready?.taskId ?? '', threadId: ready?.threadId ?? '', cards }
  })

const arrivals = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.filter((item) => item.kind === 'arrival').map((item) => item.content))

describe('an outward action', () => {
  const action = (perform: Effect.Effect<string, ConnectorFailed>, more: { readonly retryable?: boolean; readonly key?: string } = {}) =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const [project] = yield* Effect.map(
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          return yield* sql<{ id: ProjectId }>`SELECT id FROM projects LIMIT 1`
        }),
        (rows) => rows,
      )
      const projectId =
        project?.id ??
        ((yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: hosted().working })).projectId as ProjectId)
      return yield* outward({
        projectId,
        subject: { type: 'task', id: 'x' },
        target: 'github:meridian/api',
        operation: 'reply',
        key: more.key ?? 'reply:x',
        request: { body: 'hi' },
        retryable: more.retryable ?? false,
        perform,
        encode: (answer) => answer,
        decode: (kept) => (typeof kept === 'string' ? kept : undefined),
      })
    })

  it.live('is done once: asked again, its confirmed answer comes back without calling', () =>
    Effect.gen(function* () {
      let calls = 0
      const call = Effect.sync(() => `answer ${(calls += 1)}`)
      assert.strictEqual(yield* action(call), 'answer 1')
      assert.strictEqual(yield* action(call), 'answer 1')
      assert.strictEqual(calls, 1)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('is tried again after a refusal, and stays uncertain after a lost answer unless trying again is safe', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const refused = new ConnectorFailed({ product: 'github', reason: 'rejected', message: 'No' })
      const error = yield* Effect.flip(action(Effect.fail(refused), { key: 'a' }))
      assert.strictEqual(error instanceof ConnectorFailed ? error.reason : '', 'rejected')
      assert.strictEqual(yield* action(Effect.succeed('then yes'), { key: 'a' }), 'then yes')

      const lost = new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'Timed out' })
      yield* Effect.flip(action(Effect.fail(lost), { key: 'b' }))
      const [receipt] = yield* sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE idempotency_key = 'b'`
      assert.strictEqual(receipt?.state, 'uncertain')
      assert.instanceOf(yield* Effect.flip(action(Effect.succeed('again'), { key: 'b' })), OutwardUncertain)
      assert.strictEqual(yield* action(Effect.succeed('again'), { key: 'b', retryable: true }), 'again')

      // A confirmed answer the record can't read back is uncertain, not invented.
      yield* sql`UPDATE mutation_receipts SET response = '42' WHERE idempotency_key = 'a'`
      assert.instanceOf(yield* Effect.flip(action(Effect.succeed('x'), { key: 'a' })), OutwardUncertain)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('listening', () => {
  it.effect('waits as long as the host says, hears a pull request made ready or closed by hand, and stops', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { threadId, cards } = yield* withPullRequest(github, bare, working)
      const changes = yield* Changes
      // Told to wait a minute, it doesn't ask again until then, even asked to: as its run ends, or by the person.
      const before = github.calls.filter((call) => call === 'change').length
      github.failNext('change', 'rate_limited', new Date(Date.now() + 60_000).toISOString())
      yield* until(
        Effect.sync(() => github.calls.filter((call) => call === 'change').length),
        (asked) => asked > before,
      )
      const asked = github.calls.filter((call) => call === 'change').length
      const { taskId } = yield* Effect.map(cards, (all) => ({ taskId: all[0]?.taskId ?? '' }))
      yield* changes.refresh(taskId)
      yield* TestClock.adjust('10 seconds')
      yield* settle()
      assert.strictEqual(github.calls.filter((call) => call === 'change').length, asked)
      // The minute over, asked about its own task, it asks the host at once.
      github.readyByHand(1)
      yield* TestClock.adjust('1 minute')
      yield* changes.refresh(taskId)
      yield* until(arrivals(threadId), (all) => all.some((arrival) => arrival.kind === 'ready'))
      // A review that approves arrives; it isn't the lead's to answer.
      github.reviewAs(1, 'dana', 'approved', 'Ship it.')
      yield* changes.refresh(taskId)
      yield* until(arrivals(threadId), (all) => all.some((arrival) => arrival.kind === 'review'))
      github.close(1)
      yield* changes.refresh(taskId)
      yield* until(arrivals(threadId), (all) => all.some((arrival) => arrival.kind === 'closed'))
      const [card] = yield* cards
      assert.strictEqual(card?.change?.state, 'closed')
      assert.isFalse(card?.change?.listening)
      assert.notStrictEqual(card?.phase, 'settled', 'a closed pull request leaves the task as it was')
    }).pipe(Effect.provide(runtimeWith({ github })), onTestClock)
  })

  it.effect('looks once the host’s wait is over, though a Ship asked meanwhile whether its checks ran again', () => {
    const { working, bare } = hosted()
    // It says whether it conflicts: one that hasn't yet is asked again every turn.
    const github = makeFakeService({ pushUrl: () => bare, conflictsOf: () => false })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { taskId } = yield* withPullRequest(github, bare, working)
      const changes = yield* Changes
      const asked = () => github.calls.filter((call) => call === 'change').length
      yield* settle()
      const before = asked()
      github.failNext('change', 'rate_limited', new Date(Date.now() + 50_000).toISOString())
      yield* changes.refresh(taskId)
      yield* until(Effect.sync(asked), (count) => count > before)
      yield* settle()
      const told = asked()
      yield* TestClock.adjust('40 seconds')
      const [{ url } = { url: '' }] = yield* changes.ofTask(taskId)
      assert.strictEqual(yield* changes.checksRunAgain(taskId, url, '', []), 'unseen')
      assert.strictEqual(asked(), told)
      // Put off, it wasn't asked: its turn comes as it would have.
      yield* TestClock.adjust('21 seconds')
      yield* until(Effect.sync(asked), (count) => count > told)
    }).pipe(Effect.provide(runtimeWith({ github }, Duration.minutes(1))), onTestClock)
  })

  it.effect('stops when the person says: the task shows it, and nothing said after arrives', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { threadId, taskId, cards } = yield* withPullRequest(github, bare, working)
      const changes = yield* Changes
      const queries = yield* Queries
      const [listened] = yield* changes.ofTask(taskId)
      assert.isTrue(listened?.listening)
      // Another pull request's address stops nothing.
      yield* changes.stopListening(taskId, 'https://github.com/meridian/api/pull/99')
      assert.isTrue((yield* changes.ofTask(taskId))[0]?.listening)
      yield* changes.stopListening(taskId, listened?.url ?? '')
      assert.isFalse((yield* changes.ofTask(taskId))[0]?.listening)
      // The task's thread and its card say so.
      assert.isFalse((yield* queries.thread(threadId)).task.changes[0]?.listening)
      assert.isFalse((yield* cards)[0]?.change?.listening)
      // Asked again, it doesn't ask the host, and what is said there no longer arrives.
      const asked = github.calls.filter((call) => call === 'activity').length
      github.commentAs(1, 'dana', 'Anyone there?')
      yield* changes.refresh(taskId)
      yield* TestClock.adjust('1 second')
      assert.strictEqual(github.calls.filter((call) => call === 'activity').length, asked)
      assert.lengthOf(yield* arrivals(threadId), 0)
      // Stopping again does nothing more.
      yield* changes.stopListening(taskId, listened?.url ?? '')
    }).pipe(Effect.provide(runtimeWith({ github })), onTestClock)
  })

  it.effect('keeps going when the host fails, and goes quiet when the connection is removed', () => {
    const { working, bare } = hosted()
    // What the host says of a pull request after it failed, held until the test lets it go: a read under way as the connection goes.
    const gate = Effect.runSync(Deferred.make<void>())
    let holdAfter = Number.POSITIVE_INFINITY
    const activity = () => github.calls.filter((call) => call === 'activity').length
    const github = makeFakeService({
      pushUrl: () => bare,
      waitsFor: (method) => (method === 'activity' && activity() > holdAfter ? Deferred.await(gate) : Effect.void),
    })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const { threadId, taskId } = yield* withPullRequest(github, bare, working)
      const changes = yield* Changes
      const connections = yield* Connections
      const instance = yield* Instance
      // The host fails, and the next look asks it again all the same.
      github.failNext('activity', 'unreachable')
      const before = activity()
      holdAfter = before + 1
      yield* changes.refresh(taskId)
      yield* until(Effect.sync(activity), (asked) => asked > before)
      yield* changes.refresh(taskId)
      yield* until(Effect.sync(activity), (asked) => asked > before + 1)
      // Removed while that look is under way, the removal waits for it: what it reads is heard whole, in the thread and by the
      // lead, before the connection goes, and none reads after the removal began.
      const [connection] = yield* connections.list
      const connectionId = connection?.id ?? ''
      const removal = yield* Effect.forkChild(connections.remove(connectionId, instance.personId))
      yield* until(connections.whileThere(connectionId, Effect.void), Option.isNone)
      assert.isUndefined(removal.pollUnsafe(), 'the removal waits for the look under way')
      github.commentAs(1, 'dana', 'Anyone there?')
      yield* Deferred.succeed(gate, undefined)
      yield* Fiber.join(removal)
      const sql = yield* SqlClient.SqlClient
      const told = () => sql<{ body: string }>`SELECT body FROM user_inputs WHERE body LIKE '%there?%'`
      assert.deepInclude((yield* arrivals(threadId))[0], { kind: 'comment', from: 'dana', text: 'Anyone there?' })
      assert.lengthOf(yield* told(), 1)
      assert.include((yield* told())[0]?.body, 'Anyone there?')
      // Removed, the connection reads nothing more: what is said after arrives nowhere, and its lead isn't told it.
      github.commentAs(1, 'dana', 'Still there?')
      yield* changes.refresh(taskId)
      // Behind the task's lock, as every look is: once it has it, any look asked for has ended.
      yield* changes.stopListening(taskId, 'https://github.com/meridian/api/pull/99')
      yield* TestClock.adjust('1 second')
      assert.lengthOf(yield* arrivals(threadId), 1)
      assert.lengthOf(yield* told(), 1)
      assert.strictEqual(activity(), before + 2)
    }).pipe(Effect.provide(runtimeWith({ github })), onTestClock)
  })
})

describe('the tools, as agents call them', () => {
  it.live('refuse in words what a lead can’t do, and read an issue for a lead or a reviewer', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    github.addIssue({ ref: 'meridian/api#12', title: 'Refunds ignore the limit', body: 'They do.' })
    return Effect.gen(function* () {
      const { projectId, taskId, threadId } = yield* withPullRequest(github, bare, working)
      const lead = { role: 'lead' as const, projectId, threadId, sessionId: 'none', taskId }
      assert.match(yield* callTool(lead, 'read_pull_request', {}), /^PR #1, "Add a retry" \(draft\)/)
      assert.match(yield* callTool(lead, 'reply_on_pull_request', { body: 7 }), /couldn't read that/)
      assert.strictEqual(yield* callTool(lead, 'reply_on_pull_request', { body: 'On it.', thread_id: null }), 'Replied on PR #1.')

      const sql = yield* SqlClient.SqlClient
      const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${taskId}`
      // Pushing is the person's: the lead has no tool for it.
      assert.match(yield* callTool(lead, 'publish_changes', {}), /^Althar has no tool called publish_changes/)
      writeFileSync(join(folder?.path ?? '', 'loose.txt'), 'not committed\n')
      execFileSync('git', ['add', '-A'], { cwd: folder?.path })
      execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-qm', 'Loose'], { cwd: folder?.path })
      const changes = yield* Changes
      yield* changes.push(taskId, execFileSync('git', ['rev-parse', 'HEAD'], { cwd: folder?.path }).toString().trim())

      // Publishing asked the host for news at once (a round of Changes.listen); once that's done, the next read is the tool's.
      // Waited for by the round, not by a time: a look that comes late takes the failure meant for the tool.
      yield* settle()
      github.failNext('change', 'forbidden')
      assert.match(yield* callTool(lead, 'read_pull_request', {}), /^The code host said: The fake change failed/)

      assert.match(yield* callTool(lead, 'read_issue', { issue: '#12' }), /^#12: Refunds ignore the limit\n\nTodo, in meridian\/api\./)
      assert.match(
        yield* callTool({ ...lead, role: 'reviewer' }, 'read_issue', { issue: 'meridian/api#99' }),
        /can’t read meridian\/api#99/,
      )
      assert.match(yield* callTool({ ...lead, taskId: null }, 'read_pull_request', {}), /for a task’s lead/)

      // The coordinator reads and finds issues, and drafts from one it can read.
      const coordinator = { role: 'coordinator' as const, projectId, threadId: 'none', sessionId: 'coordinator-session', taskId: null }
      assert.match(yield* callTool(coordinator, 'read_issue', { issue: 'https://github.test/meridian/api/issues/12' }), /^#12: Refunds/)
      assert.match(yield* callTool(coordinator, 'read_issue', { issue: 'MER-1' }), /can’t read MER-1/)
      assert.match(yield* callTool(coordinator, 'find_issues', {}), /^- #12: Refunds ignore the limit \(Todo\)/)
      assert.match(yield* callTool(coordinator, 'draft_task', { title: 'Fix it', issue: 'MER-404' }), /can't read MER-404/)
      assert.match(
        yield* callTool(coordinator, 'draft_task', { title: 'Fix the limit', issue: '#12' }),
        /^Drafted fix-the-limit, from #12\./,
      )

      // Removed, the connection reaches nothing: the lead is told so.
      const connections = yield* Connections
      const instance = yield* Instance
      const [connection] = yield* connections.list
      yield* connections.remove(connection?.id ?? '', instance.personId)
      assert.match(yield* callTool(lead, 'read_pull_request', {}), /isn’t connected to this repository’s host/)
      assert.match(yield* callTool(coordinator, 'find_issues', {}), /no open issues/)
      // Listening waits an hour here, so nothing else asks the fake meanwhile.
    }).pipe(Effect.provide(runtimeWith({ github }, Duration.hours(1))))
  })

  it.live('tell a lead whose task has no pull request yet that Althar opens one', () => {
    const { working } = hosted()
    return Effect.gen(function* () {
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'x',
      })
      const lead = {
        role: 'lead' as const,
        projectId: project.projectId,
        threadId: created.threadId,
        sessionId: 'none',
        taskId: created.taskId,
      }
      assert.match(yield* callTool(lead, 'read_pull_request', {}), /no pull request yet/)
      // So too where it names one.
      for (const tool of ['read_check_log', 'rerun_check', 'edit_pull_request'])
        assert.match(yield* callTool(lead, tool, { check: 'unit', title: 'Round', pull_request: 'api#3' }), /no pull request yet/)
    }).pipe(Effect.provide(runtimeWith({})))
  })
})
