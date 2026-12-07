import { renameSync } from 'node:fs'
import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { afterEach } from 'vitest'
import { Effect } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { FollowUps } from '../../../src/store/records/followUps'
import { Instance } from '../../../src/store/instance/instance'
import type { ChangeTarget, ProjectId } from '@althar/domain'
import { baseBranch, forgetTold, forkOf, tell, workRemotes } from '../../../src/kit/git/forks'
import { Projects } from '../../../src/workspace/projects/projects'
import * as Runtime from '../../../src/runtime'
import { ask, cards, connect, git, pushByHand, runtimeWith } from '../../support/changesSupport'
import { HOST, hosted, late, notices, pushLog, until } from '../../support/support'
import { identify } from '@althar/testing'

/*
 * Where a fork's tasks' branches go (ADR-085): the fork, until the project
 * says the repository it was forked from, which the host must say the person
 * can push to. What is open stays where it is: a pull request already open from
 * the fork takes its commits on the fork, whatever the project says now. Here
 * the fork and the repository it came from are two bare repositories, so a
 * test sees which a branch reached.
 */

const BRANCH = 'althar/add-a-retry'
const FORK = ['you', 'api']
const UPSTREAM = ['meridian', 'api']
/** A contributor's fork of the same repository. */
const THEIRS = ['dana', 'api']

/** Whether a bare repository has a branch. */
const hasBranch = (bare: string, branch = BRANCH) => {
  try {
    execFileSync('git', ['rev-parse', '--verify', '-q', `refs/heads/${branch}`], { cwd: bare, stdio: 'ignore' })
    return true
  } catch {
    return false
  }
}

/** A fork's clone, with `origin` the fork and `upstream` the repository it came from, each a bare repository of its own. */
const forkClone = (
  options: {
    readonly canPush?: boolean
    readonly upstreamDefault?: string
    readonly saysHead?: boolean
    /** What the host says the pull request's head is, where not the commit its branch on the fork is at. */
    readonly headOf?: () => string | undefined
    /** What the clone calls the repository it came from; and whether its host says the fork is one of that repository. */
    readonly parent?: string
    readonly saysParent?: boolean
    /** Where the host's pages are: github.com's unless said, which no link to the connected host resolves to. */
    readonly webUrl?: string
    /** What each call to the host waits for: nothing unless said. */
    readonly waitsFor?: (method: string) => Effect.Effect<void>
    /** A contributor's fork (`THEIRS`), as a bare repository of its own. */
    readonly theirs?: string
  } = {},
) => {
  const { working, bare: fork } = hosted(FORK)
  git(working, 'remote', 'add', options.parent ?? 'upstream', `${HOST}/${UPSTREAM.join('/')}.git`)
  identify(working, 'Fake', 'fake@althar.test')
  const upstream = mkdtempSync(join(tmpdir(), 'althar-remote-'))
  git(upstream, 'init', '-q', '--bare', '-b', 'main')
  git(working, 'push', '-q', upstream, 'main')
  // What took a push, not what Althar fetched from: it fetches the branch a pull request goes into to look for conflicts.
  const pushes = pushLog()
  pushes.watch(fork, FORK.join('/'))
  pushes.watch(upstream, UPSTREAM.join('/'))
  const github = makeFakeService({
    ...(options.saysHead === undefined ? {} : { saysHead: options.saysHead }),
    ...(options.webUrl === undefined ? {} : { webUrl: options.webUrl }),
    ...(options.waitsFor === undefined ? {} : { waitsFor: options.waitsFor }),
    headOf: () => options.headOf?.() ?? (hasBranch(fork) ? git(fork, 'rev-parse', BRANCH) : null),
    pushUrl: (path) =>
      path.join('/') === UPSTREAM.join('/')
        ? upstream
        : path.join('/') === THEIRS.join('/') && options.theirs !== undefined
          ? options.theirs
          : fork,
  })
  github.addRepository(FORK)
  github.addRepository(UPSTREAM, options.upstreamDefault)
  github.letPush(UPSTREAM, options.canPush ?? true)
  if (options.saysParent === true) {
    github.forkFrom(FORK, UPSTREAM)
    // As reading the project's repositories asked it, before the person chose where its work goes.
    tell(`${HOST}/${FORK.join('/')}.git`, { path: UPSTREAM }, Date.now())
  }
  return { working, fork, upstream, pushedTo: pushes.pushedTo, github }
}

