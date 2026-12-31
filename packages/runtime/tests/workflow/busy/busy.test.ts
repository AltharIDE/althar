import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ActorId, ProjectId } from '@althar/domain'
import { scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Busy, type Waiter } from '../../../src/workflow/busy/busy'
import type { BusyOptions } from '../../../src/store/instance/config'
import { touchTask } from '../../../src/store/threads/cards'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Permissions } from '../../../src/policy/permissions/permissions'
import { Plans } from '../../../src/workflow/plans/plans'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Questions } from '../../../src/policy/permissions/questions'
import { Runs } from '../../../src/workflow/runs/runs'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { Live } from '../../../src/store/instance/live'
import { callTool, late, repository, roundsOf, runtime, settle, until, withWork } from '../../support/support'

/*
 * How many tasks are at work at once on this machine (workflow/busy/busy.ts, ADR-032).
 * With every place taken, the next task's first step doesn't start: it
 * waits, held in the store, and its card says why; it starts on its own,
 * oldest first, when a place frees, after a restart too. The person can stop
 * it while it waits, and a number they set takes effect at once.
 */

const GB = 1024 ** 3

/** A machine whose cores and memory give `n` at once by default: 2.5 cores and 3 GB each, and 4 GB kept. */
const runsAtOnce = (n: number) => ({ busy: { machine: { cores: Math.ceil(n * 2.5), memory: (4 + 3 * n) * GB } } })

/** The runtime, on a machine that runs `n` at once, with the queries the screens read. */
const machine = (n: number, database = ':memory:', busy: BusyOptions = {}) =>
  Queries.layer.pipe(Layer.provideMerge(runtime(database, {}, { busy: { ...runsAtOnce(n).busy, ...busy } })))

/** What a card says it waits for, without who holds the places. */
const countsOf = (queued: { readonly busy: number; readonly atOnce: number } | null | undefined) =>
  queued == null ? queued : { busy: queued.busy, atOnce: queued.atOnce }

const store = () => join(mkdtempSync(join(tmpdir(), 'althar-busy-')), 'althar.sqlite')

const opened = Effect.gen(function* () {
  const projects = yield* Projects
  const coordinator = yield* Coordinator
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return { projectId: project.projectId as ProjectId, threadId: yield* coordinator.thread(project.projectId) }
})

/** The coordinator, using a tool as the window's buttons do. */
const coordinatorOf = ({ projectId, threadId }: { projectId: string; threadId: string }): ToolAccess => ({
  role: 'coordinator',
  projectId,
  threadId,
  sessionId: 'none',
  taskId: null,
})

const person = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const [row] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
  return (row?.id ?? '') as ActorId
})

/**
 * A task whose plan, its lead Codex unless said, with no review, the person starts now: whether its lead is on it, or it
 * waits. At a light effort, it is planned small, and has the quick lane (workflow/busy/quickLane.ts).
 */
const started = (projectId: ProjectId, title: string, description: string, agentId = 'codex', effort?: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description,
      draft: true,
    })
    const actor = yield* person
    const planId = yield* plans.propose({
      projectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId, model: null, ...(effort === undefined ? {} : { effort }), skipped: false }],
      reason: null,
      actorId: actor,
      end: null,
      held: true,
    })
    return { ...created, planId, outcome: yield* plans.start(planId, actor) }
  })

/** The task's step attempts, oldest first: which step, where each stands, and why one is held. */
const attempts = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ step: string; state: string; holdReason: string | null }>`
      SELECT n.node_key AS step, a.state, a.hold_reason FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
      WHERE r.task_id = ${taskId} ORDER BY a.admitted_at, a.rowid`
  })

/** What the record says of the task's step attempts, oldest first: one held for a place says so, though it ran later. */
const facts = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ type: string }>`
      SELECT f.type FROM record_events f JOIN node_attempts a ON a.id = f.aggregate_id JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
      WHERE f.aggregate_type = 'node_attempt' AND r.task_id = ${taskId} ORDER BY f.sequence`
    return rows.map((row) => row.type)
  })

/** The agents that ran on the task's thread, oldest first. */
const sessionsOn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ agentId: string; state: string }>`
      SELECT agent_id, state FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`
  })

