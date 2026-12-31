import { execFileSync } from 'node:child_process'
import { writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'

import { ConnectorFailed } from '@althar/connectors'
import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Deferred, Duration, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { stuckOf } from '../../../src/read/queries/calls'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { fakeConnectors, HOST, hosted, items, leadRests, runtime, until } from '../../support/support'
import { identify } from '@althar/testing'

/*
 * A task's own step that opens its pull request, where changes.test.ts and
 * packages/runtime/tests/workflow/runs/rounds.test.ts don't go: the host refusing to open it, at once or once the
 * person stopped the task, a round of work after its pull request was
 * closed, and a task that follows a pull request it didn't open.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', ...args], { cwd })
    .toString()
    .trim()

const runtimeWith = (github: FakeService, more: Parameters<typeof runtime>[2] = {}) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), ...more })),
  )

/** A repository on the fake GitHub, taking what is pushed in a bare repository; its lead commits as the person does. */
const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const connect = Effect.gen(function* () {
  const connections = yield* Connections
  const instance = yield* Instance
  yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
})

/** A task in the project, planned for Codex alone as its description says, ending in a draft pull request, and started now. */
const started = (projectId: string, description: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const instance = yield* Instance
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Add a retry',
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      end: 'draft',
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    return task
  })

/** A connected GitHub, the repository opened as a project, and a task in it as above. */
const publishing = (working: string, description = 'Add a retry. [lead:finish] [lead:edit]') =>
  Effect.gen(function* () {
    yield* connect
    const projects = yield* Projects
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    return { projectId: project.projectId, ...(yield* started(project.projectId, description)) }
  })

/** What publishing said in the thread, in order. */
const published = (threadId: string) =>
  Effect.map(items(threadId), (all) =>
    all.flatMap((item) => (item.kind === 'step_result' && item.content.step === 'publish' ? [String(item.content.summary)] : [])),
  )

/** The task's open call for a step that needs the person: its id, and what it says. */
const stuckCall = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [call] = yield* until(
      sql<{ id: string; payload: string }>`
        SELECT id, payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'`,
      (rows) => rows.length === 1,
    )
    return { id: call?.id ?? '', ...(JSON.parse(call?.payload ?? '{}') as { step: string; why: string; detail: string | null }) }
  })

const runsOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

/** The fake GitHub, its first `times` openings failing as given, and how many it was asked for. */
const failing = (github: FakeService, times: number, reason: ConnectorFailed['reason'], status?: number) => {
  const asked = { count: 0 }
  const service: FakeService = {
    ...github,
    openChange: (repository, change) =>
      Effect.suspend(() => {
        asked.count += 1
        return asked.count <= times
          ? Effect.fail(
              new ConnectorFailed({ product: 'github', reason, message: 'The host failed', ...(status === undefined ? {} : { status }) }),
            )
          : github.openChange(repository, change)
      }),
  }
  return { service, asked }
}

describe('opening a task’s pull request when the host fails', () => {
  it.live('tries again once by itself where the failure may pass, and asks nothing when that opens it', () => {
    const { working, github } = onGitHub()
    const { service, asked } = failing(github, 1, 'unreachable', 502)
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* publishing(working)
      yield* until(published(task.threadId), (said) => said.length === 1)
      assert.deepStrictEqual(yield* published(task.threadId), ['Opened draft pull request #1.'])
      assert.strictEqual(asked.count, 2)
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck'`, 0)
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'succeeded' }])
    }).pipe(Effect.provide(runtimeWith(service)))
  })

  it.live('needs the person when the try again fails too', () => {
    const { working, github } = onGitHub()
    const { service, asked } = failing(github, 2, 'rate_limited', 429)
    return Effect.gen(function* () {
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['publish', 'failed_to_start'])
      assert.strictEqual(asked.count, 2)
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.provide(runtimeWith(service)))
  })

  it.live('needs the person at once where the failure won’t pass', () => {
    const { working, github } = onGitHub()
    const { service, asked } = failing(github, 1, 'forbidden', 403)
    return Effect.gen(function* () {
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['publish', 'failed_to_start'])
      assert.strictEqual(asked.count, 1)
    }).pipe(Effect.provide(runtimeWith(service)))
  })
})

