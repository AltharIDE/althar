import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Cause, Deferred, Duration, Effect, Exit, Fiber, Option } from 'effect'
import { SqlClient } from 'effect/sql'
import { vi } from 'vite-plus/test'

import * as gitCommands from '../../src/kit/git/git'

import { Coordinator } from '../../src/coordinator/coordinator'
import { SessionFailed } from '../../src/kit/errors/errors'
import { Instance } from '../../src/store/instance/instance'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import { callTool, items, notices, repository, runtime, task, until } from '../support/support'

/*
 * Sessions at their edges, where briefs/handover.test.ts, briefs/leadHandover.test.ts and
 * sessions.test.ts don't go: a coordinator handed over with one open task, a
 * lead handed over in a task of several repositories, and an agent that says
 * nothing of itself as it starts.
 */

const git = (cwd: string, ...args: Array<string>) =>
  execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd })

/** The thread's turns, oldest first: what each was prompted with, the session it went to, and where it stands. */
const prompts = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ prompt: string; providerSessionId: string; state: string }>`
      SELECT prompt, provider_session_id, state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at, rowid`
  })

/** Waits until the thread has had this many turns, each over, and its session waits for the next. */
const answered = (threadId: string, count: number) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    yield* until(
      prompts(threadId),
      (rows) => rows.length === count && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
      `${count} turns, each over`,
    )
    yield* until(
      Effect.map(sessions.running(threadId), (running) => (Option.isSome(running) && !running.value.turnRunning ? [true] : [])),
      (rows) => rows.length === 1,
      `its session to wait for turn ${count + 1}`,
    )
  })

/** The thread's sessions, oldest first. */
const sessionsOn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; state: string }>`
      SELECT id, state FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`
  })

describe('a coordinator handed to a fresh session', () => {
  it.live('says it picked up the one open task', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const threadId = yield* coordinator.thread(project.projectId)
      const access: ToolAccess = { role: 'coordinator', projectId: project.projectId, threadId, sessionId: 'none', taskId: null }
      const say = (body: string) =>
        Effect.flatMap(Runtime.envelope('thread.send', { body }), (envelope) =>
          coordinator.say({ envelope, threadId, body, disposition: 'after_current' }),
        )
      yield* say('hello')
      yield* answered(threadId, 1)
      yield* callTool(access, 'draft_task', { title: 'Tidy the README' })
      yield* say('Where are we? [coordinator:lost-once]')
      yield* until(sessionsOn(threadId), (rows) => rows.length === 2 && rows[1]?.state === 'active')
      assert.deepInclude(yield* notices(threadId), {
        source: 'runtime',
        severity: 'info',
        title: 'Fake claude-code had lost this conversation. Started it afresh.',
      })
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a lead handed to a fresh session', () => {
  it.live('in a task of several repositories, says it carries on in the same worktrees', () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const plans = yield* Plans
      const sessions = yield* Sessions
      const instance = yield* Instance
      const folder = realpathSync(mkdtempSync(join(tmpdir(), 'althar-folder-')))
      for (const name of ['api', 'web']) {
        const path = join(folder, name)
        mkdirSync(path)
        git(path, 'init', '-q', '-b', 'main')
        writeFileSync(join(path, 'README.md'), `# ${name}\n`)
        git(path, 'add', '.')
        git(path, 'commit', '-q', '-m', 'Start')
      }
      const opened = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: folder })
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: opened.projectId,
        title: 'Share the retry',
        description: 'Do it. [lead:finish]',
        draft: true,
        repositories: ['api', 'web'],
      })
      const planId = yield* plans.propose({
        projectId: opened.projectId as ProjectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        end: null,
        held: true,
      })
      yield* plans.start(planId, instance.personId)
      yield* answered(created.threadId, 1)
      const say = (body: string) =>
        Effect.flatMap(Runtime.envelope('thread.send', { body }), (envelope) =>
          sessions.send({ envelope, threadId: created.threadId, body, disposition: 'after_current' }),
        )
      // The adapter lost its session, so the same message is delivered to its replacement.
      yield* say('And now? [lead:lost-once]')
      const [, , first] = yield* until(
        prompts(created.threadId),
        (all) => all.length === 3 && all[2]?.state === 'completed',
        'the third turn, in the fresh session, completed',
      )
      assert.match(first?.prompt ?? '', /^You are carrying on a task an earlier session of yours worked on, in the same worktrees:/)
      assert.lengthOf(yield* sessionsOn(created.threadId), 2)
      // Its report there is the round's: the end of the turn before it, still being looked at as it starts, doesn't take the
      // round from it (#430).
      const reports = (yield* items(created.threadId)).filter((item) => item.kind === 'step_result')
      assert.lengthOf(reports, 2)
    }).pipe(Effect.provide(runtime())),
  )
})

