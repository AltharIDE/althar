import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type FakeService, type FakeServiceOptions, makeFakeService } from '@althar/connectors/testing'
import type { MessageSender } from '@althar/contracts'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../src/Connections'
import { Coordinator } from '../src/Coordinator'
import { Instance } from '../src/Instance'
import { Projects } from '../src/Projects'
import { timestamp } from '../src/records'
import * as Runtime from '../src/Runtime'
import { Sessions } from '../src/Sessions'
import type { ToolAccess } from '../src/ToolServer'
import { callTool, fakeConnectors, HOST, hosted, runtime } from './support'

/*
 * The coordinator's release tools at their edges (ADR-081, "A release";
 * ADR-093, release branches): what the host says where it leaves out a link,
 * a name or a commit; a host that refuses an action, which changed nothing,
 * and one that may have changed something half way, which is read back; a
 * tag on a task's pull request that hasn't landed, landed outside the
 * project, or landed where the host can't say; runs that are all done, or a
 * run the host wouldn't start again; files that aren't files; and branches
 * and pull requests the person names wrongly, or that are there already.
 * Every host here is a fake.
 */

const PATH = ['meridian', 'api']
const OTHER = '5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e5ca1ab1e'

const withHost = (host: FakeService) => runtime(':memory:', {}, { connectors: fakeConnectors({ github: host }) })

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=T', '-c', 'user.email=t@t.test', ...args], { cwd })
    .toString()
    .trim()