describe('opening a task’s pull request', () => {
  it.live('needs the person when the host refuses it, and opens it when they say to try again', () => {
    const { working, github } = onGitHub()
    github.failNext('openChange', 'rejected', undefined, 422)
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['publish', 'failed_to_start'])
      assert.include(call.detail, 'The fake openChange failed (rejected)')
      assert.lengthOf(github.changes, 0)
      yield* leadRests(task.threadId)
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call.id,
        answer: { kind: 'retry', agentId: 'codex' },
      })
      assert.deepStrictEqual(yield* published(task.threadId), ['Opened draft pull request #1.'])
      assert.lengthOf(github.changes, 1)
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'succeeded' }])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('tried again, sends what its step was to and holds what came since for Ship, never while its lead is at work', () => {
    const { working, bare, github } = onGitHub()
    github.failNext('openChange', 'rejected', undefined, 422)
    return Effect.gen(function* () {
      const runs = yield* Runs
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      const folder = sql<{ path: string; branch: string; heldAt: string | null }>`
        SELECT path, branch, held_at FROM folders WHERE task_id = ${task.taskId}`
      const { path, branch } = (yield* folder)[0] ?? assert.fail('no worktree')
      const step = git(path, 'rev-parse', 'HEAD')
      writeFileSync(join(path, 'slider.txt'), 'Slider\n')
      git(path, 'add', '-A')
      git(path, 'commit', '-q', '-m', 'Slider')
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { threadId: task.threadId }),
        threadId: task.threadId,
        body: 'Log each retry too. [lead:hang]',
      })
      const running = Effect.map(sessions.running(task.threadId), (one) => Option.exists(one, (its) => its.turnRunning))
      yield* until(running, (is) => is)
      const again = Effect.gen(function* () {
        yield* runs.answerStuck({
          envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
          attentionId: call.id,
          answer: { kind: 'retry', agentId: 'codex' },
        })
      })
      assert.deepInclude(yield* Effect.flip(again), { _tag: 'ToolRefused' })
      assert.lengthOf(github.changes, 0)

      yield* sessions.interrupt(task.threadId)
      yield* leadRests(task.threadId)
      yield* again
      assert.lengthOf(github.changes, 1)
      assert.strictEqual(git(bare, 'rev-parse', branch), git(path, 'rev-parse', 'HEAD~1'))
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', branch), git(path, 'log', '-1', '--format=%s', step))
      const [now] = yield* folder
      assert.isNotNull(now?.heldAt)
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'succeeded' }])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('whose end stopped before it could publish sends what its step was to when tried again, and holds what came since', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`CREATE TRIGGER no_publish BEFORE INSERT ON node_attempts
        WHEN (SELECT node_key FROM nodes WHERE id = NEW.node_id) = 'publish' BEGIN SELECT RAISE(ABORT, 'refused'); END`
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      yield* sql`DROP TRIGGER no_publish`
      yield* leadRests(task.threadId)
      const [folder] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM folders WHERE task_id = ${task.taskId}`
      const { path, branch } = folder ?? assert.fail('no worktree')
      const step = git(path, 'log', '-1', '--format=%s')
      writeFileSync(join(path, 'slider.txt'), 'Slider\n')
      git(path, 'add', '-A')
      git(path, 'commit', '-q', '-m', 'Slider')
      yield* (yield* Runs).answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call.id,
        answer: { kind: 'retry', agentId: 'codex' },
      })
      assert.lengthOf(github.changes, 1)
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', branch), step)
      assert.lengthOf(yield* sql`SELECT id FROM folders WHERE task_id = ${task.taskId} AND held_at IS NOT NULL`, 1)
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'succeeded' }])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('tried again once its lead wrote the branch again, sends it as it is now', () => {
    const { working, bare, github } = onGitHub()
    github.failNext('openChange', 'rejected', undefined, 422)
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      const [folder] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM folders WHERE task_id = ${task.taskId}`
      const { path, branch } = folder ?? assert.fail('no worktree')
      // Its first push reached the host before the opening failed: there, the branch goes, as the person who mended it would have it.
      git(bare, 'branch', '-D', branch)
      git(path, 'commit', '-q', '--amend', '-m', 'Retry, said better')
      yield* leadRests(task.threadId)
      yield* (yield* Runs).answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call.id,
        answer: { kind: 'retry', agentId: 'codex' },
      })
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', branch), 'Retry, said better')
      assert.deepStrictEqual(yield* sql`SELECT id FROM folders WHERE task_id = ${task.taskId} AND held_at IS NOT NULL`, [])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('sends nothing in the middle of a rebase, whose head has only some of its commits', () => {
    const { working, bare, github } = onGitHub()
    github.failNext('openChange', 'rejected', undefined, 422)
    return Effect.gen(function* () {
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const task = yield* publishing(working)
      yield* stuckCall(task.taskId)
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
      const [folder] = yield* sql<{ path: string; branch: string }>`SELECT path, branch FROM folders WHERE task_id = ${task.taskId}`
      const { path, branch } = folder ?? assert.fail('no worktree')
      const pushed = git(bare, 'rev-parse', branch)
      for (const line of ['Slider', 'Slider, warmer']) {
        writeFileSync(join(path, 'slider.txt'), `${line}\n`)
        git(path, 'add', '-A')
        git(path, 'commit', '-q', '-m', line)
      }
      // Stopped after the first of the two, everything committed.
      assert.throws(() => git(path, 'rebase', '-q', '--force-rebase', '--exec', 'false', 'HEAD~2'))
      assert.strictEqual(git(path, 'status', '--porcelain'), '')
      const refused = yield* Effect.flip(runs.publish(task.taskId, 'person'))
      assert.deepInclude(refused, { _tag: 'NoChangeToOpen', why: 'working' })
      assert.strictEqual(git(bare, 'rev-parse', branch), pushed)
      assert.lengthOf(github.changes, 0)
      git(path, 'rebase', '--abort')
      yield* runs.publish(task.taskId, 'person')
      assert.strictEqual(git(bare, 'log', '-2', '--format=%s', branch), 'Slider, warmer\nSlider')
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('says whose sign-in the host refused for which repository, and what to do, never git’s own line', () => {
    // A host that takes git's sign-in but not a push, as GitHub answers a token kept to reading: 403 to git's first question.
    const server = createServer((_request, response) => {
      response.statusCode = 403
      response.end('Write access to repository not granted.')
    })
    const listening = Effect.acquireRelease(
      Effect.callback<string>((resume) => {
        server.listen(0, '127.0.0.1', () => {
          const address = server.address()
          resume(Effect.succeed(typeof address === 'object' && address !== null ? `http://127.0.0.1:${address.port}` : ''))
        })
      }),
      () => Effect.callback<void>((resume) => void server.close(() => resume(Effect.void))),
    )
    let origin = ''
    const { working } = hosted()
    git(working, 'config', 'user.name', 'Fake')
    git(working, 'config', 'user.email', 'fake@althar.test')
    const github = makeFakeService({ pushUrl: (path) => `${origin}/${path.join('/')}.git` })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      origin = yield* listening
      const task = yield* publishing(working)
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['publish', 'push_refused'])
      assert.strictEqual(
        call.detail,
        'GitHub refused a push to meridian/api with you’s token. Give the token write access to meridian/api (a fine-grained token’s Contents: Read and write, made for meridian), or connect GitHub with one that can push there, then try again.',
      )
      assert.notInclude(call.detail ?? '', 'git push')
      // As the window reads the call: the way on it offers is the host's connection, then trying again.
      assert.strictEqual(stuckOf(call).why, 'push_refused')
      assert.lengthOf(github.changes, 0)
    }).pipe(Effect.scoped, Effect.provide(runtimeWith(github)))
  })

  it.live('asks nothing of the person when the host refuses it after they stopped the task, and opens it once resumed', () => {
    const { working, github } = onGitHub()
    const gate = Deferred.makeUnsafe<void>()
    let refused = false
    // The first time, the host refuses to open it, once the test lets the answer go.
    const refusing: FakeService = {
      ...github,
      openChange: (repository, change) =>
        refused
          ? github.openChange(repository, change)
          : Effect.andThen(
              Deferred.await(gate),
              Effect.suspend(() => {
                refused = true
                return Effect.fail(
                  new ConnectorFailed({ product: 'github', reason: 'rejected', status: 422, message: 'Validation failed' }),
                )
              }),
            ),
    }
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const tasks = yield* Tasks
      const task = yield* publishing(working)
      yield* until(
        sql<{ id: string }>`
          SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.node_key = 'publish' AND a.state = 'running'`,
        (rows) => rows.length === 1,
      )
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
      yield* Deferred.succeed(gate, undefined)
      yield* until(
        Effect.sync(() => (refused ? [refused] : [])),
        (rows) => rows.length === 1,
      )
      yield* Effect.sleep('300 millis')
      // They stopped it: nothing asks them, and the run waits to be resumed.
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE task_id = ${task.taskId} AND kind = 'stuck'`, 0)
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'suspended' }])
      yield* tasks.resume({ envelope: yield* Runtime.envelope('task.resume', {}), taskId: task.taskId })
      yield* until(published(task.threadId), (said) => said.length === 1)
      assert.deepStrictEqual(yield* published(task.threadId), ['Opened draft pull request #1.'])
      assert.deepStrictEqual(yield* runsOf(task.taskId), [{ state: 'succeeded' }])
    }).pipe(Effect.provide(runtimeWith(refusing, { stopGrace: Duration.millis(300) })))
  })

  it.live('ships what its lead did after its pull request was closed in a new one, a draft named for the one it follows', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const changes = yield* Changes
      const runs = yield* Runs
      const task = yield* publishing(working)
      yield* until(published(task.threadId), (said) => said.length === 1)
      github.close(1)
      yield* changes.refresh(task.taskId)
      yield* until(
        Effect.map(items(task.threadId), (all) => all.filter((item) => item.kind === 'arrival' && item.content.kind === 'closed')),
        (closed) => closed.length === 1,
      )
      // The person asks its lead for more, which it commits: a turn, its commit held for Ship, and nothing opens by itself.
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: 'Retry twice. [lead:finish] [lead:edit]',
      })
      yield* until(
        Effect.map(Queries.pipe(Effect.flatMap((queries) => queries.card(task.taskId))), (card) => [card]),
        ([card]) => card?.held !== undefined,
      )
      assert.lengthOf(github.changes, 1)
      assert.lengthOf(yield* runsOf(task.taskId), 1)
      // Shipped, its commits open the next pull request, a draft.
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', {}), taskId: task.taskId })
      yield* until(published(task.threadId), (said) => said.length === 2)
      assert.lengthOf(github.changes, 2)
      assert.isTrue(github.changes[1]?.draft)
      // Named by the one it follows, ahead of the task's own title.
      assert.strictEqual(github.changes[1]?.title, `After #1: ${github.changes[0]?.title}`)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keeps a Ship under way while its next pull request opens, never Ready (DEV-173)', () => {
    const { working, bare } = hosted()
    // The host takes its time over the second pull request, until the test has seen the card meanwhile.
    const gate = Deferred.makeUnsafe<void>()
    let opens = 0
    const github = makeFakeService({
      pushUrl: () => bare,
      waitsFor: (method) => (method === 'openChange' && ++opens === 2 ? Deferred.await(gate) : Effect.void),
    })
    github.addRepository(['meridian', 'api'])
    identify(working, 'Fake', 'fake@althar.test')
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const changes = yield* Changes
      const queries = yield* Queries
      const runs = yield* Runs
      const task = yield* publishing(working)
      yield* until(published(task.threadId), (said) => said.length === 1)
      github.close(1)
      yield* changes.refresh(task.taskId)
      yield* until(
        Effect.map(items(task.threadId), (all) => all.filter((item) => item.kind === 'arrival' && item.content.kind === 'closed')),
        (closed) => closed.length === 1,
      )
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: 'Retry twice. [lead:finish] [lead:edit]',
      })
      yield* until(
        Effect.map(queries.card(task.taskId), (card) => [card]),
        ([card]) => card?.held !== undefined,
      )
      // Pressed as the window does: the press waits on the host with the button busy, while the card says it's under way.
      const pressed = yield* Effect.forkChild(runs.ship({ envelope: yield* Runtime.envelope('task.ship', {}), taskId: task.taskId }))
      yield* until(
        Effect.sync(() => opens),
        (n) => n === 2,
      )
      // Shipping, the pull request held at the host: under way, nothing for the person to press, Ship included.
      assert.strictEqual((yield* queries.card(task.taskId)).phase, 'running')
      yield* Effect.sleep('200 millis')
      assert.strictEqual((yield* queries.card(task.taskId)).phase, 'running')
      yield* Deferred.succeed(gate, undefined)
      yield* Fiber.join(pressed)
      yield* until(published(task.threadId), (said) => said.length === 2)
      const [done] = yield* until(
        Effect.map(queries.card(task.taskId), (card) => [card]),
        ([card]) => card?.phase !== 'running',
      )
      assert.isUndefined(done?.held)
      assert.lengthOf(github.changes, 2)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('opens none for what its lead committed in passing as it answered: it waits for Ship (ADR-034)', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const changes = yield* Changes
      const queries = yield* Queries
      const task = yield* publishing(working)
      yield* until(published(task.threadId), (said) => said.length === 1)
      github.close(1)
      yield* changes.refresh(task.taskId)
      yield* until(
        Effect.map(items(task.threadId), (all) => all.filter((item) => item.kind === 'arrival' && item.content.kind === 'closed')),
        (closed) => closed.length === 1,
      )
      // A question, which its lead commits something for in passing as it answers.
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: 'Why twice? [lead:finish] [lead:edit] [lead:answered]',
      })
      const [card] = yield* until(
        Effect.map(queries.card(task.taskId), (one) => [one]),
        ([one]) => one?.held !== undefined,
      )
      assert.deepStrictEqual([card?.phase, card?.held?.commits], ['ready', 1])
      yield* Effect.sleep('300 millis')
      assert.lengthOf(github.changes, 1)
      assert.lengthOf(yield* runsOf(task.taskId), 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('pushes onto the pull request a task follows, and says so, opening no other', () => {
    const { working, bare } = hosted(['you', 'api'])
    git(working, 'remote', 'add', 'upstream', `${HOST}/meridian/api.git`)
    git(working, 'checkout', '-q', '-b', 'fix-send-back')
    writeFileSync(join(working, 'send.ts'), 'export const sendBack = () => 1\n')
    git(working, 'add', 'send.ts')
    git(working, 'commit', '-q', '-m', 'Send back')
    const head = git(working, 'rev-parse', 'HEAD')
    git(working, 'push', '-q', bare, 'fix-send-back')
    git(working, 'checkout', '-q', 'main')
    git(working, 'branch', '-q', '-D', 'fix-send-back')
    const tip = () => git(bare, 'rev-parse', 'refs/heads/fix-send-back')
    const github = makeFakeService({ pushUrl: () => bare, headOf: (number) => (number === 1 ? tip() : null) })
    github.addRepository(['you', 'api'])
    github.addRepository(['meridian', 'api'])
    const pull = github.addPullRequest({
      path: ['meridian', 'api'],
      title: 'Send back',
      author: 'you',
      source: 'fix-send-back',
      headSha: head,
      fork: ['you', 'api'],
    })
    return Effect.gen(function* () {
      const projects = yield* Projects
      const changes = yield* Changes
      const instance = yield* Instance
      yield* connect
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
      const [repository] = yield* projects.repositories(project.projectId)
      yield* projects.setRepository({ projectId: project.projectId, repositoryId: repository?.id ?? '', changeTarget: 'upstream' })
      const draft = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Answer the review',
        description: 'Answer it. [lead:finish] [lead:edit]',
      })
      yield* changes.attach({
        taskId: draft.taskId,
        pullRequest: `${HOST}/meridian/api/pull/${pull.number}`,
        start: true,
        actorId: instance.personId,
      })
      const plans = yield* Plans
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId: draft.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: 'draft',
        held: true,
      })
      yield* plans.start(planId, instance.personId)
      const [said] = yield* until(published(draft.threadId), (all) => all.length === 1)
      assert.strictEqual(said, 'Pushed to pull request #1, which the task follows.')
      assert.lengthOf(github.changes, 1)
      assert.strictEqual(tip(), git(draft.worktree, 'rev-parse', 'HEAD'))
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
