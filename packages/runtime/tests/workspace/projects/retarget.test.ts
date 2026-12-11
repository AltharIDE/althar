import { execFileSync } from 'node:child_process'
import { realpathSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { type Holds, holds } from '@althar/provider-adapters/testing'
import { identify } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { Connections } from '../../../src/connections/connections'
import { Changes } from '../../../src/workflow/changes/changes'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { hasBranch, Projects, startCommitOf } from '../../../src/workspace/projects/projects'
import { setToward } from '../../../src/workspace/projects/towards'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { callTool, fakeConnectors, HOST, hosted, items, runtime, settle, until } from '../../support/support'

/*
 * A running task changes the branch it works toward (a task is a conversation
 * plus parts, "Changing the branch a task works toward"): nothing pushed, its
 * branch is rebased onto the new one; pushed, its own commits go onto a fresh
 * branch from it, whose pull request opens into it; held for Ship, that waits
 * for Ship.
 */

const runtimeWith = (github: FakeService, held?: Holds) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(':memory:', held === undefined ? {} : { holds: held }, {
        connectors: fakeConnectors({ github }),
        listenEvery: Duration.hours(1),
      }),
    ),
  )

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()
const as = ['-c', 'user.name=Person', '-c', 'user.email=person@althar.test']

/** A repository on GitHub with a release branch a commit past main. */
const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  git(working, 'switch', '-q', '-c', 'release/0.8.0')
  writeFileSync(join(working, 'RELEASE.md'), '0.8.0\n')
  git(working, 'add', 'RELEASE.md')
  git(working, ...as, 'commit', '-q', '-m', 'Release notes')
  // On the host (the bare copy pushes go to), and as this clone last fetched it.
  git(working, 'push', '-q', bare, 'release/0.8.0')
  git(working, 'update-ref', 'refs/remotes/origin/release/0.8.0', 'release/0.8.0')
  git(working, 'switch', '-q', 'main')
  return { working, bare, github }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

const opened = (working: string, markers = '[coordinator:plan-no-review]') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const threadId = yield* coordinator.thread(project.projectId)
    const body = `Add a retry. [coordinator:plan] ${markers} [lead:finish] [lead:edit]`
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [ready] = yield* until(cards(project.projectId), (all) => all[0]?.phase === 'ready' && all[0].change !== null)
    const card = ready ?? assert.fail('no card')
    yield* until(
      Effect.flatMap(Sessions, (sessions) => sessions.busy(card.threadId)),
      (busy) => !busy,
    )
    const sql = yield* SqlClient.SqlClient
    const [lead] = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${card.threadId} ORDER BY started_at DESC LIMIT 1`
    const [first] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${card.taskId}`
    return {
      projectId: project.projectId,
      taskId: card.taskId,
      threadId: card.threadId,
      path: first?.path ?? '',
      lead: {
        role: 'lead' as const,
        projectId: project.projectId,
        threadId: card.threadId,
        sessionId: lead?.id ?? '',
        taskId: card.taskId,
      },
    }
  })

const notices = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : [])))

const workspacesOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{
      path: string
      branch: string
      toward: string | null
      towardAsked: string | null
      name: string | null
      heldAt: string | null
    }>`
      SELECT path, branch, toward, toward_asked, name, held_at FROM workspaces WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

/** A branch cut on the host from main, a commit on it, as cascade.yml cuts a release's: none of it fetched here. */
const cutOnHost = (working: string, bare: string, branch: string) => {
  git(working, 'switch', '-q', '-c', branch)
  git(working, ...as, 'commit', '-q', '--allow-empty', '-m', `Cut ${branch}`)
  git(working, 'push', '-q', bare, branch)
  git(working, 'switch', '-q', 'main')
  git(working, 'branch', '-q', '-D', branch)
  return git(bare, 'rev-parse', branch)
}

/** The coordinator, as its tools take it. */
const coordinatorOf = (projectId: string) =>
  Effect.map(
    Effect.flatMap(Coordinator, (coordinator) => coordinator.thread(projectId)),
    (threadId): ToolAccess => ({ role: 'coordinator', projectId, threadId, taskId: null, sessionId: 'none' }),
  )

const slugOf = (taskId: string) =>
  Effect.map(
    Effect.flatMap(SqlClient.SqlClient, (sql) => sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${taskId}`),
    ([task]) => task?.slug ?? assert.fail('no task'),
  )