describe('a lead whose folder moved', () => {
  it.live('keeps input queued when the replacement fails to start', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      const threadId = created.threadId
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* answered(threadId, 1)
      yield* Effect.flip(sessions.setModel({ threadId, model: 'large' }))
      yield* sessions.setModel({ threadId, model: 'large' })

      yield* sessions.moved(threadId)
      const say = (body: string) =>
        Effect.flatMap(Runtime.envelope('thread.send', { body }), (envelope) => sessions.send({ envelope, threadId, body }))
      yield* say('Read this in the new folder.')
      yield* until(notices(threadId), (rows) => rows.some((notice) => notice.title === "Fake codex couldn't start."))
      yield* until(sessionsOn(threadId), (rows) => rows[1]?.state === 'failed')
      assert.lengthOf(yield* prompts(threadId), 1)

      // A workable model and a new message retry the replacement, including the message that was waiting.
      yield* sessions.setModel({ threadId, model: 'small' })
      yield* say('Try now.')
      yield* answered(threadId, 2)
      const [old, , replacement] = yield* sessionsOn(threadId)
      assert.strictEqual(old?.state, 'superseded')
      assert.strictEqual(replacement?.state, 'active')
      const [, next] = yield* prompts(threadId)
      assert.strictEqual(next?.providerSessionId, replacement?.id)
      assert.match(next?.prompt ?? '', /Read this in the new folder\.\n\nTry now\.$/)
    }).pipe(Effect.provide(runtime(undefined, { failsOnce: ['large'] }))),
  )
})

describe('an agent that says nothing of itself as it starts', () => {
  it.live('starts all the same, and takes its turns', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task: created } = yield* task()
      yield* sessions.start({ threadId: created.threadId, agentId: 'codex' })
      yield* until(prompts(created.threadId), (rows) => rows[0]?.state === 'completed')
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: created.threadId, body: 'hello' })
      const said = yield* until(
        Effect.map(items(created.threadId), (all) => all.filter((item) => item.kind === 'agent_message')),
        (messages) => messages.length > 0,
      )
      assert.isNotEmpty(String(said[0]?.content.text))
    }).pipe(Effect.provide(runtime(':memory:', { bare: true }))),
  )
})

/** Hold the brief's status read until Stop interrupts it, on every platform. */
const holdBrief = Effect.gen(function* () {
  const reached = yield* Deferred.make<void>()
  const run = gitCommands.git
  const spy = vi
    .spyOn(gitCommands, 'git')
    .mockImplementation((cwd, ...args) =>
      args[0] === 'status' && args[1] === '--short'
        ? Effect.andThen(Deferred.succeed(reached, undefined), Effect.never)
        : run(cwd, ...args),
    )
  yield* Effect.addFinalizer(() => Effect.sync(() => spy.mockRestore()))
  return Deferred.await(reached).pipe(Effect.timeout(Duration.seconds(10)))
})

const assertStopped = (exit: Exit.Exit<unknown, unknown>) => {
  const failure = Exit.isFailure(exit) ? Option.getOrUndefined(Cause.findErrorOption(exit.cause)) : undefined
  assert.instanceOf(failure, SessionFailed)
  assert.deepInclude(failure, { stopped: true, reason: 'Stopped before it started.' })
}

