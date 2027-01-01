import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, symlinkSync, truncateSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { ConnectorFailed } from '@althar/connectors'
import { type FakeService, type FakeServiceOptions, makeFakeService } from '@althar/connectors/testing'
import type { MessageSender } from '@althar/contracts'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { coordinatorFolder } from '../../../src/workspace/worktrees/coordinatorFolder'
import { Errands } from '../../../src/connections/errands/errands'
import { Instance } from '../../../src/store/instance/instance'
import { MergeLine } from '../../../src/coordinator/mergeLine'
import { Projects } from '../../../src/workspace/projects/projects'
import { timestamp } from '../../../src/store/records/records'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { addItem } from '../../../src/store/threads/threads'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { callTool, fakeConnectors, HOST, hosted, runtime } from '../../support/support'

/*
 * The coordinator's part in a release (ADR-081, "A release"): tagging,
 * approving a run and publishing, each on the person's word and read from
 * the host before it acts; reading a release and its runs; running failed
 * jobs again; and a release errand that goes on across a restart without
 * doing anything twice. Every host here is a fake: no real tag is pushed and
 * nothing is published.
 */

const PATH = ['meridian', 'api']
const OTHER = '5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e'

const withHost = (host: FakeService, database = ':memory:') => runtime(database, {}, { connectors: fakeConnectors({ github: host }) })

/** The coordinator of a project of the repository, its host connected, with a live turn of its own to give word or news in. */
const project = (working: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* (yield* Coordinator).thread(opened.projectId)
    return { coordinator: yield* session(opened.projectId, threadId), sql }
  })

/** A session of the coordinator's, as one starts after a restart. */
const session = (projectId: string, threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    return { role: 'coordinator', projectId, threadId, taskId: null, sessionId } satisfies ToolAccess
  })

/** A turn begins: by the person's message in the window, or by news, which gives no word. Its message's id. */
const turn = (access: ToolAccess, body: string, sender: MessageSender = { kind: 'window' }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const origin = sender.kind === 'window' || sender.kind === 'paired_device' ? 'person' : 'news'
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
    const accepted = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId: access.threadId,
      body,
      sender,
      origin: origin === 'news' ? 'news' : 'system',
    })
    const turnId = yield* newId(Ids.turnDelivery)
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin, requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
    return accepted.inputId
  })

