import { execFileSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import type { ProjectId } from '@althar/domain'
import { identify } from '@althar/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Instance } from '../../../src/store/instance/instance'
import { Changes } from '../../../src/workflow/changes/changes'
import { Plans } from '../../../src/workflow/plans/plans'
import { Runs } from '../../../src/workflow/runs/runs'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { Projects } from '../../../src/workspace/projects/projects'
import { fakeConnectors, HOST, hosted, items, runtime, until, withWork } from '../../support/support'

/*
 * A Ship after its task merged, while every place among the agents at work is
 * taken (DEV-362): its review waits for one and starts once it frees, after a
 * restart too, the task open meanwhile. One an earlier Althar left waiting on
 * a task it kept done, which nothing would ever start, ends as Althar starts,
 * sending nothing, and what it was to send waits for the person's next Ship.
 */

const GB = 1024 ** 3
const BRANCH = 'althar/add-a-retry'

/** The runtime on a machine that runs one agent at once. */
const oneAtOnce = (github: FakeService, file = ':memory:') =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        file,
        {},
        { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1), busy: { machine: { cores: 3, memory: 7 * GB } } },
      ),
    ),
  )

const stored = () => join(mkdtempSync(join(tmpdir(), 'althar-stranded-')), 'althar.sqlite')

const onGitHub = () => {
  const { working, bare } = hosted()
  const github = makeFakeService({ pushUrl: () => bare })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const squashMerge = (bare: string, branch: string) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-merge-'))
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Host', '-c', 'user.email=host@althar.test', ...args], { cwd: clone })
  git('clone', '-q', bare, '.')
  git('merge', '-q', '--squash', `origin/${branch}`)
  git('commit', '-q', '-m', `Squashed ${branch}`)
  git('push', '-q', 'origin', 'main')
}

const cardOf = (projectId: string, taskId: string) =>
  Effect.gen(function* () {
    const board = yield* Effect.orDie((yield* Queries).board(projectId))
    return board.tasks.find((task) => task.taskId === taskId)
  })

/** The task's Ships' steps, oldest first: which step, where it stands, why one is held, and where its run stands. */
const shipSteps = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ step: string; state: string; holdReason: string | null; run: string; endedAt: string | null }>`
      SELECT n.node_key AS step, a.state, a.hold_reason, r.state AS run, r.ended_at FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
      WHERE r.task_id = ${taskId} AND json_extract(r.parameters, '$.ships') IS NOT NULL ORDER BY a.admitted_at, a.rowid`,
  )

const taskRow = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string; settledAt: string | null; held: number }>`
      SELECT k.state, k.settled_at, EXISTS (SELECT 1 FROM folders f WHERE f.task_id = k.id AND f.held_at IS NOT NULL) AS held
      FROM tasks k WHERE k.id = ${taskId}`
    return row ?? assert.fail('no task')
  })

const ship = (taskId: string) =>
  Effect.gen(function* () {
    yield* (yield* Runs).ship({ envelope: yield* Runtime.envelope('task.ship', { taskId }), taskId })
  })

const stop = (taskId: string) =>
  Effect.gen(function* () {
    yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId })
  })