/** The clone opened as a project, connected, with where its work goes set as `target`. */
const opened = (working: string, target: ChangeTarget) =>
  Effect.gen(function* () {
    yield* connect('github', HOST)
    const projects = yield* Projects
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const [repository] = yield* projects.repositories(project.projectId)
    const repositoryId = repository?.id ?? ''
    yield* projects.setRepository({ projectId: project.projectId, repositoryId, changeTarget: target })
    return {
      projectId: project.projectId,
      /** Where the project's next tasks' work goes, from now on. */
      send: (next: ChangeTarget) => projects.setRepository({ projectId: project.projectId, repositoryId, changeTarget: next }),
    }
  })

const TASK = '[coordinator:plan-no-review] [coordinator:plan] [lead:finish] [lead:edit]'

/** A task through to its pull request, with where its worktree is. */
const taskToPullRequest = (working: string, body = `Add a retry. ${TASK}`) =>
  Effect.gen(function* () {
    const projectId = yield* ask(working, body, pushByHand)
    const [ready] = yield* until(cards(projectId), (all) => all[0]?.phase === 'ready' && all[0]?.change != null)
    const taskId = ready?.taskId ?? ''
    const [workspace] = yield* (yield* SqlClient.SqlClient)<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${taskId}`
    return { projectId, taskId, here: workspace?.path ?? '', url: ready?.change?.url }
  })

/** One more commit on the task's branch, sent by the Push button: it goes where its pull request's branch is. */
const pushOneMore = (projectId: string, taskId: string, here: string, subject: string) =>
  Effect.gen(function* () {
    git(here, 'commit', '-q', '--allow-empty', '-m', subject)
    const [seen] = yield* until(cards(projectId), (all) => all[0]?.change?.unpushed === 1)
    yield* (yield* Changes).push(taskId, seen?.change?.localHead ?? '')
  })

describe('where a fork’s tasks’ branches go', () => {
  afterEach(() => forgetTold())

  it.live('opens its pull request on the repository its host says it came from, the clone calling it base', () => {
    const { working, fork, upstream, pushedTo, github } = forkClone({ parent: 'base', saysParent: true })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { url } = yield* taskToPullRequest(working)
      assert.strictEqual(url, 'https://github.com/meridian/api/pull/1')
      assert.strictEqual(github.forkOf(1), FORK.join('/'))
      assert.deepStrictEqual(pushedTo(), [FORK.join('/')])
      assert.isTrue(hasBranch(fork))
      assert.isFalse(hasBranch(upstream))
      // Its remotes are as the person left them.
      assert.deepStrictEqual(git(working, 'remote').split('\n'), ['base', 'origin'])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('pushes its branches to that repository by that name, where the person chose that and can', () => {
    const { working, fork, upstream, pushedTo, github } = forkClone({ parent: 'base', saysParent: true })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream_branch')
      const { url } = yield* taskToPullRequest(working)
      assert.strictEqual(url, 'https://github.com/meridian/api/pull/1')
      assert.isNull(github.forkOf(1))
      assert.deepStrictEqual(pushedTo(), [UPSTREAM.join('/')])
      assert.isTrue(hasBranch(upstream))
      assert.isFalse(hasBranch(fork))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('without access, a project still set to push there keeps its branches on the fork, its pull requests where they were', () => {
    const { working, fork, upstream, pushedTo, github } = forkClone({ canPush: false })
    return Effect.gen(function* () {
      // Set while the person could; the host says now they can't.
      yield* opened(working, 'upstream_branch')
      const { url } = yield* taskToPullRequest(working)
      assert.strictEqual(url, 'https://github.com/meridian/api/pull/1')
      assert.strictEqual(github.forkOf(1), FORK.join('/'))
      assert.deepStrictEqual(pushedTo(), [FORK.join('/')])
      assert.isTrue(hasBranch(fork))
      assert.isFalse(hasBranch(upstream))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('with access and the setting on, a new task pushes to the repository it came from and opens its pull request there', () => {
    const { working, fork, upstream, pushedTo, github } = forkClone({ upstreamDefault: 'trunk' })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream_branch')
      const { url, projectId, taskId, here } = yield* taskToPullRequest(working)
      assert.strictEqual(url, 'https://github.com/meridian/api/pull/1')
      // A branch of its own there: no fork in it, into that repository's default branch.
      assert.isNull(github.forkOf(1))
      assert.strictEqual(github.changes[0]?.source, BRANCH)
      assert.strictEqual(github.changes[0]?.target, 'trunk')
      assert.deepStrictEqual(pushedTo(), [UPSTREAM.join('/')])
      assert.isTrue(hasBranch(upstream))
      assert.isFalse(hasBranch(fork))
      // Its next commits go there too.
      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(upstream, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.isFalse(hasBranch(fork))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live(
    'keeps a pull request open from the fork on the fork after switching, with no new branch upstream; the next task goes upstream',
    () => {
      const { working, fork, upstream, pushedTo, github } = forkClone()
      return Effect.gen(function* () {
        const { send } = yield* opened(working, 'upstream')
        const { projectId, taskId, here } = yield* taskToPullRequest(working)
        assert.strictEqual(github.forkOf(1), FORK.join('/'))
        yield* send('upstream_branch')

        yield* pushOneMore(projectId, taskId, here, 'One more')
        assert.strictEqual(git(fork, 'log', '-1', '--format=%s', BRANCH), 'One more')
        assert.isFalse(hasBranch(upstream), 'no stray branch for the open pull request')
        assert.lengthOf(github.changes, 1)
        assert.notInclude(pushedTo(), UPSTREAM.join('/'))

        yield* ask(working, `Add a limit. ${TASK}`, pushByHand)
        yield* until(
          Effect.sync(() => github.changes),
          (all) => all.length === 2,
        )
        assert.strictEqual(github.changes[1]?.url, 'https://github.com/meridian/api/pull/2')
        assert.isNull(github.forkOf(2))
        assert.isTrue(hasBranch(upstream, github.changes[1]?.source ?? ''))
        assert.isFalse(hasBranch(fork, github.changes[1]?.source ?? ''))
      }).pipe(Effect.provide(runtimeWith({ github })))
    },
  )

  it.live('switching back sends the next task to the fork, and leaves one open upstream where it is', () => {
    const { working, fork, upstream, github } = forkClone()
    return Effect.gen(function* () {
      const { send } = yield* opened(working, 'upstream_branch')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      assert.isNull(github.forkOf(1))
      yield* send('upstream')

      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(upstream, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.isFalse(hasBranch(fork))

      yield* ask(working, `Add a limit. ${TASK}`, pushByHand)
      yield* until(
        Effect.sync(() => github.changes),
        (all) => all.length === 2,
      )
      assert.strictEqual(github.forkOf(2), FORK.join('/'))
      assert.isTrue(hasBranch(fork, github.changes[1]?.source ?? ''))
      assert.isFalse(hasBranch(upstream, github.changes[1]?.source ?? ''))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('never pushes onto the default branch of the repository it came from', () => {
    // That repository's default branch is named as the task's would be.
    const { working, fork, upstream, github } = forkClone({ upstreamDefault: BRANCH })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream_branch')
      const projectId = yield* ask(working, `Add a retry. ${TASK}`, pushByHand)
      const sql = yield* SqlClient.SqlClient
      const [card] = yield* until(cards(projectId), (all) => all.length === 1)
      // The run stops at publishing, and asks the person.
      const [call] = yield* until(
        sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE task_id = ${card?.taskId ?? ''} AND kind = 'stuck'`,
        (all) => all.length === 1,
      )
      assert.include(call?.payload, '"step":"publish"')
      assert.isFalse(hasBranch(upstream))
      assert.isFalse(hasBranch(fork))
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})