/** What Althar said in the coordinator's chat, in order. */
const lines = (access: ToolAccess) =>
  Effect.map(
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) =>
        sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${access.threadId} AND kind = 'notice' ORDER BY rowid`,
    ),
    (rows) => rows.map((row) => (JSON.parse(row.content) as { title: string }).title),
  )

const github = (options: FakeServiceOptions = {}) => {
  const host = makeFakeService(options)
  const repository = host.addRepository(PATH)
  return { host, repository, working: hosted(PATH).working }
}

describe('the coordinator tagging', () => {
  it.live('keeps a task slug before its PR exists, wakes on green, merges, and then tags that exact merge on news alone', () => {
    let green = false
    const raw = makeFakeService({ checksFor: () => [{ name: 'test', state: green ? 'passed' : 'running' }] })
    const host: FakeService = {
      ...raw,
      change: (...args) =>
        Effect.map(raw.change(...args), (change) => ({ ...change, url: change.url.replace('https://github.com', HOST) })),
    }
    const repository = host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator, sql } = yield* project(working)
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: coordinator.projectId as ProjectId,
        title: 'Release prep',
        draft: true,
      })
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
      const slug = row!.slug
      const message = yield* turn(coordinator, 'Once the release task’s PR is ready and green, merge it then tag its merge commit v0.9.0')
      const errand = yield* callTool(coordinator, 'keep_errand', {
        message,
        steps: [
          {
            key: 'merge-release',
            tool: 'merge_pull_request',
            taskId: slug,
            target: `task:${slug}`,
            request: {},
            waits: [
              { kind: 'review_settled', target: slug },
              { kind: 'checks_passed', target: slug },
            ],
          },
          {
            key: 'tag',
            tool: 'push_tag',
            taskId: slug,
            target: 'meridian/api tag v0.9.0',
            request: { tag: 'v0.9.0', commit: `task:${slug}` },
            waits: [
              { kind: 'task_merged', target: slug },
              { kind: 'lead_done', target: slug },
            ],
          },
        ],
      })
      assert.match(errand, /^errand_/)
      const line = yield* MergeLine
      const heard = () =>
        sql<{
          id: string
          body: string
        }>`SELECT id, body FROM user_inputs WHERE thread_id = ${coordinator.threadId} AND input_origin = 'news' ORDER BY sequence DESC`
      // No PR yet; keeping and watching do not occupy a coordinator turn or take any action.
      yield* line.tick(coordinator.projectId)
      assert.lengthOf(yield* heard(), 0)
      const pull = host.addPullRequest({ path: PATH, title: 'Release 0.9.0', author: 'you', draft: true })
      const at = yield* timestamp
      yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId: coordinator.projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: pull.id, ref: String(pull.number), key: String(pull.number), url: pull.url.replace('https://github.com', HOST), ...snapshotColumns({ ...pull, repository: PATH }), listening: 1, createdAt: at, updatedAt: at })}`
      yield* line.tick(coordinator.projectId)
      assert.lengthOf(yield* heard(), 0, 'a draft is not bound')
      yield* host.markReady(repository, pull)
      yield* line.tick(coordinator.projectId)
      assert.lengthOf(yield* heard(), 0, 'running checks do not wake a merge')
      assert.lengthOf(host.tagsPushed, 0)
      const report = (content: Record<string, unknown>) =>
        addItem({ projectId: coordinator.projectId as ProjectId, threadId: task.threadId }, 'step_result', content)
      yield* report({ step: 'review', verdict: 'pass', findings: [] })
      // Deliver the actual watcher's news as the next turn, as the session host does. No fresh person message.
      const deliver = (id: string) =>
        Effect.gen(function* () {
          yield* sql`UPDATE turn_deliveries SET state = 'completed' WHERE thread_id = ${coordinator.threadId}`
          const turnId = yield* newId(Ids.turnDelivery)
          yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: coordinator.projectId, threadId: coordinator.threadId, providerSessionId: coordinator.sessionId, controllerGeneration: 1, state: 'delivered', origin: 'news', requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
          yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: coordinator.projectId, deliveryId: turnId, userInputId: id, position: 1 })}`
        })
      green = true
      yield* sql`UPDATE external_links SET snapshot = json_set(snapshot, '$.checks', json(${JSON.stringify({ sha: 'older-head', outcome: 'passed' })}))
        WHERE task_id = ${task.taskId}`
      yield* line.tick(coordinator.projectId)
      assert.lengthOf(yield* heard(), 0, 'checks on an older head do not wake a merge')
      yield* sql`UPDATE external_links SET snapshot = json_set(snapshot, '$.checks.sha', json_extract(snapshot, '$.headSha'))
        WHERE task_id = ${task.taskId}`
      yield* line.tick(coordinator.projectId)
      const [mergeNews] = yield* heard()
      assert.include(mergeNews!.body, `merge_pull_request with errand "${errand}" and step "merge-release"`)
      yield* deliver(mergeNews!.id)
      assert.include(yield* callTool(coordinator, 'merge_pull_request', { errand, step: 'merge-release' }), 'Merged')
      const landed = (yield* host.change(repository, pull.number)).mergeCommit
      assert.isNotNull(landed)
      // Main moves again before the tag. The release must still tag the first PR's landed commit.
      const later = host.addPullRequest({ path: PATH, title: 'Another change', author: 'you' })
      yield* host.merge(repository, later)
      assert.notStrictEqual(yield* host.commitOf(repository, 'main'), landed)
      // Even a new PR attached to this same task cannot retarget the tag step.
      yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId: coordinator.projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: later.id, ref: String(later.number), key: String(later.number), url: later.url.replace('https://github.com', HOST), ...snapshotColumns({ ...later, repository: PATH }), listening: 1, createdAt: yield* timestamp, updatedAt: yield* timestamp })}`
      yield* line.tick(coordinator.projectId)
      assert.strictEqual((yield* heard())[0]?.id, mergeNews!.id, 'the tag still waits on the lead')
      yield* report({ step: 'implement', summary: 'Release prep complete.' })
      yield* line.tick(coordinator.projectId)
      const [tagNews] = yield* heard()
      assert.include(tagNews!.body, 'Take it now: push_tag with ')
      yield* deliver(tagNews!.id)
      const args = JSON.parse(tagNews!.body.split('Take it now: push_tag with ')[1]!.split('}.')[0]! + '}') as Record<string, unknown>
      assert.include(yield* callTool(coordinator, 'push_tag', args), 'Pushed the tag v0.9.0')
      assert.deepStrictEqual(host.tagsPushed, [{ name: 'v0.9.0', commit: landed!, moved: false }])
      assert.strictEqual((yield* sql<{ state: string }>`SELECT state FROM errands WHERE id = ${errand}`)[0]?.state, 'done')
      yield* callTool(coordinator, 'push_tag', args)
      yield* line.tick(coordinator.projectId)
      assert.lengthOf(host.tagsPushed, 1, 'news retries cannot push the tag twice')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('a task’s merge kept for later follows it from the task’s name to its number, and lets go of it once called off', () => {
    const raw = makeFakeService()
    const host: FakeService = {
      ...raw,
      change: (...args) =>
        Effect.map(raw.change(...args), (change) => ({ ...change, url: change.url.replace('https://github.com', HOST) })),
    }
    const repository = host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator, sql } = yield* project(working)
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: coordinator.projectId as ProjectId,
        title: 'Workers readiness',
        draft: true,
      })
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
      const slug = row!.slug
      const message = yield* turn(coordinator, 'merge the workers readiness PR once it’s open and green')
      const errand = yield* callTool(coordinator, 'keep_errand', {
        message,
        steps: [
          {
            key: 'merge-workers',
            tool: 'merge_pull_request',
            taskId: slug,
            target: `task:${slug}`,
            request: {},
            waits: [{ kind: 'task_pull_request', target: slug }],
          },
        ],
      })
      type Tag = {
        id: string
        quiet: boolean
        merges: ReadonlyArray<{ label: string; url: string | null; task: string | null; once: string }>
      }
      const notes = (threadId: string) =>
        Effect.map(
          sql<{ content: string }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'notice' ORDER BY rowid`,
          (rows) => rows.map((one) => JSON.parse(one.content) as { title: string; errand?: Tag }),
        )
      const latest = Effect.map(notes(coordinator.threadId), (all) => all.filter((note) => note.errand?.id === errand).at(-1))
      // Kept, with no pull request yet: by its task's name and id, quietly.
      assert.deepStrictEqual((yield* latest)?.errand, {
        id: errand,
        quiet: true,
        merges: [{ label: 'Workers readiness', url: null, task: task.taskId, once: 'once its pull request is ready' }],
      })
      // Its task's thread, which has no merge card, reads the line plainly.
      const inTask = yield* notes(task.threadId)
      assert.isTrue(inTask.some((note) => note.title.startsWith('Kept your errand')))
      assert.isTrue(inTask.every((note) => note.errand === undefined))

      // Its pull request opens: the coordinator's thread is told its number, quietly, and the task's isn't told again.
      const pull = host.addPullRequest({ path: PATH, title: 'A worker says when it’s ready', author: 'you', draft: true })
      const url = pull.url.replace('https://github.com', HOST)
      const at = yield* timestamp
      yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId: coordinator.projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: pull.id, ref: String(pull.number), key: String(pull.number), url, ...snapshotColumns({ ...pull, repository: PATH }), listening: 1, createdAt: at, updatedAt: at })}`
      yield* host.markReady(repository, pull)
      yield* (yield* MergeLine).tick(coordinator.projectId)
      const bound = yield* latest
      assert.strictEqual(bound?.errand?.quiet, true)
      assert.deepStrictEqual(
        bound?.errand?.merges.map((merge) => [merge.label, merge.url, merge.task]),
        [[`#${pull.number}`, url, task.taskId]],
      )
      assert.strictEqual((yield* notes(task.threadId)).length, inTask.length)

      // Called off: its line stands for the person, with nothing left for the merging line.
      const fresh = yield* turn(coordinator, 'actually, call that off')
      assert.match(yield* callTool(coordinator, 'cancel_errand', { errand, message: fresh }), /^Called off the errand/)
      const off = yield* latest
      assert.strictEqual(off?.errand?.quiet, false)
      assert.deepStrictEqual(off?.errand?.merges, [])
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('tags the default branch’s head on the person’s word, once, says so in its chat, and refuses news', () => {
    const { host, repository, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const head = yield* host.commitOf(repository, 'main')

      const news = yield* turn(coordinator, 'Release 0.7.0', { kind: 'internal' })
      assert.match(yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: news }), /window or a paired device/)
      assert.lengthOf(host.tagsPushed, 0)

      const word = yield* turn(coordinator, 'Tag 0.7.0')
      const said = yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: word })
      assert.include(said, `Pushed the tag v0.7.0 on ${head.slice(0, 8)} on meridian/api`)
      assert.deepStrictEqual(host.tagsPushed, [{ name: 'v0.7.0', commit: head, moved: false }])
      // Its note is the one short line, not the person's words again.
      assert.isTrue(
        (yield* lines(coordinator)).some((line) => line.startsWith('Pushed the tag v0.7.0 on ') && !line.includes('Tag 0.7.0"')),
      )
      // Asked again, it is done already: nothing more is pushed.
      yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: word })
      assert.lengthOf(host.tagsPushed, 1)
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: '-delete', message: word }), "isn't a name git takes")
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('refuses a tag that exists on another commit unless the person asked to move it, then moves it', () => {
    const { host, repository, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const head = yield* host.commitOf(repository, 'main')

      const word = yield* turn(coordinator, 'Tag main 0.7.0')
      const refused = yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: word })
      assert.include(refused, 'v0.7.0 is on 5ca1ab1e already')
      assert.include(refused, 'Moving a tag must be asked for')
      assert.strictEqual((yield* host.tag(repository, 'v0.7.0'))?.commit, OTHER)

      const moving = yield* turn(coordinator, 'Move v0.7.0 to main')
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', move: true, message: moving }), 'Moved the tag v0.7.0')
      assert.strictEqual((yield* host.tag(repository, 'v0.7.0'))?.commit, head)
      // On a commit the person names, and deleted on their word.
      const named = yield* turn(coordinator, `Tag ${OTHER.slice(0, 7)} as v0.6.9, then delete it`)
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: 'v0.6.9', commit: OTHER, message: named }), 'on 5ca1ab1e')
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: 'v0.6.9', delete: true, message: named }), 'Deleted the tag v0.6.9')
      assert.deepStrictEqual(host.tagsDeleted, ['v0.6.9'])
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('pushes a tag again that someone deleted since, on the person’s word again, and only once more', () => {
    const { host, repository, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Tag 0.7.0')
      yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: word })
      // Someone deletes it on GitHub; done before isn't done now.
      yield* host.deleteTag(repository, 'v0.7.0')
      const again = yield* turn(coordinator, 'Tag 0.7.0 again, it’s gone')
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: again }), 'Pushed the tag v0.7.0')
      assert.isNotNull(yield* host.tag(repository, 'v0.7.0'))
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', message: again }), 'is on')
      assert.lengthOf(host.tagsPushed, 2)
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('the coordinator approving and publishing', () => {
  it.live('says so with the host’s button where the account can’t approve the environment, and approves where it can', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v0.7.0', gates: [{ name: 'release', approvable: false }] })
      const read = yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' })
      assert.include(read, "which the connected account can't approve")
      assert.include(read, run.url ?? 'no url')
      assert.include(read, 'Prevent self-review')

      const word = yield* turn(coordinator, 'Approve the release run')
      const refused = yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', gate: 'release', message: word })
      assert.include(refused, "can't approve")
      assert.include(refused, run.url ?? 'no url')
      assert.include(refused, 'Nothing was approved')
      assert.lengthOf(host.approvals, 0)

      host.startRun(PATH, { ref: 'v0.7.0', name: 'homebrew-tap', gates: [{ name: 'release' }] })
      const again = yield* turn(coordinator, 'Approve the tap')
      const approved = yield* callTool(coordinator, 'approve_release_run', {
        tag: 'v0.7.0',
        gate: 'release',
        workflow: 'homebrew-tap',
        message: again,
      })
      assert.include(approved, 'Approved release for homebrew-tap on v0.7.0')
      assert.lengthOf(host.approvals, 1)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('approves again after a rerun waits on the same gate anew, and never says approved where it wasn’t', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const args = { tag: 'v0.7.0', gate: 'release', workflow: 'release' }
      host.startRun(PATH, { ref: 'v0.7.0', name: 'release', gates: [{ name: 'release' }] })
      const word = yield* turn(coordinator, 'Approve the release')
      assert.include(yield* callTool(coordinator, 'approve_release_run', { ...args, message: word }), 'Approved release')
      // Given, the run goes on: asked again, it isn't said to be approved again.
      assert.include(yield* callTool(coordinator, 'approve_release_run', { ...args, message: word }), 'goes on')
      assert.lengthOf(host.approvals, 1)
      // A job failed, it ran again, and its run waits on release anew.
      host.startRun(PATH, { ref: 'v0.7.0', name: 'release', gates: [{ name: 'release' }] })
      const again = yield* turn(coordinator, 'Approve it again')
      assert.include(yield* callTool(coordinator, 'approve_release_run', { ...args, message: again }), 'Approved release')
      assert.lengthOf(host.approvals, 2)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('publishes a draft only once its run has drafted it, and only once', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const word = yield* turn(coordinator, 'Publish 0.7.0')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word }), 'no draft release of v0.7.0 yet')
      host.draftRelease(PATH, 'v0.7.0', ['Althar-0.7.0-arm64.dmg', 'Althar-0.7.0-x64.dmg'])
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'A draft release of v0.7.0')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word }), 'Published v0.7.0')
      assert.deepStrictEqual(host.published, ['v0.7.0'])
      yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word })
      assert.deepStrictEqual(host.published, ['v0.7.0'])
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'v0.7.0 is published')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('runs a tag’s failed run again, in any turn', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      assert.include(yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0' }), 'No run on v0.7.0')
      const run = host.startRun(PATH, { ref: 'v0.7.0', state: 'failed' })
      yield* turn(coordinator, 'news', { kind: 'internal' })
      assert.include(yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0' }), "Running release's failed jobs on v0.7.0 again")
      assert.deepStrictEqual(host.rerunRuns, [run.id])
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('a run asked to run again whose answer is lost', () => {
  it.live('is said as not known, to be read before it is asked for again', () => {
    const { host, working } = github()
    const losing: FakeService = {
      ...host,
      rerunFailed: () => Effect.fail(new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'No answer came' })),
    }
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      host.startRun(PATH, { ref: 'v0.7.0', state: 'failed' })
      assert.include(
        yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0' }),
        "Althar couldn't tell whether release runs again: No answer came. Read it with read_release before you ask for it again.",
      )
    }).pipe(Effect.provide(withHost(losing)))
  })
})

