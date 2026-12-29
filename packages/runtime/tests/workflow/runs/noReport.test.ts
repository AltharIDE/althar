import type { ProjectId } from '@althar/domain'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Automations } from '../../../src/workflow/tasks/automations'
import { Instance } from '../../../src/store/instance/instance'
import { clipped, lastDone } from '../../../src/store/threads/lastDone'
import { missedReports, NO_REPORT } from '../../../src/agents/models/missedReports'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { played, script } from '@althar/provider-adapters/testing'

import { repository, runtime, until } from '../../support/support'

/*
 * A step whose agent ends its turn without its report, reminded once, and
 * ending again without it: Althar hands the step to the best model free by
 * itself, says so in the thread, and notes which model missed. Only with no
 * other model free, or handed on for this once already in the round, does it
 * need the person. An automation's run goes the same way, never asking.
 */

const withQueries = (...args: Parameters<typeof runtime>) => Queries.layer.pipe(Layer.provideMerge(runtime(...args)))

/** A task planned on these steps, as its description says, and started now. */
const planned = (description: string, steps: ReadonlyArray<{ readonly key: 'implement' | 'review'; readonly agentId: string }>) =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const projects = yield* Projects
    const instance = yield* Instance
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Retry the checkout',
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps: steps.map((step) => ({ ...step, model: null, skipped: false })),
      reason: null,
      actorId: instance.personId,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    return { projectId: project.projectId, task }
  })

/** The task's open call for a step that needs the person: what it says. */
const stuckCall = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [call] = yield* until(
      sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'`,
      (rows) => rows.length === 1,
    )
    return JSON.parse(call?.payload ?? '{}') as {
      step: string
      why: string
      detail: string | null
      agentId: string | null
      tried?: ReadonlyArray<string>
    }
  })