/** The coordinator of a project of the repository, its host connected, with a session of its own. */
const project = (working: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* (yield* Coordinator).thread(opened.projectId)
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: opened.projectId, threadId, agentId: 'codex', state: 'active', startedAt: yield* timestamp })}`
    const coordinator = { role: 'coordinator', projectId: opened.projectId, threadId, taskId: null, sessionId } satisfies ToolAccess
    return { coordinator, sql }
  })

/** A turn the person's message begins: its message's id, the word an asked-for call names. */
const turn = (access: ToolAccess, body: string, sender: MessageSender = { kind: 'window' }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${yield* timestamp} WHERE thread_id = ${access.threadId} AND state = 'delivered'`
    const accepted = yield* (yield* Sessions).send({
      envelope: yield* Runtime.envelope('thread.send', {}),
      threadId: access.threadId,
      body,
      sender,
      origin: 'system',
    })
    const turnId = yield* newId(Ids.turnDelivery)
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: access.projectId, threadId: access.threadId, providerSessionId: access.sessionId, controllerGeneration: 1, state: 'delivered', origin: 'person', requestedAt: yield* timestamp, deliveredAt: yield* timestamp })}`
    yield* sql`INSERT INTO turn_delivery_inputs ${sql.insert({ projectId: access.projectId, deliveryId: turnId, userInputId: accepted.inputId, position: 1 })}`
    return accepted.inputId
  })

const github = (options: FakeServiceOptions = {}) => {
  const { working, bare } = hosted(PATH)
  const host = makeFakeService({ pushUrl: () => bare, ...options })
  const repository = host.addRepository(PATH)
  return { host, repository, working, bare }
}

/** The host as it is, but leaving out every link, name and commit it may leave out. */
const sparing = (host: FakeService): FakeService => ({
  ...host,
  pushTag: (...args) => Effect.map(host.pushTag(...args), (tag) => ({ ...tag, url: null })),
  release: (...args) => Effect.map(host.release(...args), (release) => (release === null ? null : { ...release, name: null, url: null })),
  publishRelease: (...args) => Effect.map(host.publishRelease(...args), (release) => ({ ...release, url: null })),
  runs: (...args) =>
    Effect.map(host.runs(...args), (runs) =>
      runs.map((run) => ({ ...run, sha: null, url: null, gates: run.gates.map((gate) => ({ ...gate, url: null })) })),
    ),
  approveRun: (...args) => Effect.map(host.approveRun(...args), (run) => ({ ...run, url: null })),
  rerunFailed: () => Effect.succeed(false),
})

describe('the coordinator’s release where the host leaves things out', () => {
  it.live('says a tag, a release and its runs without the links, names and commits the host didn’t give', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Tag 1.0.0, approve its run, and publish it')
      const pushed = yield* callTool(coordinator, 'push_tag', { tag: 'v1.0.0', message: word })
      assert.include(pushed, 'Pushed the tag v1.0.0 on ')
      assert.notInclude(pushed, '(')
      host.startRun(PATH, { ref: 'v1.0.0', name: 'release', gates: [{ name: 'release' }, { name: 'audit', approvable: false }] })
      host.draftRelease(PATH, 'v1.0.0', ['Althar.dmg'])
      const read = yield* callTool(coordinator, 'read_release', { tag: 'v1.0.0' })
      assert.include(read, 'A draft release of v1.0.0, not published: files: Althar.dmg.')
      assert.include(read, '- release (run 1): queued')
      assert.include(read, "waits for release (environment): approve_release_run gives it, on the person's word")
      assert.include(read, "waits for audit, which the connected account can't approve: another of its reviewers approves it. Where")
      // The run waits on its commit unsaid: approved, as the host gave it, without a link.
      const approved = yield* callTool(coordinator, 'approve_release_run', { tag: 'v1.0.0', gate: 'release', message: word })
      assert.include(approved, 'Approved release for release on v1.0.0: it goes on now.')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', message: word }), 'Published v1.0.0.')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', message: word }), 'v1.0.0 is published already.')
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v1.0.0' }), 'v1.0.0 is published: files: Althar.dmg.')
      // A failed run the host wouldn't start again, without its link: only that it didn't.
      host.startRun(PATH, { ref: 'v1.0.0', name: 'nightly', state: 'failed' })
      assert.strictEqual(yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v1.0.0' }), "GitHub didn't run nightly again.")
    }).pipe(Effect.provide(withHost(sparing(host))))
  })

  it.live('says a run the host wouldn’t start again, and where the person can', () => {
    const { host, working } = github()
    const refusing: FakeService = { ...host, rerunFailed: () => Effect.succeed(false) }
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v1.0.0', OTHER)
      const run = host.startRun(PATH, { ref: 'v1.0.0', state: 'failed' })
      const said = yield* callTool(coordinator, 'rerun_failed_jobs', { tag: 'v1.0.0' })
      assert.include(said, "GitHub didn't run release again.")
      assert.include(said, `The person can, from ${run.url}.`)
    }).pipe(Effect.provide(withHost(refusing)))
  })

  it.live('on GitLab, says a release out already and a manual step without their links', () => {
    const host = makeFakeService({ product: 'gitlab' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v1.0.0', OTHER)
      const word = yield* turn(coordinator, 'Publish 1.0.0')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', message: word }), 'Published v1.0.0.')
      assert.include(yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', message: word }), 'v1.0.0 is released already.')
      assert.include(yield* callTool(coordinator, 'read_release', { tag: 'v1.0.0' }), 'v1.0.0 is published: no files.')
    }).pipe(Effect.provide(withHost(sparing(host))))
  })

  it.live('on Bitbucket Cloud, says the manual step only the person runs without a link, and refuses Downloads before a tag', () => {
    const host = makeFakeService({ product: 'bitbucket_cloud' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    mkdirSync(join(working, 'dist'))
    writeFileSync(join(working, 'Althar-1.0.0.bin'), 'bin')
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Publish 1.0.0')
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', files: ['Althar-1.0.0.bin'], message: word }),
        'There is no tag v1.0.0 on meridian/api yet: push_tag makes it first.',
      )
      host.tagByHand(PATH, 'v1.0.0', OTHER)
      host.startRun(PATH, { ref: 'v1.0.0', gates: [{ name: 'Deploy' }] })
      assert.match(
        yield* callTool(coordinator, 'read_release', { tag: 'v1.0.0' }),
        /waits for the manual step Deploy: Bitbucket has no API to run one, so the person runs it$/m,
      )
      // A folder in the repository isn't a file to put there.
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', files: ['dist'], message: word }),
        "dist isn't a file in one of the project's repositories",
      )
      // One file put there, its link left out; a kind of file Althar has no media type for goes as bytes.
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', files: ['Althar-1.0.0.bin'], message: word }),
        "Put Althar-1.0.0.bin in meridian/api's Downloads, for v1.0.0.",
      )
    }).pipe(Effect.provide(withHost(sparing(host))))
  })
})

describe('the coordinator’s release where the host refuses', () => {
  it.live('says a refused tag or approval changed nothing, and reads back a move refused half way', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Tag 1.0.0, then move 0.9.0 to main')
      host.failNext('pushTag', 'rejected', undefined, 422, { message: 'Tag protected by a rule' })
      const refused = yield* callTool(coordinator, 'push_tag', { tag: 'v1.0.0', message: word })
      assert.include(refused, 'The code host said: Tag protected by a rule')
      assert.lengthOf(host.tagsPushed, 0)
      // Moving is deleting then making on some hosts: refused, it may have changed, and isn't said as nothing done.
      host.tagByHand(PATH, 'v0.9.0', OTHER)
      host.failNext('pushTag', 'rejected', undefined, 422, { message: 'Half way there' })
      const moving = yield* callTool(coordinator, 'push_tag', { tag: 'v0.9.0', move: true, message: word })
      assert.include(moving, 'Half way there')
      assert.notInclude(moving, 'The code host said')
      // Deleting refused by the host changed nothing.
      host.failNext('deleteTag', 'not_found', undefined, 404, { message: 'Not yours to delete' })
      assert.include(
        yield* callTool(coordinator, 'push_tag', { tag: 'v0.9.0', delete: true, message: word }),
        'The code host said: Not yours to delete',
      )
      // Approving refused by the host changed nothing either.
      host.startRun(PATH, { ref: 'v0.9.0', name: 'release', gates: [{ name: 'release' }] })
      host.failNext('approveRun', 'forbidden', undefined, 403, { message: 'Sign in again' })
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v0.9.0', message: word }),
        'The code host said: Sign in again',
      )
      assert.lengthOf(host.approvals, 0)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('says nothing waits once every run on the tag is done, naming how each ended', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v1.0.0', OTHER)
      host.startRun(PATH, { ref: 'v1.0.0', name: 'release', state: 'passed' })
      host.startRun(PATH, { ref: 'v1.0.0', name: 'homebrew-tap', state: 'failed' })
      const word = yield* turn(coordinator, 'Approve the release')
      assert.include(
        yield* callTool(coordinator, 'approve_release_run', { tag: 'v1.0.0', gate: 'release', message: word }),
        'Nothing on v1.0.0 waits for release: its runs are done (homebrew-tap: failed, release: passed).',
      )
      assert.lengthOf(host.approvals, 0)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('publishing refused by the host changed nothing, where a release goes out at once', () => {
    const host = makeFakeService({ product: 'gitlab' })
    host.addRepository(PATH)
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      host.tagByHand(PATH, 'v1.0.0', OTHER)
      const word = yield* turn(coordinator, 'Publish 1.0.0')
      host.failNext('publishRelease', 'forbidden', undefined, 403, { message: 'Releases need a maintainer' })
      assert.include(
        yield* callTool(coordinator, 'publish_release', { tag: 'v1.0.0', message: word }),
        'The code host said: Releases need a maintainer',
      )
      assert.lengthOf(host.published, 0)
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('the coordinator tagging a task’s pull request', () => {
  /** A task of the project, by its slug, with a pull request of its own where one is given. */
  const taskWith = (
    projectId: string,
    pull?: { readonly url: string; readonly id: string; readonly number: number; readonly state: string },
  ) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* (yield* Projects).createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: projectId as ProjectId,
        title: 'Release prep',
        draft: true,
      })
      const [row] = yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`
      if (pull !== undefined) {
        const at = yield* timestamp
        yield* sql`INSERT INTO external_links ${sql.insert({ id: yield* newId(Ids.externalLink), projectId, taskId: task.taskId, product: 'github', kind: 'change', externalId: pull.id, ref: String(pull.number), key: String(pull.number), url: pull.url.replace('https://github.com', HOST), snapshot: JSON.stringify({ state: pull.state }), listening: 1, createdAt: at, updatedAt: at })}`
      }
      return row!.slug
    })

  it.live('waits for one that hasn’t landed, and refuses one that landed outside the project or whose commit the host can’t say', () => {
    const raw = makeFakeService()
    const repository = raw.addRepository(PATH)
    raw.addRepository(['meridian', 'web'])
    let landedUnsaid = false
    const host: FakeService = {
      ...raw,
      change: (...args) =>
        Effect.map(raw.change(...args), (change) => ({
          ...change,
          url: change.url.replace('https://github.com', HOST),
          ...(landedUnsaid ? { mergeCommit: null } : {}),
        })),
    }
    const { working } = hosted(PATH)
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Tag the release task’s merge v1.0.0')
      // No pull request yet, or one still open: it waits.
      const bare = yield* taskWith(coordinator.projectId)
      assert.include(
        yield* callTool(coordinator, 'push_tag', { tag: 'v1.0.0', commit: `task:${bare}`, message: word }),
        'has not merged yet',
      )
      const open = raw.addPullRequest({ path: PATH, title: 'Release prep', author: 'you' })
      const waiting = yield* taskWith(coordinator.projectId, { ...open, state: 'open' })
      assert.include(
        yield* callTool(coordinator, 'push_tag', { tag: 'v1.0.0', commit: `task:${waiting}`, message: word }),
        'has not merged yet',
      )
      // Landed in a repository that isn't the project's: refused, and nothing is pushed.
      const web = raw.addPullRequest({ path: ['meridian', 'web'], title: 'Web prep', author: 'you' })
      yield* raw.merge(yield* raw.repository(['meridian', 'web']), web)
      const elsewhere = yield* taskWith(coordinator.projectId, { ...web, state: 'merged' })
      assert.include(
        yield* callTool(coordinator, 'push_tag', { tag: 'v1.0.0', commit: `task:${elsewhere}`, message: word }),
        'That pull request is on meridian/web',
      )
      // Landed here, but the host can't say on which commit: nothing is pushed.
      const here = raw.addPullRequest({ path: PATH, title: 'API prep', author: 'you' })
      yield* raw.merge(repository, here)
      const unsaid = yield* taskWith(coordinator.projectId, { ...here, state: 'merged' })
      landedUnsaid = true
      assert.include(
        yield* callTool(coordinator, 'push_tag', { tag: 'v1.0.0', commit: `task:${unsaid}`, message: word }),
        'has not identified this pull request’s landed commit',
      )
      assert.lengthOf(raw.tagsPushed, 0)
    }).pipe(Effect.provide(withHost(host)))
  })
})