describe('a lead stopped as its brief is written', () => {
  it.live('answers the stop at once, without waiting for the brief, and never takes the thread', () => {
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const {
        task: { threadId },
      } = yield* task('Hold its brief')
      const reached = yield* holdBrief
      const starting = yield* Effect.forkChild(sessions.start({ threadId, agentId: 'codex' }))
      yield* reached
      // Its agent started (said in the log as it is), and its brief is being written, which waits.
      assert.deepEqual(
        (yield* sessionsOn(threadId)).map((one) => one.state),
        ['starting'],
      )

      const stopped = yield* sessions.stop(threadId).pipe(Effect.timeoutOption(Duration.seconds(5)))
      assert.isTrue(Option.isSome(stopped), 'The stop waited for the brief.')
      assertStopped(yield* Fiber.await(starting))
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
      assert.isEmpty(yield* prompts(threadId))
      assert.deepEqual(
        (yield* sessionsOn(threadId)).map((one) => one.state),
        ['failed'],
      )
    }).pipe(Effect.scoped, Effect.provide(runtime()))
  })

  it.live('answers the stop of a switch to another lead at once, and the new lead gets no prompt', () => {
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const {
        task: { threadId },
      } = yield* task('Hold its takeover brief')
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* answered(threadId, 1)
      // The lead it had is let go as its successor starts, which then writes its brief: held.
      const reached = yield* holdBrief
      const switching = yield* Effect.forkChild(sessions.switchAgent({ threadId, agentId: 'claude-code' }))
      yield* reached
      const [, successor] = yield* sessionsOn(threadId)
      assert.strictEqual(successor?.state, 'starting')

      const stopped = yield* sessions.stop(threadId).pipe(Effect.timeoutOption(Duration.seconds(5)))
      assert.isTrue(Option.isSome(stopped), 'The stop waited for the takeover brief.')
      assertStopped(yield* Fiber.await(switching))
      // Nothing took the thread, and the only prompt is the first lead's.
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
      const sent = yield* prompts(threadId)
      assert.lengthOf(sent, 1)
      assert.notStrictEqual(sent[0]?.providerSessionId, successor?.id)
      assert.strictEqual((yield* sessionsOn(threadId))[1]?.state, 'failed')
    }).pipe(Effect.scoped, Effect.provide(runtime()))
  })

  // Its answer gives the words back to who said them: waiting in the thread too, they would go twice.
  it.live('takes back what was said with a switch that fails, which goes once as it is said again', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const sql = yield* SqlClient.SqlClient
      const {
        task: { threadId },
      } = yield* task('Hold its takeover brief')
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* answered(threadId, 1)
      const body = 'Take it from here.'
      const switched = Effect.flatMap(Runtime.envelope('thread.send', { threadId, body }), (envelope) =>
        sessions.switchAgent({ threadId, agentId: 'claude-code', message: { envelope, body } }),
      )
      yield* Effect.gen(function* () {
        const reached = yield* holdBrief
        const switching = yield* Effect.forkChild(switched)
        yield* reached
        yield* sessions.stop(threadId)
        assertStopped(yield* Fiber.await(switching))
      }).pipe(Effect.scoped)
      const waits = Effect.map(sql<{ state: string }>`SELECT state FROM user_inputs WHERE body = ${body} ORDER BY sequence`, (rows) =>
        rows.map(({ state }) => state),
      )
      assert.deepStrictEqual(yield* waits, ['withdrawn'])
      yield* switched
      yield* answered(threadId, 2)
      assert.deepStrictEqual(yield* waits, ['withdrawn', 'delivered'])
      assert.lengthOf((yield* prompts(threadId))[1]?.prompt.split(body) ?? [], 2)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('stops the old lead while its handover brief is pending, without starting a replacement', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const {
        task: { threadId },
      } = yield* task('Hold its handover brief')
      yield* sessions.start({ threadId, agentId: 'codex' })
      yield* answered(threadId, 1)
      const reached = yield* holdBrief
      yield* sessions.moved(threadId)
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId, body: 'Read this in the new folder.' })
      yield* reached
      const stopped = yield* sessions.stop(threadId).pipe(Effect.timeoutOption(Duration.seconds(5)))
      assert.isTrue(Option.isSome(stopped), 'The stop waited for the handover brief.')
      const rows = yield* until(sessionsOn(threadId), (all) => all[0]?.state === 'completed')
      assert.lengthOf(rows, 1)
      assert.lengthOf(yield* prompts(threadId), 1)
      assert.isTrue(Option.isNone(yield* sessions.running(threadId)))
    }).pipe(Effect.scoped, Effect.provide(runtime())),
  )
})
