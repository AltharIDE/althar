import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { scenarios } from '@althar/provider-adapters/testing'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { NotFound } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { Permissions } from '../../../src/policy/permissions/permissions'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { task, runtime, turns, until } from '../../support/support'

/*
 * Allow everything on one task (ADR-043), with the fake agent running real
 * commands: turned on, what waits on the person is decided again and goes
 * ahead, and so does what the task asks next, while the project's other
 * tasks still ask; what Althar can't read goes ahead too, with the task's
 * switch on, and what git's guard cannot stop still asks; and turned off,
 * the task asks again. A call a kind always asks about says it is held. A
 * burst, several calls waiting at once, clears whole: a task's by its
 * switch, and every task's in the project by the project's.
 */

const withQueries = () => Queries.layer.pipe(Layer.provideMerge(runtime()))

const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    return yield* sessions.send({
      envelope: yield* Runtime.envelope('thread.send', { threadId, body }),
      threadId,
      body,
      disposition: 'after_current',
    })
  })

const finished = (row: { readonly state: string }) => !['pending', 'delivered'].includes(row.state)

/** Waits until `count` turns that carried input have ended. */
const ended = (threadId: string, count: number) =>
  until(turns(threadId), (rows) => rows.filter((row) => row.inputs > 0 && finished(row)).length >= count)

/** A task with Codex working on it, its project's mode as given. */
const working = (mode: 'rules' | 'ask') =>
  Effect.gen(function* () {
    const policies = yield* Policies
    const instance = yield* Instance
    const sessions = yield* Sessions
    const made = yield* task()
    yield* policies.set(made.project.projectId, { permissions: mode }, instance.personId)
    yield* sessions.start({ threadId: made.task.threadId, agentId: 'codex' })
    yield* until(turns(made.task.threadId), (rows) => rows.length >= 1 && rows.every(finished))
    return made
  })

/** The calls open on a thread, as its screen reads them. */
const calls = (threadId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    return (yield* queries.thread(threadId)).attention
  })

/** Waits for a call to open on a thread, and returns it. */
const waitingCall = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* until(
      sql<{ id: string }>`
        SELECT a.id FROM attention_requests a JOIN threads t ON t.task_id = a.task_id WHERE t.id = ${threadId} AND a.state = 'open'`,
      (rows) => rows.length > 0,
    )
    const [call] = yield* calls(threadId)
    if (call === undefined) return yield* Effect.die(new Error('no call'))
    return call
  })

/** Waits for `count` calls to open on a thread at once. */
const waitingCalls = (threadId: string, count: number) => until(calls(threadId), (open) => open.length >= count)

/** What the agent said, in order, leaving out the fake agent's echo of its brief. */
const said = (threadId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    return (yield* queries.thread(threadId)).items.flatMap((item) =>
      item.kind === 'agent_message' && !item.content.text.startsWith('echo: ') ? [item.content.text] : [],
    )
  })

/** What the agent last said it was answered, and that a call it asked about twice was refused both times. */
const lastChosen = (threadId: string) => Effect.map(said(threadId), (all) => all.findLast((one) => one.startsWith('chosen=')) ?? '')
const REFUSED_BOTH = /^chosen=reject-once,reject-once/

/** The person turns a task's allow everything on or off, from its menu. */
const allow = (taskId: string, on: boolean) =>
  Effect.gen(function* () {
    const permissions = yield* Permissions
    yield* permissions.allowEverything({
      envelope: yield* Runtime.envelope('task.set_allow_everything', { taskId, allowEverything: on }),
      taskId,
      on,
    })
  })