/** The turns on a thread, oldest first, as they stand. */
const turnsOn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at, rowid`
  })

/** The task's card on its project's board. */
const cardOf = (projectId: string, taskId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const board = yield* Effect.orDie(queries.board(projectId))
    return board.tasks.find((task) => task.taskId === taskId)
  })

/** What the workspace says of the task. */
const onHome = (taskId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const home = yield* Effect.orDie(queries.home())
    return home.tasks.find((task) => task.taskId === taskId)
  })

const say = (threadId: string, body: string, disposition: 'after_current' | 'interrupt_and_continue' = 'interrupt_and_continue') =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body, disposition })
  })

/** Althar tells the thread's agent something, quietly, as it does a check that failed: a task's work under way, not the person's. */
const tell = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const envelope = yield* Runtime.envelope('thread.send', { threadId, body }, undefined, (yield* Instance).systemId)
    yield* sessions.send({ envelope, threadId, body, disposition: 'after_current', quiet: true })
  })

/** A task whose plan, its lead Claude Code and its reviewer Codex, the person starts now. */
const reviewed = (projectId: ProjectId, title: string, description: string) =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const plans = yield* Plans
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description: withWork(description, true),
      draft: true,
    })
    const actor = yield* person
    const planId = yield* plans.propose({
      projectId,
      taskId: created.taskId,
      steps: [
        { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
        { key: 'review', agentId: 'codex', model: null, skipped: false },
      ],
      reason: null,
      actorId: actor,
      end: null,
      held: true,
    })
    return { ...created, outcome: yield* plans.start(planId, actor) }
  })

/** What the agents on the thread said, in order. */
const replies = (threadId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.thread(threadId))
    return snapshot.items.flatMap((item) => (item.kind === 'agent_message' ? [String(item.content.text)] : []))
  })

/** The question the thread's agent asked, once it has. */
const askedOn = (threadId: string) =>
  Effect.map(
    until(
      Effect.flatMap(
        SqlClient.SqlClient,
        (sql) => sql<{ id: string; state: string; payload: string }>`
        SELECT id, state, payload FROM attention_requests WHERE kind = 'question' AND json_extract(payload, '$.threadId') = ${threadId}`,
      ),
      (rows) => rows.length === 1,
    ),
    (rows) => rows[0]?.id ?? '',
  )

/** Where the question stands, and whether its answer waits for a place. */
const questionOf = (attentionId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ state: string; waits: string | null }>`
      SELECT state, json_extract(payload, '$.waitsForPlace') AS waits FROM attention_requests WHERE id = ${attentionId}`
    return { state: row?.state, kept: row?.waits != null }
  })

/** The person answers the question, as the window does. */
const answerIt = (attentionId: string) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    yield* runs.answer({
      envelope: yield* Runtime.envelope('attention.answer_question', { attentionId }),
      attentionId,
      answers: { database: { values: ['sqlite'] } },
    })
  })

/** A lead asking a follow-up question. Its implementation is done, so it owes no later step reminder. */
const asking = (taskId: string, threadId: string) =>
  Effect.gen(function* () {
    yield* until(attempts(taskId), (rows) => rows.at(-1)?.state === 'succeeded')
    yield* idle(threadId)
    yield* say(threadId, scenarios.question, 'after_current')
    return yield* askedOn(threadId)
  })

/** Waits until the thread's agent is on, between turns. */
const idle = (threadId: string) =>
  Effect.flatMap(Sessions, (sessions) =>
    until(
      Effect.map(sessions.running(threadId), (live) => (Option.isSome(live) && !live.value.turnRunning ? [true] : [])),
      (rows) => rows.length === 1,
    ),
  )

/** Since when a turn on the thread waits for a place, as the thread keeps it; null where none waits. */
const waitsOn = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ since: string | null }>`SELECT waits_for_place AS since FROM threads WHERE id = ${threadId}`
    return row?.since ?? null
  })

/** Waits until the task's card says it waits for a free agent. */
const queuedOn = (projectId: string, taskId: string) =>
  until(
    Effect.map(cardOf(projectId, taskId), (card) => (card?.queued == null ? [] : [card.queued])),
    (rows) => rows.length === 1,
  )

/**
 * Waits until the task's latest step is running, and its agent has been given its turn: a step reads as running while the turn is
 * still being readied, and a task no agent was ever given a turn of waits as new work after a restart, behind work under way.
 */
const working = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* until(attempts(taskId), (rows) => rows.at(-1)?.state === 'running')
    yield* until(
      sql<{ state: string }>`
        SELECT d.state FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id WHERE h.task_id = ${taskId} ORDER BY d.requested_at, d.rowid`,
      (rows) => rows.length > 0 && rows.at(-1)?.state !== 'pending',
    )
  })

/** Waits until the task's latest step waits for a place. */
const waiting = (taskId: string) =>
  until(attempts(taskId), (rows) => rows.at(-1)?.state === 'held' && rows.at(-1)?.holdReason === 'machine_busy')

describe('Agents at once', () => {
  it.live('start what fits, and the next plan waits, saying why, until a place frees; then it starts on its own', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      assert.strictEqual(first.outcome, 'running')
      assert.strictEqual(second.outcome, 'running')
      yield* working(first.taskId)
      yield* working(second.taskId)

      const third = yield* started(projectId, 'Third', 'Do it. [lead:finish]')
      assert.strictEqual(third.outcome, 'waiting')
      assert.deepStrictEqual(yield* attempts(third.taskId), [{ step: 'implement', state: 'held', holdReason: 'machine_busy' }])
      // No agent starts on it, and its card says what it waits for: under way, not stopped, and not held for a usage limit.
      assert.deepStrictEqual(yield* sessionsOn(third.threadId), [])
      const card = yield* cardOf(projectId, third.taskId)
      assert.strictEqual(card?.phase, 'running')
      assert.strictEqual(card?.step, 'implement')
      assert.deepStrictEqual(countsOf(card?.queued), { busy: 2, atOnce: 2 })
      // It names the tasks that hold the places, none of them only by something it left running.
      assert.deepStrictEqual(
        card?.queued?.holders?.map((holder) => [holder.title, holder.kept]),
        [
          ['First', false],
          ['Second', false],
        ],
      )
      // The window hears the same: both places in use of two, nothing lowered, the third waiting for one, none on a worker.
      assert.deepStrictEqual(yield* (yield* Busy).places, { busy: 2, configured: 2, atOnce: 2, why: null, waiting: 1, onWorkers: 0 })
      // Placed on the home's workers by their plans, they take none of this computer's places: the number counts none of
      // them, and the window hears they run on the workers.
      const sql = yield* SqlClient.SqlClient
      for (const [taskId, worker] of [
        [first.taskId, 'wrk_' + '7'.repeat(32)],
        [second.taskId, 'wrk_' + '8'.repeat(32)],
      ] as const)
        yield* sql`UPDATE task_plans SET parameters = json_set(coalesce(parameters, '{}'), '$.workerId', ${worker})
          WHERE task_id = ${taskId} AND state = 'accepted'`
      assert.deepInclude(yield* (yield* Busy).places, { busy: 0, configured: 2, onWorkers: 2 })
      for (const taskId of [first.taskId, second.taskId])
        yield* sql`UPDATE task_plans SET parameters = json_remove(parameters, '$.workerId') WHERE task_id = ${taskId} AND state = 'accepted'`
      assert.isNull(card?.waits)
      assert.deepStrictEqual(countsOf((yield* onHome(third.taskId))?.queued), { busy: 2, atOnce: 2 })
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)

      // The first is told to finish: once it has, the third starts by itself, and finishes too.
      yield* say(first.threadId, '[lead:finish]')
      yield* until(attempts(third.taskId), (rows) => rows[0]?.state === 'succeeded')
      assert.deepStrictEqual(
        (yield* sessionsOn(third.threadId)).map((session) => session.agentId),
        ['codex'],
      )
      const done = yield* until(
        Effect.map(cardOf(projectId, third.taskId), (card) => (card === undefined ? [] : [card])),
        (cards) => cards[0]?.phase === 'ready',
      )
      assert.isNull(done[0]?.queued)
      // The second worked on all along.
      assert.strictEqual((yield* attempts(second.taskId))[0]?.state, 'running')
    }).pipe(Effect.provide(machine(2))),
  )

  it.live('start the oldest that waits first', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* working(first.taskId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      const third = yield* started(projectId, 'Third', 'Work on it. [lead:wait]')
      yield* waiting(second.taskId)
      yield* waiting(third.taskId)
      // Their cards say in what order they will start, the oldest first, for the board to list them so: in the line, up next.
      assert.isTrue((yield* cardOf(projectId, second.taskId))?.inLine)
      assert.isUndefined((yield* cardOf(projectId, second.taskId))?.reordered)
      assert.strictEqual((yield* cardOf(projectId, second.taskId))?.place, 1)
      assert.strictEqual((yield* cardOf(projectId, third.taskId))?.place, 2)
      assert.isUndefined((yield* cardOf(projectId, first.taskId))?.place)
      const tasks = yield* Tasks
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
      yield* working(second.taskId)
      // The second started, so the third is first in line, and no card of a task at work has a place.
      assert.isUndefined((yield* cardOf(projectId, second.taskId))?.place)
      assert.strictEqual((yield* cardOf(projectId, third.taskId))?.place, 1)
      // One place: the third waits on behind the second.
      assert.deepStrictEqual((yield* attempts(third.taskId)).at(-1), { step: 'implement', state: 'held', holdReason: 'machine_busy' })
      assert.deepStrictEqual(countsOf((yield* cardOf(projectId, third.taskId))?.queued), { busy: 1, atOnce: 1 })
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('start an aside the coordinator asks for while every task place is taken, without joining the line', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* opened
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* working(first.taskId)
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const said = yield* callTool(access, 'start_task', {
        title: 'Try the double jump',
        description: 'Jump twice and say whether it lands. [lead:finish]',
        lead: { agent: 'codex' },
      })
      assert.match(said, /^Started try-the-double-jump: its lead is on it now/)
      const sql = yield* SqlClient.SqlClient
      const [quick] = yield* sql<{ id: string }>`SELECT id FROM tasks WHERE slug = 'try-the-double-jump'`
      const taskId = quick?.id ?? ''
      yield* until(attempts(taskId), (rows) => rows[0]?.state === 'succeeded')
      assert.isNull((yield* cardOf(projectId, taskId))?.queued)
      assert.isUndefined((yield* cardOf(projectId, taskId))?.inLine)
      assert.isUndefined((yield* cardOf(projectId, taskId))?.place)
      assert.strictEqual((yield* (yield* Busy).now).busy, 1)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('can be stopped while it waits, and resumed by the person, when it starts at once though every place is taken', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const tasks = yield* Tasks
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* working(first.taskId)
      const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
      yield* waiting(second.taskId)
      assert.include(yield* tasksActions(second.threadId), 'stop')

      // Stopped, it no longer waits: it is the person's to resume, and no place starts it.
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
      assert.deepStrictEqual(
        (yield* attempts(second.taskId)).map((row) => row.state),
        ['cancelled'],
      )
      const stopped = yield* cardOf(projectId, second.taskId)
      assert.strictEqual(stopped?.phase, 'stopped')
      assert.isNull(stopped?.queued)

      // Resumed by the person while the first still works, it starts at once: what the person does never waits.
      yield* tasks.resume({ envelope: yield* Runtime.envelope('task.resume', {}), taskId: second.taskId })
      yield* until(attempts(second.taskId), (rows) => rows.at(-1)?.state === 'succeeded')
      assert.deepStrictEqual(
        (yield* sessionsOn(second.threadId)).map((session) => session.agentId),
        ['codex'],
      )
      assert.isNull((yield* cardOf(projectId, second.taskId))?.queued)
      // The first worked on all along.
      assert.strictEqual((yield* attempts(first.taskId))[0]?.state, 'running')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('take a number the person sets at once: more at once starts what waits, without a restart', () =>
    Effect.gen(function* () {
      const busy = yield* Busy
      const { projectId } = yield* opened
      assert.deepStrictEqual(yield* busy.atOnce, {
        count: 1,
        own: null,
        machine: { count: 1, cores: 3, memory: 7, byCores: 1, byMemory: 1 },
      })
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* working(first.taskId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* waiting(second.taskId)
      yield* busy.set(2)
      yield* working(second.taskId)
      assert.deepStrictEqual(countsOf(yield* busy.now), { busy: 2, atOnce: 2 })
      // Fewer again leaves what works at work: the next waits until it is below the number.
      yield* busy.set(1)
      const third = yield* started(projectId, 'Third', 'Work on it. [lead:wait]')
      yield* waiting(third.taskId)
      assert.deepStrictEqual(countsOf((yield* cardOf(projectId, third.taskId))?.queued), { busy: 2, atOnce: 1 })
      yield* busy.set(null)
      assert.strictEqual((yield* busy.atOnce).count, 1)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('wakes the next task after a turn ends while its step record is still running', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* working(first.taskId)
      const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
      yield* waiting(second.taskId)
      const sessions = yield* Sessions
      yield* until(sessions.busy(first.threadId), Boolean)
      yield* sessions.interrupt(first.threadId)
      yield* until(turnsOn(first.threadId), (rows) => rows.some((row) => row.state === 'interrupted'))
      assert.strictEqual((yield* attempts(first.taskId))[0]?.state, 'running')
      assert.notInclude(
        (yield* (yield* Busy).now).holders.map((holder) => holder.taskId),
        first.taskId,
      )
      yield* until(attempts(second.taskId), (rows) => rows[0]?.state === 'succeeded')
    }).pipe(Effect.provide(machine(1, ':memory:', { every: Duration.minutes(1) }))),
  )

  it.live('counts a working lead again when its open permission is set aside', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      yield* (yield* Policies).set(
        projectId,
        { permissions: 'ask', allowEverything: false, commands: [{ pattern: 'git status', decision: 'ask' }] },
        (yield* Instance).personId,
      )
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* until(turnsOn(first.threadId), (rows) => rows.some((row) => row.state === 'delivered'))
      const sessions = yield* Sessions
      const busy = yield* Busy
      assert.strictEqual((yield* busy.now).holders.find((holder) => holder.taskId === first.taskId)?.reason, 'turn')
      const asked = yield* Effect.forkChild(
        sessions.askPermission(first.threadId, {
          sessionId: 'fake',
          toolCallId: 'waiting-permission',
          title: 'Run git status',
          kind: 'execute',
          rawInput: { command: 'git status' },
          paths: [],
          options: [
            { optionId: 'allow_once', name: 'Yes', kind: 'allow_once' },
            { optionId: 'decline', name: 'No', kind: 'reject_once' },
          ],
        }),
      )
      const queries = yield* Queries
      const [call] = yield* Effect.raceFirst(
        until(
          Effect.map(queries.thread(first.threadId), (thread) => thread.attention),
          (calls) => calls.length === 1,
        ),
        Fiber.join(asked).pipe(Effect.flatMap((decision) => Effect.die(new Error(`Permission answered too soon: ${decision.reason}`)))),
      )
      if (call === undefined) return yield* Effect.die(new Error('The permission did not open'))
      assert.strictEqual((yield* busy.now).busy, 0)
      assert.isTrue(yield* (yield* Permissions).setAside(call.id))
      assert.strictEqual((yield* Fiber.join(asked)).decision, 'reject')
      assert.isTrue((yield* queries.thread(first.threadId)).attention.find((attention) => attention.id === call.id)?.setAside)
      assert.strictEqual((yield* busy.now).holders.find((holder) => holder.taskId === first.taskId)?.reason, 'turn')
      const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
      assert.strictEqual(second.outcome, 'waiting')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('tell the person’s answer to its lead at once, though every place is taken', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      const question = yield* asking(first.taskId, first.threadId)
      // An open question has already freed the place, before the person answers.
      assert.notInclude(
        (yield* (yield* Busy).now).holders.map((holder) => holder.taskId),
        first.taskId,
      )
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      // Answered now, the first's lead goes on at once, as a second agent at work: what the person does never waits.
      yield* answerIt(question)
      assert.include(
        yield* until(replies(first.threadId), (said) => said.some((text) => text.startsWith('answer='))),
        'answer={"database":"sqlite"}',
      )
      assert.deepStrictEqual(yield* questionOf(question), { state: 'answered', kept: false })
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
      // The second worked on all along.
      assert.strictEqual((yield* attempts(second.taskId))[0]?.state, 'running')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('tell an answer kept to wait for a place, as answers once were, at once', () =>
    Effect.gen(function* () {
      const busy = yield* Busy
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      const question = yield* asking(first.taskId, first.threadId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      // An answer kept for a place, as one was before the person's answers went on at once: it is theirs, and goes now.
      yield* (yield* Questions).answer({
        envelope: yield* Runtime.envelope('attention.answer_question', { attentionId: question }),
        attentionId: question,
        answers: { database: { values: ['sqlite'] } },
        keep: true,
      })
      yield* busy.wake
      assert.include(
        yield* until(replies(first.threadId), (said) => said.some((text) => text.startsWith('answer='))),
        'answer={"database":"sqlite"}',
      )
      assert.deepStrictEqual(yield* questionOf(question), { state: 'answered', kept: false })
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('deliver what the person says to an idle lead at once, though every place is taken', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      const turns = (yield* turnsOn(first.threadId)).length
      // Its lead is idle, and every place taken: a word from the person goes on all the same, and its task never waits.
      yield* say(first.threadId, 'Look again.', 'after_current')
      yield* until(turnsOn(first.threadId), (rows) => rows.length === turns + 1)
      assert.isNull(yield* waitsOn(first.threadId))
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
      // The second worked on all along.
      assert.strictEqual((yield* attempts(second.taskId))[0]?.state, 'running')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('hold what Althar tells an idle lead until it has a place, and deliver it then', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const tasks = yield* Tasks
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      const turns = (yield* turnsOn(first.threadId)).length
      // Althar's own word would make it a second agent at work: it waits, as a task's work under way, and its task says so.
      yield* tell(first.threadId, 'The checks failed.')
      yield* queuedOn(projectId, first.taskId)
      assert.deepStrictEqual(countsOf((yield* cardOf(projectId, first.taskId))?.queued), { busy: 1, atOnce: 1 })
      // Its lead has worked on it: it continues up next, first, ahead of any line (ADR-065), and the person can move it there.
      assert.isUndefined((yield* cardOf(projectId, first.taskId))?.inLine)
      assert.isTrue((yield* cardOf(projectId, first.taskId))?.continues)
      assert.strictEqual((yield* cardOf(projectId, first.taskId))?.place, 1)
      assert.isTrue(yield* (yield* Busy).move(first.taskId, 0))
      yield* Effect.sleep('300 millis')
      assert.lengthOf(yield* turnsOn(first.threadId), turns)
      // Once the second stops, it is delivered.
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
      yield* until(turnsOn(first.threadId), (rows) => rows.length === turns + 1)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('start a review at once in its task’s place, though what its lead left running still runs', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const sessions = yield* Sessions
      const task = yield* reviewed(projectId, 'Served', 'Serve it, then finish. [lead:serve] [lead:finish] [review:pass]')
      assert.strictEqual(task.outcome, 'running')
      // The lead's step is done, and the server it left running still runs: the review goes on in the task's place.
      yield* until(attempts(task.taskId), (rows) => rows.at(-1)?.step === 'review' && rows.at(-1)?.state === 'succeeded')
      assert.isFalse((yield* facts(task.taskId)).includes('node_attempt.held'), 'the review never waited for a place')
      const left = yield* sessions.running(task.threadId)
      assert.strictEqual(Option.isSome(left) ? left.value.background.filter((one) => one.ended === null).length : 0, 1)
      // The completed task holds no place, though its preview remains available.
      yield* idle(task.threadId)
      yield* busyAt(0)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('a preview gives no priority over work that waited longer', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const busy = yield* Busy
      const task = yield* started(projectId, 'Served', 'Serve it, then finish. [lead:serve] [lead:finish]', 'claude-code')
      yield* until(attempts(task.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(task.threadId)
      yield* busyAt(0)
      // Work of another task under way waited first; then the task's own, as a review that waited from before a restart.
      const begun: Array<string> = []
      const waiters = [
        { taskId: 'other', order: 'underway', since: '2026-01-01T00:00:00.000Z' },
        { taskId: task.taskId, review: true, order: 'underway', since: '2026-01-02T00:00:00.000Z' },
      ].map((waiter): Waiter => ({
        ...(waiter as Omit<Waiter, 'start'>),
        // Holds its place from here on, as work under way does.
        start: Effect.andThen(
          Effect.sync(() => begun.push(waiter.taskId)),
          Effect.never,
        ),
      }))
      yield* busy.queue(Effect.sync(() => waiters.filter((waiter) => !begun.includes(waiter.taskId))))
      yield* until(
        Effect.sync(() => begun),
        (rows) => rows.length === 1,
      )
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(begun, ['other'])
      assert.strictEqual((yield* busy.now).busy, 1)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('retries a queue source that could not be read, even without another wake', () =>
    Effect.gen(function* () {
      const busy = yield* Busy
      let reads = 0
      let available = false
      let started = false
      const waiter: Waiter = {
        taskId: 'waiting-after-read-error',
        order: 'underway',
        since: '2026-01-01T00:00:00.000Z',
        start: Effect.sync(() => {
          started = true
        }),
      }
      yield* busy.queue(
        Effect.suspend(() => {
          reads++
          return available ? Effect.succeed(started ? [] : [waiter]) : Effect.fail('temporarily unavailable')
        }),
      )
      yield* until(
        Effect.sync(() => reads),
        (count) => count > 0,
      )
      // Let any startup wakes drain, then check that the timer still retries the failed source.
      yield* Effect.sleep('200 millis')
      const before = reads
      yield* Effect.sleep('200 millis')
      assert.isAbove(reads, before)
      available = true
      yield* until(
        Effect.sync(() => started),
        (value) => value,
      )
    }).pipe(Effect.provide(machine(1, ':memory:', { every: Duration.millis(50) }))),
  )

  it.live('keep a task’s place between its own steps: its review goes on, ahead of a task that waited longer', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const task = yield* reviewed(projectId, 'Reviewed', 'Work on it. [lead:wait] [review:pass]')
      yield* working(task.taskId)
      const other = yield* started(projectId, 'Other', 'Work on it. [lead:wait]')
      yield* waiting(other.taskId)
      // The lead finishes: its review takes its place at once, though the other has waited all along.
      yield* say(task.threadId, '[lead:finish]')
      yield* until(attempts(task.taskId), (rows) => rows.at(-1)?.step === 'review' && rows.at(-1)?.state === 'succeeded')
      assert.isFalse((yield* facts(task.taskId)).includes('node_attempt.held'), 'the review never waited for a place')
      // Then the task is the person's, and the other has the place.
      yield* working(other.taskId)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('give a task’s work that waited its task’s place first once it frees, ahead of work under way that waited longer', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const busy = yield* Busy
      const task = yield* started(projectId, 'Task', 'Work on it. [lead:wait]')
      yield* working(task.taskId)
      // Another task's work under way waits, then the task's own, while its lead holds the place.
      const begun: Array<string> = []
      const waiters = [
        { taskId: 'other', order: 'underway', since: '2026-01-01T00:00:00.000Z' },
        { taskId: task.taskId, review: true, order: 'underway', since: '2026-01-02T00:00:00.000Z' },
      ].map((waiter): Waiter => ({
        ...(waiter as Omit<Waiter, 'start'>),
        // Holds its place from here on, as work under way does.
        start: Effect.andThen(
          Effect.sync(() => begun.push(waiter.taskId)),
          Effect.never,
        ),
      }))
      yield* busy.queue(Effect.sync(() => waiters.filter((waiter) => !begun.includes(waiter.taskId))))
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(begun, [])
      // The lead's step ends and its place frees: the task's work has it, and the other waits on.
      yield* say(task.threadId, '[lead:finish]')
      yield* until(
        Effect.sync(() => begun),
        (rows) => rows.length === 1,
      )
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(begun, [task.taskId])
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('give a task’s work that waited its task’s place once it frees, though the person’s work takes every other one', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const busy = yield* Busy
      const sessions = yield* Sessions
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const task = yield* started(projectId, 'Task', 'Work on it. [lead:wait]')
      yield* working(task.taskId)
      // The task's own work waits while its lead holds the place.
      const begun: Array<string> = []
      const waiter: Waiter = {
        taskId: task.taskId,
        review: true,
        order: 'underway',
        since: '2026-01-02T00:00:00.000Z',
        start: Effect.andThen(
          Effect.sync(() => begun.push(task.taskId)),
          Effect.never,
        ),
      }
      yield* busy.queue(Effect.sync(() => (begun.length === 0 ? [waiter] : [])))
      yield* Effect.sleep('300 millis')
      assert.deepStrictEqual(begun, [])
      // The person says something to the first's lead: it goes on, one over.
      yield* say(first.threadId, scenarios.slow, 'after_current')
      yield* until(
        Effect.map(sessions.running(first.threadId), (live) => (Option.isSome(live) && live.value.turnRunning ? [true] : [])),
        (rows) => rows.length === 1,
      )
      yield* busyAt(2)
      // The lead's step ends: its place is its task's work's, though the person's turn still takes the only other.
      yield* say(task.threadId, '[lead:finish]')
      yield* until(
        Effect.sync(() => begun),
        (rows) => rows.length === 1,
      )
      const live = yield* sessions.running(first.threadId)
      assert.isTrue(Option.isSome(live) && live.value.turnRunning, 'the person’s turn still ran')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('say no wait on a task with an agent of its own in a turn, whatever else of it waits', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const task = yield* reviewed(projectId, 'Reviewed', 'Work on it. [lead:finish] [review:wait]')
      yield* until(attempts(task.taskId), (rows) => rows.at(-1)?.step === 'review' && rows.at(-1)?.state === 'running')
      yield* idle(task.threadId)
      // Althar tells the lead something while the task's reviewer holds the place: the lead's turn waits.
      yield* tell(task.threadId, 'The checks failed.')
      yield* until(waitsOn(task.threadId), (since) => since !== null)
      const busy = yield* Busy
      const card = yield* cardOf(projectId, task.taskId)
      assert.deepStrictEqual([card?.queued, card?.phase, card?.continues], [null, 'running', undefined])
      assert.deepStrictEqual([(yield* busy.places).busy, (yield* busy.places).waiting], [1, 0])
      // Another task that waits says the same number as the load peek, which counts it alone as waiting.
      const other = yield* started(projectId, 'Other', 'Do it. [lead:finish]')
      yield* waiting(other.taskId)
      const [queued] = yield* queuedOn(projectId, other.taskId)
      assert.deepStrictEqual([queued?.busy, (yield* busy.places).busy, (yield* busy.places).waiting], [1, 1, 1])
      assert.deepStrictEqual(
        queued?.holders?.map((holder) => [holder.title, holder.role, holder.reason]),
        [['Reviewed', 'reviewer', 'turn']],
      )
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('start a task’s review in its own place though the person’s work has taken every place and one more', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const sessions = yield* Sessions
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const task = yield* reviewed(projectId, 'Served', 'Work on it. [lead:wait] [review:pass]')
      yield* working(task.taskId)
      // The person says something to the first's lead: it goes on, one over.
      yield* say(first.threadId, scenarios.slow, 'after_current')
      yield* until(
        Effect.map(sessions.running(first.threadId), (live) => (Option.isSome(live) && live.value.turnRunning ? [true] : [])),
        (rows) => rows.length === 1,
      )
      yield* busyAt(2)
      // The lead serves and finishes: its review goes on in the task's place, its server running on.
      yield* say(task.threadId, '[lead:serve] [lead:finish]')
      yield* until(attempts(task.taskId), (rows) => rows.at(-1)?.step === 'review' && rows.at(-1)?.state === 'succeeded')
      assert.isFalse((yield* facts(task.taskId)).includes('node_attempt.held'), 'the review never waited for a place')
      const left = yield* sessions.running(task.threadId)
      assert.strictEqual(Option.isSome(left) ? left.value.background.filter((one) => one.ended === null).length : 0, 1)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('ask for a place for each turn: one the person adds goes on ahead of a task that waited longer', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const sessions = yield* Sessions
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      // A long turn on the first's lead takes the place: the second waits for it.
      yield* say(first.threadId, scenarios.slow, 'after_current')
      yield* until(
        Effect.map(sessions.running(first.threadId), (live) => (Option.isSome(live) && live.value.turnRunning ? [true] : [])),
        (rows) => rows.length === 1,
      )
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      assert.strictEqual(second.outcome, 'waiting')
      // The person says more to the first while its turn runs, at length; then that turn ends.
      const turns = (yield* turnsOn(first.threadId)).length
      yield* say(first.threadId, scenarios.slow, 'after_current')
      yield* sessions.interrupt(first.threadId)
      // What the person said goes on first, though the second waited longer; the second waits on while it runs.
      yield* until(turnsOn(first.threadId), (rows) => rows.length === turns + 1 && rows.at(-1)?.state === 'delivered')
      assert.deepStrictEqual((yield* attempts(second.taskId)).at(-1), { step: 'implement', state: 'held', holdReason: 'machine_busy' })
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('let a turn that waits go once the person stops its agent: its task waits no more', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const sessions = yield* Sessions
      const tasks = yield* Tasks
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      const turns = (yield* turnsOn(first.threadId)).length
      yield* tell(first.threadId, 'The checks failed.')
      yield* queuedOn(projectId, first.taskId)
      // The person stops the first's lead: nothing of it waits, and its card no longer says so.
      yield* sessions.stop(first.threadId)
      yield* until(
        Effect.map(cardOf(projectId, first.taskId), (card) => (card?.queued == null ? [true] : [])),
        (rows) => rows.length === 1,
      )
      // A place frees: the stopped lead isn't started for it.
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
      yield* Effect.sleep('500 millis')
      assert.lengthOf(yield* turnsOn(first.threadId), turns)
      assert.isTrue(Option.isNone(yield* sessions.running(first.threadId)))
    }).pipe(Effect.provide(machine(1))),
  )
})

/** Waits for the slot count to catch up with a session event. */
const busyAt = (n: number) =>
  Effect.flatMap(Busy, (busy) =>
    until(
      Effect.map(busy.now, (now) => [now.busy]),
      (rows) => rows[0] === n,
    ),
  )

describe('Agents at once, settled for', () => {
  it.live('have looked at what waits again by the time the runtime settles after what may free a place, however late it looks', () =>
    Effect.gen(function* () {
      yield* opened
      yield* settle()
      const heard = yield* roundsOf('Busy.heard')
      const looked = yield* roundsOf('Busy.look')
      yield* late()
      // The computer came back online, as Live says: what waits for a place is looked at again.
      yield* (yield* Live).publish({ _tag: 'Connection', online: true })
      yield* settle()
      assert.strictEqual((yield* roundsOf('Busy.heard')) - heard, 1)
      assert.strictEqual((yield* roundsOf('Busy.look')) - looked, 1)
    }).pipe(Effect.scoped, Effect.provide(machine(1))),
  )
})

describe('Agent places belong to work, not previews', () => {
  it.live('a finished task leaves its preview up without holding a place', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const sessions = yield* Sessions
      const first = yield* started(projectId, 'Preview', 'Serve then finish. [lead:serve] [lead:finish]', 'claude-code')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const left = yield* sessions.running(first.threadId)
      assert.isTrue(Option.isSome(left) && left.value.background.some((command) => command.ended === null))
      assert.deepStrictEqual((yield* (yield* Busy).now).holders, [])
      const second = yield* started(projectId, 'Next', 'Work. [lead:wait]')
      assert.strictEqual(second.outcome, 'running')
      yield* working(second.taskId)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('completion wakes the queue with its preview still running', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'Preview', 'Serve and wait. [lead:serve] [lead:wait]', 'claude-code')
      yield* working(first.taskId)
      const second = yield* started(projectId, 'Second', 'Work. [lead:wait]')
      yield* waiting(second.taskId)
      yield* say(first.threadId, '[lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* working(second.taskId)
      const live = yield* (yield* Sessions).running(first.threadId)
      assert.isTrue(Option.isSome(live) && live.value.background.some((command) => command.ended === null))
    }).pipe(Effect.provide(machine(1))),
  )

  for (const state of ['stopped', 'abandoned'] as const) {
    it.live(`ignore stale work records after a task is ${state}`, () =>
      Effect.gen(function* () {
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'Stale', 'Work. [lead:wait]')
        yield* working(first.taskId)
        const second = yield* started(projectId, 'Next', 'Work. [lead:wait]')
        yield* waiting(second.taskId)
        // Its lead's turn under way, not only its step: a stop before the turn begins has nothing to stop, and the turn
        // that begins after it would hold the place, as any turn at work does.
        yield* until(turnsOn(first.threadId), (rows) => rows.at(-1)?.state === 'delivered')
        yield* (yield* Sessions).interrupt(first.threadId)
        yield* idle(first.threadId)
        const sql = yield* SqlClient.SqlClient
        if (state === 'stopped') yield* sql`UPDATE runs SET state = 'suspended' WHERE task_id = ${first.taskId}`
        else yield* sql`UPDATE tasks SET state = 'abandoned' WHERE id = ${first.taskId}`
        const busy = yield* Busy
        yield* busy.wake
        yield* working(second.taskId)
        assert.deepStrictEqual(
          (yield* busy.now).holders.map((holder) => holder.taskId),
          [second.taskId],
        )
      }).pipe(Effect.provide(machine(1))),
    )

    it.live(`a ${state} task frees its place and wakes the queue`, () =>
      Effect.gen(function* () {
        const { projectId } = yield* opened
        const tasks = yield* Tasks
        const first = yield* started(projectId, 'First', 'Work. [lead:wait]')
        yield* working(first.taskId)
        const second = yield* started(projectId, 'Second', 'Work. [lead:wait]')
        assert.strictEqual(second.outcome, 'waiting')
        yield* waiting(second.taskId)
        if (state === 'stopped') yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
        else yield* tasks.abandon({ envelope: yield* Runtime.envelope('task.abandon', {}), taskId: first.taskId })
        yield* working(second.taskId)
        assert.deepStrictEqual(
          (yield* (yield* Busy).now).holders.map((holder) => holder.taskId),
          [second.taskId],
        )
      }).pipe(Effect.provide(machine(1))),
    )
  }
})

/**
 * A stand-in for `ps`, for agents that are no process here: the tree of every agent is one process whose CPU time rises
 * by a second a reading while `burning`, else stands still; with `churning`, a short-lived worker besides, a new one each reading.
 */
const fakeCpu = () => {
  const cpu = { burning: false, churning: false, total: 0, unreadable: false, workers: 0, burstEvery: 0, reads: 0 }
  const of: NonNullable<BusyOptions['cpuOf']> = (agents) =>
    Effect.sync(() => {
      if (cpu.burning) cpu.total += 1_000
      if (cpu.churning) cpu.workers += 1
      cpu.reads += 1
      // A burst of work that a reading finds only now and then: a worker alive at every n-th reading, gone at the rest.
      const burst = cpu.burstEvery > 0 && cpu.reads % cpu.burstEvery === 0
      return new Map(
        agents.map((agent) => [
          agent.threadId,
          cpu.unreadable ? null : new Map([[1, cpu.total], ...(cpu.churning || burst ? [[1_000 + cpu.reads, 0] as [number, number]] : [])]),
        ]),
      )
    })
  return { cpu, of }
}

/** A machine that runs `n` at once, whose agents' CPU the test sets: read every 50 ms, and quiet for a second before it counts as idle. */
const withCpu = <A, E, R>(n: number, body: (cpu: ReturnType<typeof fakeCpu>['cpu']) => Effect.Effect<A, E, R>) => {
  const fake = fakeCpu()
  return body(fake.cpu).pipe(
    Effect.provide(machine(n, ':memory:', { cpuOf: fake.of, sample: Duration.millis(50), quiet: Duration.millis(1_000) })),
  )
}

/** Unfinished work with a background command, outside a plan: CPU activity keeps its place. */
const served = (projectId: ProjectId, title: string) =>
  Effect.gen(function* () {
    const task = yield* (yield* Projects).createTask({
      envelope: yield* Runtime.envelope('task.create', { title }),
      projectId,
      title,
      description: 'Background work.',
      draft: true,
    })
    const sessions = yield* Sessions
    yield* sessions.start({ threadId: task.threadId, agentId: 'claude-code' })
    yield* say(task.threadId, 'Serve it. [lead:serve]')
    // Its server started and the turn that started it over: the server is there before the turn ends, and between the
    // first turn and this one the lead is between turns too, so neither alone says the lead is done.
    const running = yield* until(
      Effect.map(sessions.running(task.threadId), (live) => (Option.isSome(live) && !live.value.turnRunning ? live.value.background : [])),
      (left) => left.length === 1,
    )
    return { ...task, serverId: running[0]?.id ?? '' }
  })

/**
 * A task whose lead is at work: what another left running counts beside it, as it doesn't while no agent is at work
 * here (DEV-323).
 */
const atWork = (projectId: ProjectId, title = 'Busy') =>
  Effect.gen(function* () {
    const task = yield* started(projectId, title, 'Work on it. [lead:wait]')
    yield* working(task.taskId)
    return task
  })

describe('Agents at once, and what they left running', () => {
  it.live('take no place for a server left running that sits idle', () =>
    withCpu(1, () =>
      Effect.gen(function* () {
        const { projectId } = yield* opened
        const sessions = yield* Sessions
        const first = yield* served(projectId, 'First')
        // Nothing uses CPU: the server is still there, and takes no place.
        yield* busyAt(0)
        const left = yield* sessions.running(first.threadId)
        assert.strictEqual(Option.isSome(left) ? left.value.background.length : 0, 1)
        // The next task starts at once, and finishes, though the cap is one.
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        assert.strictEqual(second.outcome, 'running')
        yield* until(attempts(second.taskId), (rows) => rows[0]?.state === 'succeeded')
      }),
    ),
  )

  it.live('take no place for what a chat on Scratch left running, however hard it works', () =>
    withCpu(1, (cpu) =>
      Effect.gen(function* () {
        cpu.burning = true
        const { projectId } = yield* opened
        const chat = yield* (yield* Projects).createTask({
          envelope: yield* Runtime.envelope('task.create', { title: 'Chat' }),
          projectId,
          title: 'Chat',
          description: 'Serve it. [lead:serve]',
          draft: true,
          plain: true,
          shelf: 'scratch',
          request: 'Serve it. [lead:serve]',
        })
        const actor = yield* person
        const plans = yield* Plans
        const planId = yield* plans.propose({
          projectId,
          taskId: chat.taskId,
          steps: [{ key: 'implement', agentId: 'claude-code', model: null, skipped: false }],
          reason: null,
          actorId: actor,
          end: null,
          here: true,
          aside: true,
          held: true,
        })
        yield* plans.start(planId, actor)
        const sessions = yield* Sessions
        yield* until(
          Effect.map(sessions.running(chat.threadId), (live) =>
            Option.isSome(live) && !live.value.turnRunning ? live.value.background : [],
          ),
          (left) => left.length === 1,
        )
        const busy = yield* Busy
        yield* until(busy.now, (now) => now.holders.length === 0)
        assert.strictEqual((yield* busy.places).busy, 0)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        assert.strictEqual(second.outcome, 'running')
      }),
    ),
  )

  it.live('count a test run left running, and say it keeps the place, with what to stop', () =>
    withCpu(2, (cpu) =>
      Effect.gen(function* () {
        cpu.burning = true
        const coordinator = yield* opened
        const { projectId } = coordinator
        const sessions = yield* Sessions
        const first = yield* served(projectId, 'First')
        const other = yield* atWork(projectId)
        // Well past the time an idle server stops counting, it still holds its place, beside the agent at work.
        yield* Effect.sleep('2200 millis')
        assert.strictEqual((yield* (yield* Busy).now).busy, 2)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        assert.strictEqual(second.outcome, 'waiting')
        yield* waiting(second.taskId)
        // The waiting task says who keeps the places: the first, by what it left running, and what to stop.
        const holders = (yield* cardOf(projectId, second.taskId))?.queued?.holders ?? []
        assert.sameDeepMembers(
          holders.map((holder) => [holder.taskId, holder.title, holder.threadId, holder.kept, holder.running.map((left) => left.id)]),
          [
            [first.taskId, 'First', first.threadId, true, [first.serverId]],
            [other.taskId, 'Busy', other.threadId, false, []],
          ],
        )
        // The coordinator reads the same of it: where it stands, and what holds each place.
        const read = yield* callTool(coordinatorOf(coordinator), 'read_task', { task: 'second' })
        assert.include(read, 'It is first in Up next, waiting for a free agent: this computer runs 2 at a time. ')
        assert.match(read, /busy's lead is (in a turn|starting) and first keeps a place only by what it left running \(.+\)\./)
        yield* sessions.stopBackground(first.threadId, first.serverId)
        yield* until(attempts(second.taskId), (rows) => rows[0]?.state === 'succeeded')
      }),
    ),
  )

  it.live('keep counting a test run that idles for a moment', () =>
    withCpu(1, (cpu) =>
      Effect.gen(function* () {
        cpu.burning = true
        const { projectId } = yield* opened
        yield* served(projectId, 'First')
        yield* Effect.sleep('300 millis')
        // A pause shorter than the quiet it takes to stop counting.
        cpu.burning = false
        yield* Effect.sleep('150 millis')
        assert.strictEqual((yield* (yield* Busy).now).busy, 1)
        cpu.burning = true
        yield* Effect.sleep('1500 millis')
        assert.strictEqual((yield* (yield* Busy).now).busy, 1)
        // Quiet for good, it stops counting.
        cpu.burning = false
        yield* busyAt(0)
      }),
    ),
  )

  it.live('keep counting a runner whose short-lived workers end between readings, though no CPU time is left in the tree', () =>
    withCpu(2, (cpu) =>
      Effect.gen(function* () {
        cpu.churning = true
        const { projectId } = yield* opened
        yield* served(projectId, 'First')
        yield* atWork(projectId)
        // Far past the quiet that frees an idle server's place: each reading finds other workers than the last.
        yield* Effect.sleep('2500 millis')
        assert.strictEqual((yield* (yield* Busy).now).busy, 2)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        assert.strictEqual(second.outcome, 'waiting')
        // The workers stop: the place frees, and what waited takes it.
        cpu.churning = false
        yield* until(attempts(second.taskId), (rows) => rows[0]?.state === 'succeeded')
      }),
    ),
  )

  it.live("tell the waiting task's thread, and the cards, who holds the places as they change, so an open view reads them again", () =>
    withCpu(2, (cpu) =>
      Effect.gen(function* () {
        cpu.burning = true
        const { projectId } = yield* opened
        const queries = yield* Queries
        yield* atWork(projectId)
        const first = yield* served(projectId, 'First')
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        const third = yield* started(projectId, 'Third', 'Do it. [lead:finish]')
        yield* waiting(second.taskId)
        yield* waiting(third.taskId)
        const holders = (taskId: string) =>
          Effect.map(cardOf(projectId, taskId), (card) => card?.queued?.holders?.map((holder) => [holder.title, holder.kept]) ?? [])
        assert.sameDeepMembers(yield* holders(third.taskId), [
          ['Busy', false],
          ['First', true],
        ])
        // The server goes quiet: the second takes the place, and the third, still waiting, is told, on its own thread too.
        const at = yield* queries.cursor
        cpu.burning = false
        yield* working(second.taskId)
        yield* until(holders(third.taskId), (rows) => rows.length === 2 && rows.some((row) => row[0] === 'Second'))
        assert.sameDeepMembers(yield* holders(third.taskId), [
          ['Busy', false],
          ['Second', false],
        ])
        const changes = yield* queries.changesSince(at, 100)
        assert.isTrue(changes.some((change) => change.aggregateType === 'task' && change.threadId === third.threadId))
        assert.isTrue(first.serverId !== '')
      }),
    ),
  )

  it.live(
    'keep counting a runner whose bursts are seen only now and then, while they come more often than the quiet, and free it once they stop',
    () =>
      withCpu(1, (cpu) =>
        Effect.gen(function* () {
          // A worker alive at every 5th reading (250 ms), gone between: the tree is the same idle parent at the rest, for far
          // longer than the second it takes an idle server to stop counting.
          cpu.burstEvery = 5
          const { projectId } = yield* opened
          yield* served(projectId, 'First')
          yield* Effect.sleep('2500 millis')
          assert.strictEqual((yield* (yield* Busy).now).busy, 1)
          // The bursts stop: nothing shows work for the quiet, and the place frees.
          cpu.burstEvery = 0
          yield* busyAt(0)
        }),
      ),
  )

  it.live('count a server again once it starts working', () =>
    withCpu(2, (cpu) =>
      Effect.gen(function* () {
        const { projectId } = yield* opened
        yield* served(projectId, 'First')
        yield* busyAt(0)
        yield* atWork(projectId)
        yield* busyAt(1)
        // A request makes it work: it holds its place again, beside the agent at work, and the next task waits.
        cpu.burning = true
        yield* busyAt(2)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        assert.strictEqual(second.outcome, 'waiting')
      }),
    ),
  )

  it.live('start a waiting task as soon as the server it waits for goes idle, with nothing else happening', () =>
    withCpu(2, (cpu) =>
      Effect.gen(function* () {
        cpu.burning = true
        const { projectId } = yield* opened
        yield* served(projectId, 'First')
        yield* atWork(projectId)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        yield* waiting(second.taskId)
        // The server goes quiet: no turn ends, no one answers, nothing is stopped.
        cpu.burning = false
        yield* until(attempts(second.taskId), (rows) => rows[0]?.state === 'succeeded')
        // Only the agent at work holds a place once it is done and the idle server counts no more.
        yield* busyAt(1)
      }),
    ),
  )

  it.live('read what the machine says of an agent that is no process, and count it, as it cannot say', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      yield* served(projectId, 'First')
      yield* Effect.sleep('600 millis')
      assert.strictEqual((yield* (yield* Busy).now).busy, 1)
      // Telling the clients about a task that isn't there changes nothing.
      yield* touchTask('missing')
    }).pipe(Effect.provide(machine(1, ':memory:', { sample: Duration.millis(50), quiet: Duration.millis(100) }))),
  )

  it.live('let a session that ended go from what is read, with what it left running', () =>
    withCpu(1, (cpu) =>
      Effect.gen(function* () {
        cpu.burning = true
        const { projectId } = yield* opened
        const sessions = yield* Sessions
        const first = yield* served(projectId, 'First')
        yield* Effect.sleep('300 millis')
        yield* sessions.stop(first.threadId)
        yield* busyAt(0)
        yield* Effect.sleep('300 millis')
        assert.strictEqual((yield* (yield* Busy).now).busy, 0)
      }),
    ),
  )

  it.live('count what it cannot read the CPU of', () =>
    withCpu(2, (cpu) =>
      Effect.gen(function* () {
        cpu.unreadable = true
        const { projectId } = yield* opened
        yield* served(projectId, 'First')
        yield* atWork(projectId)
        yield* Effect.sleep('2200 millis')
        assert.strictEqual((yield* (yield* Busy).now).busy, 2)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
        assert.strictEqual(second.outcome, 'waiting')
      }),
    ),
  )
})

describe('Finished previews cannot keep places through CPU samples', () => {
  for (const unreadable of [false, true]) {
    it.live(`a finished preview takes no place with ${unreadable ? 'unreadable' : 'busy'} CPU`, () =>
      withCpu(1, (cpu) =>
        Effect.gen(function* () {
          cpu.burning = true
          cpu.unreadable = unreadable
          const { projectId } = yield* opened
          const first = yield* started(projectId, 'Finished preview', 'Serve then finish. [lead:serve] [lead:finish]', 'claude-code')
          yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
          yield* idle(first.threadId)
          yield* Effect.sleep('1200 millis')
          assert.deepStrictEqual((yield* (yield* Busy).now).holders, [])
          const second = yield* started(projectId, 'Next', 'Work. [lead:wait]')
          assert.strictEqual(second.outcome, 'running')
        }),
      ),
    )
  }
})

describe('Live turns after the task stops or finishes', () => {
  for (const state of ['done', 'abandoned', 'suspended'] as const) {
    it.live(`a live turn still takes a place with ${state} records`, () =>
      Effect.gen(function* () {
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'Still working', 'Work. [lead:wait]')
        yield* working(first.taskId)
        const sessions = yield* Sessions
        yield* until(sessions.busy(first.threadId), (busy) => busy)
        const sql = yield* SqlClient.SqlClient
        if (state === 'suspended') yield* sql`UPDATE runs SET state = 'suspended' WHERE task_id = ${first.taskId}`
        else yield* sql`UPDATE tasks SET state = ${state} WHERE id = ${first.taskId}`
        const busy = yield* Busy
        assert.isTrue((yield* busy.now).holders.some((holder) => holder.taskId === first.taskId && !holder.kept))
        const second = yield* started(projectId, 'Next', 'Work. [lead:wait]')
        assert.strictEqual(second.outcome, 'waiting')
        yield* waiting(second.taskId)
        yield* sessions.stop(first.threadId)
        yield* working(second.taskId)
      }).pipe(Effect.provide(machine(1))),
    )
  }
})

describe('Agents at once, across a restart', () => {
  it.live('carry on a stuck step at once as the person answered, though every place is taken', () =>
    Effect.gen(function* () {
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* opened
      // Its lead can't start: the step needs the person, and takes no place meanwhile.
      const stuck = yield* started(projectId, 'Stuck', 'Do it. [lead:finish]', 'missing')
      const [call] = yield* until(
        sql<{ id: string }>`SELECT id FROM attention_requests WHERE task_id = ${stuck.taskId} AND kind = 'stuck' AND state = 'open'`,
        (rows) => rows.length === 1,
      )
      const other = yield* started(projectId, 'Other', 'Work on it. [lead:wait]')
      yield* working(other.taskId)
      // Handed to Codex while the other works: the person's answer goes on at once, and the step finishes on Codex.
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'retry', agentId: 'codex' },
      })
      yield* until(attempts(stuck.taskId), (rows) => rows.at(-1)?.state === 'succeeded')
      assert.deepStrictEqual(
        (yield* sessionsOn(stuck.threadId)).map((session) => session.agentId),
        ['missing', 'codex'],
      )
      assert.isNull((yield* cardOf(projectId, stuck.taskId))?.queued)
      // The other worked on all along.
      assert.strictEqual((yield* attempts(other.taskId))[0]?.state, 'running')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('start an idle lead again for what Althar told it, once there is a place, though Althar restarted meanwhile', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
        yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
        yield* idle(first.threadId)
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        yield* working(second.taskId)
        yield* tell(first.threadId, 'The checks failed.')
        yield* queuedOn(projectId, first.taskId)
        return { projectId, first, second, turns: (yield* turnsOn(first.threadId)).length }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const { projectId, first, second, turns } = before
        yield* until(sessionsOn(second.threadId), (rows) => rows.length === 2)
        // Still waiting, and saying so; once the second is stopped, the lead starts again and is told.
        assert.deepStrictEqual(countsOf((yield* cardOf(projectId, first.taskId))?.queued), { busy: 1, atOnce: 1 })
        const tasks = yield* Tasks
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
        yield* until(turnsOn(first.threadId), (rows) => rows.length === turns + 1)
        assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
      }).pipe(Effect.provide(machine(1, file)))
    }),
  )

  it.live('let what waited go once it is delivered: nothing of it starts again after a restart', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const tasks = yield* Tasks
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
        yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
        yield* idle(first.threadId)
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        yield* working(second.taskId)
        const turns = (yield* turnsOn(first.threadId)).length
        yield* tell(first.threadId, 'The checks failed.')
        yield* queuedOn(projectId, first.taskId)
        assert.isNotNull(yield* waitsOn(first.threadId))
        // The second stops: what waited is delivered, and nothing of it waits any more, on the card or the thread.
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
        yield* until(
          turnsOn(first.threadId),
          (rows) => rows.length === turns + 1 && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
        )
        assert.isNull(yield* waitsOn(first.threadId))
        assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
        return { projectId, first, turns: turns + 1, sessions: (yield* sessionsOn(first.threadId)).length }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const { projectId, first, turns, sessions } = before
        yield* Effect.sleep('1 second')
        assert.lengthOf(yield* turnsOn(first.threadId), turns)
        assert.lengthOf(yield* sessionsOn(first.threadId), sessions)
        assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
      }).pipe(Effect.provide(machine(1, file)))
    }),
  )

  it.live('let a wait for a place an earlier Althar left on an idle lead go after a restart, with places free', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
        yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
        yield* idle(first.threadId)
        // As an earlier Althar left it, holding a turn for a usage limit as a wait for a place, the words it held taken back since.
        yield* sql`UPDATE threads SET waits_for_place = ${new Date().toISOString()} WHERE id = ${first.threadId}`
        return { projectId, first }
      }).pipe(Effect.provide(machine(2, file)))

      yield* Effect.gen(function* () {
        const { projectId, first } = before
        // Places free: its lead starts again and takes one, and its card stops saying it waits for an agent.
        yield* until(waitsOn(first.threadId), (since) => since === null)
        yield* until(cardOf(projectId, first.taskId), (card) => card?.queued === null)
      }).pipe(Effect.provide(machine(2, file)))
    }),
  )

  it.live('let the person stop a task whose idle lead waits for a place after a restart: it never starts', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
        yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
        yield* idle(first.threadId)
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        yield* working(second.taskId)
        yield* tell(first.threadId, 'The checks failed.')
        yield* queuedOn(projectId, first.taskId)
        return { projectId, first, second }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const { projectId, first, second } = before
        const tasks = yield* Tasks
        yield* until(sessionsOn(second.threadId), (rows) => rows.length === 2)
        // Nothing is on the first, but it waits: the person can stop it, and then it waits no more.
        assert.include(yield* tasksActions(first.threadId), 'stop')
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
        assert.isNull(yield* waitsOn(first.threadId))
        assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
        const sessions = (yield* sessionsOn(first.threadId)).length
        const turns = (yield* turnsOn(first.threadId)).length
        // A place frees: the first isn't started for it.
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: second.taskId })
        yield* Effect.sleep('1 second')
        assert.lengthOf(yield* turnsOn(first.threadId), turns)
        assert.lengthOf(yield* sessionsOn(first.threadId), sessions)
      }).pipe(Effect.provide(machine(1, file)))
    }),
  )

  it.live('let a turn that waited go after a restart where Althar stopped as the person stopped its agent: it never starts', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const sessions = yield* Sessions
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
        yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
        yield* idle(first.threadId)
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        yield* working(second.taskId)
        yield* tell(first.threadId, 'The checks failed.')
        yield* queuedOn(projectId, first.taskId)
        const since = yield* waitsOn(first.threadId)
        // The person stops the first's lead, and Althar stops before what follows its end is done: as the store stood then, the
        // turn it waited to give is still on its thread, and its end still owed.
        yield* sessions.stop(first.threadId)
        yield* settle()
        const [session] = yield* sql<{ id: string }>`
          SELECT id FROM provider_sessions WHERE thread_id = ${first.threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
        const sessionId = session?.id ?? assert.fail('no session')
        yield* sql`UPDATE threads SET waits_for_place = ${since} WHERE id = ${first.threadId}`
        yield* sql`UPDATE work_items SET state = 'claimed', claimed_by_instance_id = ${(yield* Instance).id}, lease_expires_at = updated_at
          WHERE kind = 'session_ended' AND subject_id = ${sessionId}`
        return {
          first,
          sessionId,
          sessions: (yield* sessionsOn(first.threadId)).length,
          turns: (yield* turnsOn(first.threadId)).length,
        }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { first, sessionId, sessions, turns } = before
        // A place is free at once: what follows the end lets the turn go, and the stopped lead isn't started for it.
        yield* until(waitsOn(first.threadId), (since) => since === null)
        yield* settle()
        assert.lengthOf(yield* sessionsOn(first.threadId), sessions)
        assert.lengthOf(yield* turnsOn(first.threadId), turns)
        assert.deepStrictEqual(yield* sql`SELECT state, attempts FROM work_items WHERE subject_id = ${sessionId}`, [
          { state: 'done', attempts: 2 },
        ])
      }).pipe(Effect.provide(machine(2, file)))
    }),
  )

  it.live('start the agent the person switched an idle lead to at once, though every place is taken', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      // Switched to Claude Code, with a word for it: what the person does goes on, and Claude Code takes it.
      yield* sessions.switchAgent({
        threadId: first.threadId,
        agentId: 'claude-code',
        message: { envelope: yield* Runtime.envelope('thread.send', {}), body: 'Look again.' },
      })
      const sql = yield* SqlClient.SqlClient
      yield* until(
        sql<{ agentId: string }>`
          SELECT s.agent_id FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
          WHERE d.thread_id = ${first.threadId} AND d.state != 'requested' ORDER BY d.requested_at DESC LIMIT 1`,
        (rows) => rows[0]?.agentId === 'claude-code',
      )
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('start the agent the person switched an idle lead to at once with nothing said, though every place is taken', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
      yield* working(second.taskId)
      // Switched from the model picker, with no word for it: its brief is its first turn, and the person's, so it goes on.
      yield* sessions.switchAgent({ threadId: first.threadId, agentId: 'claude-code', byPerson: true })
      const sql = yield* SqlClient.SqlClient
      yield* until(
        sql<{ agentId: string }>`
          SELECT s.agent_id FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
          WHERE d.thread_id = ${first.threadId} AND d.state != 'requested' ORDER BY d.requested_at DESC LIMIT 1`,
        (rows) => rows[0]?.agentId === 'claude-code',
      )
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('let the person change a plan whose first step waits, after a restart too, and start it as changed', () =>
    Effect.gen(function* () {
      const file = store()
      /** The plan as its run keeps it: who leads, who reviews, and how it ends. */
      const planOf = (taskId: string) =>
        Effect.gen(function* () {
          const sql = yield* SqlClient.SqlClient
          const [run] = yield* sql<{ parameters: string }>`SELECT parameters FROM runs WHERE task_id = ${taskId}`
          const [plan] = yield* sql<{
            parameters: string
          }>`SELECT parameters FROM task_plans WHERE task_id = ${taskId} AND state = 'accepted'`
          return { run: JSON.parse(run?.parameters ?? '{}'), plan: JSON.parse(plan?.parameters ?? '{}') }
        })
      const before = yield* Effect.gen(function* () {
        const plans = yield* Plans
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
        yield* working(first.taskId)
        const second = yield* started(projectId, 'Second', 'Do it. [lead:finish] [review:pass]')
        yield* waiting(second.taskId)
        assert.isTrue((yield* cardOf(projectId, second.taskId))?.planWaits)
        // Its branch can still be picked from the remote's, but none made for it: a hold doesn't stop it starting while
        // the host makes one, toward the old branch (ADR-093).
        const choices = (yield* cardOf(projectId, second.taskId))?.plan
        assert.strictEqual(choices?.defaultBranch, 'main')
        assert.isUndefined(choices?.repositoryId)
        // Changed while it waits: Claude Code leads now, Codex reviews, and it ends on its branch.
        const steps = [
          { key: 'implement' as const, agentId: 'claude-code', model: null, skipped: false },
          { key: 'review' as const, agentId: 'codex', model: null, skipped: false },
        ]
        yield* plans.change(second.planId, steps, yield* person, 'none')
        const changed = yield* planOf(second.taskId)
        assert.deepStrictEqual(changed.run.steps, steps)
        assert.deepStrictEqual(changed.plan.steps, steps)
        assert.strictEqual(changed.run.end, 'none')
        // One at work already can't be changed so: its plan stays as it was.
        yield* plans.change(first.planId, steps, yield* person, 'none')
        assert.strictEqual((yield* planOf(first.taskId)).run.steps[0].agentId, 'codex')
        assert.isUndefined((yield* cardOf(projectId, first.taskId))?.planWaits)
        return { projectId, first, second }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const plans = yield* Plans
        const { projectId, first, second } = before
        yield* until(sessionsOn(first.threadId), (rows) => rows.length === 2)
        yield* waiting(second.taskId)
        assert.isTrue((yield* cardOf(projectId, second.taskId))?.planWaits)
        // Changed again after the restart: its reviewer skipped.
        yield* plans.change(
          second.planId,
          [
            { key: 'implement', agentId: 'claude-code', model: null, skipped: false },
            { key: 'review', agentId: 'codex', model: null, skipped: true },
          ],
          yield* person,
        )
        assert.isTrue((yield* planOf(second.taskId)).run.steps[1].skipped)
        // Once a place frees, it starts as changed: on Claude Code, with no review, and on to how it ends now.
        const tasks = yield* Tasks
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
        yield* until(attempts(second.taskId), (rows) => rows[0]?.state === 'succeeded' && rows.length === 2)
        assert.deepStrictEqual(
          (yield* sessionsOn(second.threadId)).map((session) => session.agentId),
          ['claude-code'],
        )
        assert.deepStrictEqual(
          (yield* attempts(second.taskId)).map((row) => row.step),
          ['implement', 'publish'],
        )
        assert.isUndefined((yield* cardOf(projectId, second.taskId))?.planWaits)
      }).pipe(Effect.provide(machine(1, file)))
    }),
  )

  it.live('hold a task that waits for a place: it leaves the line, waits until it is started, and takes a place again then', () =>
    Effect.gen(function* () {
      const plans = yield* Plans
      const sql = yield* SqlClient.SqlClient
      const { projectId } = yield* opened
      const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
      yield* working(first.taskId)
      const second = yield* started(projectId, 'Second', 'Do it. [lead:finish]')
      const third = yield* started(projectId, 'Third', 'Do it. [lead:finish]')
      yield* waiting(second.taskId)
      yield* waiting(third.taskId)
      const queries = yield* Queries
      const lineOf = () =>
        Effect.map(Effect.orDie(queries.board(projectId)), (board) =>
          board.tasks.filter((task) => task.inLine === true).map((task) => task.taskId),
        )
      assert.deepStrictEqual(yield* lineOf(), [second.taskId, third.taskId])

      // Held while it waits, it is out of the line: the one behind it moves up, and it waits for the person, not a place.
      assert.isTrue(yield* plans.hold(second.planId, yield* person))
      assert.deepStrictEqual(yield* lineOf(), [third.taskId])
      const held = yield* cardOf(projectId, second.taskId)
      assert.strictEqual(held?.phase, 'held')
      assert.isNull(held?.queued)
      assert.isUndefined(held?.planWaits)
      assert.deepStrictEqual(
        (yield* sql<{ state: string; startsAt: string | null }>`SELECT state, starts_at FROM task_plans WHERE id = ${second.planId}`)[0],
        { state: 'proposed', startsAt: null },
      )
      assert.deepStrictEqual(
        (yield* attempts(second.taskId)).map((row) => row.state),
        ['cancelled'],
      )
      // Held already, holding again changes nothing; and one at work isn't held.
      assert.isFalse(yield* plans.hold(second.planId, yield* person))
      assert.isFalse(yield* plans.hold(first.planId, yield* person))
      assert.strictEqual((yield* cardOf(projectId, first.taskId))?.phase, 'running')

      // A place frees: the one behind goes on, and the held one stays put.
      const tasks = yield* Tasks
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
      yield* until(attempts(third.taskId), (rows) => rows.some((row) => row.state === 'succeeded'))
      assert.deepStrictEqual(
        (yield* attempts(second.taskId)).map((row) => row.state),
        ['cancelled'],
      )

      // Started again, it takes a place as a new task does, in line behind none, and runs once it has one.
      assert.isNotNull(yield* plans.start(second.planId, yield* person))
      yield* until(attempts(second.taskId), (rows) => rows.some((row) => row.state === 'succeeded'))
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM runs WHERE task_id = ${second.taskId}`)[0]?.n, 2)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('keep what waits, and carry on what was working first, then what waited, oldest first', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
        yield* working(first.taskId)
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        yield* waiting(second.taskId)
        return { projectId, first, second }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const { projectId, first, second } = before
        // The first was working: it carries on, on its own place; the second still waits, saying why.
        yield* until(sessionsOn(first.threadId), (rows) => rows.length === 2)
        yield* working(first.taskId)
        yield* waiting(second.taskId)
        assert.deepStrictEqual(countsOf((yield* cardOf(projectId, second.taskId))?.queued), { busy: 1, atOnce: 1 })
        assert.deepStrictEqual(yield* sessionsOn(second.threadId), [])
        // Once the first is stopped, the second starts by itself.
        const tasks = yield* Tasks
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
        yield* working(second.taskId)
        assert.deepStrictEqual(
          (yield* sessionsOn(second.threadId)).map((session) => session.agentId),
          ['codex'],
        )
      }).pipe(Effect.provide(machine(1, file)))
    }),
  )

  it.live('hold every step a restart stopped until it has a place, the first admitted first', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const busy = yield* Busy
        yield* busy.set(2)
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        yield* working(first.taskId)
        yield* working(second.taskId)
        // Back to one at a time for the next launch.
        yield* busy.set(1)
        return { projectId, first, second }
      }).pipe(Effect.provide(machine(2, file)))

      yield* Effect.gen(function* () {
        const { projectId, first, second } = before
        // One place: the first admitted carries on, and the other waits for it, kept so a restart doesn't lose it.
        yield* working(first.taskId)
        yield* waiting(second.taskId)
        assert.deepStrictEqual(countsOf((yield* cardOf(projectId, second.taskId))?.queued), { busy: 1, atOnce: 1 })
      }).pipe(Effect.provide(machine(2, file)))
    }),
  )
})

/** The project's line as the cards say it, in order: each task's title, starred while the line is in the person's order. */
const lineOn = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const board = yield* Effect.orDie(queries.board(projectId))
    return board.tasks
      .filter((task) => task.inLine === true)
      .toSorted((a, b) => (a.place ?? 0) - (b.place ?? 0))
      .map((task) => `${task.title}${task.reordered === true ? '*' : ''}`)
  })

describe('The line', () => {
  it.live('start it in the order the person puts it, with a task that joins later at its end, after a restart too', () =>
    Effect.gen(function* () {
      const file = store()
      const before = yield* Effect.gen(function* () {
        const busy = yield* Busy
        const { projectId } = yield* opened
        const first = yield* started(projectId, 'First', 'Work on it. [lead:wait]')
        yield* working(first.taskId)
        const second = yield* started(projectId, 'Second', 'Work on it. [lead:wait]')
        const third = yield* started(projectId, 'Third', 'Work on it. [lead:wait]')
        const fourth = yield* started(projectId, 'Fourth', 'Work on it. [lead:wait]')
        for (const one of [second, third, fourth]) yield* waiting(one.taskId)
        assert.deepStrictEqual(yield* lineOn(projectId), ['Second', 'Third', 'Fourth'])
        // The person puts the fourth first: it says so, and the rest keep their order.
        assert.isTrue(yield* busy.move(fourth.taskId, 0))
        assert.deepStrictEqual(yield* lineOn(projectId), ['Fourth*', 'Second*', 'Third*'])
        // Moved back where it was, the line is the oldest first again.
        yield* busy.move(fourth.taskId, 9)
        assert.deepStrictEqual(yield* lineOn(projectId), ['Second', 'Third', 'Fourth'])
        yield* busy.move(third.taskId, 0)
        assert.deepStrictEqual(yield* lineOn(projectId), ['Third*', 'Second*', 'Fourth*'])
        // One that joins later goes to the end.
        const fifth = yield* started(projectId, 'Fifth', 'Work on it. [lead:wait]')
        yield* waiting(fifth.taskId)
        assert.deepStrictEqual(yield* lineOn(projectId), ['Third*', 'Second*', 'Fourth*', 'Fifth*'])
        return { projectId, first, second, third }
      }).pipe(Effect.provide(machine(1, file)))

      yield* Effect.gen(function* () {
        const { projectId, first, second, third } = before
        yield* until(sessionsOn(first.threadId), (rows) => rows.length === 2)
        yield* working(first.taskId)
        // The order is kept across the restart.
        assert.deepStrictEqual(yield* lineOn(projectId), ['Third*', 'Second*', 'Fourth*', 'Fifth*'])
        // A place frees: the one the person put first starts, not the one that waited longest; the rest are oldest first again.
        const tasks = yield* Tasks
        yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: first.taskId })
        yield* working(third.taskId)
        assert.strictEqual((yield* attempts(second.taskId)).at(-1)?.state, 'held')
        assert.deepStrictEqual(yield* lineOn(projectId), ['Second', 'Fourth', 'Fifth'])
        const busy = yield* Busy
        yield* busy.move(second.taskId, 2)
        assert.deepStrictEqual(yield* lineOn(projectId), ['Fourth*', 'Fifth*', 'Second*'])
        // Put back oldest first, the line is no longer the person's.
        yield* busy.oldestFirst(projectId)
        assert.deepStrictEqual(yield* lineOn(projectId), ['Second', 'Fourth', 'Fifth'])
      }).pipe(Effect.provide(machine(1, file)))
    }),
  )
})

/** The project's Up next as its cards say it, in the order places are given: each task's title, marked when it continues. */
const upNextOn = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const board = yield* Effect.orDie(queries.board(projectId))
    return board.tasks
      .filter((task) => task.queued != null && (task.inLine === true || task.continues === true))
      .toSorted((a, b) => (a.place ?? 0) - (b.place ?? 0))
      .map((task) => `${task.title}${task.continues === true ? ' (continues)' : ''}`)
  })

describe('Up next, one order', () => {
  it.live('puts what continues anywhere in the line, and gives places in that order', () =>
    Effect.gen(function* () {
      const coordinator = yield* opened
      const { projectId } = coordinator
      const tasks = yield* Tasks
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const holder = yield* started(projectId, 'Holder', 'Work on it. [lead:wait]')
      yield* working(holder.taskId)
      // Althar tells the first's idle lead something it must act on: its turn waits, and continues ahead of the line.
      yield* tell(first.threadId, 'The checks failed.')
      yield* queuedOn(projectId, first.taskId)
      const later = yield* started(projectId, 'Later', 'Work on it. [lead:wait]')
      yield* waiting(later.taskId)
      assert.deepStrictEqual(yield* upNextOn(projectId), ['First (continues)', 'Later'])
      const turns = (yield* turnsOn(first.threadId)).length
      // The person puts the line's task first, ahead of what continues: a move the coordinator makes as the board does.
      const said = yield* callTool(coordinatorOf(coordinator), 'move_to_front', { task: 'later' })
      assert.include(said, 'is first in line now')
      assert.deepStrictEqual(yield* upNextOn(projectId), ['Later', 'First (continues)'])
      assert.isTrue((yield* cardOf(projectId, later.taskId))?.reordered)
      // A place frees: the one put first has it, and what continues still waits.
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: holder.taskId })
      yield* working(later.taskId)
      assert.lengthOf(yield* turnsOn(first.threadId), turns)
      assert.deepStrictEqual(yield* upNextOn(projectId), ['First (continues)'])
      // And back the other way: what continues can go behind the line, and ahead of it again.
      const last = yield* started(projectId, 'Last', 'Work on it. [lead:wait]')
      yield* waiting(last.taskId)
      assert.isTrue(yield* (yield* Busy).move(first.taskId, 1))
      assert.deepStrictEqual(yield* upNextOn(projectId), ['Last', 'First (continues)'])
      yield* (yield* Busy).oldestFirst(projectId)
      assert.deepStrictEqual(yield* upNextOn(projectId), ['First (continues)', 'Last'])
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('starts a plan moved to the front of Up next, first in line, held or come due', () =>
    Effect.gen(function* () {
      const coordinator = yield* opened
      const { projectId } = coordinator
      const plans = yield* Plans
      const projects = yield* Projects
      const tasks = yield* Tasks
      const holder = yield* started(projectId, 'Holder', 'Work on it. [lead:wait]')
      yield* working(holder.taskId)
      const waits = yield* started(projectId, 'Waits', 'Work on it. [lead:wait]')
      yield* waiting(waits.taskId)
      // A plan held for the person, which no agent's place is ordered for yet.
      const created = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Planned' }),
        projectId,
        title: 'Planned',
        description: 'Work on it. [lead:wait]',
        draft: true,
      })
      yield* plans.propose({
        projectId,
        taskId: created.taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: yield* person,
        end: null,
        held: true,
      })
      assert.strictEqual((yield* cardOf(projectId, created.taskId))?.phase, 'held')
      const said = yield* callTool(coordinatorOf(coordinator), 'move_to_front', { task: 'planned' })
      assert.include(said, 'plan started, first in line')
      yield* waiting(created.taskId)
      assert.deepStrictEqual(yield* upNextOn(projectId), ['Planned', 'Waits'])
      // The place that frees is its.
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: holder.taskId })
      yield* working(created.taskId)
      assert.deepStrictEqual(yield* upNextOn(projectId), ['Waits'])
      // Once at work, it no longer stands where it was put.
      const sql = yield* SqlClient.SqlClient
      assert.isNull((yield* sql<{ lineAt: string | null }>`SELECT line_at FROM tasks WHERE id = ${created.taskId}`)[0]?.lineAt)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('cancels a turn Althar asked of an idle lead that waits for a place; its lead reads it with its next turn', () =>
    Effect.gen(function* () {
      const coordinator = yield* opened
      const { projectId } = coordinator
      const tasks = yield* Tasks
      const sql = yield* SqlClient.SqlClient
      const first = yield* started(projectId, 'First', 'Do it. [lead:finish]')
      yield* until(attempts(first.taskId), (rows) => rows[0]?.state === 'succeeded')
      yield* idle(first.threadId)
      const holder = yield* started(projectId, 'Holder', 'Work on it. [lead:wait]')
      yield* working(holder.taskId)
      yield* tell(first.threadId, 'The checks failed.')
      yield* queuedOn(projectId, first.taskId)
      assert.isTrue((yield* cardOf(projectId, first.taskId))?.turnWaits)
      const turns = (yield* turnsOn(first.threadId)).length
      // Its lead isn't in a turn: stopping its turn lets go of the one that waits.
      const said = yield* callTool(coordinatorOf(coordinator), 'stop_task', { task: 'first', turn: true })
      assert.include(said, 'Cancelled the turn')
      assert.isNull(yield* waitsOn(first.threadId))
      assert.isNull((yield* cardOf(projectId, first.taskId))?.queued ?? null)
      assert.deepStrictEqual(yield* upNextOn(projectId), [])
      const inputs = sql<{
        state: string
      }>`SELECT state FROM user_inputs WHERE thread_id = ${first.threadId} AND body = 'The checks failed.'`
      assert.deepStrictEqual(yield* inputs, [{ state: 'noted' }])
      // A place frees: nothing starts for it.
      yield* tasks.stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: holder.taskId })
      yield* Effect.sleep('300 millis')
      assert.lengthOf(yield* turnsOn(first.threadId), turns)
      // The person's next word is its next turn, and it reads what it was told with it.
      yield* say(first.threadId, 'Go on.', 'after_current')
      yield* until(inputs, (rows) => rows[0]?.state === 'delivered')
      assert.lengthOf(yield* turnsOn(first.threadId), turns + 1)
    }).pipe(Effect.provide(machine(1))),
  )
})

describe('The quick lane', () => {
  it.live('start a task planned small at once though every place is taken, ahead of a long one that waits; one at a time', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const long = yield* started(projectId, 'Long', 'Work on it. [lead:wait]')
      yield* working(long.taskId)
      const waits = yield* started(projectId, 'Waits', 'Work on it. [lead:wait]')
      assert.strictEqual(waits.outcome, 'waiting')

      // A one-line fix, its lead at a light effort with no review, takes the place beyond the number, though Waits waited longer.
      const small = yield* started(projectId, 'Small', 'Fix it. [lead:wait]', 'codex', 'low')
      assert.strictEqual(small.outcome, 'running')
      yield* working(small.taskId)
      // The lane holds one: a second small task waits, and so does Waits, whose card counts the lane as one beyond the number.
      const smallToo = yield* started(projectId, 'Small too', 'Fix it. [lead:finish]', 'codex', 'low')
      assert.strictEqual(smallToo.outcome, 'waiting')
      yield* until(
        Effect.map(cardOf(projectId, waits.taskId), (card) => (card?.queued?.busy === 2 ? [card.queued] : [])),
        (rows) => rows.length === 1,
      )
      assert.deepStrictEqual(countsOf((yield* cardOf(projectId, waits.taskId))?.queued), { busy: 2, atOnce: 1 })
      assert.deepStrictEqual(
        (yield* cardOf(projectId, waits.taskId))?.queued?.holders?.map((holder) => holder.title),
        ['Long', 'Small'],
      )

      // The first small one done, the lane frees for the next small one; the long one that waits still does.
      yield* say(small.threadId, '[lead:finish]')
      yield* until(attempts(smallToo.taskId), (rows) => rows[0]?.state === 'succeeded')
      assert.deepStrictEqual((yield* attempts(waits.taskId)).at(-1), { step: 'implement', state: 'held', holdReason: 'machine_busy' })
      assert.strictEqual((yield* attempts(long.taskId))[0]?.state, 'running')
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('leave a task at its agent’s own effort, or a harder one, to wait as any does', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const long = yield* started(projectId, 'Long', 'Work on it. [lead:wait]')
      yield* working(long.taskId)
      const unsaid = yield* started(projectId, 'Unsaid', 'Fix it. [lead:wait]')
      assert.strictEqual(unsaid.outcome, 'waiting')
      yield* waiting(unsaid.taskId)
      const harder = yield* started(projectId, 'Harder', 'Fix it. [lead:wait]', 'codex', 'high')
      assert.strictEqual(harder.outcome, 'waiting')
      yield* waiting(harder.taskId)
    }).pipe(Effect.provide(machine(1))),
  )

  it.live('give no place beyond the number with the lane turned off', () =>
    Effect.gen(function* () {
      const { projectId } = yield* opened
      const long = yield* started(projectId, 'Long', 'Work on it. [lead:wait]')
      yield* working(long.taskId)
      const small = yield* started(projectId, 'Small', 'Fix it. [lead:wait]', 'codex', 'low')
      assert.strictEqual(small.outcome, 'waiting')
      yield* waiting(small.taskId)
    }).pipe(Effect.provide(machine(1, ':memory:', { quick: 0 }))),
  )
})

/** What the person can do to the task now, from its thread. */
const tasksActions = (threadId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    return (yield* Effect.orDie(queries.thread(threadId))).task.actions
  })