/** A reviewed task with its pull request open, or merged where `merged`, its lead's commit since waiting for Ship. */
const followUp = (working: string, bare: string, github: FakeService, merged = true) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const sessions = yield* Sessions
    const instance = yield* Instance
    yield* (yield* Connections).connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const projectId = project.projectId as ProjectId
    const coordinator = yield* Coordinator
    const body = 'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [review:pass]'
    yield* coordinator.say({
      envelope: yield* Runtime.envelope('thread.send', { body }),
      threadId: yield* coordinator.thread(projectId),
      body,
      disposition: 'after_current',
    })
    const board = yield* until(
      Effect.flatMap(Queries, (queries) => Effect.orDie(queries.board(projectId))),
      (all) => all.tasks[0]?.phase === 'ready' && all.tasks[0].change !== null,
    )
    const { taskId, threadId } = board.tasks[0] ?? assert.fail('no task')
    yield* until(sessions.busy(threadId), (busy) => !busy)
    if (merged) {
      squashMerge(bare, BRANCH)
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(taskId)
      yield* until(cardOf(projectId, taskId), (card) => card?.phase === 'settled')
    }
    const words = 'Make it retry twice. tidy pls [lead:commit]'
    const live = Option.isSome(yield* sessions.running(threadId))
    yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body: words }), threadId, body: words })
    if (!live) yield* Effect.ignore(sessions.startLast(threadId))
    yield* until(taskRow(taskId), (row) => row.held === 1)
    yield* until(sessions.busy(threadId), (busy) => !busy)
    const [turn] = yield* sql<{
      state: string
    }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY rowid DESC LIMIT 1`
    assert.strictEqual(turn?.state, 'completed')
    return { projectId, taskId, threadId }
  })

/** Another task whose lead takes the one place there is, until it is stopped. */
const holder = (projectId: ProjectId) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const actorId = (yield* Instance).personId
    const task = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title: 'Holds the place',
      description: withWork('Work on it. [lead:wait]', false),
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId,
      end: null,
      held: true,
    })
    yield* plans.start(planId, actorId)
    const sessions = yield* Sessions
    yield* until(sessions.running(task.threadId), (on) => Option.isSome(on) && on.value.turnRunning)
    return task
  })

/** Frees the place another task holds. */
const stopOthers = (task: { readonly projectId: string; readonly taskId: string }) =>
  Effect.gen(function* () {
    const board = yield* Effect.orDie((yield* Queries).board(task.projectId))
    for (const one of board.tasks) if (one.taskId !== task.taskId) yield* stop(one.taskId)
  })

const waiting = (taskId: string) =>
  until(shipSteps(taskId), (steps) => steps[0]?.state === 'held' && steps[0].holdReason === 'machine_busy')

/** The Ship as an Althar before DEV-362 left it: under way, its review waiting, on a task still done. */
const asLeftBefore = (taskId: string, settledAt: string, since: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`UPDATE tasks SET state = 'done', settled_at = ${settledAt} WHERE id = ${taskId}`
    // Its plan's run, from before it settled.
    yield* sql`UPDATE runs SET created_at = '2026-01-10T09:00:00.000Z' WHERE task_id = ${taskId} AND state <> 'running'`
    yield* sql`UPDATE run_attempts SET started_at = '2026-01-10T09:00:00.000Z' WHERE run_id IN (SELECT id FROM runs WHERE task_id = ${taskId} AND state <> 'running')`
    yield* sql`UPDATE runs SET created_at = ${since} WHERE task_id = ${taskId} AND state = 'running'`
    yield* sql`UPDATE run_attempts SET started_at = ${since} WHERE run_id IN (SELECT id FROM runs WHERE task_id = ${taskId} AND state = 'running')`
  })

const reviewsAsked = (taskId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ id: string }>`SELECT d.id FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
      WHERE t.task_id = ${taskId} AND t.kind = 'step' AND t.node_key = 'review'`,
  )

describe('a Ship whose review waits for a place', () => {
  for (const merged of [true, false])
    it.live(`${merged ? 'after its task merged' : 'on a task still open'}, reviews once one frees, then ships once`, () => {
      const { working, bare, github } = onGitHub()
      return Effect.gen(function* () {
        const task = yield* followUp(working, bare, github, merged)
        const before = (yield* reviewsAsked(task.taskId)).length
        const other = yield* holder(task.projectId)
        yield* ship(task.taskId)
        yield* waiting(task.taskId)
        const card = yield* until(cardOf(task.projectId, task.taskId), (one) => one?.phase === 'running')
        // Its clock runs from this Ship: the task is open, with no settled time to stop it at.
        assert.isNull(card?.settledAt)
        const [shipped] = yield* (yield* SqlClient.SqlClient)<{ startedAt: string }>`
          SELECT max(a.started_at) AS started_at FROM run_attempts a JOIN runs r ON r.id = a.run_id WHERE r.task_id = ${task.taskId}`
        assert.strictEqual(card?.startedAt, shipped?.startedAt)
        // The task's screen reads the same from its thread.
        const shown = (yield* (yield* Queries).thread(task.threadId)).task
        assert.deepStrictEqual([shown.phase, shown.startedAt, shown.settledAt], ['running', shipped?.startedAt, null])
        assert.strictEqual(card?.step, 'review')
        assert.isNotNull(card?.queued)
        assert.deepInclude(yield* taskRow(task.taskId), { state: 'open', settledAt: null })
        assert.lengthOf(github.changes, 1)

        yield* stop(other.taskId)
        yield* until(taskRow(task.taskId), (row) => row.held === 0)
        const steps = yield* until(shipSteps(task.taskId), (all) => all.every((step) => step.run === 'succeeded'))
        assert.deepStrictEqual(
          steps.map((step) => [step.step, step.state]),
          [
            ['review', 'succeeded'],
            ['publish', 'succeeded'],
          ],
        )
        assert.lengthOf(yield* reviewsAsked(task.taskId), before + 1)
        assert.lengthOf(github.changes, merged ? 2 : 1)
      }).pipe(Effect.provide(oneAtOnce(github)))
    })

  it.live('after its task merged, still reviews and ships once after Althar restarts', () => {
    const { working, bare, github } = onGitHub()
    const file = stored()
    return Effect.gen(function* () {
      const { task, other } = yield* Effect.gen(function* () {
        const task = yield* followUp(working, bare, github)
        const other = yield* holder(task.projectId)
        yield* ship(task.taskId)
        yield* waiting(task.taskId)
        return { task, other }
      }).pipe(Effect.provide(oneAtOnce(github, file)))
      yield* Effect.gen(function* () {
        yield* stop(other.taskId)
        yield* until(shipSteps(task.taskId), (all) => all.length === 2 && all.every((step) => step.run === 'succeeded'))
        assert.lengthOf(github.changes, 2)
      }).pipe(Effect.provide(oneAtOnce(github, file)))
    })
  })
})

describe('a Ship an earlier Althar left waiting on a done task', () => {
  it.live('ends as Althar starts, sending nothing, and its commits ship on the next press, reviewed once', () => {
    const { working, bare, github } = onGitHub()
    const file = stored()
    const settledAt = '2026-01-10T10:00:00.000Z'
    const since = '2026-01-15T10:00:00.000Z'
    return Effect.gen(function* () {
      const task = yield* Effect.gen(function* () {
        const task = yield* followUp(working, bare, github)
        yield* holder(task.projectId)
        yield* ship(task.taskId)
        yield* waiting(task.taskId)
        yield* asLeftBefore(task.taskId, settledAt, since)
        return { ...task, reviews: (yield* reviewsAsked(task.taskId)).length }
      }).pipe(Effect.provide(oneAtOnce(github, file)))

      yield* Effect.gen(function* () {
        const [step] = yield* shipSteps(task.taskId)
        assert.deepInclude(step, { step: 'review', state: 'cancelled', holdReason: null, run: 'cancelled' })
        assert.isNotNull(step?.endedAt)
        // Done as it was, its follow-up commits kept and the person's to ship, with nothing counting on.
        assert.deepStrictEqual(yield* taskRow(task.taskId), { state: 'done', settledAt, held: 1 })
        const card = yield* until(cardOf(task.projectId, task.taskId), (one) => one?.phase === 'ready')
        assert.strictEqual(card?.held?.commits, 1)
        assert.isNull(card?.step)
        // How long it took, to when it settled: from its plan's run, not the Ship that came to nothing.
        assert.strictEqual(card?.startedAt, '2026-01-10T09:00:00.000Z')
        const shown = (yield* (yield* Queries).thread(task.threadId)).task
        assert.deepStrictEqual([shown.phase, shown.startedAt, shown.settledAt], ['ready', '2026-01-10T09:00:00.000Z', settledAt])
        const said = (yield* items(task.threadId)).filter(
          (item) => item.content['title'] === 'A Ship left waiting on this task has ended. Nothing went up.',
        )
        assert.lengthOf(said, 1)
        assert.lengthOf(github.changes, 1)
        assert.lengthOf(yield* reviewsAsked(task.taskId), task.reviews)
        yield* stopOthers(task)

        yield* ship(task.taskId)
        yield* until(shipSteps(task.taskId), (all) => all.at(-1)?.step === 'publish' && all.at(-1)?.run === 'succeeded')
        assert.lengthOf(github.changes, 2)
        assert.lengthOf(yield* reviewsAsked(task.taskId), task.reviews + 1)
      }).pipe(Effect.provide(oneAtOnce(github, file)))
    })
  })

  it.live('goes on where its review was under way as Althar stopped, its task open for it', () => {
    const { working, bare, github } = onGitHub()
    const file = stored()
    return Effect.gen(function* () {
      const task = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* followUp(working, bare, github)
        yield* holder(task.projectId)
        yield* ship(task.taskId)
        yield* waiting(task.taskId)
        const now = new Date().toISOString()
        yield* asLeftBefore(task.taskId, now, now)
        yield* sql`UPDATE node_attempts SET state = 'admitted', hold_reason = NULL, output = NULL WHERE state = 'held'`
        return task
      }).pipe(Effect.provide(oneAtOnce(github, file)))
      yield* Effect.gen(function* () {
        assert.strictEqual((yield* taskRow(task.taskId)).state, 'open')
        yield* stopOthers(task)
        yield* until(shipSteps(task.taskId), (all) => all.at(-1)?.step === 'publish' && all.every((step) => step.run === 'succeeded'))
        assert.lengthOf(github.changes, 2)
      }).pipe(Effect.provide(oneAtOnce(github, file)))
    })
  })

  it.live('finishes a review a restart had left waiting, and sends nothing until the person ships again', () => {
    const { working, bare, github } = onGitHub()
    const file = stored()
    return Effect.gen(function* () {
      const task = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* followUp(working, bare, github)
        yield* holder(task.projectId)
        yield* ship(task.taskId)
        yield* waiting(task.taskId)
        const since = '2026-01-15T10:00:00.000Z'
        yield* asLeftBefore(task.taskId, '2026-01-10T10:00:00.000Z', since)
        // Under way once, then held again by an Althar that restarted.
        yield* sql`UPDATE node_attempts SET output = ${JSON.stringify({ place: { how: 'restart' }, since })} WHERE state = 'held'`
        const [run] = yield* sql<{ id: string }>`SELECT id FROM runs WHERE task_id = ${task.taskId} AND state = 'running'`
        return { ...task, runId: run?.id ?? assert.fail('no Ship') }
      }).pipe(Effect.provide(oneAtOnce(github, file)))
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        assert.strictEqual((yield* taskRow(task.taskId)).state, 'open')
        yield* stopOthers(task)
        yield* until(sql<{ state: string }>`SELECT state FROM runs WHERE id = ${task.runId}`, (rows) => rows[0]?.state === 'succeeded')
        const steps = yield* shipSteps(task.taskId)
        assert.include(
          steps.map((step) => `${step.step} ${step.state}`),
          'review succeeded',
        )
        // Its review is kept, and nothing went up: its commits still wait.
        assert.lengthOf(github.changes, 1)
        assert.strictEqual((yield* taskRow(task.taskId)).held, 1)
        yield* until(cardOf(task.projectId, task.taskId), (card) => card?.phase === 'ready' && card.held?.commits === 1)
        yield* ship(task.taskId)
        yield* until(taskRow(task.taskId), (row) => row.held === 0)
        assert.lengthOf(github.changes, 2)
      }).pipe(Effect.provide(oneAtOnce(github, file)))
    })
  })
})

describe('a Ship cut short between being admitted and its first step', () => {
  for (const state of ['open', 'done'] as const)
    it.live(`ends as Althar starts, its commits kept for the next Ship, on a task ${state}`, () => {
      const { working, bare, github } = onGitHub()
      const file = stored()
      return Effect.gen(function* () {
        const task = yield* Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const task = yield* followUp(working, bare, github)
          yield* holder(task.projectId)
          yield* ship(task.taskId)
          yield* waiting(task.taskId)
          if (state === 'done') yield* asLeftBefore(task.taskId, '2026-01-10T10:00:00.000Z', '2026-01-15T10:00:00.000Z')
          // As it stood once its run was written, nothing admitted on it yet.
          yield* sql`DELETE FROM node_attempts WHERE state = 'held'`
          yield* sql`DELETE FROM nodes WHERE NOT EXISTS (SELECT 1 FROM node_attempts a WHERE a.node_id = nodes.id)`
          return task
        }).pipe(Effect.provide(oneAtOnce(github, file)))
        yield* Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const runs = yield* sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${task.taskId} ORDER BY created_at, rowid`
          assert.deepStrictEqual(
            runs.map((run) => run.state),
            ['succeeded', 'cancelled'],
          )
          assert.deepInclude(yield* taskRow(task.taskId), { state, held: 1 })
          assert.lengthOf(github.changes, 1)
          yield* stopOthers(task)
          yield* ship(task.taskId)
          yield* until(taskRow(task.taskId), (row) => row.held === 0)
          assert.lengthOf(github.changes, 2)
        }).pipe(Effect.provide(oneAtOnce(github, file)))
      })
    })
})