describe('allow everything on a task (ADR-043)', () => {
  it.live('lets through what waits and what the task asks next, while the project’s other tasks ask, and asks again once off', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const projects = yield* Projects
      const queries = yield* Queries
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* working('ask')
      const other = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Second' }),
        projectId: project.projectId,
        title: 'Second',
      })
      yield* sessions.start({ threadId: other.threadId, agentId: 'codex' })
      yield* until(turns(other.threadId), (rows) => rows.length >= 1 && rows.every(finished))

      yield* say(created.threadId, `${scenarios.run}echo first`)
      yield* say(other.threadId, `${scenarios.run}echo other`)
      yield* waitingCall(created.threadId)
      yield* waitingCall(other.threadId)

      yield* allow(created.taskId, true)
      // What waited on the person goes ahead; the other task's call still waits.
      yield* ended(created.threadId, 1)
      assert.deepStrictEqual(yield* said(created.threadId), ['chosen=allow_once'])
      assert.lengthOf(yield* calls(other.threadId), 1)
      assert.deepStrictEqual((yield* queries.thread(created.threadId)).task.allowEverything, { task: true, project: false })
      assert.deepStrictEqual((yield* queries.thread(other.threadId)).task.allowEverything, { task: false, project: false })
      // Kept as the person's fact, once: turning it on again changes nothing.
      yield* allow(created.taskId, true)
      const facts = yield* sql<{ payload: string }>`
        SELECT payload FROM record_events WHERE aggregate_id = ${created.taskId} AND type = 'task.allow_everything_set'`
      assert.deepStrictEqual(
        facts.map((each) => JSON.parse(each.payload)),
        [{ allowEverything: true }],
      )

      // What it asks next goes ahead, with no one asked.
      yield* say(created.threadId, `${scenarios.run}echo second`)
      yield* ended(created.threadId, 2)
      assert.deepStrictEqual(yield* said(created.threadId), ['chosen=allow_once', 'chosen=allow_once'])
      assert.deepStrictEqual(yield* calls(created.threadId), [])

      // Off, it asks again.
      yield* allow(created.taskId, false)
      yield* say(created.threadId, `${scenarios.run}echo third`)
      const again = yield* waitingCall(created.threadId)
      assert.strictEqual(again.command, 'echo third')
      assert.deepStrictEqual((yield* queries.thread(created.threadId)).task.allowEverything, { task: false, project: false })
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('clears a burst: what waits on a task goes ahead by its switch, and what waits anywhere in the project by the project’s', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const projects = yield* Projects
      const policies = yield* Policies
      const permissions = yield* Permissions
      const instance = yield* Instance
      const queries = yield* Queries
      const { project, task: created } = yield* working('ask')
      const other = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', { title: 'Second' }),
        projectId: project.projectId,
        title: 'Second',
      })
      yield* sessions.start({ threadId: other.threadId, agentId: 'codex' })
      yield* until(turns(other.threadId), (rows) => rows.length >= 1 && rows.every(finished))

      // Parallel tool calls, each a call of its own, waiting together.
      yield* say(created.threadId, `${scenarios.runEach}echo one; echo two; echo three`)
      yield* say(other.threadId, `${scenarios.runEach}echo four; echo five`)
      yield* waitingCalls(created.threadId, 3)
      yield* waitingCalls(other.threadId, 2)

      // The task's switch clears its own stack, not the other task's.
      yield* allow(created.taskId, true)
      yield* ended(created.threadId, 1)
      assert.deepStrictEqual(yield* said(created.threadId), ['chosen=allow_once,allow_once,allow_once'])
      assert.deepStrictEqual(yield* calls(created.threadId), [])
      assert.lengthOf(yield* calls(other.threadId), 2)

      // The project's switch, as its rules screen sets it: the rules, then what waits decided again by them.
      yield* policies.set(project.projectId as ProjectId, { allowEverything: true }, instance.personId)
      yield* permissions.reconsider(project.projectId)
      yield* ended(other.threadId, 1)
      assert.deepStrictEqual(yield* said(other.threadId), ['chosen=allow_once,allow_once'])
      assert.deepStrictEqual(yield* calls(other.threadId), [])
      assert.deepStrictEqual((yield* queries.thread(other.threadId)).task.allowEverything, { task: false, project: true })
      const board = yield* queries.board(project.projectId)
      // Nothing waits on the person anywhere in the project.
      assert.deepStrictEqual(board.calls, [])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('runs what Althar can’t read once everything is allowed, beside a Never it cannot see into', () =>
    Effect.gen(function* () {
      const policies = yield* Policies
      const instance = yield* Instance
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* working('ask')
      yield* policies.set(project.projectId as ProjectId, { never: ['deploy'] }, instance.personId)
      // A command that could deploy, by words Althar can't read until it runs: once the task allows everything, it goes ahead.
      yield* say(created.threadId, `${scenarios.run}echo $(echo deploy)`)
      yield* waitingCall(created.threadId)
      yield* allow(created.taskId, true)
      yield* ended(created.threadId, 1)
      assert.deepStrictEqual(yield* said(created.threadId), ['chosen=allow_once'])
      const [decision] = yield* sql<{ outcome: string; reason: string }>`
        SELECT d.outcome, d.reason FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
        JOIN provider_sessions s ON s.id = r.provider_session_id JOIN threads t ON t.id = s.thread_id
        WHERE t.id = ${created.threadId} ORDER BY d.decided_at DESC LIMIT 1`
      assert.strictEqual(decision?.outcome, 'allow')
      // So too where the project never allows only what git's guard stops: on every platform, as it no longer hangs on the guard,
      // which Windows hasn't.
      yield* policies.set(project.projectId as ProjectId, { never: ['delete-branch'] }, instance.personId)
      yield* say(created.threadId, `${scenarios.run}echo $(echo deploy)`)
      yield* ended(created.threadId, 2)
      assert.deepStrictEqual((yield* said(created.threadId)).slice(-1), ['chosen=allow_once'])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('asks before a command that can’t be undone, though its call began as a tool of an MCP server', () =>
    Effect.gen(function* () {
      for (const [scenario, says] of [
        [scenarios.codexMcpThenCommandAsk, 'git push --force origin main'],
        [scenarios.codexMcpThenCommandBareAsk, 'git push --force origin main'],
        // The command as its title alone.
        [scenarios.codexMcpThenTitledAsk, 'git push --force origin main'],
        [scenarios.codexMcpThenTitledBareAsk, 'git push --force origin main'],
        // It began as a merge: what it is titled after takes nothing from what that asks.
        [scenarios.codexMergeThenTitledAsk, 'echo inert'],
        [scenarios.codexListThenMergeThenTitledAsk, 'echo inert'],
        // One no bridge's mark names, asked about by another title: a card can't keep the one it had before, so none is shown.
        [scenarios.unmarkedListThenMergeAsk, undefined],
        // Another call as its input alone: one that only reads, and still not what it said before.
        [scenarios.titledThenOtherInputAsk, 'mcp__notes__list'],
        [scenarios.titledThenCommandInputAsk, 'git push --force origin main'],
      ] as const) {
        const { task: created } = yield* working('ask')
        yield* allow(created.taskId, true)
        // Refused, however often that very call is asked about, and by the call's id alone.
        yield* say(created.threadId, scenario)
        yield* ended(created.threadId, 1)
        assert.match(yield* lastChosen(created.threadId), REFUSED_BOTH, scenario)
        // Made again as a new call, and contradicting itself again, it is the person's.
        yield* say(created.threadId, scenario)
        if (says === undefined) {
          yield* ended(created.threadId, 2)
          assert.match(yield* lastChosen(created.threadId), REFUSED_BOTH, scenario)
          assert.lengthOf(yield* calls(created.threadId), 0, scenario)
          continue
        }
        const call = yield* waitingCall(created.threadId)
        assert.include(JSON.stringify(call), says, scenario)
        yield* (yield* Permissions).answer({
          envelope: yield* Runtime.envelope('permission.answer', { attentionId: call.id }),
          attentionId: call.id,
          decision: 'reject',
        })
        // Asked about again by its id, it is no new call.
        yield* ended(created.threadId, 2)
        assert.match(yield* lastChosen(created.threadId), REFUSED_BOTH, scenario)
        assert.lengthOf(yield* calls(created.threadId), 0, scenario)
      }
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('closes a call the person hasn’t answered once its agent says it is another, and refuses what it became', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* working('ask')
      const gate = join(mkdtempSync(join(tmpdir(), 'althar-held-')), 'open')
      yield* say(created.threadId, `${scenarios.heldThenChanged}:${gate}`)
      yield* waitingCall(created.threadId)
      writeFileSync(gate, '')
      const asks = () =>
        sql<{ state: string; payload: string }>`
          SELECT state, payload FROM attention_requests WHERE task_id = ${created.taskId} AND kind = 'permission' ORDER BY created_at, id`
      // What it became is refused, to be made again, and no card is shown for it.
      yield* ended(created.threadId, 1)
      const [first, ...more] = yield* asks()
      assert.deepStrictEqual([first?.state, more], ['withdrawn', []])
      assert.include(first?.payload ?? '', 'mcp__notes__list')
      assert.match(yield* lastChosen(created.threadId), REFUSED_BOTH)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('asks before a server’s tool the agent doesn’t name, and anew where what it is given changes', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task: created } = yield* working('ask')
      yield* allow(created.taskId, true)
      const gate = join(mkdtempSync(join(tmpdir(), 'althar-held-')), 'open')
      yield* say(created.threadId, `${scenarios.markedHeldThenOtherArgument}:${gate}`)
      assert.include(JSON.stringify(yield* waitingCall(created.threadId)), 'which server')
      writeFileSync(gate, '')
      const states = () =>
        sql<{ state: string }>`
          SELECT state FROM attention_requests WHERE task_id = ${created.taskId} AND kind = 'permission' ORDER BY created_at, id`
      const both = yield* until(states(), (rows) => rows.length === 2 && rows[0]?.state !== 'open')
      assert.deepStrictEqual(
        both.map(({ state }) => state),
        ['withdrawn', 'open'],
      )
      yield* (yield* Sessions).interrupt(created.threadId)
      yield* until(calls(created.threadId), (open) => open.length === 0)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('says a call is held where a kind the project always asks about keeps it, and lets it through once everything is', () =>
    Effect.gen(function* () {
      const { task: created } = yield* working('rules')
      yield* say(created.threadId, `${scenarios.run}bun run deploy`)
      const call = yield* waitingCall(created.threadId)
      assert.isTrue(call.held)
      assert.deepStrictEqual(call.always?.allow, [])
      yield* allow(created.taskId, true)
      yield* ended(created.threadId, 1)
      assert.deepStrictEqual(yield* said(created.threadId), ['chosen=allow_once'])
    }).pipe(Effect.provide(withQueries())),
  )

  it.effect('refuses a task it doesn’t know', () =>
    Effect.gen(function* () {
      const failed = yield* Effect.flip(allow('task_missing', true))
      assert.instanceOf(failed, NotFound)
    }).pipe(Effect.provide(runtime())),
  )
})