describe('the coordinator where there is nothing to do yet', () => {
  it.live('reads no release before its draft, approves nothing before a run, and runs nothing again where nothing failed', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'The tag v0.7.0 is on 5ca1ab1e on meridian/api.')
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v9' }), 'meridian/api has no tag v9.')
      const word = yield* turn(coordinator, 'Approve the release run')
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', gate: 'release', message: word }),
        'No run on v0.7.0 yet: nothing waits for release.',
      )
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', gate: 'release', workflow: 'release', message: word }),
        'No run of release on v0.7.0 yet',
      )
      host.startRun(PATH, { ref: 'v0.7.0', name: 'release', state: 'running' })
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', gate: 'release', message: word }),
        'The run on v0.7.0 goes on, and waits for release not yet, or no longer.',
      )
      assert.lengthOf(host.approvals, 0)
      assert.include(
        yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0' }),
        'None of the runs on v0.7.0 failed (release: running), so nothing runs again.',
      )
      host.draftRelease(PATH, 'v0.7.0', [])
      assert.include(
        yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }),
        'A draft release of v0.7.0, "v0.7.0", not published: no files.',
      )
      const publish = yield* turn(coordinator, 'Publish it')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: publish }), 'Published v0.7.0')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: publish }), 'v0.7.0 is published already')
      assert.match(
        yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0', repository: 'nowhere' }),
        /^The project’s repositories are .*\. Name one of those\.$/,
      )
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('the coordinator releasing on Bitbucket', () => {
  it.live('links the manual step only the person runs, and puts the repository’s files in Downloads', () => {
    // Through the one fake host the harness connects, as Bitbucket Cloud's adapter releases.
    const host = makeFakeService({ product: 'bitbucket_cloud' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    writeFileSync(join(working, 'Althar-0.7.0.zip'), 'zip')
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v0.7.0', gates: [{ name: 'Deploy' }] })
      const word = yield* turn(coordinator, 'Release 0.7.0 and publish it')
      const step = yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', message: word })
      assert.include(step, 'Bitbucket has no API to run one')
      assert.include(step, run.url ?? 'no url')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word }), 'name them (files)')
      const outside = mkdtempSync(join(tmpdir(), 'althar-outside-'))
      writeFileSync(join(outside, 'secret.txt'), 'no')
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files: [join(outside, 'secret.txt')], message: word }),
        "isn't a file in one of the project's repositories",
      )
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files: ['Althar-0.7.0.zip'], message: word }),
        'Put Althar-0.7.0.zip in meridian/api',
      )
      assert.deepStrictEqual(host.published, ['v0.7.0'])
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live.skipIf(process.platform === 'win32')('puts a file asked for by a link in Downloads under the name it was asked by, once', () => {
    const host = makeFakeService({ product: 'bitbucket_cloud' })
    const repository = host.addRepository(PATH)
    const { working } = hosted(PATH)
    writeFileSync(join(working, 'build-4127.out'), 'zip')
    symlinkSync('build-4127.out', join(working, 'Althar-latest.zip'))
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const word = yield* turn(coordinator, 'Publish 0.7.0')
      const publish = callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files: ['Althar-latest.zip'], message: word })
      assert.include(yield* publish, 'Put Althar-latest.zip in meridian/api')
      assert.deepStrictEqual(
        ((yield* host.release(repository, 'v0.7.0'))?.files ?? []).map((file) => file.name),
        ['Althar-latest.zip'],
      )
      assert.include(yield* publish, 'holds')
      assert.deepStrictEqual(host.published, ['v0.7.0'])
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('puts the rest in Downloads after a publish refused half way, and nothing twice', () => {
    const host = makeFakeService({ product: 'bitbucket_cloud' })
    const repository = host.addRepository(PATH)
    const { working } = hosted(PATH)
    writeFileSync(join(working, 'Althar-0.7.0.zip'), 'zip')
    writeFileSync(join(working, 'Althar-0.7.0.dmg'), 'dmg')
    // The first file goes up, and the host stops answering before the second.
    let half = true
    const halting: FakeService = {
      ...host,
      publishRelease: (repo, tag, release) => {
        if (!half) return host.publishRelease(repo, tag, release)
        half = false
        return Effect.flatMap(host.publishRelease(repo, tag, { files: (release.files ?? []).slice(0, 1) }), () =>
          Effect.fail(
            new ConnectorFailed({ product: 'bitbucket_cloud', reason: 'unreachable', message: 'The service did not answer in time' }),
          ),
        )
      },
    }
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const word = yield* turn(coordinator, 'Publish 0.7.0')
      const files = ['Althar-0.7.0.zip', 'Althar-0.7.0.dmg']
      assert.notInclude(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files, message: word }), 'Put ')
      // Read back: one is there, the other isn't, so the rest goes up.
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files, message: word }), 'Put Althar-0.7.0.zip')
      const names = ((yield* host.release(repository, 'v0.7.0'))?.files ?? []).map((file) => file.name)
      assert.sameMembers(names, files)
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files, message: word }), 'holds')
    }).pipe(Effect.provide(withHost(halting)))
  })
})

