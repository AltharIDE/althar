import { execFileSync } from 'node:child_process'
import { appendFileSync, mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { fakeConnectors, HOST, hosted, notices, runtime, until } from '../../support/support'

/*
 * A done task of two repositories, one merged through its pull request and
 * one merged here, with commits after in each: leaving them out says, for
 * each repository, what they came after.
 */

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

const runtimeWith = (github: FakeService) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )

const commitIn = (path: string, file: string, message: string) => {
  appendFileSync(join(path, file), `${message}\n`)
  git(path, 'add', '-A')
  git(path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', message)
  return git(path, 'rev-parse', 'HEAD')
}

describe('a done task of two repositories with commits after in each', () => {
  it.live('leaves them out, saying what they came after in each: a pull request, or where its branch started', () => {
    const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
    const bares: Record<string, string> = {}
    for (const name of ['api', 'web']) {
      const path = join(folder, name)
      mkdirSync(path)
      git(path, 'init', '-q', '-b', 'main')
      writeFileSync(join(path, 'README.md'), `# ${name}\n`)
      git(path, 'add', '.')
      git(path, '-c', 'user.name=T', '-c', 'user.email=t@t.test', 'commit', '-q', '-m', 'Start')
      git(path, 'remote', 'add', 'origin', `${HOST}/meridian/${name}.git`)
      bares[name] = mkdtempSync(join(tmpdir(), 'althar-remote-'))
      execFileSync('git', ['init', '-q', '--bare', '-b', 'main'], { cwd: bares[name] })
      git(path, 'push', '-q', bares[name] ?? '', 'main')
    }
    const github = makeFakeService({ pushUrl: (path) => bares[path.at(-1) ?? ''] ?? '' })
    github.addRepository(['meridian', 'api'])
    github.addRepository(['meridian', 'web'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const projects = yield* Projects
      const plans = yield* Plans
      const changes = yield* Changes
      const queries = yield* Queries
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folder })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Share the retry',
        description: '[lead:finish]',
        draft: true,
        repositories: ['api', 'web'],
      })
      const worktrees = yield* sql<{ slug: string; path: string }>`
          SELECT b.slug, w.path FROM folders w JOIN repository_bindings b ON b.id = w.binding_id
          WHERE w.task_id = ${task.taskId} ORDER BY b.created_at, b.rowid`
      const [api, web] = worktrees
      const card = Effect.map(queries.coordinator(project.projectId), (snapshot) =>
        snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
      )
      // Its plan changes api alone, whose pull request opens; web gets a commit in no pull request.
      commitIn(api?.path ?? '', 'retry.txt', 'Retry')
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: task.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
      })
      yield* plans.start(planId, instance.personId)
      yield* until(Effect.orDie(card), (all) => all[0]?.phase === 'ready' && all[0].change !== null)
      const webHead = commitIn(web?.path ?? '', 'retry.txt', 'Web first')

      // api's merges on the host, and web is merged here: the task is done.
      github.mergeByHand(1)
      yield* changes.refresh(task.taskId)
      yield* until(Effect.orDie(card), (all) => all[0]?.change?.state === 'merged')
      yield* changes.mergeHere(task.taskId, [{ repository: web?.slug ?? '', head: webHead }])
      yield* until(sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`, ([row]) => row?.state === 'done')

      // A commit after in each, in no pull request.
      commitIn(api?.path ?? '', 'retry.txt', 'More for api')
      commitIn(web?.path ?? '', 'retry.txt', 'More for web')
      yield* until(Effect.orDie(card), (all) => all[0]?.unshipped?.commits === 2)
      // Its lead, stopped as it merged, started again since, as by the person writing to it.
      const sessions = yield* Sessions
      yield* sessions.startLast(task.threadId)
      assert.isTrue(Option.isSome(yield* sessions.running(task.threadId)))
      yield* (yield* Tasks).leaveOut({ envelope: yield* Runtime.envelope('task.leave_out', {}), taskId: task.taskId })
      assert.include(
        (yield* notices(task.threadId)).map((notice) => notice.title),
        'Abandoned 2 commits.',
      )
      // Settled again without them, its lead stops.
      yield* until(
        Effect.map(sessions.running(task.threadId), (running) => (Option.isNone(running) ? [true] : [])),
        (gone) => gone.length === 1,
      )

      // What comes after opens a pull request in each without them, web's first too.
      commitIn(api?.path ?? '', 'after.txt', 'After for api')
      commitIn(web?.path ?? '', 'after.txt', 'After for web')
      yield* until(Effect.orDie(card), (all) => all[0]?.unshipped?.commits === 2)
      yield* (yield* Runs).publish(task.taskId, 'person')
      const sent = github.changes.slice(1).map((change) => {
        const name = change.url.includes('/web/') ? 'web' : 'api'
        return [name, git(bares[name] ?? '', 'log', '--format=%s', `main..${change.source}`)]
      })
      assert.deepStrictEqual(sent, [
        ['api', 'After for api'],
        ['web', 'After for web'],
      ])
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('a task merged here, with commits after it the person left out', () => {
  it.live('opens its first pull request without them', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const projects = yield* Projects
      const changes = yield* Changes
      const runs = yield* Runs
      const queries = yield* Queries
      yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Share the retry',
        description: '[lead:finish]',
        draft: true,
      })
      const [folder] = yield* sql<{ path: string; slug: string }>`
          SELECT w.path, b.slug FROM folders w JOIN repository_bindings b ON b.id = w.binding_id WHERE w.task_id = ${task.taskId}`
      const path = folder?.path ?? ''
      const plans = yield* Plans
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: task.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: 'none',
      })
      const card = Effect.map(queries.coordinator(project.projectId), (snapshot) =>
        snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : [])),
      )
      commitIn(path, 'retry.txt', 'Retry')
      yield* plans.start(planId, instance.personId)
      yield* until(Effect.orDie(card), (all) => all[0]?.phase === 'ready')
      yield* changes.mergeHere(task.taskId, [{ repository: folder?.slug ?? '', head: git(path, 'rev-parse', 'HEAD') }])
      yield* until(sql<{ state: string }>`SELECT state FROM tasks WHERE id = ${task.taskId}`, ([row]) => row?.state === 'done')
      commitIn(path, 'left.txt', 'Left out')
      yield* (yield* Tasks).leaveOut({ envelope: yield* Runtime.envelope('task.leave_out', {}), taskId: task.taskId })
      commitIn(path, 'after.txt', 'After')
      // The person goes on with it, which opens it again.
      yield* sql`UPDATE tasks SET state = 'open', settled_at = NULL WHERE id = ${task.taskId}`
      yield* runs.publish(task.taskId, 'person')
      const sent = github.changes[0]?.source ?? ''
      assert.strictEqual(git(bare, 'log', '--format=%s', `main..${sent}`), 'After')
      assert.strictEqual(git(path, 'rev-parse', '--abbrev-ref', 'HEAD'), sent)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
