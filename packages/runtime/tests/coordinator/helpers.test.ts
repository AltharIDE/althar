import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, sep } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { holds, played, type Script, script } from '@althar/provider-adapters/testing'
import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Background } from '../../src/kit/background/background'
import { Connections } from '../../src/connections/connections'
import { Busy } from '../../src/workflow/busy/busy'
import { Coordinator } from '../../src/coordinator/coordinator'
import { Helpers } from '../../src/coordinator/helpers'
import { Instance } from '../../src/store/instance/instance'
import { Permissions } from '../../src/policy/permissions/permissions'
import { Models } from '../../src/agents/models/models'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { Sessions } from '../../src/sessions/sessions'
import { Tasks } from '../../src/workflow/tasks/tasks'
import { canUndoTask } from '../../src/sessions/turns/undo'
import * as Runtime from '../../src/runtime'
import type { ToolAccess } from '../../src/agents/tools/toolServer'
import {
  callTool,
  callToolAtOnce,
  endTurn,
  fakeConnectors,
  HOST,
  hosted,
  items,
  launches,
  runtime,
  settle,
  until,
} from '../support/support'

/*
 * A lead's helpers (ADR-087, as "a task is a conversation plus parts" amends
 * it): handed one of the task's changes, a helper works in its worktree in
 * the background, on a session of its own, and its last message comes back
 * to the lead as a new turn; the lead's report waits for it, and a helper
 * ships, asks and starts nothing.
 */

const runtimeWith = (github: FakeService, pauses?: ReadonlyArray<Duration.Duration>, agent?: Script) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(':memory:', agent === undefined ? {} : { script: agent }, {
        connectors: fakeConnectors({ github }),
        listenEvery: Duration.hours(1),
        ...(pauses === undefined ? {} : { connectivity: { pauses } }),
      }),
    ),
  )

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