describe('the coordinator releasing where a host has no drafts, or no releases', () => {
  it.live('on GitLab, makes the release, which is publishing it, once there is a tag', () => {
    const host = makeFakeService({ product: 'gitlab' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Publish 0.7.0, approve its run, and delete v0.6.0')
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'has no tag v0.7.0')
      // Deleting takes no commit nor a move; one that isn't there is nothing to delete.
      assert.include(
        yield* callTool(coordinator, 'push_tag', { tag: 'v0.6.0', delete: true, move: true, message: word }),
        'Deleting a tag takes no commit',
      )
      assert.include(yield* callTool(coordinator, 'push_tag', { tag: 'v0.6.0', delete: true, message: word }), 'nothing to delete')
      // Nothing to approve before there is a run, nor once its runs are done.
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', workflow: 'deploy', message: word }),
        'No run of deploy on v0.7.0 yet',
      )
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word }), 'push_tag makes it first')
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', files: ['a.zip'], message: word }),
        'publish without files',
      )
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      const before = yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' })
      assert.include(before, 'has no drafts: publish_release makes it')
      assert.include(before, 'No CI run on v0.7.0 yet')
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', name: 'Meridian 0.7', notes: 'Faster', message: word }),
        'Published v0.7.0',
      )
      // Asked again, it is released already: nothing more is made.
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word }), 'v0.7.0 is released already')
      assert.deepStrictEqual(host.published, ['v0.7.0'])
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'v0.7.0 is published')
      // A deployment only another reviewer approves; and nothing failed to run again.
      host.startRun(PATH, { ref: 'v0.7.0', name: 'deploy', state: 'passed', gates: [{ name: 'production', approvable: false }] })
      const read = yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' })
      assert.include(read, "which the connected account can't approve")
      assert.include(yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0' }), 'None of the runs on v0.7.0 failed')
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', message: word }),
        "deploy on v0.7.0 waits for production, which the connected account can't approve",
      )
      assert.include(yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0', workflow: 'lint' }), 'No run on v0.7.0 of lint')
      assert.include(yield* callTool(coordinator, 'read_release_steps', {}), 'GitLab has no drafts')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('on Bitbucket Cloud, reads the tag and its Downloads, and runs a failed pipeline again whole', () => {
    const host = makeFakeService({ product: 'bitbucket_cloud' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      assert.include(
        yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }),
        'Bitbucket Cloud has no releases: the tag v0.7.0 is there',
      )
      const run = host.startRun(PATH, { ref: 'v0.7.0', name: 'release', state: 'failed' })
      assert.include(yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v0.7.0' }), 'Bitbucket runs the pipeline again whole')
      assert.deepStrictEqual(host.rerunRuns, [run.id])
      assert.include(yield* callTool(coordinator, 'read_release_steps', {}), 'the tag, then its files in Downloads')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('on Bitbucket Data Center, says the tag is the release and refuses to publish', () => {
    const host = makeFakeService({ product: 'bitbucket_dc' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Publish 0.7.0')
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'No tag v0.7.0, so no release.')
      host.tagByHand(PATH, 'v0.7.0', OTHER)
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v0.7.0' }), 'Bitbucket Data Center has no releases')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', message: word }), 'There is nothing to publish')
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.7.0', message: word }),
        'whoever runs them approves them there',
      )
      assert.include(yield* callTool(coordinator, 'read_release_steps', { repository: 'nowhere' }), 'The project’s repositories are')
      assert.include(yield* callTool(coordinator, 'read_release_steps', {}), 'Bitbucket Data Center has no releases')
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('another repository’s release steps', () => {
  it.live('reads its release workflow from the coordinator’s copy, and asks the person where it says nothing', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      assert.include(yield* callTool(coordinator, 'read_release_steps', {}), 'says nothing of how it is released')
      mkdirSync(join(working, '.github', 'workflows'), { recursive: true })
      writeFileSync(
        join(working, '.github', 'workflows', 'ship.yml'),
        "on:\n  push:\n    tags: ['v*']\njobs:\n  ship:\n    environment: production\n",
      )
      writeFileSync(join(working, '.github', 'workflows', 'lint.yml'), 'on: pull_request\njobs:\n  lint: {}\n')
      execFileSync('git', ['add', '-A'], { cwd: working })
      execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-qm', 'Ship on a tag'], { cwd: working })
      // Each turn's copy is fresh from the default branch.
      yield* coordinatorFolder(coordinator.projectId)
      const steps = yield* callTool(coordinator, 'read_release_steps', {})
      assert.include(steps, '--- .github/workflows/ship.yml')
      assert.include(steps, 'environment: production')
      assert.notInclude(steps, 'lint.yml')
      assert.include(steps, 'GitHub drafts a release')
      assert.include(steps, 'keep_note')
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('a release errand', () => {
  it.live('goes on across a restart in the middle, reading back what it did and doing nothing twice', () =>
    Effect.gen(function* () {
      const database = join(mkdtempSync(join(tmpdir(), 'althar-release-restart-')), 'profile.sqlite')
      const { host, repository, working } = github({ checksOn: () => [{ name: 'post-merge', state: 'passed' }] })
      // The approval reaches GitHub, and its answer is lost on the way back, once.
      let lose = true
      const lossy: FakeService = {
        ...host,
        approveRun: (...args: Parameters<FakeService['approveRun']>) =>
          Effect.flatMap(host.approveRun(...args), (run) => {
            if (!lose) return Effect.succeed(run)
            lose = false
            return Effect.fail(
              new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'The service did not answer in time' }),
            )
          }),
      }
      const head = yield* host.commitOf(repository, 'main')
      const where = 'meridian/api'
      const steps = [
        {
          key: 'tag',
          tool: 'push_tag',
          target: `${where} tag v0.7.0`,
          request: { tag: 'v0.7.0', commit: head },
          waits: [{ kind: 'post-merge', target: head }],
        },
        {
          key: 'approve',
          tool: 'approve_release_run',
          target: `${where} tag v0.7.0 approval`,
          request: { tag: 'v0.7.0', gate: 'release', workflow: 'release' },
          waits: [{ kind: 'run', target: 'v0.7.0' }],
        },
        {
          key: 'publish',
          tool: 'publish_release',
          target: `${where} release v0.7.0`,
          request: { tag: 'v0.7.0' },
          waits: [{ kind: 'draft', target: 'v0.7.0' }],
        },
      ]
      const before = yield* Effect.gen(function* () {
        const { coordinator } = yield* project(working)
        const word = yield* turn(coordinator, 'Release 0.7.0, and publish it once the draft is there')
        const kept = yield* callTool(coordinator, 'keep_errand', { message: word, steps })
        const errand = /^errand_[0-9a-f]+$/.test(kept) ? kept : ''
        assert.isNotEmpty(errand, kept)
        // The real sweep watches post-merge checks, and wakes only the next step.
        yield* (yield* MergeLine).tick(coordinator.projectId)
        const sql = yield* SqlClient.SqlClient
        assert.lengthOf(
          yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${coordinator.threadId} AND input_origin = 'news' AND body LIKE '%Take it now: push_tag with%'`,
          1,
        )
        yield* turn(coordinator, 'post-merge passed on main', { kind: 'internal' })
        assert.include(
          yield* callTool(coordinator, 'push_tag', { tag: 'v0.7.0', commit: head, errand, step: 'tag' }),
          'Pushed the tag v0.7.0',
        )
        host.startRun(PATH, { ref: 'v0.7.0', name: 'release', gates: [{ name: 'release' }] })
        yield* (yield* MergeLine).tick(coordinator.projectId)
        assert.lengthOf(
          yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${coordinator.threadId} AND input_origin = 'news' AND body LIKE '%Take it now: approve_release_run with%'`,
          1,
        )
        yield* turn(coordinator, 'The release run waits for approval', { kind: 'internal' })
        const lost = yield* callTool(coordinator, 'approve_release_run', {
          tag: 'v0.7.0',
          gate: 'release',
          workflow: 'release',
          errand,
          step: 'approve',
        })
        assert.include(lost, 'uncertain')
        return { errand, projectId: coordinator.projectId, threadId: coordinator.threadId }
      }).pipe(Effect.provide(withHost(lossy, database)))
      assert.lengthOf(host.approvals, 1, 'the approval happened; only its answer was lost')

      // Althar starts again, over the same profile; the coordinator's new session hears news.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const coordinator = yield* session(before.projectId, before.threadId)
        yield* turn(coordinator, 'The release run goes on', { kind: 'internal' })
        const args = { tag: 'v0.7.0', gate: 'release', workflow: 'release', errand: before.errand, step: 'approve' }
        // Read back: nothing waits for release any more while the run goes on, so it was given; nothing is approved again.
        assert.include(yield* callTool(coordinator, 'approve_release_run', args), 'any more: it was given')
        assert.include(
          yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', errand: before.errand, step: 'publish' }),
          'no draft release of v0.7.0 yet',
        )
        const [run] = yield* host.runs(repository, 'v0.7.0')
        host.finishRun(run!.id, 'passed')
        host.draftRelease(PATH, 'v0.7.0', ['Althar-0.7.0-arm64.dmg'])
        yield* (yield* MergeLine).tick(coordinator.projectId)
        assert.lengthOf(
          yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${coordinator.threadId} AND input_origin = 'news' AND body LIKE '%Take it now: publish_release with%'`,
          1,
        )
        yield* turn(coordinator, 'The draft is there', { kind: 'internal' })
        assert.include(
          yield* callTool(coordinator, 'publish_release', { tag: 'v0.7.0', errand: before.errand, step: 'publish' }),
          'Published v0.7.0',
        )
        assert.lengthOf(host.tagsPushed, 1)
        assert.lengthOf(host.approvals, 1)
        assert.deepStrictEqual(host.published, ['v0.7.0'])
        assert.strictEqual((yield* sql<{ state: string }>`SELECT state FROM errands WHERE id = ${before.errand}`)[0]?.state, 'done')
      }).pipe(Effect.provide(withHost(host, database)))
    }),
  )
})

describe('a release errand whose goal is met another way, or out of reach', () => {
  const where = 'meridian/api'
  const approve = (tag: string) => ({
    key: 'approve',
    tool: 'approve_release_run',
    target: `${where} tag ${tag} approval`,
    request: { tag, gate: 'release', workflow: 'release' },
    waits: [{ kind: 'run', target: tag }],
  })
  const publish = (tag: string) => ({
    key: 'publish',
    tool: 'publish_release',
    target: `${where} release ${tag}`,
    request: { tag },
    waits: [{ kind: 'draft', target: tag }],
  })
  /** The coordinator keeps an errand on the person's word, and the merge line sweeps. */
  const keeping = (working: string) =>
    Effect.gen(function* () {
      const { coordinator, sql } = yield* project(working)
      const keep = (words: string, steps: ReadonlyArray<Record<string, unknown>>) =>
        Effect.gen(function* () {
          const kept = yield* callTool(coordinator, 'keep_errand', { message: yield* turn(coordinator, words), steps })
          assert.match(kept, /^errand_[0-9a-f]+$/)
          return kept
        })
      const state = (id: string) => Effect.map(sql<{ state: string }>`SELECT state FROM errands WHERE id = ${id}`, ([row]) => row?.state)
      const woken = (tool: string) =>
        sql`SELECT id FROM user_inputs WHERE thread_id = ${coordinator.threadId} AND input_origin = 'news' AND body LIKE ${`%Take it now: ${tool} with%`}`
      const tick = Effect.flatMap(MergeLine, (line) => line.tick(coordinator.projectId))
      return { coordinator, sql, keep, state, woken, tick, said: lines(coordinator) }
    })

  it.live('closes as done, in one line, once its release is published already, as 0.10.0 was while it waited for a draft', () => {
    const { host, repository, working } = github()
    return Effect.gen(function* () {
      const s = yield* keeping(working)
      host.tagByHand(PATH, 'v0.10.0', OTHER)
      host.draftRelease(PATH, 'v0.10.0')
      yield* host.publishRelease(repository, 'v0.10.0', {})
      const id = yield* s.keep('Publish 0.10.0 once the release run has drafted it', [publish('v0.10.0')])
      yield* s.tick
      assert.strictEqual(yield* s.state(id), 'done')
      assert.strictEqual((yield* s.said).at(-1), 'Errand done: v0.10.0 is published already')
      assert.lengthOf(yield* s.woken('publish_release'), 0)
      // Swept on, for days: nothing more is said of it.
      const said = (yield* s.said).length
      yield* s.tick
      yield* s.sql`UPDATE errands SET news_at = '2000-01-01T00:00:00.000Z'`
      yield* (yield* Errands).remind(s.coordinator.projectId)
      assert.lengthOf(yield* s.said, said)
      assert.deepStrictEqual(host.published, ['v0.10.0'], 'published once, by hand, never by Althar')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('an approval closes as done once its run went past it, and goes on to publish, as 0.11.0’s did after it shipped', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const s = yield* keeping(working)
      host.tagByHand(PATH, 'v0.11.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v0.11.0', name: 'release', gates: [{ name: 'release' }] })
      const id = yield* s.keep('Approve the 0.11.0 release run, then publish it', [approve('v0.11.0'), publish('v0.11.0')])
      // Another workflow on the tag passing says nothing of the approval: the release run still waits for it.
      host.finishRun(host.startRun(PATH, { ref: 'v0.11.0', name: 'tests' }).id, 'passed')
      yield* s.tick
      assert.strictEqual((yield* s.sql`SELECT 1 FROM errand_steps WHERE errand_id = ${id} AND state = 'done'`).length, 0)
      assert.lengthOf(yield* s.woken('approve_release_run'), 1)
      // Approved on GitHub by hand before the coordinator took it, and the run went through.
      host.finishRun(run.id, 'passed')
      yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
      yield* s.tick
      assert.strictEqual(yield* s.state(id), 'open')
      assert.strictEqual((yield* s.said).at(-1), 'The release run on v0.11.0 went through already. Next: publish the v0.11.0 release')
      // Its draft comes: the next step is taken as it always was.
      host.draftRelease(PATH, 'v0.11.0')
      yield* s.tick
      assert.lengthOf(yield* s.woken('publish_release'), 1)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('closes, saying once what happened and what the person can do, where its run failed or was cancelled', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const s = yield* keeping(working)
      host.tagByHand(PATH, 'v0.12.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v0.12.0', name: 'release' })
      const id = yield* s.keep('Approve the 0.12.0 release run, then publish it', [approve('v0.12.0'), publish('v0.12.0')])
      // Running, and waiting on nothing yet, while another workflow's run on the tag failed: it waits.
      host.finishRun(host.startRun(PATH, { ref: 'v0.12.0', name: 'tests' }).id, 'failed')
      yield* s.tick
      assert.strictEqual(yield* s.state(id), 'open')
      host.finishRun(run.id, 'failed')
      yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
      yield* s.tick
      assert.strictEqual(yield* s.state(id), 'cancelled')
      const said = yield* s.said
      assert.strictEqual(
        said.at(-1),
        'Errand closed: approve the v0.12.0 release run, then publish the v0.12.0 release — the release run on v0.12.0 failed. Rerun its failed jobs, then ask again.',
      )
      yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
      yield* s.tick
      assert.lengthOf(yield* s.said, said.length, 'said once')
      // Publishing alone, whose tag's runs were cancelled: which of them drafts the release isn't known, so it waits.
      host.tagByHand(PATH, 'v0.13.0', OTHER)
      host.finishRun(host.startRun(PATH, { ref: 'v0.13.0', name: 'release' }).id, 'cancelled')
      const publishing = yield* s.keep('Publish 0.13.0 once it is drafted', [publish('v0.13.0')])
      yield* s.tick
      assert.strictEqual(yield* s.state(publishing), 'open')
      assert.lengthOf(host.approvals, 0)
      assert.lengthOf(host.published, 0)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('an approval only the person can give says so once, and wakes no one to be refused', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const s = yield* keeping(working)
      host.tagByHand(PATH, 'v0.14.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v0.14.0', name: 'release', gates: [{ name: 'release', approvable: false }] })
      const id = yield* s.keep('Approve the 0.14.0 release run, then publish it', [approve('v0.14.0'), publish('v0.14.0')])
      for (let sweep = 0; sweep < 3; sweep++) {
        yield* s.sql`DELETE FROM observations WHERE subject_type IN ('errand_outcome', 'errand_wake')`
        yield* s.tick
      }
      assert.lengthOf(yield* s.woken('approve_release_run'), 0)
      const yours = (yield* s.said).filter((line) => line.startsWith('Errand waits on you'))
      assert.deepStrictEqual(yours, [
        'Errand waits on you: approve the v0.14.0 release run, then publish the v0.14.0 release — the release run on v0.14.0 waits for release, which Althar’s account can’t approve. Approve it on the host; the errand goes on once it is.',
      ])
      // It was the one reminder: days on, nothing says it again.
      yield* s.sql`UPDATE errands SET news_at = '2000-01-01T00:00:00.000Z'`
      yield* (yield* Errands).remind(s.coordinator.projectId)
      assert.lengthOf(
        (yield* s.said).filter((line) => line.startsWith('Errand still')),
        0,
      )
      // The person approves it on GitHub; the run goes through, and the errand goes on to publish.
      host.finishRun(run.id, 'passed')
      yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
      yield* s.tick
      assert.strictEqual((yield* s.said).at(-1), 'The release run on v0.14.0 went through already. Next: publish the v0.14.0 release')
      assert.strictEqual(yield* s.state(id), 'open')
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('leaves a step whose own call’s answer was lost to that call, which reads it back and finishes it once', () => {
    const { host, working } = github()
    let lose = true
    const lossy: FakeService = {
      ...host,
      approveRun: (...args: Parameters<FakeService['approveRun']>) =>
        Effect.flatMap(host.approveRun(...args), (run) => {
          if (!lose) return Effect.succeed(run)
          lose = false
          return Effect.fail(
            new ConnectorFailed({ product: 'github', reason: 'unreachable', message: 'The service did not answer in time' }),
          )
        }),
    }
    return Effect.gen(function* () {
      const s = yield* keeping(working)
      host.tagByHand(PATH, 'v0.15.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v0.15.0', name: 'release', gates: [{ name: 'release' }] })
      const id = yield* s.keep('Approve the 0.15.0 release run, then publish it', [approve('v0.15.0'), publish('v0.15.0')])
      yield* s.tick
      yield* turn(s.coordinator, 'The release run waits for approval', { kind: 'internal' })
      const args = { tag: 'v0.15.0', gate: 'release', workflow: 'release', errand: id, step: 'approve' }
      assert.include(yield* callTool(s.coordinator, 'approve_release_run', args), 'uncertain')
      // The run goes through on the approval whose answer was lost: the sweep leaves the step to its call.
      host.finishRun(run.id, 'passed')
      const before = (yield* s.said).length
      yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
      yield* s.tick
      assert.lengthOf(yield* s.sql`SELECT 1 FROM errand_steps WHERE errand_id = ${id} AND state = 'done'`, 0)
      assert.lengthOf(yield* s.said, before)
      // The sweep wakes that call once, though its gate is gone, so it reads back what happened; not again on later sweeps.
      const lost = s.sql`SELECT id FROM user_inputs WHERE thread_id = ${s.coordinator.threadId} AND input_origin = 'news' AND body LIKE '%answer was lost%'`
      assert.lengthOf(yield* lost, 1)
      yield* s.sql`DELETE FROM observations WHERE subject_type IN ('errand_outcome', 'errand_wake')`
      yield* s.tick
      assert.lengthOf(yield* lost, 1)
      // Taken as the wake says, it finishes the step with its line, and nothing is approved twice.
      yield* turn(s.coordinator, 'Its last answer was lost', { kind: 'internal' })
      assert.include(yield* callTool(s.coordinator, 'approve_release_run', args), 'any more')
      assert.lengthOf(yield* s.sql`SELECT 1 FROM errand_steps WHERE errand_id = ${id} AND state = 'done'`, 1)
      assert.lengthOf(host.approvals, 1)
      yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
      yield* s.tick
      assert.lengthOf(
        (yield* s.said).filter((line) => line.includes('went through already')),
        0,
        'the sweep says nothing of it after',
      )
    }).pipe(Effect.provide(withHost(lossy)))
  })

  it.live(
    'an approval kept with no workflow, as before it was asked for, wakes on no other workflow’s gate, and waits for its release',
    () => {
      const { host, repository, working } = github()
      return Effect.gen(function* () {
        const s = yield* keeping(working)
        host.tagByHand(PATH, 'v0.16.0', OTHER)
        const id = yield* s.keep('Approve the 0.16.0 release run', [approve('v0.16.0')])
        // As an older version kept it: no workflow.
        yield* s.sql`UPDATE errand_steps SET request = ${JSON.stringify({ gate: 'release', tag: 'v0.16.0' })} WHERE errand_id = ${id}`
        host.startRun(PATH, { ref: 'v0.16.0', name: 'deploy-docs', gates: [{ name: 'release' }] })
        host.startRun(PATH, { ref: 'v0.16.0', name: 'tap', gates: [{ name: 'release', approvable: false }] })
        yield* s.tick
        assert.lengthOf(yield* s.woken('approve_release_run'), 0)
        assert.lengthOf(
          (yield* s.said).filter((line) => line.startsWith('Errand waits on you')),
          0,
        )
        assert.strictEqual(yield* s.state(id), 'open')
        // Its release out, it is done.
        host.draftRelease(PATH, 'v0.16.0')
        yield* host.publishRelease(repository, 'v0.16.0', {})
        yield* s.sql`DELETE FROM observations WHERE subject_type = 'errand_outcome'`
        yield* s.tick
        assert.strictEqual(yield* s.state(id), 'done')
        assert.strictEqual((yield* s.said).at(-1), 'Errand done: v0.16.0 is published already')
        assert.lengthOf(host.approvals, 0)
      }).pipe(Effect.provide(withHost(host)))
    },
  )

  it.live('a tag already on its commit is done without waking anyone; one on another commit closes the errand', () => {
    const { host, repository, working } = github({ checksOn: () => [{ name: 'post-merge', state: 'running' }] })
    return Effect.gen(function* () {
      const s = yield* keeping(working)
      const head = yield* host.commitOf(repository, 'main')
      const tag = (name: string) => ({
        key: 'tag',
        tool: 'push_tag',
        target: `${where} tag ${name}`,
        request: { tag: name, commit: head },
        waits: [{ kind: 'post-merge', target: head }],
      })
      host.tagByHand(PATH, 'host-v0.3.4', head)
      host.tagByHand(PATH, 'host-v0.3.5', OTHER)
      const done = yield* s.keep('Tag host-v0.3.4 once main is green', [tag('host-v0.3.4')])
      const taken = yield* s.keep('Tag host-v0.3.5 once main is green', [tag('host-v0.3.5')])
      yield* s.tick
      assert.strictEqual(yield* s.state(done), 'done')
      assert.strictEqual(yield* s.state(taken), 'cancelled')
      const said = yield* s.said
      assert.include(said, 'Errand done: host-v0.3.4 is tagged already')
      assert.include(
        said,
        `Errand closed: tag host-v0.3.5 — host-v0.3.5 is on ${OTHER.slice(0, 8)} already, not on ${head.slice(0, 8)}. Ask to move it, if it belongs there.`,
      )
      assert.lengthOf(yield* s.woken('push_tag'), 0)
      assert.lengthOf(host.tagsPushed, 2, 'only the two tagged by hand')
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('the coordinator preparing release branches', () => {
  it.live('makes branches from a commit or tag, and preserves the branch already on the host', () => {
    const { working, bare } = hosted(PATH)
    const host = makeFakeService({ pushUrl: () => bare })
    host.addRepository(PATH)
    const git = (...args: Array<string>) => execFileSync('git', args, { cwd: working, encoding: 'utf8' }).trim()
    const initial = git('rev-parse', 'HEAD')
    git('tag', 'v0.7.0', initial)
    git('push', bare, 'v0.7.0')
    writeFileSync(join(working, 'release.txt'), 'Release')
    git('add', 'release.txt')
    git('-c', 'user.name=Test', '-c', 'user.email=test@example.test', 'commit', '-qm', 'Prepare the release')
    const later = git('rev-parse', 'HEAD')
    git('push', bare, 'main')
    const at = (branch: string) => git('--git-dir', bare, 'rev-parse', `refs/heads/${branch}`)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const message = yield* turn(coordinator, 'Prepare the release branches')
      const create = (branch: string, from?: string) => callTool(coordinator, 'create_branch', { branch, from, message })
      for (const invalid of ['  ', '-force', 'release/*', 'release..old', 'release/']) {
        assert.include(yield* create(invalid), "isn't a name git takes")
      }
      assert.include(yield* create('release/0.7', '-main'), "isn't a branch, a tag or a commit")
      assert.include(yield* create('release/0.7', 'no-such-ref'), 'has no branch, tag or commit no-such-ref')
      assert.include(yield* create('release/0.7', 'f'.repeat(40)), 'has no branch, tag or commit')
      assert.include(yield* create('refs/heads/release/0.7', 'v0.7.0'), 'Made release/0.7')
      assert.strictEqual(at('release/0.7'), initial)
      assert.include(yield* create('release/0.8', later), 'Made release/0.8')
      assert.strictEqual(at('release/0.8'), later)
      assert.include(yield* create('release/0.7', initial), 'already')
      assert.include(yield* create('release/0.7'), 'never moves a branch that is there')
      assert.strictEqual(at('release/0.7'), initial)
      // What that read of main left here isn't taken for a start that isn't there, once the branch is gone from the host.
      git('--git-dir', bare, 'update-ref', '-d', 'refs/heads/release/0.7')
      assert.include(yield* create('release/0.7', 'no-such-ref'), 'has no branch, tag or commit no-such-ref')
      assert.include(yield* create('release/0.7', 'f'.repeat(40)), 'has no branch, tag or commit')
      assert.throws(() => at('release/0.7'))
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('opens a release pull request once with its requested draft status and reports when the branch cannot be read', () => {
    const { host, working } = github()
    const failing: FakeService = {
      ...host,
      branchHead: (repo, branch) =>
        branch === 'release/missing' || branch === 'release/offline'
          ? Effect.fail(
              new ConnectorFailed({
                product: 'github',
                reason: branch === 'release/missing' ? 'not_found' : 'unreachable',
                message: 'The release host is offline',
              }),
            )
          : host.branchHead(repo, branch),
    }
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const message = yield* turn(coordinator, 'Open a draft to bring the release fixes back to main')
      const open = (from: string, title = 'Bring back fixes', draft = true) =>
        callTool(coordinator, 'open_pull_request', {
          from,
          title,
          draft,
          body: '  Fix the installer.  ',
          message,
        })
      assert.include(yield* open('main'), 'main is both')
      assert.include(yield* open('release/0.7', '  '), 'Give it a title')
      assert.include(yield* open('release/missing'), 'has no branch release/missing')
      assert.include(yield* open('release/offline'), 'The release host is offline')
      assert.match(yield* open('release/0.7'), /Opened .* as a draft: release\/0\.7 into main/)
      assert.include(yield* open('release/0.7', 'Alternative title'), 'is open from release/0.7 already, into main')
      assert.match(yield* open('release/0.8', 'Merge the installer fix', false), /Opened PR #\d+ \([^)]+\): release\/0\.8 into main/)
      const repo = yield* host.repository(PATH)
      const drafted = yield* host.findChange(repo, 'release/0.7')
      assert.strictEqual(drafted?.draft, true)
      assert.strictEqual(drafted?.body, 'Fix the installer.')
    }).pipe(Effect.provide(withHost(failing)))
  })
})

describe('the coordinator’s release fallbacks', () => {
  it.live('distinguishes a refused tag from an uncertain move and can delete a tag on the person’s word', () => {
    const { host, repository, working } = github()
    const tag = 'v0.7.0'
    const replies: ReadonlyArray<ConnectorFailed['reason']> = ['forbidden', 'unreachable', 'rejected']
    let attempts = 0
    const refusing: FakeService = {
      ...host,
      pushTag: (_repo, _wanted) =>
        Effect.suspend(() =>
          Effect.fail(
            new ConnectorFailed({
              product: 'github',
              reason: replies[attempts++] ?? 'forbidden',
              message: 'The release tag is protected.',
            }),
          ),
        ),
    }
    return Effect.gen(function* () {
      const { coordinator, sql } = yield* project(working)
      const message = yield* turn(coordinator, 'Make the release tags')
      const push = (input: Record<string, unknown>) => callTool(coordinator, 'push_tag', { tag, message, ...input })
      assert.include(yield* push({ tag: 'v0.7.lock' }), "isn't a name git takes")
      assert.include(yield* push({}), 'The code host said: The release tag is protected.')
      assert.include(yield* push({ tag: 'v0.7.1' }), 'The release tag is protected.')
      host.tagByHand(PATH, tag, OTHER)
      assert.include(yield* push({ move: true }), 'The release tag is protected.')
      const receipts = yield* sql<{ state: string }>`SELECT state FROM mutation_receipts WHERE operation = 'push_tag' ORDER BY rowid`
      assert.deepStrictEqual(
        receipts.map(({ state }) => state),
        ['failed', 'uncertain', 'uncertain'],
      )
      assert.strictEqual((yield* host.tag(repository, tag))?.commit, OTHER)
      const remove = yield* turn(coordinator, 'Delete the old release tag')
      assert.include(yield* push({ delete: true, message: remove }), `Deleted the tag ${tag}`)
      assert.isNull(yield* host.tag(repository, tag))
      assert.deepStrictEqual(host.tagsDeleted, [tag])
    }).pipe(Effect.provide(withHost(refusing)))
  })

  it.live('shows a gate, run and draft without web links and says when the host declined to rerun CI', () => {
    const { host, working } = github()
    const withoutLinks: FakeService = {
      ...host,
      release: (repo, tag) =>
        Effect.map(host.release(repo, tag), (release) => (release === null ? null : { ...release, name: null, url: null })),
      runs: (repo, tag) =>
        Effect.map(host.runs(repo, tag), (runs) =>
          runs.map((run) => ({
            ...run,
            url: run.name === 'rerun with a button' ? run.url : null,
            gates: run.gates.map((gate) => ({ ...gate, url: null })),
          })),
        ),
      rerunFailed: () => Effect.succeed(false),
      approveRun: (repo, run, gate) => Effect.map(host.approveRun(repo, run, gate), (after) => ({ ...after, url: null })),
      publishRelease: (repo, tag, input) => Effect.map(host.publishRelease(repo, tag, input), (out) => ({ ...out, url: null })),
    }
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const tag = 'v0.7.0'
      const unlinked = host.startRun(PATH, { ref: tag, name: 'rerun without a button', state: 'failed' })
      const linked = host.startRun(PATH, { ref: tag, name: 'rerun with a button', state: 'failed' })
      host.tagByHand(PATH, tag, OTHER)
      host.draftRelease(PATH, tag)
      host.startRun(PATH, { ref: tag, name: 'signed installer', gates: [{ name: 'sign' }] })
      host.startRun(PATH, { ref: tag, name: 'protected deploy', gates: [{ name: 'production', approvable: false }] })
      const read = yield* callTool(coordinator, 'read_release', { tag })
      assert.include(read, `A draft release of ${tag}`)
      assert.include(read, '(environment): approve_release_run gives it')
      assert.include(read, 'another of its reviewers approves it. Where')
      assert.include(read.split('\n'), `- rerun without a button (run ${unlinked.id}): failed`)
      const rerun = (workflow: string) => callTool(coordinator, 'rerun_failed_jobs', { tag, workflow })
      assert.strictEqual(yield* rerun('rerun without a button'), "GitHub didn't run rerun without a button again.")
      assert.include(yield* rerun('rerun with a button'), linked.url ?? 'no link')
      const message = yield* turn(coordinator, 'Approve signing and publish the release')
      assert.include(yield* callTool(coordinator, 'approve_release_run', { tag, workflow: 'signed installer', message }), 'it goes on now.')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag, message }), `Published ${tag}. Everyone`)
      const again = yield* turn(coordinator, 'Is the release published now?')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag, message: again }), 'is published already.')
      assert.include(yield* callTool(coordinator, 'read_release', { tag }), `${tag} is published:`)
    }).pipe(Effect.provide(withHost(withoutLinks)))
  })

  it.live('only puts regular files within the size limit in Bitbucket Downloads', () => {
    const host = makeFakeService({ product: 'bitbucket_cloud' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    const oversized = join(working, 'large.zip')
    writeFileSync(oversized, '')
    truncateSync(oversized, 512 * 1024 * 1024 + 1)
    writeFileSync(join(working, 'installer.bin'), 'installer')
    const mediaTypes: Array<string> = []
    const inspect: FakeService = {
      ...host,
      publishRelease: (repo, tag, input) =>
        Effect.tap(host.publishRelease(repo, tag, input), () =>
          Effect.sync(() => {
            mediaTypes.push(...(input.files ?? []).map((one) => one.mediaType))
          }),
        ).pipe(Effect.map((out) => ({ ...out, url: null }))),
    }
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const tag = 'v0.7.0'
      const message = yield* turn(coordinator, 'Put the installer in Downloads')
      const publish = (file: string) => callTool(coordinator, 'publish_release', { tag, files: [file], message })
      assert.include(yield* publish('installer.bin'), 'push_tag makes it first')
      host.tagByHand(PATH, tag, OTHER)
      assert.include(yield* publish('missing.bin'), "isn't a file")
      assert.include(yield* publish('.'), "isn't a file")
      assert.include(yield* publish('large.zip'), 'over 512 MiB')
      assert.lengthOf(host.published, 0)
      assert.strictEqual(yield* publish('installer.bin'), "Put installer.bin in meridian/api's Downloads, for v0.7.0.")
      assert.deepStrictEqual(mediaTypes, ['application/octet-stream'])
    }).pipe(Effect.provide(withHost(inspect)), Effect.ensuring(Effect.sync(() => truncateSync(oversized, 0))))
  })
})