describe('a task whose pull request on the fork closed', () => {
  afterEach(() => forgetTold())

  /** A fork whose pull requests open on the fork itself, as its project says, and a task through to its own there. */
  const onTheFork = (working: string) =>
    Effect.gen(function* () {
      yield* opened(working, 'fork')
      const { projectId, taskId, here, url } = yield* taskToPullRequest(working)
      assert.strictEqual(url, `${HOST}/you/api/pull/1`)
      const [thread] = yield* (yield* SqlClient.SqlClient)<{ id: string }>`
        SELECT id FROM threads WHERE task_id = ${taskId} AND kind = 'task'`
      return { projectId, taskId, here, threadId: thread?.id ?? '' }
    })

  /** Its work goes on into the repository the fork came from, from the same branch on the fork, opened by hand. */
  const upstreamFrom = (github: FakeService, target?: string) =>
    github.addPullRequest({
      path: UPSTREAM,
      title: 'Add a retry',
      author: 'you',
      source: BRANCH,
      fork: FORK,
      ...(target === undefined ? {} : { target }),
    })

  /** The thread's lines about a pull request it follows. */
  const following = (threadId: string) =>
    Effect.map(notices(threadId), (all) => all.flatMap((notice) => (notice.title?.startsWith('Following') === true ? [notice.title] : [])))

  /** What follows from each close is done: the look for where its branch went upstream, with each it made again. */
  const lookedUpstream = until(
    Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ state: string }>`SELECT state FROM work_items WHERE kind = 'change_closed'`),
    (all) => all.length > 0 && all.every((one) => one.state === 'done'),
  )

  /** How many times the host was asked what is open from a branch. */
  const looks = (github: FakeService) => github.calls.filter((call) => call === 'findChanges').length

  const LINE = 'Following PR #2 on meridian/api, from the same branch: Add a retry'

  it.live('follows the one open from its branch into the repository the fork came from, as if attached, and says so', () => {
    const { working, fork, github } = forkClone({ webUrl: HOST })
    return Effect.gen(function* () {
      yield* late()
      const { projectId, taskId, here, threadId } = yield* onTheFork(working)
      const upstream = upstreamFrom(github)
      github.close(1)

      const changes = yield* Changes
      const [followed] = yield* until(
        Effect.map(changes.ofTask(taskId), (all) => all.filter((one) => one.listening)),
        (all) => all[0]?.url === upstream.url,
      )
      assert.isTrue(followed?.attached)
      assert.deepStrictEqual(
        (yield* changes.ofTask(taskId)).map((one) => [one.url, one.state, one.listening]),
        [
          [`${HOST}/you/api/pull/1`, 'closed', false],
          [upstream.url, 'open', true],
        ],
      )
      assert.deepStrictEqual(yield* following(threadId), [LINE])
      // Its next commit goes to that pull request's branch, the fork's, as one attached does.
      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(fork, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.lengthOf(github.changes, 2)

      // Given again, as after a restart that stopped once it had followed it: it is followed once, and said once.
      const sql = yield* SqlClient.SqlClient
      const [closed] = yield* sql<{
        id: string
      }>`SELECT id FROM external_links WHERE task_id = ${taskId} AND url = ${`${HOST}/you/api/pull/1`}`
      const followUps = yield* FollowUps
      const end = { _tag: 'ChangeClosed', threadId, taskId, linkId: closed?.id ?? '' } as const
      yield* followUps.release(yield* sql.withTransaction(followUps.owe(projectId as ProjectId, end)))
      yield* lookedUpstream
      assert.strictEqual(looks(github), 2)
      assert.deepStrictEqual(yield* following(threadId), [LINE])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('looks again where its host couldn’t say at first, and follows it once', () => {
    const { working, github } = forkClone({ webUrl: HOST })
    return Effect.gen(function* () {
      yield* late()
      const { threadId } = yield* onTheFork(working)
      upstreamFrom(github)
      github.failNext('findChanges', 'unreachable')
      github.close(1)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 2)
      assert.deepStrictEqual(yield* following(threadId), [LINE])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('looks at the next launch where Althar stopped as it looked', () => {
    let holding = true
    // The host takes its time, and Althar stops meanwhile.
    const { working, github } = forkClone({
      webUrl: HOST,
      waitsFor: (method) => (method === 'findChanges' && holding ? Effect.never : Effect.void),
    })
    const database = join(mkdtempSync(join(tmpdir(), 'althar-upstream-')), 'althar.sqlite')
    return Effect.gen(function* () {
      const { threadId } = yield* Effect.scoped(
        Effect.gen(function* () {
          const task = yield* onTheFork(working)
          upstreamFrom(github)
          github.close(1)
          yield* until(
            Effect.sync(() => looks(github)),
            (asked) => asked === 1,
          )
          return task
        }).pipe(Effect.provide(runtimeWith({ github }, database))),
      )
      holding = false
      yield* Effect.scoped(
        Effect.gen(function* () {
          yield* lookedUpstream
          assert.strictEqual(looks(github), 2)
          assert.deepStrictEqual(yield* following(threadId), [LINE])
          // What the first launch owed, given again: the same look, its second attempt.
          const sql = yield* SqlClient.SqlClient
          assert.deepStrictEqual(yield* sql`SELECT attempts FROM work_items WHERE kind = 'change_closed'`, [{ attempts: 2 }])
        }).pipe(Effect.provide(runtimeWith({ github }, database))),
      )
    })
  })

  it.live('follows none where none is open from its branch there, and the person can still attach one', () => {
    const { working, github } = forkClone({ webUrl: HOST })
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* onTheFork(working)
      github.close(1)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 1)
      const changes = yield* Changes
      // Opened there since, by hand: attaching waits for the look that heard the first close, and is the person's.
      const upstream = upstreamFrom(github)
      const attached = yield* changes.attach({ taskId, pullRequest: upstream.url, actorId: (yield* Instance).personId })
      assert.strictEqual(attached.kind, 'attached')
      assert.deepStrictEqual(yield* following(threadId), ['Following PR #2: Add a retry'])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('follows none where several are open from its branch there, one into each branch, and the person attaches one', () => {
    const { working, github } = forkClone({ webUrl: HOST })
    return Effect.gen(function* () {
      const { taskId, threadId } = yield* onTheFork(working)
      const intoMain = upstreamFrom(github)
      upstreamFrom(github, 'release/0.8')
      github.close(1)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 1)
      assert.deepStrictEqual(yield* following(threadId), [])
      const changes = yield* Changes
      // Waits for the look that heard it close, which took neither.
      const attached = yield* changes.attach({ taskId, pullRequest: intoMain.url, actorId: (yield* Instance).personId })
      assert.strictEqual(attached.kind, 'attached')
      assert.deepStrictEqual(yield* following(threadId), ['Following PR #2: Add a retry'])
      assert.deepStrictEqual(
        (yield* changes.ofTask(taskId)).flatMap((one) => (one.listening ? [one.url] : [])),
        [intoMain.url],
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves it to another task that follows it already, saying nothing', () => {
    const { working, github } = forkClone({ webUrl: HOST })
    return Effect.gen(function* () {
      const { projectId, threadId } = yield* onTheFork(working)
      const upstream = upstreamFrom(github)
      // Another task, made by hand, follows it from its head.
      const projects = yield* Projects
      const other = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Take it upstream' }),
        projectId,
        title: 'Take it upstream',
      })
      const changes = yield* Changes
      const personId = (yield* Instance).personId
      const attached = yield* changes.attach({ taskId: other.taskId, pullRequest: upstream.url, start: true, actorId: personId })
      assert.strictEqual(attached.kind, 'attached')

      github.close(1)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 1)
      assert.deepStrictEqual(yield* following(threadId), [])
      assert.deepStrictEqual(
        (yield* changes.ofTask(other.taskId)).flatMap((one) => (one.listening ? [one.url] : [])),
        [upstream.url],
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('asks its host nothing where it was from someone else’s fork, though a branch of yours has that name', () => {
    const theirs = mkdtempSync(join(tmpdir(), 'althar-remote-'))
    git(theirs, 'init', '-q', '--bare', '-b', 'main')
    const { working, github } = forkClone({ webUrl: HOST, theirs })
    git(working, 'checkout', '-q', '-b', 'patch-1')
    git(working, 'commit', '-q', '--allow-empty', '-m', 'Retry on timeouts')
    const head = git(working, 'rev-parse', 'HEAD')
    git(working, 'push', '-q', theirs, 'patch-1')
    git(working, 'checkout', '-q', 'main')
    git(working, 'branch', '-q', '-D', 'patch-1')
    github.addRepository(THEIRS)
    github.letPush(THEIRS, false)
    // Dana's, into the fork, which lets the fork's maintainers push to it.
    const pull = github.addPullRequest({
      path: FORK,
      title: 'Retry on timeouts',
      author: 'dana',
      source: 'patch-1',
      headSha: head,
      fork: THEIRS,
    })
    github.allowForkPush(pull.number)
    // Yours, from a branch of yours of that name, into the repository the fork came from: nothing to do with Dana's.
    github.addPullRequest({ path: UPSTREAM, title: 'Bump the client', author: 'you', source: 'patch-1', fork: FORK })
    return Effect.gen(function* () {
      const { projectId } = yield* opened(working, 'fork')
      const projects = yield* Projects
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Answer Dana' }),
        projectId,
        title: 'Answer Dana',
      })
      const changes = yield* Changes
      const personId = (yield* Instance).personId
      const attached = yield* changes.attach({ taskId: task.taskId, pullRequest: pull.url, start: true, actorId: personId })
      assert.strictEqual(attached.kind, 'attached')

      github.close(pull.number)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 0)
      assert.deepStrictEqual(yield* following(task.threadId), ['Following PR #1: Retry on timeouts'])
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('asks its host nothing where its pull request was upstream already', () => {
    const { working, github } = forkClone({ webUrl: HOST })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { taskId, url } = yield* taskToPullRequest(working)
      assert.strictEqual(url, `${HOST}/meridian/api/pull/1`)
      upstreamFrom(github)
      github.close(1)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 0)
      assert.deepStrictEqual(
        (yield* (yield* Changes).ofTask(taskId)).map((one) => [one.url, one.listening]),
        [[url, false]],
      )
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('asks its host nothing where the project isn’t a fork', () => {
    const { working, bare } = hosted(FORK)
    identify(working, 'Fake', 'fake@althar.test')
    const github = makeFakeService({
      webUrl: HOST,
      headOf: () => (hasBranch(bare) ? git(bare, 'rev-parse', BRANCH) : null),
      pushUrl: () => bare,
    })
    github.addRepository(FORK)
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      yield* taskToPullRequest(working)
      github.close(1)
      yield* lookedUpstream
      assert.strictEqual(looks(github), 0)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})

describe('a clone whose remotes were renamed by hand', () => {
  it('sends its work to origin, not to the fork that sorts first by name', () => {
    const named = [
      { name: 'fork', url: `${HOST}/you/api.git` },
      { name: 'origin', url: `${HOST}/meridian/api.git` },
    ]
    assert.isNull(forkOf(named))
    assert.deepStrictEqual(workRemotes(named, [`${HOST}/you/api.git`, `${HOST}/meridian/api.git`]), [
      `${HOST}/meridian/api.git`,
      `${HOST}/you/api.git`,
    ])
    // No origin at all: what it was added with.
    assert.deepStrictEqual(workRemotes([{ name: 'fork', url: 'a' }], ['a', 'b']), ['a', 'b'])
  })

  it('opens a task started before the rename into that branch, not one called upstream/main', () => {
    assert.strictEqual(baseBranch('upstream/main', false), 'main')
    assert.strictEqual(baseBranch('origin/main', false), 'main')
    assert.strictEqual(baseBranch('main', false), 'main')
    // A branch of this clone's that is called that stays as it is.
    assert.strictEqual(baseBranch('upstream/next', true), 'upstream/next')
  })

  it.live('keeps a pull request open from the fork on the fork, and opens new ones as a normal project', () => {
    const { working, fork, upstream, pushedTo, github } = forkClone()
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      assert.strictEqual(github.forkOf(1), FORK.join('/'))

      // The person renames them: the repository it came from is origin now, and the fork is `fork`.
      git(working, 'remote', 'rename', 'origin', 'fork')
      git(working, 'remote', 'rename', 'upstream', 'origin')
      assert.deepStrictEqual(pushedTo(), [FORK.join('/')])

      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(fork, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.isFalse(hasBranch(upstream), 'no new branch upstream for the open pull request')
      assert.lengthOf(github.changes, 1)

      // A new task is a normal project's: a branch of origin's, a pull request there.
      yield* ask(working, `Add a limit. ${TASK}`, pushByHand)
      yield* until(
        Effect.sync(() => github.changes),
        (all) => all.length === 2,
      )
      assert.strictEqual(github.changes[1]?.url, 'https://github.com/meridian/api/pull/2')
      assert.isNull(github.forkOf(2))
      assert.isTrue(hasBranch(upstream, github.changes[1]?.source ?? ''))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  /** The person renames them: the repository it came from is origin now, and the fork is `fork`. */
  const rename = (working: string) => {
    git(working, 'remote', 'rename', 'origin', 'fork')
    git(working, 'remote', 'rename', 'upstream', 'origin')
  }

  /** The task's next commit, refused by the Push button and by publishing alike, with what each said. */
  const refusedBoth = (projectId: string, taskId: string, here: string) =>
    Effect.gen(function* () {
      const changes = yield* Changes
      git(here, 'commit', '-q', '--allow-empty', '-m', 'One more')
      const pushed = yield* Effect.flip(changes.push(taskId, git(here, 'rev-parse', 'HEAD')))
      const [run] = yield* (yield* SqlClient.SqlClient)<{ id: string }>`SELECT id FROM runs WHERE task_id = ${taskId}`
      const published = yield* Effect.flip(
        changes.publish({ projectId: projectId as ProjectId, taskId, runId: run?.id ?? '', end: 'draft' }),
      )
      return [pushed, published].map((refused) => ({ tag: (refused as { _tag?: string })._tag, why: (refused as { why?: string }).why }))
    })

  it.live('refuses to push a pull request whose fork is gone, rather than make its branch upstream', () => {
    const { working, upstream, github } = forkClone()
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      rename(working)
      github.loseFork(1)
      const sql = yield* SqlClient.SqlClient
      yield* until(
        sql<{
          head: string
        }>`SELECT json_extract(snapshot, '$.head') AS head FROM external_links WHERE task_id = ${taskId} AND kind = 'change'`,
        (all) => all[0]?.head === '[]',
      )

      assert.deepStrictEqual(yield* refusedBoth(projectId, taskId, here), [
        { tag: 'PushRefused', why: 'fork_gone' },
        { tag: 'PushRefused', why: 'fork_gone' },
      ])
      assert.isFalse(hasBranch(upstream), 'no new branch upstream for the open pull request')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('finds a pull request its host doesn’t place on the fork, where its branch stands at its head', () => {
    const { working, fork, upstream, github } = forkClone({ saysHead: false })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      rename(working)

      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(fork, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.isFalse(hasBranch(upstream), 'no new branch upstream for the open pull request')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('leaves an unrelated branch of that name upstream alone, though the push would have gone through', () => {
    const { working, fork, upstream, github } = forkClone({ saysHead: false })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      rename(working)
      // At a commit the task's is built on, so the plain push isn't refused as behind.
      git(upstream, 'update-ref', `refs/heads/${BRANCH}`, 'refs/heads/main')
      const theirs = git(upstream, 'rev-parse', BRANCH)

      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(fork, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.strictEqual(git(upstream, 'rev-parse', BRANCH), theirs)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('refuses a pull request its branch could be either of two for, each at its head', () => {
    const { working, fork, upstream, github } = forkClone({ saysHead: false })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      rename(working)
      const head = git(fork, 'rev-parse', BRANCH)
      git(fork, 'push', '-q', upstream, `${head}:refs/heads/${BRANCH}`)

      assert.deepStrictEqual(yield* refusedBoth(projectId, taskId, here), [
        { tag: 'PushRefused', why: 'unplaced' },
        { tag: 'PushRefused', why: 'unplaced' },
      ])
      assert.strictEqual(git(fork, 'rev-parse', BRANCH), head)
      assert.strictEqual(git(upstream, 'rev-parse', BRANCH), head)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('takes no saved head for the pull request’s, where the host can’t be read', () => {
    const { working, fork, upstream, github } = forkClone({ saysHead: false })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { taskId, here } = yield* taskToPullRequest(working)
      rename(working)
      const saved = git(fork, 'rev-parse', BRANCH)
      // Upstream's branch of that name stands where the pull request last was; the fork's has moved on since.
      git(fork, 'push', '-q', upstream, `${saved}:refs/heads/${BRANCH}`)
      const tree = git(fork, 'rev-parse', `${saved}^{tree}`)
      const moved = git(fork, '-c', 'user.name=Them', '-c', 'user.email=them@althar.test', 'commit-tree', tree, '-p', saved, '-m', 'Theirs')
      git(fork, 'update-ref', `refs/heads/${BRANCH}`, moved)
      git(here, 'commit', '-q', '--allow-empty', '-m', 'One more')

      github.failNext('change', 'unreachable')
      yield* Effect.exit((yield* Changes).push(taskId, git(here, 'rev-parse', 'HEAD')))
      assert.strictEqual(git(upstream, 'rev-parse', BRANCH), saved, 'upstream’s branch of that name stays as it was')
      assert.strictEqual(git(fork, 'rev-parse', BRANCH), moved)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('refuses a pull request whose other repository can’t be read, where only one that can stands at its head', () => {
    let head: string | undefined
    const { working, fork, upstream, github } = forkClone({ saysHead: false, headOf: () => head })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      rename(working)
      head = git(fork, 'rev-parse', BRANCH)
      git(fork, 'push', '-q', upstream, `${head}:refs/heads/${BRANCH}`)
      // The fork answers nothing for now: its branch may be there all the same.
      renameSync(fork, `${fork}.away`)

      assert.deepStrictEqual(yield* refusedBoth(projectId, taskId, here), [
        { tag: 'PushRefused', why: 'unplaced' },
        { tag: 'PushRefused', why: 'unplaced' },
      ])
      assert.strictEqual(git(upstream, 'rev-parse', BRANCH), head)
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('refuses a pull request no branch of that name stands at the head of', () => {
    const { working, fork, upstream, github } = forkClone({ saysHead: false, headOf: () => 'f'.repeat(40) })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      rename(working)
      const head = git(fork, 'rev-parse', BRANCH)

      assert.deepStrictEqual(yield* refusedBoth(projectId, taskId, here), [
        { tag: 'PushRefused', why: 'unplaced' },
        { tag: 'PushRefused', why: 'unplaced' },
      ])
      assert.strictEqual(git(fork, 'rev-parse', BRANCH), head)
      assert.isFalse(hasBranch(upstream), 'no new branch upstream for the open pull request')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})

describe('a pull request whose host doesn’t say where its branch is', () => {
  it.live('still takes its commits on the fork, where its branch is, in a clone not renamed', () => {
    const { working, fork, upstream, github } = forkClone({ saysHead: false })
    return Effect.gen(function* () {
      yield* opened(working, 'upstream')
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(fork, 'log', '-1', '--format=%s', BRANCH), 'One more')
      assert.isFalse(hasBranch(upstream))
    }).pipe(Effect.provide(runtimeWith({ github })))
  })

  it.live('still takes them in a normal project, whose branch is on its own repository', () => {
    const { working, bare } = hosted(FORK)
    identify(working, 'Fake', 'fake@althar.test')
    const github = makeFakeService({
      saysHead: false,
      headOf: () => (hasBranch(bare) ? git(bare, 'rev-parse', BRANCH) : null),
      pushUrl: () => bare,
    })
    github.addRepository(FORK)
    return Effect.gen(function* () {
      yield* connect('github', HOST)
      const { projectId, taskId, here } = yield* taskToPullRequest(working)
      yield* pushOneMore(projectId, taskId, here, 'One more')
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'One more')
    }).pipe(Effect.provide(runtimeWith({ github })))
  })
})