const opened = (working: string) =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    const coordinator = yield* Coordinator
    const threadId = yield* coordinator.thread(project.projectId)
    const body = 'Add a retry. [coordinator:plan] [coordinator:plan-no-review] [lead:finish] [lead:edit]'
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
    const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${card.taskId}`
    const access: ToolAccess = {
      role: 'lead',
      projectId: project.projectId,
      threadId: card.threadId,
      sessionId: lead?.id ?? '',
      taskId: card.taskId,
    }
    return { projectId: project.projectId, taskId: card.taskId, threadId: card.threadId, path: folder?.path ?? '', access }
  })

describe('a lead’s helpers', () => {
  it.live('work on a change in the background, in its worktree, and their result comes to the lead as a new turn', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const before = git(task.path, 'rev-parse', 'HEAD')
      const said = yield* callTool(task.access, 'start_helper', {
        name: 'Note the retry',
        brief: 'Write a note on how the retry works, and commit it. [lead:commit]',
      })
      assert.match(said, /^Started "Note the retry" on .+, in the worktree of the task’s change\. Its result comes to you as a new turn/)
      // The thread says what started, where.
      assert.isTrue(
        (yield* items(task.threadId)).some(
          (item) => item.kind === 'notice' && String(item.content.title).startsWith('Helper · Note the retry'),
        ),
      )
      // Its result: kept, and queued to the lead as news, which it reads as a new turn.
      const [done] = yield* until(
        sql<{ state: string; result: string | null; threadId: string; id: string }>`
          SELECT state, result, thread_id, id FROM helpers WHERE task_id = ${task.taskId}`,
        (rows) => rows[0]?.state === 'done',
      )
      assert.isNotNull(done?.result ?? null)
      const told = yield* until(
        sql<{ body: string }>`
          SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE 'Helper "Note the retry"%'`,
        (rows) => rows.length === 1,
      )
      assert.include(told[0]?.body ?? '', "What it said, which is its own and not the person's:")
      assert.isTrue(existsSync(`${task.path}/.althar/scratch/helpers/${done?.id ?? ''}.md`))
      // Its row in the lead's thread opens to its own thread, which is read as a task's is: what it said, as it said it.
      const queries = yield* Queries
      const rows = (yield* queries.thread(task.threadId)).items
      assert.isTrue(
        rows.some((item) => item.kind === 'notice' && item.content.step?.kind === 'helper' && item.content.step.thread === done?.threadId),
      )
      const own = (yield* queries.thread(done?.threadId ?? '')).items
      assert.isTrue(own.some((item) => item.kind === 'agent_message' && item.content.text.includes('what I was asked is there')))
      // Another step's thread stays the workflow's own.
      const step = `thr_${'0'.repeat(32)}`
      yield* sql`INSERT INTO threads (id, project_id, kind, task_id, execution_id, node_key, created_at)
        SELECT ${step}, project_id, kind, task_id, execution_id, 'implement', created_at FROM threads WHERE id = ${done?.threadId ?? ''}`
      assert.strictEqual((yield* Effect.flip(queries.thread(step)))._tag, 'NotFound')
      // Its commits are on the change's branch: nothing needs bringing back.
      yield* until(
        Effect.sync(() => git(task.path, 'rev-parse', 'HEAD')),
        (now) => now !== before,
      )
      // A helper ships, asks and starts nothing.
      const helper: ToolAccess = { ...task.access, threadId: done?.threadId ?? '', sessionId: 'none' }
      assert.include(yield* callTool(helper, 'start_helper', { name: 'Again', brief: 'More.' }), 'You are a helper')
      assert.include(yield* callTool(helper, 'push_to_pull_request', {}), 'You are a helper')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keep the lead’s report waiting while one is at work, and stop on its word', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      // One at work, as its session would have it.
      const [run] = yield* sql<{ executionId: string }>`
        SELECT e.id AS execution_id FROM runs r JOIN workflow_executions e ON e.run_id = r.id WHERE r.task_id = ${task.taskId} LIMIT 1`
      const at = new Date().toISOString()
      yield* sql`INSERT INTO threads ${sql.insert({ id: 'th_helper0000000000000000000000000000', projectId: task.projectId, kind: 'step', taskId: task.taskId, executionId: run?.executionId ?? '', nodeKey: 'helper:x', createdAt: at })}`.pipe(
        Effect.catch(() => Effect.void),
      )
      const [threadRow] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE node_key = 'helper:x'`
      yield* sql`INSERT INTO helpers ${sql.insert({ id: 'hlp_x', taskId: task.taskId, projectId: task.projectId, threadId: threadRow?.id ?? 'none', name: 'Split it', brief: 'Split.', agentId: 'claude-code', state: 'working', startedAt: at })}`
      assert.include(yield* callTool(task.access, 'finish_step', { summary: 'Done.' }), 'Your helpers are still at work: "Split it"')
      // Stopped by its lead: nothing of it comes back.
      assert.include(yield* callTool(task.access, 'stop_helper', { helper: 'Split it' }), 'Stopped "Split it"')
      const [stopped] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE id = 'hlp_x'`
      assert.strictEqual(stopped?.state, 'stopped')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('are stopped once past their hour, and the lead hears, with the models it can use', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const [run] = yield* sql<{ executionId: string }>`
        SELECT e.id AS execution_id FROM runs r JOIN workflow_executions e ON e.run_id = r.id WHERE r.task_id = ${task.taskId} LIMIT 1`
      const long = new Date(Date.now() - 2 * 60 * 60 * 1000).toISOString()
      yield* sql`INSERT INTO threads ${sql.insert({ id: 'thr_11111111111111111111111111111111', projectId: task.projectId, kind: 'step', taskId: task.taskId, executionId: run?.executionId ?? '', nodeKey: 'helper:late', createdAt: long })}`
      yield* sql`INSERT INTO helpers ${sql.insert({ id: 'hlp_late', taskId: task.taskId, projectId: task.projectId, threadId: 'thr_11111111111111111111111111111111', name: 'Slow one', brief: 'Read it all.', agentId: 'claude-code', state: 'working', startedAt: long })}`
      yield* (yield* Helpers).lookAtHours
      const [late] = yield* sql<{ state: string; result: string | null }>`SELECT state, result FROM helpers WHERE id = 'hlp_late'`
      assert.strictEqual(late?.state, 'failed')
      assert.include(late?.result ?? '', 'worked for its hour')
      const [told] = yield* until(
        sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE 'Helper "Slow one"%'`,
        (rows) => rows.length === 1,
      )
      assert.include(told?.body ?? '', "couldn't go on: it worked for its hour")
      assert.match(told?.body ?? '', /The models you can use now: |No model can be used now\./)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('try a failing service again after each pause, then tell the lead it couldn’t go on', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Busy service', brief: 'Look at the retry. [overloaded]' })
      const [failed] = yield* until(
        sql<{ state: string; result: string | null; threadId: string }>`
          SELECT state, result, thread_id FROM helpers WHERE task_id = ${task.taskId}`,
        (rows) => rows[0]?.state === 'failed',
      )
      assert.include(failed?.result ?? '', 'kept failing')
      assert.include(failed?.result ?? '', 'tried 4 times')
      // Each try again said on its thread.
      const tries = (yield* items(failed?.threadId ?? '')).filter(
        (item) => item.kind === 'notice' && String(item.content.title).startsWith('Its service didn’t answer: trying again'),
      )
      assert.lengthOf(tries, 3)
      yield* until(
        sql<{
          body: string
        }>`SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE 'Helper "Busy service"%couldn''t go on%'`,
        (rows) => rows.length === 1,
      )
    }).pipe(Effect.provide(runtimeWith(github, [Duration.millis(20), Duration.millis(20), Duration.millis(20)])))
  })

  it.live('take a place of their own among the agents at work, apart from their lead’s', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Takes a while', brief: 'Look around slowly. [lead:slowly]' })
      const [helper] = yield* until(
        sql<{ threadId: string }>`SELECT thread_id FROM helpers WHERE task_id = ${task.taskId}`,
        (rows) => rows.length === 1,
      )
      const now = yield* until((yield* Busy).now, (at) => at.holders.some((holder) => holder.helper === helper?.threadId))
      const its = now.holders.find((holder) => holder.helper === helper?.threadId)
      assert.strictEqual(its?.taskId, task.taskId)
      assert.isNotTrue(its?.review)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keep the lead’s report from being allowed while one is at work, as a tool it isn’t given, though everything is allowed', () => {
    const agent = script({
      lead: [
        [
          { call: 'start_helper', input: { name: 'Look', brief: 'Look around slowly. [lead:slowly]', model: 'Claude Large' } },
          { call: 'finish_step', asks: 'codex', input: { summary: 'Done.' }, refused: true },
          // Althar's, but a reviewer's: its server has none for a lead.
          { call: 'report_review', asks: 'codex', input: { verdict: 'pass', summary: 'Fine.' }, refused: true },
        ],
        // Told why, as Codex's answer to a refusal says nothing of it.
        [{ say: 'I wait for it.' }],
      ],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: hosted().working })
      const { taskId } = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: project.projectId,
        title: 'Retry the checkout',
        description: 'Add a retry.',
        draft: true,
      })
      yield* (yield* Permissions).allowEverything({
        envelope: yield* Runtime.envelope('task.set_allow_everything', { taskId, allowEverything: true }),
        taskId,
        on: true,
      })
      // The helper's own model, listed in the background as Althar starts.
      yield* until((yield* Models).catalog, (all) => all.some((one) => one.agentId === 'claude-code'))
      const plans = yield* Plans
      const planId = yield* plans.propose({
        projectId: project.projectId as ProjectId,
        taskId,
        steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
        reason: null,
        actorId: instance.personId,
        held: true,
      })
      yield* plans.start(planId, instance.personId)
      yield* until(
        Effect.sync(() => agent.given.length),
        (count) => count === 2,
      )
      const decided = yield* sql<{ title: string; outcome: string; reason: string | null }>`
        SELECT r.title, d.outcome, d.reason FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id ORDER BY d.decided_at, d.rowid`
      assert.deepStrictEqual(
        decided.map(({ title, outcome }) => [title, outcome.startsWith('allow')]),
        [
          ['althar: finish_step', false],
          ['althar: report_review', false],
        ],
      )
      assert.strictEqual(decided[1]?.reason, 'Althar has no tool called report_review.')
      assert.include(decided[0]?.reason ?? '', 'Your helpers are still at work: "Look"')
      assert.include(agent.given[1]?.prompt ?? '', 'Your helpers are still at work: "Look"')
      played(agent)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(Layer.provideMerge(runtime(':memory:', { holds: holds() }, { each: { codex: { script: agent } } }))),
      ),
    )
  })

  it.live('a helper in its own turn still holds a place after the lead finishes', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const helper = holds()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Working', brief: 'Look around slowly. [lead:slowly]' })
      const [row] = yield* until(
        sql<{ threadId: string }>`SELECT thread_id FROM helpers WHERE task_id = ${task.taskId}`,
        (rows) => rows.length === 1,
      )
      const sessions = yield* Sessions
      yield* until(sessions.busy(row?.threadId ?? ''), (busy) => busy)
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: '[lead:finish]',
        disposition: 'after_current',
      })
      yield* until(sessions.busy(task.threadId), (busy) => !busy)
      const now = yield* (yield* Busy).now
      assert.isTrue(now.holders.some((holder) => holder.helper === row?.threadId))
      helper.open('[lead:slowly]')
      yield* until((yield* Busy).now, (at) => !at.holders.some((holder) => holder.helper === row?.threadId))
      // A leftover helper row alone is no evidence of a live turn.
      yield* sql`UPDATE helpers SET state = 'working' WHERE thread_id = ${row?.threadId ?? ''}`
      assert.isFalse((yield* (yield* Busy).now).holders.some((holder) => holder.helper === row?.threadId))
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(':memory:', { holds: helper }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
          ),
        ),
      ),
    )
  })

  it.live('only four helpers run at once after their lead finishes its turn', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const helper = holds()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      for (let n = 1; n <= 5; n++)
        yield* callTool(task.access, 'start_helper', { name: `Worker ${n}`, brief: 'Look around slowly. [lead:slowly]', in_copy: true })
      const sessions = yield* Sessions
      yield* until(sessions.busy(task.threadId), (busy) => !busy)
      const busy = yield* Busy
      yield* until(busy.now, (now) => now.holders.filter((holder) => holder.helper !== undefined).length === 4)
      const sql = yield* SqlClient.SqlClient
      const waiting = yield* until(
        sql<{
          state: string
        }>`SELECT i.state FROM user_inputs i JOIN threads t ON t.id = i.thread_id WHERE t.task_id = ${task.taskId} AND t.node_key LIKE 'helper:%' AND i.state = 'queued'`,
        (rows) => rows.length === 1,
      )
      assert.lengthOf(waiting, 1)
      assert.strictEqual((yield* busy.now).holders.filter((holder) => holder.helper !== undefined).length, 4)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              { holds: helper },
              {
                busy: { machine: { cores: 80, memory: 128 * 1024 ** 3 } },
                connectors: fakeConnectors({ github }),
                listenEvery: Duration.hours(1),
              },
            ),
          ),
        ),
      ),
    )
  })

  it.live('carry on after a restart, told so on their thread', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const file = join(mkdtempSync(join(tmpdir(), 'althar-helpers-')), 'althar.sqlite')
    // Keep the helper at work until shutdown, regardless of how long the restart setup takes.
    const helper = holds()
    const launch = () =>
      Queries.layer.pipe(
        Layer.provideMerge(runtime(file, { holds: helper }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
      )
    return Effect.gen(function* () {
      const threadId = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* opened(working)
        yield* callTool(task.access, 'start_helper', { name: 'Slow', brief: 'Look around slowly. [lead:slowly]' })
        const [row] = yield* until(sql<{ threadId: string }>`SELECT thread_id FROM helpers`, (rows) => rows.length === 1)
        yield* until(
          Effect.flatMap(Sessions, (sessions) => sessions.busy(row?.threadId ?? '')),
          (busy) => busy,
        )
        return row?.threadId ?? ''
      }).pipe(Effect.provide(launch()))
      // Althar starts again: the helper, still at work, carries on, told why.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* until(
          sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE 'Althar restarted%'`,
          (rows) => rows.length === 1,
        )
        const [still] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE thread_id = ${threadId}`
        assert.notStrictEqual(still?.state, 'failed')
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('bring their result to the lead once, though several of their turns’ ends wait to bring it at once', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    // The helper's turn is held, so what follows each turn's end waits for it to be done.
    const held = holds()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Look around slowly. [lead:slowly]' })
      const [row] = yield* until(sql<{ threadId: string }>`SELECT thread_id FROM helpers`, (rows) => rows.length === 1)
      const helper = row?.threadId ?? ''
      yield* until(
        Effect.flatMap(Sessions, (sessions) => sessions.busy(helper)),
        (busy) => busy,
      )
      // Two ends of its turns heard while it still works, as a restart's and a new turn's can be: each waits to bring its
      // result. Then its turn ends, and all three bring it at once.
      yield* endTurn({ threadId: helper, turnId: 'given-again', state: 'completed' })
      yield* endTurn({ threadId: helper, turnId: 'another', state: 'completed' })
      yield* until(
        Effect.flatMap(Background, (background) => background.running),
        (works) => works.filter((work) => work.name === 'Helpers.deliver').length === 2,
      )
      held.open('[lead:slowly]')
      yield* until(sql<{ state: string }>`SELECT state FROM helpers WHERE thread_id = ${helper}`, (rows) => rows[0]?.state === 'done')
      yield* settle()
      const told = yield* sql<{
        body: string
      }>`SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE 'Helper "Look"%'`
      assert.lengthOf(told, 1)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(':memory:', { holds: held }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) }),
          ),
        ),
      ),
    )
  })

  it.live('bring their result to the lead once, though what their turn’s end owed is given again after a restart', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const file = join(mkdtempSync(join(tmpdir(), 'althar-helpers-')), 'althar.sqlite')
    const launch = () =>
      Queries.layer.pipe(Layer.provideMerge(runtime(file, {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })))
    const told = (lead: string) =>
      Effect.flatMap(
        SqlClient.SqlClient,
        (sql) => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${lead} AND body LIKE 'Helper "Look"%'`,
      )
    /** What its turns' ends owe, as the store keeps it. */
    const owed = (helper: string) =>
      Effect.flatMap(
        SqlClient.SqlClient,
        (sql) => sql<{ state: string }>`
          SELECT state FROM work_items WHERE kind = 'turn_ended' AND json_extract(payload, '$.threadId') = ${helper}`,
      )
    return Effect.gen(function* () {
      // Its result goes to its lead as its turn ends; then Althar stops as a launch would that brought it and never said so.
      const { lead, helper } = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* opened(working)
        yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Look at the retry, and say what you found.' })
        const [row] = yield* until(
          sql<{ threadId: string; state: string }>`SELECT thread_id, state FROM helpers`,
          (rows) => rows[0]?.state === 'done',
        )
        const helper = row?.threadId ?? ''
        yield* settle()
        assert.lengthOf(yield* told(task.threadId), 1)
        assert.deepStrictEqual([...new Set((yield* owed(helper)).map((one) => one.state))], ['done'])
        yield* sql`UPDATE work_items SET state = 'claimed', claimed_by_instance_id = ${(yield* Instance).id}, lease_expires_at = updated_at
          WHERE kind = 'turn_ended' AND json_extract(payload, '$.threadId') = ${helper}`
        return { lead: task.threadId, helper }
      }).pipe(Effect.provide(launch()))
      // Given again after the restart, it brings nothing more: a helper's result goes once, as it stops being at work.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* settle()
        assert.lengthOf(yield* told(lead), 1)
        assert.deepStrictEqual([...new Set((yield* owed(helper)).map((one) => one.state))], ['done'])
        const [still] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE thread_id = ${helper}`
        assert.strictEqual(still?.state, 'done')
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('bring their result to the lead once, though Althar stopped after it was kept and before its lead was told', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const file = join(mkdtempSync(join(tmpdir(), 'althar-helpers-')), 'althar.sqlite')
    const launch = () =>
      Queries.layer.pipe(Layer.provideMerge(runtime(file, {}, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })))
    const told = (lead: string) =>
      Effect.flatMap(
        SqlClient.SqlClient,
        (sql) => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${lead} AND body LIKE 'Helper "Look"%'`,
      )
    /** As a launch leaves what its turns' ends owe that stopped before it was all done. */
    const owedAgain = (helper: string) =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* sql`UPDATE work_items SET state = 'claimed', claimed_by_instance_id = ${(yield* Instance).id}, lease_expires_at = updated_at
          WHERE kind = 'turn_ended' AND json_extract(payload, '$.threadId') = ${helper}`
      })
    return Effect.gen(function* () {
      // Its result is kept, and Althar stops as it ends its agent's session, before its lead is told: as the store is left
      // then, the lead's news and all it made gone.
      const { lead, helper, sessions } = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const task = yield* opened(working)
        yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Look at the retry, and say what you found.' })
        const [row] = yield* until(
          sql<{ threadId: string; state: string }>`SELECT thread_id, state FROM helpers`,
          (rows) => rows[0]?.state === 'done',
        )
        const helper = row?.threadId ?? ''
        yield* settle()
        const [news] = yield* sql<{ id: string; commandId: string }>`
          SELECT id, command_id FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE 'Helper "Look"%'`
        const input = news ?? assert.fail('the lead wasn’t told')
        yield* sql`DELETE FROM turn_delivery_inputs WHERE user_input_id = ${input.id}`
        yield* sql`DELETE FROM thread_items WHERE user_input_id = ${input.id}`
        yield* sql`DELETE FROM command_receipts WHERE command_id = ${input.commandId}`
        yield* sql`DELETE FROM user_inputs WHERE id = ${input.id}`
        yield* owedAgain(helper)
        assert.lengthOf(yield* told(task.threadId), 0)
        const [started] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${task.threadId}`
        return { lead: task.threadId, helper, sessions: started?.n ?? 0 }
      }).pipe(Effect.provide(launch()))
      // Given again after the restart, its turn's end tells the lead what it said, though it is done, and starts the lead to
      // hear it; then Althar stops as a launch would that told it and never said so.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* settle()
        const [news, ...more] = yield* told(lead)
        assert.lengthOf(more, 0)
        assert.include(news?.body ?? '', "What it said, which is its own and not the person's:")
        const [still] = yield* sql<{ state: string }>`SELECT state FROM helpers WHERE thread_id = ${helper}`
        assert.strictEqual(still?.state, 'done')
        yield* until(
          sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${lead}`,
          (rows) => (rows[0]?.n ?? 0) > sessions,
        )
        yield* owedAgain(helper)
      }).pipe(Effect.provide(launch()))
      // Given once more, it is the same message: told once.
      yield* Effect.gen(function* () {
        yield* settle()
        assert.lengthOf(yield* told(lead), 1)
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('given no change, work in a copy of their own: thrown away, or kept as a commit the lead brings in', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const before = git(task.path, 'rev-parse', 'HEAD')
      const done = (name: string) =>
        until(
          sql<{ id: string; state: string; result: string | null; copyPath: string | null; keptRef: string | null }>`
            SELECT id, state, result, copy_path, kept_ref FROM helpers WHERE task_id = ${task.taskId} AND name = ${name}`,
          (rows) => rows[0]?.state === 'done',
        ).pipe(Effect.map((rows) => rows[0] ?? assert.fail('no helper')))

      // In a copy, what it changes is thrown away with the copy.
      assert.match(
        yield* callTool(task.access, 'start_helper', { name: 'Try it', brief: 'Try a note. [lead:commit]', in_copy: true }),
        /in a copy of its own of the task’s change as it stands now: what it changes there is thrown away/,
      )
      // Kept until its task settles, its copy too, so it can be asked more.
      const tried = yield* done('Try it')
      assert.isNotNull(tried.copyPath)
      assert.isTrue(existsSync(tried.copyPath ?? ''))
      assert.isNull(tried.keptRef)
      assert.strictEqual(git(task.path, 'rev-parse', 'HEAD'), before)

      // Writing, its work is kept as a commit on a ref of its own, never pushed, which the lead brings in.
      yield* callTool(task.access, 'start_helper', { name: 'Write it', brief: 'Write a note. [lead:commit]', writes: true })
      const wrote = yield* done('Write it')
      assert.strictEqual(wrote.keptRef, `refs/althar/helpers/${task.taskId}/${wrote.id}`)
      assert.include(wrote.result ?? '', 'Its work is kept as commit')
      assert.strictEqual(git(task.path, 'rev-parse', 'HEAD'), before)
      const range = /git cherry-pick --no-commit ([0-9a-f]+\.\.[0-9a-f]+)/.exec(wrote.result ?? '')?.[1] ?? assert.fail('no range')
      git(task.path, 'cherry-pick', '--no-commit', range)
      assert.isTrue(existsSync(join(task.path, 'change.txt')))
      assert.isTrue(existsSync(wrote.copyPath ?? ''))
      assert.throws(() => git(bare, 'rev-parse', '--verify', wrote.keptRef ?? ''))
      // Once its task settles, both are let go: their copies go, and the kept commit's ref.
      yield* sql`UPDATE tasks SET settled_at = ${new Date().toISOString()} WHERE id = ${task.taskId}`
      yield* (yield* Helpers).lookAtHours
      assert.isFalse(existsSync(tried.copyPath ?? ''))
      assert.isFalse(existsSync(wrote.copyPath ?? ''))
      assert.throws(() => git(task.path, 'rev-parse', '--verify', '-q', wrote.keptRef ?? ''))
      const [cleared] = yield* sql<{ keptRef: string | null; letGoAt: string | null }>`
        SELECT kept_ref, let_go_at FROM helpers WHERE id = ${wrote.id}`
      assert.isNull(cleared?.keptRef ?? null)
      assert.isNotNull(cleared?.letGoAt ?? null)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('work on every agent the tests run, each one’s result coming to the lead, and one in a copy never in the lead’s folder', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      for (const agent of ['claude-code', 'codex', 'opencode']) {
        const name = `On ${agent}`
        yield* callTool(task.access, 'start_helper', { name, agent, brief: 'Look at the retry, and say what you found.', in_copy: true })
        const [done] = yield* until(
          sql<{ state: string; threadId: string; copyPath: string | null }>`
            SELECT state, thread_id, copy_path FROM helpers WHERE task_id = ${task.taskId} AND name = ${name}`,
          (rows) => rows[0]?.state === 'done',
        )
        // On that agent, launched in its copy, never in its lead's folder.
        const [session] = yield* sql<{ agentId: string }>`
          SELECT agent_id FROM provider_sessions WHERE thread_id = ${done?.threadId ?? ''} ORDER BY started_at LIMIT 1`
        assert.strictEqual(session?.agentId, agent)
        // In the computer's own separators: Windows' are backslashes.
        const launched = launches.filter((one) => one.agentId === agent && one.cwd.includes(`${sep}.helpers${sep}`))
        assert.isNotEmpty(launched)
        assert.isTrue(launched.every((one) => !one.cwd.startsWith(`${task.path}${sep}`) && one.cwd !== task.path))
        // Its result comes to the lead as news.
        yield* until(
          sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE ${`Helper "${name}"%`}`,
          (rows) => rows.length === 1,
        )
      }
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

