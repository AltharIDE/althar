import { identify } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import type { NoChangeToOpen } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { endTurn, fakeConnectors, HOST, hosted, runtime, until } from '../../support/support'

/*
 * A change whose folder is on another branch than its own: another change's its lead started there with git, or a colleague's
 * checked out to look at it. What is there never goes up as this change's.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

const commitIn = (path: string, file: string, message: string) => {
  writeFileSync(join(path, file), `${message}\n`)
  git(path, 'add', '-A')
  git(path, 'commit', '-q', '-m', message)
  return git(path, 'rev-parse', 'HEAD')
}

const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

/** `reports`: how long after a lead's turn what it did with git is followed. */
const runtimeWith = (github: FakeService, reports: Duration.Duration = Duration.millis(1)) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), idle: { reports } }),
    ),
  )

/** A task whose work is done, ending as given, with its folder and its card. */
const worked = (working: string, end: 'draft' | 'none') =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const instance = yield* Instance
    const plans = yield* Plans
    const projects = yield* Projects
    const queries = yield* Queries
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const { projectId } = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const { taskId, threadId } = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Add a retry',
      description: 'Add a retry. [lead:finish] [lead:edit]',
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end,
    })
    yield* plans.start(planId, instance.personId)
    const card = Effect.map(Effect.orDie(queries.coordinator(projectId)), (snapshot) =>
      snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
    )
    yield* until(card, (all) => all[0]?.phase === 'ready' && (end === 'none' || all[0].change !== null))
    const [folder] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM folders WHERE task_id = ${taskId}`
    return { taskId, threadId, card, ...(folder ?? assert.fail('no folder')) }
  })

/** What the lead's turn did with git, followed as it ends: a folder's branches and how each stands. */
const followed = (task: { readonly taskId: string; readonly threadId: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* endTurn({ threadId: task.threadId, turnId: 'turn_1', state: 'completed', stopReason: 'end_turn' })
    return yield* until(
      sql<{ branch: string; state: string }>`SELECT branch, state FROM folders WHERE task_id = ${task.taskId} ORDER BY created_at, rowid`,
      (rows) => rows.length === 2,
    )
  })

describe('a folder its lead switched to another change’s branch', () => {
  it.live('opens that change’s pull request alone, never the one it left with its commits', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'none')
      const pushed = git(bare, 'rev-parse', task.branch)
      git(task.path, 'checkout', '-q', '-b', 'two')
      commitIn(task.path, 'two.txt', 'Two')
      assert.deepStrictEqual(yield* followed(task), [
        { branch: task.branch, state: 'away' },
        { branch: 'two', state: 'ready' },
      ])
      yield* (yield* Runs).publish(task.taskId)
      assert.deepStrictEqual(
        github.changes.map((change) => change.source),
        ['two'],
      )
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('counts and sends none of it to the pull request it left', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const changes = yield* Changes
      const task = yield* worked(working, 'draft')
      const [before] = yield* task.card
      const url = before?.change?.url ?? assert.fail('no pull request')
      const pushed = git(bare, 'rev-parse', task.branch)
      git(task.path, 'checkout', '-q', '-b', 'two')
      const head = commitIn(task.path, 'two.txt', 'Two')
      yield* followed(task)
      const shown = (yield* task.card).flatMap((card) => [card.change, ...(card.earlier ?? [])])
      for (const change of shown) if (change?.url === url) assert.deepStrictEqual([change.localHead, change.unpushed], [null, 0])
      const refused = yield* Effect.flip(changes.push(task.taskId, head, url))
      assert.deepInclude(refused, { _tag: 'NoChangeToOpen', why: 'elsewhere', branch: task.branch, on: 'two' })
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a folder on a branch checked out to look at it', () => {
  it.live('sends nothing of it as the change’s own, and says where the folder is', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* worked(working, 'none')
      const pushed = git(bare, 'rev-parse', task.branch)
      const head = commitIn(task.path, 'retry.txt', 'Its own')
      git(task.path, 'checkout', '-q', '-b', 'fix-login', 'main')
      commitIn(task.path, 'login.txt', 'A colleague’s')
      const elsewhere = { _tag: 'NoChangeToOpen', why: 'elsewhere', branch: task.branch, on: 'fix-login' }
      assert.deepInclude(yield* Effect.flip((yield* Runs).publish(task.taskId)), elsewhere)
      const sql = yield* SqlClient.SqlClient
      const [binding] = yield* sql<{ slug: string }>`SELECT slug FROM repository_bindings LIMIT 1`
      const heads = [{ repository: binding?.slug ?? '', head }]
      assert.deepInclude(yield* Effect.flip((yield* Changes).pushBranch(task.taskId, heads)), elsewhere)
      assert.strictEqual(git(bare, 'rev-parse', task.branch), pushed)
      git(task.path, 'checkout', '-q', '--detach')
      const nowhere = (yield* Effect.flip((yield* Runs).publish(task.taskId))) as NoChangeToOpen
      assert.deepStrictEqual([nowhere.why, nowhere.on], ['elsewhere', undefined])
      // Back on its own, it opens, and none of the person's tags go with it, as their own pushes may take them.
      git(task.path, 'config', 'push.followTags', 'true')
      git(task.path, 'tag', '-a', 'mine', '-m', 'Mine alone', `${task.branch}~1`)
      git(task.path, 'checkout', '-q', task.branch)
      yield* (yield* Runs).publish(task.taskId)
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', task.branch), 'Its own')
      assert.strictEqual(git(bare, 'tag'), '')
    }).pipe(Effect.provide(runtimeWith(github, Duration.hours(1))))
  })
})