describe('the coordinator’s release branches at their edges', () => {
  it.live('refuses a branch or a start git wouldn’t take, makes one from a commit or a tag, and refuses one from nowhere', () => {
    const { host, working, bare } = github()
    const main = git(bare, 'rev-parse', 'main')
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Make the release branches')
      assert.include(yield* callTool(coordinator, 'create_branch', { branch: '-x', message: word }), "isn't a name git takes for a branch")
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/1..0', message: word }),
        "isn't a name git takes for a branch",
      )
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/1.0', from: '--all', message: word }),
        "`--all` isn't a branch, a tag or a commit.",
      )
      // From a commit this clone has.
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/1.0', from: main, message: word }),
        `Made release/1.0 on meridian/api, from ${main} at ${main.slice(0, 8)}`,
      )
      // Asked again, it is there on that commit: done.
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/1.0', from: main, message: word }),
        'Made release/1.0',
      )
      // From a tag on the host.
      git(bare, 'tag', 'v0.9.0', main)
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/0.9', from: 'v0.9.0', message: word }),
        `Made release/0.9 on meridian/api, from v0.9.0 at ${main.slice(0, 8)}`,
      )
      // From a commit nobody has, and from a name that is neither a branch nor a tag.
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/2.0', from: 'deadbeefdeadbeef', message: word }),
        'meridian/api has no branch, tag or commit deadbeefdeadbeef.',
      )
      assert.include(
        yield* callTool(coordinator, 'create_branch', { branch: 'release/2.0', from: 'nowhere', message: word }),
        'meridian/api has no branch, tag or commit nowhere.',
      )
      assert.lengthOf(host.changes, 0)
    }).pipe(Effect.provide(withHost(host)))
  })

  it.live('refuses a pull request from a branch into itself, without a title, or from no branch; one open already is done', () => {
    const { host, working } = github()
    return Effect.gen(function* () {
      const { coordinator } = yield* project(working)
      const word = yield* turn(coordinator, 'Open the release PR back into main')
      assert.include(
        yield* callTool(coordinator, 'open_pull_request', { from: 'main', title: 'Main into main', message: word }),
        'A pull request goes from one branch into another: main is both.',
      )
      assert.include(
        yield* callTool(coordinator, 'open_pull_request', { from: 'release/1.0', title: '   ', message: word }),
        'Give it a title.',
      )
      host.failNext('branchHead', 'not_found')
      assert.include(
        yield* callTool(coordinator, 'open_pull_request', { from: 'release/1.0', title: 'Release 1.0', message: word }),
        'meridian/api has no branch release/1.0.',
      )
      host.failNext('branchHead', 'unreachable', undefined, undefined, { message: 'The host is away' })
      assert.include(
        yield* callTool(coordinator, 'open_pull_request', { from: 'release/1.0', title: 'Release 1.0', message: word }),
        'The host is away',
      )
      // Opened as a draft where the host has drafts; asked again, it is open already.
      const opened = yield* callTool(coordinator, 'open_pull_request', {
        from: 'release/1.0',
        into: 'main',
        title: 'Release 1.0',
        body: '  The fixes.  ',
        draft: true,
        message: word,
      })
      assert.include(opened, 'as a draft: release/1.0 into main')
      assert.deepInclude(host.changes[0], { source: 'release/1.0', target: 'main', draft: true, body: 'The fixes.' })
      const again = yield* turn(coordinator, 'Open it again')
      assert.include(
        yield* callTool(coordinator, 'open_pull_request', { from: 'release/1.0', title: 'Release 1.0', message: again }),
        'is open from release/1.0 already, into main.',
      )
      assert.lengthOf(host.changes, 1)
    }).pipe(Effect.provide(withHost(host)))
  })
})