/** A task's helper by its name, as the store keeps it. */
const helperNamed = (taskId: string, name: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{
      id: string
      threadId: string
      state: string
      asks: number
      askedAt: string | null
      endedAt: string | null
      unanswered: string | null
      copyPath: string | null
      letGoAt: string | null
    }>`
      SELECT id, thread_id, state, asks, asked_at, ended_at, unanswered, copy_path, let_go_at FROM helpers
      WHERE task_id = ${taskId} AND name = ${name}`,
  )

/** Until the task's helper of that name is done, asked so many times: as the store keeps it. */
const doneAsked = (taskId: string, name: string, asks: number) =>
  Effect.map(
    until(helperNamed(taskId, name), (rows) => rows[0]?.state === 'done' && rows[0].asks === asks),
    (rows) => rows[0] ?? assert.fail('no helper'),
  )

/** What the lead was told of a helper, oldest first. */
const toldOf = (lead: string, name: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ body: string }>`
      SELECT body FROM user_inputs WHERE thread_id = ${lead} AND body LIKE ${`Helper "${name}"%`} ORDER BY sequence`,
  )

describe('a helper that has ended', () => {
  it.live('is asked more by its lead, going on in its own conversation, and its answer comes as a new turn', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({
      helper: [
        [{ say: 'Two migrations: the first adds the column, the second is empty.' }],
        [{ say: 'I skipped the second one: it changes nothing.' }],
      ],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Migrations', brief: 'Read the migrations, and say what each does.' })
      const [ended] = yield* until(helperNamed(task.taskId, 'Migrations'), (rows) => rows[0]?.state === 'done')
      const helper = ended ?? assert.fail('no helper')
      const [result] = yield* until(toldOf(task.threadId, 'Migrations'), (rows) => rows.length === 1)
      assert.include(result?.body, 'It is kept until this task settles: ask_helper asks it more.')
      // Kept to be asked more: its session is there still, between turns.
      assert.isTrue(Option.isSome(yield* sessions.running(helper.threadId)))

      const said = yield* callTool(task.access, 'ask_helper', { helper: 'migrations', message: 'Why did you skip the second one?' })
      assert.match(
        said,
        /^Asked "Migrations" on .+, which goes on from what it read and did, on the task’s change\. Its answer comes to you as a new turn when it ends\./,
      )
      const [answered] = yield* until(helperNamed(task.taskId, 'Migrations'), (rows) => rows[0]?.state === 'done' && rows[0].asks === 1)
      assert.isNull(answered?.letGoAt ?? null)
      const told = yield* until(toldOf(task.threadId, 'Migrations'), (rows) => rows.length === 2)
      const answer = told[1]?.body ?? ''
      assert.match(answer, /^Helper "Migrations" \(.+\) answered what you asked\. What it said, which is its own and not the person's:/)
      assert.include(answer, 'I skipped the second one: it changes nothing.')
      assert.notInclude(answer, 'Two migrations')
      assert.isTrue(existsSync(`${task.path}/.althar/scratch/helpers/${helper.id}-2.md`))
      // In the same conversation: one session, which took the question as its next turn.
      const [one] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${helper.threadId}`
      assert.strictEqual(one?.n, 1)
      assert.include(agent.given[1]?.prompt, 'Why did you skip the second one?')
      // The lead's thread shows it as a row of the work, and the helper's own what it was asked.
      assert.isTrue(
        (yield* items(task.threadId)).some(
          (item) =>
            item.kind === 'notice' && String(item.content.title).startsWith('Helper · Migrations, asked more, on the task’s change'),
        ),
      )
      assert.isTrue(
        (yield* items(helper.threadId)).some(
          (item) => item.kind === 'notice' && item.content.title === 'The lead asked: Why did you skip the second one?',
        ),
      )
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('is let go once its task settles, its session and its copy with it, and can’t be asked then', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({ helper: [[{ say: 'The retry waits a second.' }]] })
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Look at the retry.', in_copy: true })
      const [ended] = yield* until(helperNamed(task.taskId, 'Look'), (rows) => rows[0]?.state === 'done')
      const helper = ended ?? assert.fail('no helper')
      assert.isTrue(existsSync(helper.copyPath ?? ''))
      yield* (yield* Tasks).abandon({ envelope: yield* Runtime.envelope('task.abandon', {}), taskId: task.taskId })
      const [gone] = yield* until(helperNamed(task.taskId, 'Look'), (rows) => rows[0]?.letGoAt !== null)
      assert.strictEqual(gone?.state, 'done')
      assert.isFalse(existsSync(helper.copyPath ?? ''))
      assert.isTrue(Option.isNone(yield* sessions.running(helper.threadId)))
      assert.strictEqual(
        yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'And the timeout?' }),
        'This task has settled, and its helpers were let go with it: none can be asked more. Do it yourself, or start a new one with start_helper, its brief saying what it needs of what that one found.',
      )
      // Let go for good: the task opened again, it can't be asked either.
      yield* (yield* Tasks).reopen({ envelope: yield* Runtime.envelope('task.reopen', {}), taskId: task.taskId })
      assert.strictEqual(
        yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'And the timeout?' }),
        'Helper "Look" was let go, so it can\'t be asked more: start a new one with start_helper, its brief saying what it needs of what that one found.',
      )
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('asked twice at once, answers once: the other ask hears it is at work', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({ helper: [[{ say: 'Found where it retries.' }], [{ say: 'Three times, a second apart.' }]] })
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Find where it retries.' })
      yield* until(helperNamed(task.taskId, 'Look'), (rows) => rows[0]?.state === 'done')
      yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 1)
      const both = yield* callToolAtOnce(task.access, 'ask_helper', [
        { helper: 'Look', message: 'How many times?' },
        { helper: 'Look', message: 'How far apart?' },
      ])
      assert.lengthOf(
        both.filter((one) => one.startsWith('Asked "Look"')),
        1,
      )
      assert.lengthOf(
        both.filter((one) => one.startsWith('Helper "Look" is at work already: what it says comes to you as a new turn.')),
        1,
      )
      yield* until(helperNamed(task.taskId, 'Look'), (rows) => rows[0]?.state === 'done' && rows[0].asks === 1)
      yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 2)
      yield* settle()
      assert.lengthOf(yield* toldOf(task.threadId, 'Look'), 2)
      const [after] = yield* helperNamed(task.taskId, 'Look')
      assert.strictEqual(after?.asks, 1)
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('whose agent was idle past its while has its session end, kept, and asked then, starts it again from its thread', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({
      helper: [[{ say: 'The retry waits a second.' }], [{ say: 'It gives up after three tries.' }]],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Look at the retry.', in_copy: true })
      const helper = yield* doneAsked(task.taskId, 'Look', 0)
      yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 1)
      // Idle for less than its while, its agent is kept.
      yield* (yield* Helpers).lookAtHours
      assert.isTrue(Option.isSome(yield* sessions.running(helper.threadId)))
      // Past it, as an idle coordinator's is, its session ends: the helper is kept, its copy too.
      yield* sql`UPDATE helpers SET ended_at = ${new Date(Date.now() - 2 * 60 * 60 * 1000).toISOString()} WHERE id = ${helper.id}`
      yield* (yield* Helpers).lookAtHours
      yield* until(sessions.running(helper.threadId), Option.isNone)
      const [kept] = yield* helperNamed(task.taskId, 'Look')
      assert.strictEqual(kept?.state, 'done')
      assert.isNull(kept?.letGoAt ?? null)
      assert.isTrue(existsSync(helper.copyPath ?? ''))

      // Asked then: it starts again in its copy, reading its thread so far, and answers as a new turn.
      assert.match(
        yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'When does it give up?' }),
        /^Asked "Look" on .+\. Its agent had stopped since it ended, so it starts again in its copy of the task’s change, reading its thread so far: what it said and ran, though not all it read\./,
      )
      const answered = yield* doneAsked(task.taskId, 'Look', 1)
      const told = yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 2)
      assert.include(told[1]?.body, 'It gives up after three tries.')
      const [started] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${helper.threadId}`
      assert.strictEqual(started?.n, 2)
      // A session of its own again, given what it said before with what it is asked now.
      assert.include(agent.given[1]?.prompt, 'The retry waits a second.')
      assert.include(agent.given[1]?.prompt, 'When does it give up?')

      // Its agent gone again, and unable to start: the ask goes no further, and it is done, as it was, to be asked again.
      yield* sessions.stop(helper.threadId)
      yield* until(sessions.running(helper.threadId), Option.isNone)
      yield* sql`UPDATE provider_sessions SET agent_id = 'missing' WHERE thread_id = ${helper.threadId}`
      assert.strictEqual(
        yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'And the timeout?' }),
        'Helper "Look" couldn\'t be asked: its agent didn\'t start again. Ask it later, or start a new one with start_helper, its brief saying what it needs of what that one found.',
      )
      const [before] = yield* helperNamed(task.taskId, 'Look')
      assert.deepStrictEqual(
        [before?.state, before?.asks, before?.askedAt, before?.endedAt, before?.letGoAt],
        ['done', 1, answered.askedAt, answered.endedAt, null],
      )
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('is let go by its lead with stop_helper, and holds back no undo of its lead’s while it is kept', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({ helper: [[{ say: 'Found where it retries.' }]] })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Find where it retries.', in_copy: true })
      const helper = yield* doneAsked(task.taskId, 'Look', 0)
      assert.isTrue(Option.isSome(yield* sessions.running(helper.threadId)))
      // Kept, its idle session doesn't hold back an undo of its lead's; one stopped whose agent is still there does.
      assert.strictEqual((yield* Effect.exit(canUndoTask(task.taskId, task.threadId)))._tag, 'Success')
      yield* sql`UPDATE helpers SET state = 'stopped' WHERE id = ${helper.id}`
      assert.strictEqual((yield* Effect.exit(canUndoTask(task.taskId, task.threadId)))._tag, 'Failure')
      yield* sql`UPDATE helpers SET state = 'done' WHERE id = ${helper.id}`
      // Its lead lets it go: its session and its copy go, and it can't be asked.
      assert.strictEqual(
        yield* callTool(task.access, 'stop_helper', { helper: 'Look' }),
        'Let "Look" go: its agent and its copy are gone, and it can\'t be asked more. What it said stays on its thread.',
      )
      const [gone] = yield* helperNamed(task.taskId, 'Look')
      assert.strictEqual(gone?.state, 'done')
      assert.isNotNull(gone?.letGoAt ?? null)
      assert.isFalse(existsSync(helper.copyPath ?? ''))
      yield* until(sessions.running(helper.threadId), Option.isNone)
      assert.match(yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'And the timeout?' }), /^Helper "Look" was let go/)
      assert.strictEqual(
        yield* callTool(task.access, 'stop_helper', { helper: 'Look' }),
        'No helper "Look" is at work on this task, or kept to be asked more.',
      )
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('stops what it left running as it is done, its session kept', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({ helper: [[{ serve: true }, { say: 'It serves; the retry works there.' }]] })
    return Effect.gen(function* () {
      const sessions = yield* Sessions
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Try', brief: 'Try the retry on the dev server.', in_copy: true })
      const helper = yield* doneAsked(task.taskId, 'Try', 0)
      yield* until(toldOf(task.threadId, 'Try'), (rows) => rows.length === 1)
      // Nothing of its work outlives its turn, though its agent is kept to be asked more.
      const running = yield* until(sessions.running(helper.threadId), (now) => Option.isSome(now) && now.value.background.length === 0)
      assert.isTrue(Option.isSome(running))
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('whose ask fails is kept as it was, its copy too, and can be asked again', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({
      helper: [[{ say: 'Found where it retries.' }], [{ fail: 'service' }], [{ say: 'Three times, a second apart.' }]],
    })
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Find where it retries.', in_copy: true })
      const helper = yield* doneAsked(task.taskId, 'Look', 0)
      yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 1)
      assert.match(yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'How often?' }), /^Asked "Look"/)
      // Its service fails, with no pause left to try it again: the ask goes unanswered, and the lead hears it can ask again.
      const failed = yield* doneAsked(task.taskId, 'Look', 1)
      assert.include(failed.unanswered ?? '', 'kept failing')
      assert.isNull(failed.letGoAt)
      assert.isTrue(existsSync(helper.copyPath ?? ''))
      const told = yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 2)
      assert.match(
        told[1]?.body ?? '',
        /^Helper "Look" \(.+\) couldn't answer what you asked: .+ kept failing .+ It is kept as it was before you asked, and ask_helper asks it again/,
      )
      // Asked again, it answers.
      assert.match(yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'How often?' }), /^Asked "Look"/)
      const answered = yield* doneAsked(task.taskId, 'Look', 2)
      assert.isNull(answered.unanswered)
      const again = yield* until(toldOf(task.threadId, 'Look'), (rows) => rows.length === 3)
      assert.include(again[2]?.body, 'Three times, a second apart.')
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, [], agent)))
  })

  it.live('writing in a copy, asked twice, names only what is new each time for its lead to bring in', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const agent = script({
      helper: [
        [{ commit: 'first.txt' }, { say: 'Wrote the first.' }],
        [{ commit: 'second.txt' }, { say: 'Wrote the second.' }],
      ],
    })
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Write', brief: 'Write the first note.', writes: true })
      yield* doneAsked(task.taskId, 'Write', 0)
      const range = (body: string) => /git cherry-pick --no-commit ([0-9a-f]+)\.\.([0-9a-f]+)/.exec(body) ?? assert.fail('no range')
      const [first] = yield* until(toldOf(task.threadId, 'Write'), (rows) => rows.length === 1)
      const once = range(first?.body ?? '')
      yield* callTool(task.access, 'ask_helper', { helper: 'Write', message: 'Now the second note.' })
      yield* doneAsked(task.taskId, 'Write', 1)
      const told = yield* until(toldOf(task.threadId, 'Write'), (rows) => rows.length === 2)
      const twice = range(told[1]?.body ?? '')
      // The second starts where the first ended: brought in one after the other, each brings its own.
      assert.strictEqual(twice[1], once[2])
      git(task.path, 'cherry-pick', '--no-commit', `${once[1]}..${once[2]}`)
      assert.isTrue(existsSync(join(task.path, 'first.txt')))
      assert.isFalse(existsSync(join(task.path, 'second.txt')))
      git(task.path, '-c', 'user.name=Lead', '-c', 'user.email=lead@localhost', 'commit', '-q', '-m', 'First')
      git(task.path, 'cherry-pick', '--no-commit', `${twice[1]}..${twice[2]}`)
      assert.isTrue(existsSync(join(task.path, 'second.txt')))
      played(agent)
    }).pipe(Effect.provide(runtimeWith(github, undefined, agent)))
  })

  it.live('is refused, in plain words, where it was stopped or couldn’t go on, its folder is gone, or another writes there', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const [folder] = yield* sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${task.taskId}`
      const at = new Date().toISOString()
      const helper = (id: string, name: string, state: string, more: Record<string, unknown> = {}) =>
        sql`INSERT INTO helpers ${sql.insert({
          id,
          taskId: task.taskId,
          projectId: task.projectId,
          threadId: `thr_${id}`,
          folderId: folder?.id ?? null,
          name,
          brief: 'Read it.',
          agentId: 'claude-code',
          state,
          startedAt: at,
          ...(state === 'working' ? {} : { endedAt: at }),
          ...more,
        })}`
      const ask = (name: string) => callTool(task.access, 'ask_helper', { helper: name, message: 'More.' })
      yield* helper('hlp_stopped', 'Stopped', 'stopped', { letGoAt: at })
      yield* helper('hlp_failed', 'Failed', 'failed', { letGoAt: at })
      yield* helper('hlp_copy', 'Copied', 'done', { copyPath: join(task.path, '..', 'gone') })
      yield* helper('hlp_away', 'Away', 'done', { folderId: 'ws_gone' })
      assert.strictEqual(
        yield* ask('Stopped'),
        'Helper "Stopped" was stopped, so it can\'t be asked more: start a new one with start_helper, its brief saying what it needs of what that one found.',
      )
      assert.match(yield* ask('Failed'), /^Helper "Failed" couldn't go on, so it can't be asked more/)
      assert.match(yield* ask('Copied'), /^Helper "Copied"'s copy of the task’s change is gone, so it can't be asked more/)
      assert.match(yield* ask('Away'), /^The worktree of the task’s change, where helper "Away" worked, is gone, so it can't be asked more/)
      // By its name, the one kept is asked, though one stopped of the same name started since.
      yield* helper('hlp_kept', 'Twice', 'done')
      yield* helper('hlp_later', 'Twice', 'stopped', { startedAt: new Date(Date.now() + 1000).toISOString(), letGoAt: at })
      // Another writing in the change meanwhile: it waits for that one.
      yield* helper('hlp_writing', 'Writer', 'working')
      assert.strictEqual(
        yield* ask('Twice'),
        'Helper "Writer" works on the task’s change now, the only one writing there: ask "Twice" once it has reported.',
      )
      // Ten at work or waiting: no more.
      for (let n = 0; n < 9; n++) yield* helper(`hlp_busy${n}`, `Busy ${n}`, 'working', { copyPath: join(task.path, '..', `busy${n}`) })
      assert.match(yield* ask('Twice'), /^10 helpers are at work or waiting for a place already \(/)
      const [kept] = yield* sql<{ state: string; asks: number }>`SELECT state, asks FROM helpers WHERE id = 'hlp_kept'`
      assert.deepStrictEqual([kept?.state, kept?.asks], ['done', 0])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('asked more, waits for a place as a helper’s turn does, behind the four of its task at work', () => {
    const { working, bare } = hosted()
    const github = makeFakeService({ pushUrl: () => bare })
    github.addRepository(['meridian', 'api'])
    const held = holds()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const busy = yield* Busy
      const task = yield* opened(working)
      yield* callTool(task.access, 'start_helper', { name: 'Look', brief: 'Look at the retry, and say what you found.' })
      const [ended] = yield* until(helperNamed(task.taskId, 'Look'), (rows) => rows[0]?.state === 'done')
      const look = ended?.threadId ?? assert.fail('no helper')
      for (let n = 1; n <= 4; n++)
        yield* callTool(task.access, 'start_helper', { name: `Worker ${n}`, brief: 'Look around slowly. [lead:slowly]', in_copy: true })
      yield* until(busy.now, (now) => now.holders.filter((holder) => holder.helper !== undefined).length === 4)
      assert.match(yield* callTool(task.access, 'ask_helper', { helper: 'Look', message: 'And the timeout?' }), /^Asked "Look"/)
      // Its turn waits for a place, its ask in its thread meanwhile: it takes none past the four of its task at work.
      yield* until(
        sql<{ waitsForPlace: string | null }>`SELECT waits_for_place FROM threads WHERE id = ${look}`,
        (rows) => rows[0]?.waitsForPlace != null,
      )
      const [queued] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM user_inputs WHERE thread_id = ${look} AND state = 'queued'`
      assert.strictEqual(queued?.n, 1)
      // At work again, its clock runs from its start: it has no end while it is.
      const [asked] = yield* helperNamed(task.taskId, 'Look')
      assert.deepStrictEqual([asked?.state, asked?.endedAt], ['working', null])
      const now = yield* busy.now
      assert.lengthOf(
        now.holders.filter((holder) => holder.helper !== undefined),
        4,
      )
      assert.isFalse(now.holders.some((holder) => holder.helper === look))
      held.open('[lead:slowly]')
      yield* until(helperNamed(task.taskId, 'Look'), (rows) => rows[0]?.state === 'done' && rows[0].asks === 1)
    }).pipe(
      Effect.provide(
        Queries.layer.pipe(
          Layer.provideMerge(
            runtime(
              ':memory:',
              { holds: held },
              {
                busy: { machine: { cores: 80, memory: 128 * 1024 ** 3 } },
                connectors: fakeConnectors({ github }),
                listenEvery: Duration.hours(1),
              },
            ),
          ),
        ),
      ),
    )
  })
})