describe('changing the branch a running task works toward', () => {
  it.live('rebases a change nothing of which was pushed onto the new branch', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      const docs = (yield* workspacesOf(task.taskId))[1] ?? assert.fail('no change')
      writeFileSync(join(docs.path, 'docs.md'), 'how it retries\n')
      git(docs.path, 'add', 'docs.md')
      git(docs.path, ...as, 'commit', '-q', '-m', 'Docs')
      const said = yield* callTool(task.lead, 'work_toward', { toward: 'release/0.8.0', change: 'Docs' })
      assert.include(said, 'works toward release/0.8.0 now: its 1 commit rebased onto it.')
      const after = (yield* workspacesOf(task.taskId))[1]
      assert.strictEqual(after?.toward, 'release/0.8.0')
      assert.strictEqual(after?.branch, docs.branch)
      // On the release branch now, its own commit on top.
      assert.strictEqual(git(docs.path, 'log', '--format=%s', '-2'), 'Docs\nRelease notes')
      // The task's first change, pushed, stays where it was.
      assert.strictEqual((yield* workspacesOf(task.taskId))[0]?.toward, null)
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('moves a change already pushed onto a fresh branch from the new one, whose pull request opens into it', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const before = (yield* workspacesOf(task.taskId))[0] ?? assert.fail('no workspace')
      const said = yield* callTool(task.lead, 'work_toward', { toward: 'release/0.8.0' })
      assert.include(said, `works toward release/0.8.0 now, on ${before.branch}-2`)
      assert.include(said, 'PR #1 still goes into main: close it once the new one is open.')
      const after = (yield* workspacesOf(task.taskId))[0]
      assert.strictEqual(after?.branch, `${before.branch}-2`)
      assert.strictEqual(after?.toward, 'release/0.8.0')
      // Its own commits, cherry-picked onto the release branch.
      assert.include(git(task.path, 'log', '--format=%s'), 'Release notes')
      // Its new pull request opens into the release branch; the old one is left open, followed no more.
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      assert.deepStrictEqual([github.changes[1]?.source, github.changes[1]?.target], [`${before.branch}-2`, 'release/0.8.0'])
      assert.strictEqual(github.changes[0]?.state, 'open')
      const sql = yield* SqlClient.SqlClient
      const [old] = yield* sql<{ listening: number }>`SELECT listening FROM external_links WHERE url = ${github.changes[0]?.url ?? ''}`
      assert.strictEqual(old?.listening, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keeps a tweak that waits for Ship held on the fresh branch, which only Ship opens', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const sessions = yield* Sessions
      const body = 'Make it retry twice. [lead:commit]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* until(workspacesOf(task.taskId), (rows) => rows[0]?.heldAt != null)
      yield* until(
        Effect.flatMap(Sessions, (all) => all.busy(task.threadId)),
        (busy) => !busy,
      )
      const before = (yield* workspacesOf(task.taskId))[0] ?? assert.fail('no workspace')
      yield* callTool(task.lead, 'work_toward', { toward: 'release/0.8.0' })
      const after = (yield* workspacesOf(task.taskId))[0]
      assert.strictEqual(after?.branch, `${before.branch}-2`)
      assert.isNotNull(after?.heldAt ?? null)
      // Nothing opened, nothing pushed: it waits for Ship.
      assert.lengthOf(github.changes, 1)
      assert.throws(() => git(bare, 'rev-parse', '--verify', `${before.branch}-2`))
      yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      assert.deepStrictEqual([github.changes[1]?.source, github.changes[1]?.target], [`${before.branch}-2`, 'release/0.8.0'])
      assert.include(git(bare, 'log', '--format=%s', `${before.branch}-2`), 'Release notes')
      assert.isTrue((yield* notices(task.threadId)).some((title) => title.includes('PR #1 still goes into main')))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('moves the mark of what its review read with its commits, so the next review reads only what came since', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working, '[review:pass]')
      const sessions = yield* Sessions
      const body = 'Make it retry twice. tidy pls [lead:commit]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* until(workspacesOf(task.taskId), (rows) => rows[0]?.heldAt != null)
      yield* until(
        Effect.flatMap(Sessions, (all) => all.busy(task.threadId)),
        (busy) => !busy,
      )
      yield* callTool(task.lead, 'work_toward', { toward: 'release/0.8.0' })
      // What the review read, cherry-picked: the commit under the tweak's copy.
      const readAs = git(task.path, 'rev-parse', 'HEAD~1')
      yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      const [brief] = yield* until(
        sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%'`,
        (rows) => rows.length === 1,
      )
      assert.include(brief?.body, `git diff ${readAs.slice(0, 12)}`)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('moving a pushed change, where git would write a test’s identity', () => {
  it.live('picks its commits as Althar, and says so in the task’s thread with the file', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      // What a test left in the repository's own config, which every worktree of it shares.
      identify(working, 'T', 't@t.test')
      assert.include(yield* callTool(task.lead, 'work_toward', { toward: 'release/0.8.0' }), 'works toward release/0.8.0 now')
      assert.strictEqual(git(task.path, 'log', '-1', '--format=%cn <%ce>'), 'Althar <althar@localhost>')
      const said = (yield* items(task.threadId)).flatMap((item) => (item.kind === 'notice' ? [String(item.content.title)] : []))
      const warnings = said.filter((title) => title.startsWith('Git here would write commits as a test’s identity'))
      assert.lengthOf(warnings, 1)
      assert.include(warnings[0], `“T” (user.name) from ${join(realpathSync(working), '.git', 'config')}`)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('pointing a task at any branch its host has, on the coordinator’s word', () => {
  // 10 Dec: release/0.12 cut on GitHub minutes before, the coordinator pointed a running prototype at it while its lead
  // worked. The call waited for the lead's turn to end, up to half an hour, and the coordinator's gave up after five
  // minutes, twice, with nothing said and the task still on main.
  it.live('answers at once while its lead works, and moves it as the turn ends, its thread saying how it went', () => {
    const { working, bare, github } = onGitHub()
    const held = holds()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Icons' })
      const icons = (yield* workspacesOf(task.taskId))[1] ?? assert.fail('no change')
      writeFileSync(join(icons.path, 'icons.md'), 'snow on the icon\n')
      git(icons.path, 'add', 'icons.md')
      git(icons.path, ...as, 'commit', '-q', '-m', 'Icons')
      const cut = cutOnHost(working, bare, 'release/0.12')
      // As this clone saw it a moment later: on its remote, no branch of its own.
      git(working, 'update-ref', 'refs/remotes/origin/release/0.12', cut)
      const sessions = yield* Sessions
      const body = 'Refine the Christmas icons. [lead:slowly]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      const coordinator = yield* coordinatorOf(task.projectId)
      const said = yield* callTool(coordinator, 'work_toward', {
        task: yield* slugOf(task.taskId),
        toward: 'release/0.12',
        change: 'Icons',
      }).pipe(Effect.timeoutOrElse({ duration: Duration.seconds(10), orElse: () => Effect.succeed('no answer: it waited') }))
      assert.strictEqual(said, 'Moving to work toward release/0.12 once its lead’s turn ends: the task’s thread says how it went.')
      // Nothing moves under its lead: asked, and kept, until its turn ends.
      assert.deepInclude((yield* workspacesOf(task.taskId))[1], { toward: null, towardAsked: 'refs/heads/release/0.12' })
      assert.isTrue(yield* sessions.busy(task.threadId))
      assert.include(yield* notices(task.threadId), 'Moving to work toward release/0.12 once its lead’s turn ends.')
      held.open('[lead:slowly]')
      yield* until(workspacesOf(task.taskId), (rows) => rows[1]?.toward === 'release/0.12')
      assert.isNull((yield* workspacesOf(task.taskId))[1]?.towardAsked ?? null)
      assert.strictEqual(git(icons.path, 'log', '--format=%s', '-2'), 'Icons\nCut release/0.12')
      yield* until(notices(task.threadId), (all) =>
        all.some((title) => title.endsWith(' works toward release/0.12 now: its 1 commit rebased onto it.')),
      )
    }).pipe(Effect.provide(runtimeWith(github, held)))
  })

  it.live('says in the task’s thread why it stays, where its host has no such branch', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const coordinator = yield* coordinatorOf(task.projectId)
      const said = yield* callTool(coordinator, 'work_toward', { task: yield* slugOf(task.taskId), toward: 'release/9.9' })
      assert.strictEqual(said, 'Moving to work toward release/9.9: the task’s thread says how it went.')
      const [why] = yield* until(
        Effect.map(notices(task.threadId), (all) => all.filter((title) => title.startsWith('Didn’t move'))),
        (all) => all.length === 1,
      )
      assert.match(why ?? '', /^Didn’t move to work toward release\/9\.9: \S+ has no branch release\/9\.9, on its remote or here\.$/)
      assert.deepInclude((yield* workspacesOf(task.taskId))[0], { toward: null, towardAsked: null })
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('refuses at once a name git takes for no branch', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const coordinator = yield* coordinatorOf(task.projectId)
      const said = yield* callTool(coordinator, 'work_toward', { task: yield* slugOf(task.taskId), toward: 'release 0.12' })
      assert.include(said, '“release 0.12” isn’t a name git takes for a branch: nothing changed.')
      assert.deepInclude((yield* workspacesOf(task.taskId))[0], { toward: null, towardAsked: null })
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('asks to work toward a branch, one after another and as things stand', () => {
  it.live('moves to the last asked while its lead works, the first never moving it back', () => {
    const { working, bare, github } = onGitHub()
    const held = holds()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Icons' })
      const icons = (yield* workspacesOf(task.taskId))[1] ?? assert.fail('no change')
      git(working, 'update-ref', 'refs/remotes/origin/release/0.12', cutOnHost(working, bare, 'release/0.12'))
      const sessions = yield* Sessions
      const body = 'Refine the icons. [lead:slowly]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      const coordinator = yield* coordinatorOf(task.projectId)
      const slug = yield* slugOf(task.taskId)
      yield* callTool(coordinator, 'work_toward', { task: slug, toward: 'release/0.8.0', change: 'Icons' })
      yield* callTool(coordinator, 'work_toward', { task: slug, toward: 'release/0.12', change: 'Icons' })
      held.open('[lead:slowly]')
      yield* until(workspacesOf(task.taskId), (rows) => rows[1]?.toward === 'release/0.12' && rows[1]?.towardAsked === null)
      assert.strictEqual(git(icons.path, 'log', '--format=%s', '-1'), 'Cut release/0.12')
      // Settled, and nothing left to move it back to the first.
      yield* settle()
      assert.strictEqual((yield* workspacesOf(task.taskId))[1]?.toward, 'release/0.12')
    }).pipe(Effect.provide(runtimeWith(github, held)))
  })

  it.live('answers its own lead at once in its turn, and moves only once that turn ends', () => {
    const { working, bare, github } = onGitHub()
    const held = holds()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Icons' })
      const icons = (yield* workspacesOf(task.taskId))[1] ?? assert.fail('no change')
      const cut = cutOnHost(working, bare, 'release/0.12')
      git(working, 'update-ref', 'refs/remotes/origin/release/0.12', cut)
      const sessions = yield* Sessions
      const body = 'Refine the icons. [lead:slowly]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      const said = yield* callTool(task.lead, 'work_toward', { toward: 'release/0.12', change: 'Icons' }).pipe(
        Effect.timeoutOrElse({ duration: Duration.seconds(10), orElse: () => Effect.succeed('no answer: it waited') }),
      )
      assert.strictEqual(said, 'Moving to work toward release/0.12 once your turn ends: the task’s thread says how it went.')
      assert.strictEqual((yield* workspacesOf(task.taskId))[1]?.toward, null)
      held.open('[lead:slowly]')
      yield* until(workspacesOf(task.taskId), (rows) => rows[1]?.toward === 'release/0.12')
      assert.strictEqual(git(icons.path, 'rev-parse', 'HEAD'), cut)
    }).pipe(Effect.provide(runtimeWith(github, held)))
  })

  it.live('lets a plan’s choice take the place of an ask still waiting, even one to stay where it is', () => {
    const { working, github } = onGitHub()
    const held = holds()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const sessions = yield* Sessions
      const body = 'Keep going. [lead:slowly]'
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId, body }),
        threadId: task.threadId,
        body,
      })
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      const coordinator = yield* coordinatorOf(task.projectId)
      yield* callTool(coordinator, 'work_toward', { task: yield* slugOf(task.taskId), toward: 'release/0.8.0' })
      // The plan says to stay on main, after the ask.
      yield* setToward(task.taskId, null)
      held.open('[lead:slowly]')
      yield* until(workspacesOf(task.taskId), (rows) => rows[0]?.towardAsked === null)
      yield* settle()
      assert.strictEqual((yield* workspacesOf(task.taskId))[0]?.toward, null)
      assert.notInclude(git(task.path, 'log', '--format=%s'), 'Release notes')
    }).pipe(Effect.provide(runtimeWith(github, held)))
  })

  it.live('leaves a folder taken off its branch as it is, and says why', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      const docs = (yield* workspacesOf(task.taskId))[1] ?? assert.fail('no change')
      // Off its branch by hand, as a look at an older commit leaves it.
      git(docs.path, 'switch', '-q', '--detach', 'HEAD')
      writeFileSync(join(docs.path, 'mine.md'), 'not the task’s\n')
      const coordinator = yield* coordinatorOf(task.projectId)
      yield* callTool(coordinator, 'work_toward', { task: yield* slugOf(task.taskId), toward: 'release/0.8.0', change: 'Docs' })
      const [why] = yield* until(
        Effect.map(notices(task.threadId), (all) => all.filter((title) => title.startsWith('Didn’t move'))),
        (all) => all.length === 1,
      )
      assert.match(why ?? '', new RegExp(`folder is on no branch, not on its branch, ${docs.branch}: it stays as it is`))
      // Nothing staged, committed or moved.
      assert.strictEqual(git(docs.path, 'status', '--porcelain'), '?? mine.md')
      assert.strictEqual(git(docs.path, 'branch', '--show-current'), '')
      assert.deepInclude((yield* workspacesOf(task.taskId))[1], { toward: null, towardAsked: null })
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('takes a branch named whole as that one, where the host has both origin/topic and topic', () => {
    const { working, bare, github } = onGitHub()
    const topic = cutOnHost(working, bare, 'topic')
    const literal = cutOnHost(working, bare, 'origin/topic')
    git(working, 'update-ref', 'refs/remotes/origin/topic', topic)
    git(working, 'update-ref', 'refs/remotes/origin/origin/topic', literal)
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.lead, 'start_change', { name: 'Docs' })
      const docs = (yield* workspacesOf(task.taskId))[1] ?? assert.fail('no change')
      const said = yield* callTool(task.lead, 'work_toward', { toward: 'refs/heads/origin/topic', change: 'Docs' })
      assert.include(said, 'works toward origin/topic now')
      assert.strictEqual((yield* workspacesOf(task.taskId))[1]?.toward, 'origin/topic')
      assert.strictEqual(git(docs.path, 'rev-parse', 'HEAD'), literal)
      // Its shorthand is the branch on the remote: topic.
      yield* callTool(task.lead, 'work_toward', { toward: 'origin/topic', change: 'Docs' })
      assert.strictEqual((yield* workspacesOf(task.taskId))[1]?.toward, 'topic')
      assert.strictEqual(git(docs.path, 'rev-parse', 'HEAD'), topic)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('opens the pull request into the new branch after a restart between the move and its opening', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const before = (yield* workspacesOf(task.taskId))[0] ?? assert.fail('no workspace')
      // The move made, as Runs makes it, and Althar stopped before the pull request opened.
      const changes = yield* Changes
      const asked = yield* changes.askToward(task.taskId, 'release/0.8.0', null, (yield* Instance).personId)
      const moved = yield* changes.retarget(task.taskId, null, { ask: asked?.id ?? '', commitLeft: false, fetched: false })
      assert.lengthOf(moved.opens, 1)
      const sql = yield* SqlClient.SqlClient
      const [marked] = yield* sql<{
        towardOpening: number
      }>`SELECT toward_opening FROM workspaces WHERE task_id = ${task.taskId} AND name IS NULL`
      assert.strictEqual(marked?.towardOpening, 1)
      assert.lengthOf(github.changes, 1)
      // Looked at again, as a launch does: it opens.
      yield* (yield* Runs).workToward({ taskId: task.taskId, toward: 'release/0.8.0' })
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      assert.deepStrictEqual([github.changes[1]?.source, github.changes[1]?.target], [`${before.branch}-2`, 'release/0.8.0'])
      yield* until(
        sql<{ towardOpening: number }>`SELECT toward_opening FROM workspaces WHERE task_id = ${task.taskId} AND name IS NULL`,
        (rows) => rows[0]?.towardOpening === 0,
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a branch its host has that this clone has never fetched', () => {
  it.live('is found, fetched whole, where the clone’s own fetch takes only its default branch', () => {
    const { working, bare } = hosted()
    const clone = git(working, 'rev-parse', '--show-toplevel')
    // A clone of main alone: what `git fetch origin` brings it is main, never a branch cut since.
    git(clone, 'remote', 'set-url', 'origin', bare)
    git(clone, 'config', 'remote.origin.fetch', '+refs/heads/main:refs/remotes/origin/main')
    const cut = cutOnHost(working, bare, 'release/0.12')
    return Effect.gen(function* () {
      assert.isTrue(yield* hasBranch(clone, 'release/0.12'))
      assert.deepInclude(yield* startCommitOf(clone, 'release/0.12'), { baseRef: 'origin/release/0.12', baseCommit: cut, fetched: true })
      assert.isFalse(yield* hasBranch(clone, 'release/9.9'))
    })
  })
})
