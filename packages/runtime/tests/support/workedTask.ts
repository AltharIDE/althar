import { execFileSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, type FakeServiceOptions, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { identify } from '@althar/testing'
import { assert } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../src/connections/connections'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Instance } from '../../src/store/instance/instance'
import { Changes } from '../../src/workflow/changes/changes'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { fakeConnectors, HOST, hosted, runtime, until } from './support'

/*
 * A task whose work is done in a worktree of its own, on the fake GitHub: what a test of its branches and pull requests
 * starts from.
 */

export const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

export const commitIn = (path: string, file: string, message: string) => {
  writeFileSync(join(path, file), `${message}\n`)
  git(path, 'add', '-A')
  git(path, 'commit', '-q', '-m', message)
  return git(path, 'rev-parse', 'HEAD')
}

export const onGitHub = (options: Partial<FakeServiceOptions> = {}) => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare, ...options })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

/** `reports`: how long after a lead's turn what it did with git is followed. */
export const runtimeWith = (github: FakeService, reports: Duration.Duration = Duration.millis(1), database = ':memory:') =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(database, {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), idle: { reports } }),
    ),
  )

/** A task whose work is done, ending as given, with its folder and its card. */
export const worked = (working: string, end: 'draft' | 'none') =>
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

/** Main on the host as others leave it: with `line` in a file, committed by someone. Its commit. */
export const mainMoves = (bare: string, file: string, line: string) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-main-'))
  execFileSync('git', ['clone', '-q', '-b', 'main', bare, clone])
  const head = commitIn(clone, file, line)
  git(clone, 'push', '-q', 'origin', 'main')
  return head
}

/** The host merges its pull request by squashing what it has of it, its branch left as it was. */
export const lands = (bare: string, github: FakeService, task: { readonly taskId: string; readonly branch: string }) =>
  Effect.gen(function* () {
    const clone = mkdtempSync(join(tmpdir(), 'althar-merge-'))
    execFileSync('git', ['clone', '-q', '-b', 'main', bare, clone])
    git(clone, 'merge', '-q', '--squash', `origin/${task.branch}`)
    git(clone, 'commit', '-q', '-m', `Squashed ${task.branch}`)
    git(clone, 'push', '-q', 'origin', 'main')
    github.mergeByHand(1)
    yield* (yield* Changes).refresh(task.taskId)
    const sql = yield* SqlClient.SqlClient
    yield* until(
      sql<{ state: string }>`SELECT state FROM external_links WHERE task_id = ${task.taskId}`,
      (all) => all[0]?.state === 'merged',
    )
  })

/** A task whose draft pull request merged so: settled. */
export const merged = (working: string, bare: string, github: FakeService) =>
  Effect.gen(function* () {
    const task = yield* worked(working, 'draft')
    yield* lands(bare, github, task)
    yield* until(task.card, (all) => all[0]?.phase === 'settled')
    return task
  })