/** What the record notes of each step that missed its report: who, and who it was handed to. */
const missed = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const rows = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = ${NO_REPORT} ORDER BY sequence`
  return rows.map((row) => JSON.parse(row.payload) as { agentId: string; step: string; handedTo: string | null })
})

/** What Althar said in the task's thread of a step without its report. */
const saidOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{ title: string; about: string | null }>`
      SELECT json_extract(content, '$.title') AS title, json_extract(content, '$.about') AS about FROM thread_items
      WHERE thread_id = ${threadId} AND kind = 'notice' AND json_extract(content, '$.title') LIKE ${'%without a report%'}`
    return rows
  })

describe('a step that ends without its report', () => {
  it.live('is reminded once, then handed to another agent, which finishes it, and nothing asks the person', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task } = yield* planned('Fix the heading. [lead:finish]', [{ key: 'implement', agentId: 'claude-code' }])
      const [card] = yield* until(
        Effect.map((yield* Queries).board(projectId), (board) => board.tasks),
        (cards) => cards[0]?.phase === 'ready',
      )
      assert.strictEqual(card?.summary, 'Did the task.')
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'stuck'`, 0)
      // Reminded once first, naming the tool and what to do without it.
      const prompts = yield* sql<{
        prompt: string
      }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY requested_at`
      const reminders = prompts.filter((turn) => turn.prompt.startsWith("Your step isn't done until you call Althar's finish_step tool"))
      assert.lengthOf(reminders, 1)
      assert.include(reminders[0]?.prompt, "If finish_step isn't among your tools, say so in a line")
      // Handed on to another agent, which the thread says, as something Althar dealt with.
      const sessions = yield* sql<{ agentId: string }>`
        SELECT agent_id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at, rowid`
      assert.strictEqual(sessions[0]?.agentId, 'claude-code')
      const taker = sessions.at(-1)?.agentId
      assert.notStrictEqual(taker, 'claude-code')
      const [said] = yield* saidOf(task.threadId)
      assert.match(said?.title ?? '', /^.+ ended twice without a report\. .+ takes the work over\.$/)
      // What it last did, as its thread says it, so nobody needs to open it to tell why (DEV-311).
      assert.include(said?.title ?? '', "It last said: “Done. Althar's finish_step and report_review aren't among my tools.”")
      assert.strictEqual(said?.about, 'stall')
      // The record notes which model missed, and who took the step: counted for the week.
      assert.deepStrictEqual(
        (yield* missed).map((one) => [one.agentId, one.step, one.handedTo]),
        [['claude-code', 'implement', taker ?? null]],
      )
      const week = yield* missedReports
      assert.deepStrictEqual(
        week.map((one) => [one.agentId, one.count]),
        [['claude-code', 1]],
      )
    }).pipe(Effect.provide(withQueries(':memory:', {}, { each: { 'claude-code': { noReport: true } } }))),
  )

  it.live('hands a review that ends without its report to another reviewer, away from the lead', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // The lead commits, so the branch has something built and the review runs.
      const { projectId, task } = yield* planned('Fix the heading. [lead:commit] [lead:finish] [review:pass]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex' },
      ])
      yield* until(
        Effect.map((yield* Queries).board(projectId), (board) => board.tasks),
        (cards) => cards[0]?.phase === 'ready',
      )
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'stuck'`, 0)
      const reviewers = yield* sql<{ agentId: string }>`
        SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND t.node_key = 'review' ORDER BY s.started_at, s.rowid`
      assert.deepStrictEqual(
        reviewers.map((one) => one.agentId),
        ['codex', 'opencode'],
      )
      const [said] = yield* saidOf(task.threadId)
      assert.match(said?.title ?? '', /takes the review over\.$/)
    }).pipe(Effect.provide(withQueries(':memory:', {}, { each: { codex: { noReport: true } } }))),
  )

  it.live('takes a Codex reviewer’s report, asked for as Codex asks for an MCP call, never read as a command', () => {
    // codex-acp 2.18.0 asks for Althar's tool as kind `execute`, titled `althar: report_review`: the reader rules once took
    // `althar:` for a command, and the review was handed over without its report (althar-cloud#10).
    const reviewer = script({
      reviewer: [[{ call: 'report_review', asks: 'codex', input: { verdict: 'pass', summary: 'The heading holds.' } }]],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task } = yield* planned('Fix the heading. [lead:commit] [lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex' },
      ])
      yield* until(
        Effect.map((yield* Queries).board(projectId), (board) => board.tasks),
        (cards) => cards[0]?.phase === 'ready',
      )
      played(reviewer)
      assert.deepStrictEqual(
        reviewer.answered.map((one) => [one.call, one.refused]),
        [['report_review', false]],
      )
      // Its own reviewer reported: nobody took the review over, and the round passed on its word.
      const reviews = yield* sql<{ agentId: string; verdict: string | null }>`
        SELECT s.agent_id, json_extract(a.output, '$.verdict') AS verdict FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN provider_sessions s ON s.id = a.provider_session_id JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND n.node_key = 'review' ORDER BY a.admitted_at`
      assert.deepStrictEqual(
        reviews.map((one) => [one.agentId, one.verdict]),
        [['codex', 'pass']],
      )
      assert.lengthOf(yield* saidOf(task.threadId), 0)
      assert.lengthOf(yield* missed, 0)
    }).pipe(Effect.provide(withQueries(':memory:', {}, { each: { codex: { script: reviewer } } })))
  })

  it.live('takes an Antigravity reviewer’s report, asked for as its bridge asks for an MCP call', () => {
    // Its server 1.3.0 asks about every MCP tool, saying which in `_meta.mcp`.
    const reviewer = script({
      reviewer: [[{ call: 'report_review', asks: 'antigravity', input: { verdict: 'pass', summary: 'The heading holds.' } }]],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task } = yield* planned('Fix the heading. [lead:commit] [lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'antigravity' },
      ])
      yield* until(
        Effect.map((yield* Queries).board(projectId), (board) => board.tasks),
        (cards) => cards[0]?.phase === 'ready',
      )
      played(reviewer)
      assert.deepStrictEqual(
        reviewer.answered.map((one) => [one.call, one.refused]),
        [['report_review', false]],
      )
      // Its own reviewer reported: nobody took the review over, and the round passed on its word.
      const reviews = yield* sql<{ agentId: string; verdict: string | null }>`
        SELECT s.agent_id, json_extract(a.output, '$.verdict') AS verdict FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN provider_sessions s ON s.id = a.provider_session_id JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND n.node_key = 'review' ORDER BY a.admitted_at`
      assert.deepStrictEqual(
        reviews.map((one) => [one.agentId, one.verdict]),
        [['antigravity', 'pass']],
      )
      assert.lengthOf(yield* saidOf(task.threadId), 0)
      assert.lengthOf(yield* missed, 0)
    }).pipe(Effect.provide(withQueries(':memory:', {}, { each: { antigravity: { script: reviewer } } })))
  })

  it.live('takes a Codex reviewer’s report after Althar refuses one of its commands: the refusal never ends its turn', () => {
    // Codex offers only its `cancel`, which ends its turn, for most commands: Althar answers `decline`, which its patch of
    // codex-acp takes, and the reviewer carries on to its report. On 9 Dec a refused `sed` ended a review with its `cancel`,
    // and the review was said to be the person's interruption.
    const reviewer = script({
      reviewer: [
        [
          { run: 'touch notes.md', refused: true },
          { call: 'report_review', input: { verdict: 'pass', summary: 'The heading holds.' } },
        ],
        // Codex can't read a refusal's reason in the refused call, so it is told it after its turn.
        [{ say: 'Noted.' }],
      ],
    })
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task } = yield* planned('Fix the heading. [lead:commit] [lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex' },
      ])
      yield* until(
        Effect.map((yield* Queries).board(projectId), (board) => board.tasks),
        (cards) => cards[0]?.phase === 'ready',
      )
      played(reviewer)
      // Refused with the option that carries on: the turn it was refused in went on to its report.
      assert.deepStrictEqual(
        reviewer.answered.map((one) => [one.call, one.refused]),
        [
          ['touch notes.md', true],
          ['report_review', false],
        ],
      )
      assert.strictEqual(reviewer.answered[0]?.answer, 'decline')
      assert.lengthOf(reviewer.given, 2)
      assert.include(reviewer.given[1]?.prompt, "Althar's rules refused this (touch notes.md)")
      const reviews = yield* sql<{ agentId: string; verdict: string | null }>`
        SELECT s.agent_id, json_extract(a.output, '$.verdict') AS verdict FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN provider_sessions s ON s.id = a.provider_session_id JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND n.node_key = 'review' ORDER BY a.admitted_at`
      assert.deepStrictEqual(
        reviews.map((one) => [one.agentId, one.verdict]),
        [['codex', 'pass']],
      )
    }).pipe(Effect.provide(withQueries(':memory:', {}, { each: { codex: { script: reviewer } } })))
  })

  it.live('needs the person, as before, where no other model is free', () =>
    Effect.gen(function* () {
      const { task } = yield* planned('Fix the heading. [lead:finish]', [{ key: 'implement', agentId: 'claude-code' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why, call.agentId, call.tried], ['implement', 'no_report', 'claude-code', undefined])
      // The card says what it last did, not only that it stopped.
      assert.strictEqual(call.detail, "It last said: “Done. Althar's finish_step and report_review aren't among my tools.”")
      assert.deepStrictEqual(
        (yield* missed).map((one) => [one.agentId, one.handedTo]),
        [['claude-code', null]],
      )
      assert.lengthOf(yield* saidOf(task.threadId), 0)
    }).pipe(
      Effect.provide(
        withQueries(
          ':memory:',
          {},
          {
            signedOut: ['codex', 'opencode'],
            each: { 'claude-code': { noReport: true } },
          },
        ),
      ),
    ),
  )

  it.live('needs the person once the model it was handed to ends without its report too: handed on once a round', () =>
    Effect.gen(function* () {
      const { task } = yield* planned('Fix the heading. [lead:finish]', [{ key: 'implement', agentId: 'claude-code' }])
      const call = yield* stuckCall(task.taskId)
      assert.strictEqual(call.why, 'no_report')
      assert.deepStrictEqual(call.tried, ['handed_on'])
      const notes = yield* missed
      assert.lengthOf(notes, 2)
      assert.strictEqual(notes[0]?.agentId, 'claude-code')
      assert.isNotNull(notes[0]?.handedTo)
      assert.strictEqual(notes[1]?.agentId, notes[0]?.handedTo)
      assert.isNull(notes[1]?.handedTo)
    }).pipe(
      Effect.provide(
        withQueries(
          ':memory:',
          {},
          { each: { 'claude-code': { noReport: true }, codex: { noReport: true }, opencode: { noReport: true } } },
        ),
      ),
    ),
  )

  it.live('says only what the agent it was handed to last did, not the refusal of the one before it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const instance = yield* Instance
      const { task } = yield* planned('Fix the heading. [lead:finish]', [{ key: 'implement', agentId: 'claude-code' }])
      yield* stuckCall(task.taskId)
      const [first, second] = yield* sql<{ id: string }>`
        SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at, rowid`
      const [turn] = yield* sql<{ id: string; projectId: string }>`
        SELECT id, project_id FROM turn_deliveries WHERE provider_session_id = ${second?.id ?? ''} ORDER BY requested_at DESC LIMIT 1`
      const [attempt] = yield* sql<{ id: string }>`
        SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} ORDER BY a.attempt_number DESC, a.rowid DESC LIMIT 1`
      const projectId = turn?.projectId ?? ''
      const hex = (n: number) => n.toString(16).padStart(32, '0')
      let made = 0
      /** A call in a session's part of the thread, now; refused for `reason`, where it was. */
      const call = (sessionId: string, callId: string, title: string, status: string, reason?: string) =>
        Effect.gen(function* () {
          const at = new Date().toISOString()
          made += 1
          const [next] = yield* sql<{
            n: number
          }>`SELECT coalesce(max(sequence), 0) + 1 AS n FROM thread_items WHERE thread_id = ${task.threadId}`
          yield* sql`INSERT INTO thread_items ${sql.insert({
            id: `item_${hex(made)}`,
            projectId,
            threadId: task.threadId,
            sequence: next?.n ?? 1,
            kind: 'tool_call',
            providerSessionId: sessionId,
            toolCallId: callId,
            content: JSON.stringify({ title, kind: 'other', status }),
            createdAt: at,
          })}`
          if (reason === undefined) return
          yield* sql`INSERT INTO permission_requests ${sql.insert({
            id: `perm_${hex(made)}`,
            projectId,
            providerSessionId: sessionId,
            toolCallId: callId,
            toolKind: 'other',
            title,
            actionDigest: `digest-${made}`,
            state: 'decided',
            receivedAt: at,
          })}`
          yield* sql`INSERT INTO decisions ${sql.insert({
            id: `dec_${hex(made)}`,
            projectId,
            permissionRequestId: `perm_${hex(made)}`,
            outcome: 'reject',
            scope: 'once',
            reason,
            decidedByActorId: instance.systemId,
            decidedAt: at,
          })}`
        })
      // The first agent's report was refused; the one it was handed to said nothing, and its own call, by the same id, failed.
      yield* call(first?.id ?? '', 'c1', 'althar: finish_step', 'failed', "Althar can't tell what this does, and this role only reads.")
      yield* call(second?.id ?? '', 'c1', 'npm test', 'failed')
      yield* sql`UPDATE thread_items SET undone_at = created_at WHERE provider_session_id = ${second?.id ?? ''} AND kind = 'agent_message'`
      const failed = { attemptId: attempt?.id ?? '', turnId: turn?.id ?? '' }
      assert.strictEqual(yield* lastDone(task.threadId, failed), 'Its last call, npm test, failed.')
      // A real turn with neither a useful last call nor words can still say how it ended.
      yield* sql`UPDATE thread_items SET content = 'null' WHERE provider_session_id = ${second?.id ?? ''} AND kind = 'tool_call'`
      assert.isNull(yield* lastDone(task.threadId, { ...failed, turnId: 'missing' }))
      assert.isNull(yield* lastDone(task.threadId, failed, { failure: ' ', errorClass: 'unknown', stopReason: 'end_turn' }))
      assert.strictEqual(yield* lastDone(task.threadId, failed, { errorClass: 'context_full' }), 'Its context filled up.')
      assert.strictEqual(yield* lastDone(task.threadId, failed, { stopReason: 'max_tokens' }), 'Its output ran out.')
      assert.strictEqual(
        yield* lastDone(task.threadId, { ...failed, attemptId: 'missing' }, { failure: ' API   refused ', errorClass: 'context_full' }),
        'It ended on: API refused.',
      )
      yield* sql`UPDATE thread_items SET content = ${JSON.stringify({ title: '  git status  ' })} WHERE provider_session_id = ${second?.id ?? ''} AND kind = 'tool_call'`
      assert.strictEqual(yield* lastDone(task.threadId, failed), 'Its last call was git status.')
      // Its own refusal, of its own call, is said.
      yield* call(second?.id ?? '', 'c2', 'althar: finish_step', 'failed', 'Refused for this test.')
      assert.strictEqual(yield* lastDone(task.threadId, failed), 'Althar refused its call althar: finish_step: Refused for this test.')
      yield* sql`UPDATE decisions SET reason = '   ' WHERE permission_request_id IN
        (SELECT id FROM permission_requests WHERE provider_session_id = ${second?.id ?? ''} AND tool_call_id = 'c2')`
      yield* sql`UPDATE thread_items SET content = ${JSON.stringify({ title: '  ' })} WHERE provider_session_id = ${second?.id ?? ''} AND tool_call_id = 'c2'`
      assert.strictEqual(yield* lastDone(task.threadId, failed), 'Althar refused a call of its.')
    }).pipe(
      Effect.provide(
        withQueries(
          ':memory:',
          {},
          { each: { 'claude-code': { noReport: true }, codex: { noReport: true }, opencode: { noReport: true } } },
        ),
      ),
    ),
  )

  it.live("hands an automation's run on by itself, and never asks the person", () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const automations = yield* Automations
      const instance = yield* Instance
      const projects = yield* Projects
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const automationId = yield* automations.make({
        projectId: project.projectId as ProjectId,
        definition: {
          name: 'Nightly dependency check',
          prompt: 'Check the dependencies. [lead:finish]',
          schedule: { every: 'week', days: [1, 2, 3, 4, 5], at: '03:00' },
          zone: 'Europe/London',
          lead: { agentId: 'codex', model: null },
          work: { kind: 'task', review: null, end: null },
          allowEverything: true,
          minutes: 45,
          late: 'once',
        },
        on: true,
        actorId: instance.personId,
      })
      yield* automations.runNow(automationId, instance.personId)
      const [ran] = yield* until(
        sql<{
          state: string
          taskId: string | null
        }>`SELECT state, task_id FROM automation_occurrences WHERE automation_id = ${automationId}`,
        (rows) => rows[0]?.state === 'made',
      )
      const [thread] = yield* sql<{ id: string }>`SELECT id FROM threads WHERE task_id = ${ran?.taskId ?? ''} AND kind = 'task'`
      const [said] = yield* saidOf(thread?.id ?? '')
      assert.match(said?.title ?? '', /ended twice without a report/)
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests`, 0)
      assert.deepStrictEqual(
        (yield* missed).map((one) => one.agentId),
        ['codex'],
      )
    }).pipe(
      Effect.provide(
        withQueries(
          ':memory:',
          {},
          {
            each: { codex: { noReport: true } },
            automations: { zone: () => 'Europe/London', tick: Duration.millis(100), settle: Duration.zero, stagger: false },
          },
        ),
      ),
    ),
  )
})

describe('the last words on a missing report', () => {
  it.effect('fits prose on one line and ends long words with an ellipsis', () =>
    Effect.sync(() => {
      assert.strictEqual(clipped('  Agent\n ran\t tests.  ', 30), 'Agent ran tests.')
      assert.strictEqual(clipped('It ran tests, then stopped', 17), 'It ran tests…')
      assert.strictEqual(clipped('checksum0123456789', 10), 'checksum01…')
    }),
  )
})
