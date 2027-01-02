import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from 'node:fs'
import { request } from 'node:http'
import { homedir, tmpdir } from 'node:os'
import { basename, dirname, join } from 'node:path'

import type { ProjectId } from '@althar/domain'
import { SECRET_PLACES } from '@althar/provider-adapters'
import { BUILT, BUILT_SETTLED, scenarios } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../src/store/records/linkSnapshots'
import { RuntimeConfig, type StallOptions } from '../../src/store/instance/config'
import { Coordinator, CoordinatorUnavailable } from '../../src/coordinator/coordinator'
import { coordinatorNews, modelNamer } from '../../src/sessions/briefs/coordinatorNews'
import { NotFound } from '../../src/kit/errors/errors'
import { FollowUps } from '../../src/store/records/followUps'
import { builtAsk } from '../../src/store/artifacts/evidence'
import { Instance } from '../../src/store/instance/instance'
import { setPlansAndReviews } from '../../src/policy/plansAndReviews'
import { Models } from '../../src/agents/models/models'
import { Plans } from '../../src/workflow/plans/plans'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import { Runs } from '../../src/workflow/runs/runs'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { Tasks } from '../../src/workflow/tasks/tasks'
import { addItem } from '../../src/store/threads/threads'
import { KEEP_ALIVE_MS, ToolServer, type ToolAccess } from '../../src/agents/tools/toolServer'
import {
  callTool,
  endTurn,
  fakeSandbox,
  notices,
  repository,
  runtime,
  sessionMetas,
  settle,
  task as newTask,
  turns,
  turnsFor,
  until,
  withWork,
} from '../support/support'
import { knownModels } from '../support/knownModels'

/*
 * The coordinator loop (docs/plans/mvp.md): the person asks the coordinator,
 * it drafts and plans a task, the plan starts when its time comes, the lead
 * implements, another agent reviews, the lead settles, the review looks
 * again, and the task is ready. The fake agent plays each role from markers
 * in what it is told.
 */

const opened = Effect.gen(function* () {
  yield* knownModels
  const projects = yield* Projects
  const coordinator = yield* Coordinator
  const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return { projectId: project.projectId, threadId: yield* coordinator.thread(project.projectId) }
})

const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const coordinator = yield* Coordinator
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
  })

const cardsOf = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

const pick = (record: Record<string, unknown>, keys: ReadonlyArray<string>) => Object.fromEntries(keys.map((key) => [key, record[key]]))

/** What a thread was told of drafts with no plan. */
const told = (threadId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE ${'%no plan, so%'}`,
  )

/** What a turn's end owed, as the store keeps it. */
const owed = (turnId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ state: string; attempts: number }>`
      SELECT state, attempts FROM work_items WHERE kind = 'turn_ended' AND subject_id = ${turnId}`,
  )

/** The runtime with the queries screens read, as the API has it. */
const withQueries = (...args: Parameters<typeof runtime>) => Queries.layer.pipe(Layer.provideMerge(runtime(...args)))

const results = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const rows = yield* sql<{
      content: string
    }>`SELECT content FROM thread_items WHERE thread_id = ${threadId} AND kind = 'step_result' ORDER BY sequence`
    return rows.map((row) => JSON.parse(row.content) as { step: string; verdict?: string; summary: string; built?: string })
  })

describe('the coordinator loop', () => {
  it.live('reads its head alone with the times of its newest turns, for the items the window holds', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* opened
      const queries = yield* Queries
      yield* say(threadId, 'Hello.')
      const whole = yield* until(Effect.orDie(queries.coordinator(projectId)), (read) => (read.turns ?? []).length === 1)
      const head = yield* Effect.orDie(queries.coordinator(projectId, { limit: 0 }))
      assert.deepStrictEqual(head.items, [])
      assert.deepStrictEqual(head.turns, whole.turns)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('plans a task that runs Implement, then Review, settling and checking the fixes until they pass', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]')

      // The plan shows as a card, then starts on its own when its time comes.
      const [planned] = yield* until(cardsOf(projectId), (cards) => cards.length === 1 && cards[0]?.plan != null)
      assert.strictEqual(planned?.title, 'Add a retry')
      assert.deepStrictEqual(
        planned?.plan?.steps.map((step) => [step.key, step.agentId]),
        [
          ['implement', 'claude-code'],
          ['review', 'codex'],
        ],
      )
      assert.strictEqual(planned?.plan?.reason, 'It knows the code.')
      // The task keeps what the person said it from, in their words, for its thread to open with and its lead to read.
      const [kept] = yield* sql<{ request: string | null }>`SELECT request FROM tasks`
      assert.strictEqual(kept?.request, 'Add a retry. [coordinator:plan] [lead:finish] [lead:edit] [review:findings]')
      const [ready] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      const [briefed] = yield* sql<{ prompt: string }>`
        SELECT d.prompt FROM turn_deliveries d WHERE d.thread_id = ${ready?.threadId ?? ''} ORDER BY d.requested_at LIMIT 1`
      assert.include(briefed?.prompt, 'What the person asked for, in their words:\n\nAdd a retry. [coordinator:plan]')
      assert.deepStrictEqual([ready?.summary, ready?.lead, ready?.startedAt !== null], ['Fixed the heading.', 'claude-code', true])

      // A turn of the lead's starts and ends the card's work under way, and says so both times: a step reports mid-turn.
      const touches = Effect.map(
        sql<{ revision: number }>`SELECT revision FROM thread_items WHERE kind = 'task' AND thread_id = ${threadId}`,
        (rows) => rows[0]?.revision ?? 0,
      )
      const before = yield* touches
      const sessions = yield* Sessions
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', { body: 'hello' }),
        threadId: ready?.threadId ?? '',
        body: 'hello',
        disposition: 'after_current',
      })
      yield* until(
        Effect.map(touches, (revision) => (revision >= before + 2 ? [revision] : [])),
        (rows) => rows.length === 1,
      )
      // Other touches of the card count too, so the turn is over only once its delivery ended.
      yield* until(
        turns(ready?.threadId ?? ''),
        (rows) =>
          rows.some((row) => row.prompt?.includes('hello') === true) && rows.every((row) => !['pending', 'delivered'].includes(row.state)),
      )
      // What the person said is a turn, not a round (a task is a conversation plus parts): no run opens, and the task is ready as it was.
      assert.lengthOf(yield* sql<{ state: string }>`SELECT state FROM runs WHERE plan_id IS NULL`, 0)
      assert.strictEqual((yield* cardsOf(projectId))[0]?.phase, 'ready')

      // Implement, a review with a finding, the lead settling it, and a check of the fix that passes.
      const steps = yield* results(ready?.threadId ?? '')
      assert.deepStrictEqual(
        steps.map((step) => [step.step, step.verdict ?? null, step.summary]),
        [
          ['implement', null, 'Did the task.'],
          ['review', 'changes_requested', 'The heading needs fixing.'],
          ['settle', null, 'Fixed the heading.'],
          ['review', 'pass', 'The change holds.'],
        ],
      )
      // What the task built, said finishing, and said again by the settling that changed the work.
      assert.deepStrictEqual(
        steps.flatMap((step) => (step.built === undefined ? [] : [[step.step, step.built]])),
        [
          ['implement', BUILT],
          ['settle', BUILT_SETTLED],
        ],
      )
      const nodes = yield* sql<{ nodeKey: string; iteration: number; state: string }>`
        SELECT node_key, iteration, state FROM nodes ORDER BY created_at, iteration`
      assert.deepStrictEqual(
        nodes.map((node) => [node.nodeKey, node.iteration, node.state]),
        [
          ['implement', 0, 'succeeded'],
          ['review', 0, 'succeeded'],
          ['settle', 0, 'succeeded'],
          ['review', 1, 'succeeded'],
        ],
      )
      // The lead said what became of the finding, and the record keeps it with the settling that did it.
      const [finding] = yield* sql<{ severity: string; claim: string; state: string; settled: number }>`
        SELECT severity, claim, state, settled_in_attempt_id IS NOT NULL AS settled FROM findings`
      assert.deepStrictEqual({ ...finding }, { severity: 'major', claim: 'The heading is wrong.', state: 'fixed', settled: 1 })
      const [run] = yield* sql<{ state: string }>`SELECT state FROM runs WHERE plan_id IS NOT NULL`
      assert.strictEqual(run?.state, 'succeeded')
      // Each round read a copy of the work as it stood, and the record keeps which code that was; the lead's branch is untouched.
      const snapshots = yield* sql<{ commitSha: string; nodeKey: string }>`
        SELECT s.commit_sha, n.node_key FROM folder_snapshots s JOIN node_attempts a ON a.id = s.node_attempt_id
        JOIN nodes n ON n.id = a.node_id ORDER BY s.taken_at`
      assert.deepStrictEqual(
        snapshots.map((snapshot) => snapshot.nodeKey),
        ['review', 'review'],
      )
      const [folder] = yield* sql<{ path: string; baseCommit: string }>`SELECT path, base_commit FROM folders`
      // Beside the task's folder, not in it: `<project>/.review/<task>/<repository>`.
      const taskFolder = dirname(folder?.path ?? '')
      const copy = join(dirname(taskFolder), '.review', basename(taskFolder), basename(folder?.path ?? ''))
      const head = (cwd: string) => execFileSync('git', ['rev-parse', 'HEAD'], { cwd }).toString().trim()
      assert.strictEqual(head(copy), snapshots.at(-1)?.commitSha)
      // Althar commits nothing on the lead's branch: what is there, the lead committed.
      assert.deepStrictEqual(
        execFileSync('git', ['log', '--format=%an %s', `${folder?.baseCommit}..HEAD`], { cwd: folder?.path })
          .toString()
          .trim()
          .split('\n'),
        ['Fake Settle the review', 'Fake Change it'],
      )
      assert.isTrue(existsSync(join(copy, 'settled.txt')))
      // The task was drafted by the coordinator, as the record says.
      const [author] = yield* sql<{ kind: string; agentId: string }>`
        SELECT a.kind, a.agent_id FROM tasks k JOIN actors a ON a.id = k.created_by_actor_id`
      assert.deepStrictEqual({ ...author }, { kind: 'agent', agentId: 'coordinator' })

      // The coordinator reads what came of it.
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      assert.strictEqual(yield* callTool(access, 'list_tasks', {}), '- add-a-retry: Add a retry (ready, led by Fake claude-code)')
      const task = yield* callTool(access, 'read_task', { task: 'add-a-retry' })
      // Its pull request, as last seen: a merged one finishes a done task, whatever its last run said; an open one on no known host says so.
      const [taskRow] = yield* sql<{ id: string; projectId: string }>`SELECT id, project_id FROM tasks WHERE slug = 'add-a-retry'`
      const at = new Date().toISOString()
      const change = (state: string, snapshot: Record<string, unknown> = {}) =>
        sql`UPDATE external_links SET ${sql.update(snapshotColumns({ number: 106, title: 'Add a retry', url: 'https://github.com/acme/app/pull/106', state, draft: false, words: {}, repository: ['acme', 'app'], ...snapshot }))} WHERE task_id = ${taskRow?.id ?? ''}`
      yield* sql`INSERT INTO external_links ${sql.insert({
        id: `xlink_${'2'.repeat(32)}`,
        projectId: taskRow?.projectId ?? '',
        taskId: taskRow?.id ?? '',
        connectionId: null,
        product: 'github',
        kind: 'change',
        externalId: '106',
        ref: '106',
        key: '106',
        url: 'https://github.com/acme/app/pull/106',
        snapshot: '{}',
        createdAt: at,
        updatedAt: at,
      })}`
      yield* change('open', { draft: true })
      assert.match(
        yield* callTool(access, 'list_tasks', {}),
        /\(ready, led by Fake claude-code\) — PR #106 draft, as last seen \(its host is not known\)/,
      )
      yield* change('merged')
      yield* sql`UPDATE tasks SET state = 'done' WHERE id = ${taskRow?.id ?? ''}`
      assert.strictEqual(
        yield* callTool(access, 'list_tasks', {}),
        '- add-a-retry: Add a retry (finished, merged, led by Fake claude-code) — PR #106 merged',
      )
      const finished = yield* callTool(access, 'read_task', { task: 'add-a-retry' })
      assert.match(finished, /Pull request:\nPR #106 merged: Add a retry\nURL: https:\/\/github\.com\/acme\/app\/pull\/106\nMerged/)
      assert.match(finished, /The task is finished \(merged\): nothing waits on the person\./)
      yield* change('closed')
      yield* sql`UPDATE tasks SET state = 'open' WHERE id = ${taskRow?.id ?? ''}`
      // Closed on a host Althar can't tell, it may have been reopened: not finished.
      assert.match(
        yield* callTool(access, 'list_tasks', {}),
        /\(ready, led by .*\) — PR #106 closed, as last seen \(its host is not known\)/,
      )
      yield* sql`DELETE FROM external_links WHERE task_id = ${taskRow?.id ?? ''}`
      assert.match(task, /Branch \S+, in \S+\./)
      // What it built, as it now stands, before the rounds that got it there.
      assert.include(task, `What it built, as its lead says it now stands:\n${BUILT_SETTLED}`)
      assert.isBelow(task.indexOf(BUILT_SETTLED), task.indexOf('implement: Did the task.'))
      assert.match(task, /review \(changes_requested\): The heading needs fixing\.\n\nsettle: Fixed the heading\./)
      assert.match(yield* callTool(access, 'read_thread', { task: 'add-a-retry' }), /\[review, pass\] The change holds\./)
      assert.match(yield* callTool(access, 'propose_plan', { task: 'add-a-retry', lead: { agent: 'codex' } }), /has started already/)
      assert.match(yield* callTool(access, 'message_lead', { task: 'add-a-retry', message: 'Stop.', now: true }), /^Passed on/)
      // Its plan done, a lead that changes the work after reports a round of its own (ADR-034), and says again what the task
      // built: without it, Althar asks.
      const [leadSession] = yield* sql<{ id: string }>`
        SELECT id FROM provider_sessions WHERE thread_id = ${ready?.threadId ?? ''} ORDER BY started_at DESC, rowid DESC LIMIT 1`
      const [worktree] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${ready?.taskId ?? ''} LIMIT 1`
      writeFileSync(join(worktree?.path ?? '', 'AGAIN.md'), 'Again.\n')
      execFileSync('git', ['-C', worktree?.path ?? '', 'add', 'AGAIN.md'])
      execFileSync('git', [
        '-C',
        worktree?.path ?? '',
        '-c',
        'user.name=Lead',
        '-c',
        'user.email=lead@example.com',
        'commit',
        '-qm',
        'Again',
      ])
      const lead: ToolAccess = {
        role: 'lead',
        projectId,
        threadId: ready?.threadId ?? '',
        sessionId: leadSession?.id ?? 'none',
        taskId: ready?.taskId ?? null,
      }
      assert.strictEqual(yield* callTool(lead, 'finish_step', { summary: 'Again.' }), builtAsk(false))
      // What the person says to a task goes to its lead, not the coordinator.
      assert.instanceOf(yield* Effect.flip(say(ready?.threadId ?? '', 'Hello')), NotFound)
      // Where its pull requests can't be read just now, the list says nothing of them and the task says so, rather than guessing.
      yield* (yield* Coordinator).reading(() => Effect.succeed(undefined))
      assert.match(yield* callTool(access, 'list_tasks', {}), /^- add-a-retry: Add a retry \([^)]*\)$/)
      assert.match(
        yield* callTool(access, 'read_task', { task: 'add-a-retry' }),
        /\n\nPull request: Althar could not read its state just now\.$/,
      )
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('stops after two rounds when the person set two', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* setPlansAndReviews({ rounds: 2, roundsOut: 'ask' })
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Tighten the types. [coordinator:plan] [lead:finish] [lead:edit] [review:always]')
      const [waiting] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'waiting')
      const [call] = yield* sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE kind = 'stuck'`
      assert.deepStrictEqual(pick(JSON.parse(call?.payload ?? '{}') as Record<string, unknown>, ['step', 'why', 'round']), {
        step: 'review',
        why: 'round_limit',
        round: 2,
      })
      assert.deepStrictEqual(
        (yield* results(waiting?.threadId ?? '')).map((step) => step.step),
        ['implement', 'review', 'settle', 'review', 'settle'],
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(50) }))),
  )

  it.live('goes on to its end after its check when the lead settled every finding, saying the last fixes were not reviewed', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      // The default for when a check reopens what the lead then settles: it goes on.
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Tighten the types. [coordinator:plan] [lead:finish] [lead:edit] [review:always]')
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'stuck'`, 0)
      // The fix checked once, the check reopening it, and the second fix not read again.
      assert.deepStrictEqual(
        (yield* results(card?.threadId ?? '')).map((step) => step.step),
        ['implement', 'review', 'settle', 'review', 'settle'],
      )
      const notices = yield* sql<{ title: string; description: string | null }>`
        SELECT json_extract(content, '$.title') AS title, json_extract(content, '$.description') AS description
        FROM thread_items WHERE thread_id = ${card?.threadId ?? ''} AND kind = 'notice'`
      assert.deepStrictEqual(
        notices.map((notice) => [notice.title, notice.description]).filter(([title]) => /weren’t reviewed/.test(title ?? '')),
        [['Reviewed twice; the last fixes weren’t reviewed.', null]],
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(50) }))),
  )

  it.live('stops after its check with a finding the lead left open', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Tighten the types. [coordinator:plan] [lead:finish] [lead:edit] [lead:leave-open] [review:always]')
      // Checked once and settled again, a finding still open: the person's.
      const [waiting] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'waiting')
      const [call] = yield* sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE kind = 'stuck'`
      const asked = JSON.parse(call?.payload ?? '{}') as Record<string, unknown>
      assert.deepStrictEqual(pick(asked, ['step', 'why', 'round']), { step: 'review', why: 'round_limit', round: 2 })
      assert.isAbove(Number(asked.open), 0)
      assert.isDefined(waiting)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(50) }))),
  )

  it.live('stops at its last round when the lead set a finding aside with no reason, which is no settling', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* setPlansAndReviews({ rounds: 1 })
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Tighten the types. [coordinator:plan] [lead:finish] [lead:edit] [lead:decline-quietly] [review:always]')
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'waiting')
      const [call] = yield* sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE kind = 'stuck'`
      assert.deepStrictEqual(pick(JSON.parse(call?.payload ?? '{}') as Record<string, unknown>, ['why', 'open']), {
        why: 'round_limit',
        open: 2,
      })
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(50) }))),
  )

  it.live('stops after its check for the person, and takes a settling that changes nothing as the last word', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      yield* setPlansAndReviews({ roundsOut: 'ask' })
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Tighten the types. [coordinator:plan] [lead:finish] [lead:edit] [review:always]')
      // Checked once, and settled again with changes no check reads: it needs the person.
      const [waiting] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'waiting')
      const [call] = yield* sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE kind = 'stuck'`
      assert.deepStrictEqual(pick(JSON.parse(call?.payload ?? '{}') as Record<string, unknown>, ['step', 'why', 'round', 'open']), {
        step: 'review',
        why: 'round_limit',
        round: 2,
        open: 0,
      })
      // Accepted as it is, it's ready.
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'abandon' },
      })
      const [first] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(first?.taskId, waiting?.taskId)
      assert.deepStrictEqual(
        (yield* results(first?.threadId ?? '')).map((step) => [step.step, step.verdict ?? null]),
        [
          ['implement', null],
          ['review', 'changes_requested'],
          ['settle', null],
          ['review', 'changes_requested'],
          ['settle', null],
        ],
      )
      // The lead sets the findings aside: nothing changed, so there's nothing new to review.
      yield* say(threadId, 'Rename a file. [coordinator:plan] [lead:finish] [lead:edit] [review:findings] [lead:set-aside]')
      const [second] = yield* until(cardsOf(projectId), (cards) => cards.length === 2 && cards.every((card) => card.phase === 'ready'))
      const later = (yield* cardsOf(projectId)).find((card) => card.taskId !== first?.taskId) ?? second
      assert.deepStrictEqual(
        (yield* results(later?.threadId ?? '')).map((step) => step.step),
        ['implement', 'review', 'settle'],
      )
      const aside = yield* sql<{ state: string; response: string | null }>`
        SELECT f.state, f.response FROM findings f JOIN node_attempts a ON a.id = f.review_attempt_id JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${later?.taskId ?? ''}`
      assert.deepStrictEqual(
        aside.map((row) => [row.state, row.response]),
        [['set_aside', 'It reads as intended.']],
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(50) }))),
  )

  it.live("stops the run when its lead can't start, and replaces a plan proposed again", () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const projects = yield* Projects
      const { projectId } = yield* opened
      const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
      const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
      // A task opened by hand can be planned too.
      const task = yield* projects.createTask({ envelope: yield* Runtime.envelope('task.create', {}), projectId, title: 'Nobody to do it' })
      const propose = (agentId: string, model: string | null) =>
        plans.propose({
          projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
          taskId: task.taskId,
          steps: [{ key: 'implement', agentId, model, skipped: false }],
          reason: null,
          actorId: actor,
        })
      const replaced = yield* propose('codex', 'large')
      const planId = yield* propose('missing', null)
      const states = yield* sql<{ id: string; state: string }>`SELECT id, state FROM task_plans ORDER BY proposed_at`
      assert.deepStrictEqual(
        states.map((plan) => [plan.id, plan.state]),
        [
          [replaced, 'replaced'],
          [planId, 'proposed'],
        ],
      )
      // A plan no longer proposed is past changing, holding or starting.
      yield* plans.change(replaced, [], actor)
      yield* plans.hold(replaced, actor)
      yield* plans.start(replaced, actor)
      assert.strictEqual((yield* cardsOf(projectId)).length, 1)
      // The lead can't start: Implement needs the person, who can hand it to another agent.
      yield* plans.start(planId, actor)
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'waiting')
      assert.strictEqual(card?.plan?.steps[0]?.agentId, 'missing')
      const [call] = yield* sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE kind = 'stuck'`
      assert.deepStrictEqual(pick(JSON.parse(call?.payload ?? '{}') as Record<string, unknown>, ['step', 'why', 'agentId']), {
        step: 'implement',
        why: 'not_installed',
        agentId: 'missing',
      })
      // Handed to Codex, Implement carries on there.
      const runs = yield* Runs
      const answer = {
        envelope: yield* Runtime.envelope('attention.answer', {}),
        attentionId: call?.id ?? '',
        answer: { kind: 'retry', agentId: 'codex' },
      } as const
      yield* runs.answerStuck(answer)
      const [lead] = yield* until(
        sql<{ agentId: string; state: string }>`
          SELECT s.agent_id, a.state FROM provider_sessions s JOIN node_attempts a ON a.provider_session_id = s.id WHERE s.agent_id = 'codex'`,
        (rows) => rows.length === 1,
      )
      assert.deepStrictEqual({ ...lead }, { agentId: 'codex', state: 'running' })
      // Answered once: a second answer finds it closed.
      const closed = yield* Effect.flip(runs.answerStuck(answer))
      assert.strictEqual((closed as { readonly _tag?: string })._tag, 'AttentionClosed')
      // Started again, a plan runs once.
      yield* plans.start(planId, actor)
      yield* runs.run(planId)
      yield* runs.run('pln_missing')
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM runs`)[0]?.n, 1)
      const threadId = yield* (yield* Coordinator).thread(projectId)
      const coordinator: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      assert.match(yield* callTool(coordinator, 'list_tasks'), /nobody-to-do-it: Nobody to do it \(open/)
      assert.instanceOf(yield* Effect.flip(plans.start('pln_missing', actor)), NotFound)
      // A plan with nothing to implement has nothing to run.
      const other = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Empty',
        draft: true,
      })
      const empty = yield* plans.propose({
        projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
        taskId: other.taskId,
        steps: [],
        reason: null,
        actorId: actor,
      })
      yield* plans.start(empty, actor)
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM runs`)[0]?.n, 1)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.minutes(5) }))),
  )

  it.live('starts the lead again to settle, when it had stopped', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const projects = yield* Projects
      const sessions = yield* Sessions
      const { projectId } = yield* opened
      const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
      const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
      const task = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId,
        title: 'Settle later [lead:finish] [lead:edit] [review:wait]',
        draft: true,
      })
      const planId = yield* plans.propose({
        projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
        taskId: task.taskId,
        steps: [
          { key: 'implement', agentId: 'claude-code', model: 'large', effort: 'high', skipped: false },
          { key: 'review', agentId: 'codex', model: null, effort: 'low', skipped: false },
        ],
        reason: null,
        actorId: actor,
      })
      yield* plans.start(planId, actor)
      // The review is under way, its reviewer at work until the test reports for it (`[review:wait]`: one that ended its
      // turn without its report would be reminded, then handed on, racing the report), and the lead has stopped.
      const reviewing = (iteration: number) =>
        until(
          sql<{ id: string }>`
            SELECT a.id FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            WHERE n.node_key = 'review' AND n.iteration = ${iteration} AND a.state = 'running'`,
          (rows) => rows.length === 1,
        )
      yield* reviewing(0)
      yield* sessions.stop(task.threadId)
      yield* until(
        Effect.map(sessions.running(task.threadId), (running) => (running._tag === 'None' ? [running] : [])),
        (rows) => rows.length === 1,
      )
      const reviewer: ToolAccess = { role: 'reviewer', projectId, threadId: 'none', sessionId: 'none', taskId: task.taskId }
      assert.match(
        yield* callTool(reviewer, 'report_review', {
          verdict: 'changes_requested',
          summary: 'One thing.',
          findings: [{ severity: 'minor', claim: 'Say why.' }],
        }),
        /^Althar has your review\. The lead settles/,
      )
      // The lead settles, and the review of its fixes passes; its reviewer, at work until then, stops.
      yield* reviewing(1)
      assert.match(yield* callTool(reviewer, 'report_review', { verdict: 'pass', summary: 'The change holds.' }), /The change passes/)
      const [reviewThread] = yield* sql<{ id: string }>`
        SELECT id FROM threads WHERE task_id = ${task.taskId} AND kind = 'step' AND node_key = 'review'`
      yield* sessions.stop(reviewThread?.id ?? '')
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.deepStrictEqual(
        (yield* results(card?.threadId ?? '')).map((step) => step.step),
        ['implement', 'review', 'settle', 'review'],
      )
      const leads = yield* sql<{ model: string | null; effort: string | null }>`
        SELECT model, effort FROM provider_sessions WHERE thread_id = ${task.threadId}`
      assert.deepStrictEqual(
        leads.map((lead) => [lead.model, lead.effort]),
        [
          ['large', 'high'],
          ['large', 'high'],
        ],
      )
      // Each review ran at the effort the plan gave it.
      const reviewers = yield* sql<{ effort: string | null }>`
        SELECT effort FROM provider_sessions WHERE agent_id = 'codex' AND project_id = ${projectId}`
      assert.isNotEmpty(reviewers)
      assert.isTrue(reviewers.every((reviewer) => reviewer.effort === 'low'))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('plans a step at the effort the coordinator picks, which its card shows and its lead starts at', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const models = yield* Models
      const { projectId, threadId } = yield* opened
      // Once each agent has said what its models offer.
      yield* models.catalog
      yield* until(models.catalog, (all) => all.every((agent) => !agent.probing))
      yield* say(threadId, 'Rework the cache. [coordinator:plan-effort] [coordinator:plan-no-review] [lead:finish]')
      const [card] = yield* until(cardsOf(projectId), (cards) => cards.length === 1 && cards[0]?.plan != null)
      assert.deepStrictEqual(card?.plan?.steps, [
        { key: 'implement', agentId: 'claude-code', model: 'large', effort: 'high', skipped: false },
      ])
      // Its countdown over, its lead starts at it: what it is on is recorded once it has started.
      const [lead] = yield* until(
        sql<{ effort: string | null }>`
          SELECT s.effort FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.kind = 'task' AND s.state <> 'starting'`,
        (rows) => rows.length === 1,
      )
      assert.strictEqual(lead?.effort, 'high')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('holds, changes and starts a plan when the person says', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const { projectId, threadId } = yield* opened
      const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
      const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
      yield* say(threadId, 'Something small. [coordinator:plan-no-review] [lead:finish]')
      const [card] = yield* until(cardsOf(projectId), (cards) => cards.length === 1 && cards[0]?.plan != null)
      const planId = card?.plan?.id ?? ''
      assert.deepStrictEqual(
        card?.plan?.steps.map((step) => step.key),
        ['implement'],
      )
      yield* plans.hold(planId, actor)
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'held')
      yield* plans.change(planId, [{ key: 'implement', agentId: 'codex', model: 'large', skipped: false }], actor)
      const [changed] = yield* cardsOf(projectId)
      assert.strictEqual(changed?.plan?.steps[0]?.agentId, 'codex')
      // Before any agent starts on it, its task is led by the plan's lead, on the plan's model, not by nobody.
      const queries = yield* Queries
      assert.deepStrictEqual((yield* Effect.orDie(queries.thread(changed?.threadId ?? '', {}))).task.lead, {
        agentId: 'codex',
        model: 'large',
        account: null,
      })
      // Held, it doesn't start on its own.
      yield* Effect.sleep('600 millis')
      assert.strictEqual((yield* cardsOf(projectId))[0]?.phase, 'held')
      // Started twice at once, as when the person presses Start as the countdown ends, it runs once.
      yield* Effect.all([plans.start(planId, actor), plans.start(planId, actor)], { concurrency: 'unbounded' })
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM runs`)[0]?.n, 1)
      const [lead] = yield* until(
        sql<{ agentId: string }>`SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.kind = 'task'`,
        (rows) => rows.length === 1,
      )
      assert.strictEqual(lead?.agentId, 'codex')
      // With no review, the lead's summary makes it ready.
      const [ready] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(ready?.summary, 'Did the task.')

      // The coordinator hears what became of its plan before the person's next words, once, and speaks of it as it is.
      const told = (body: string) =>
        until(
          sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${threadId} AND prompt LIKE ${`%${body}%`}`,
          (rows) => rows.length === 1,
        )
      yield* say(threadId, 'How did it go?')
      const [heard] = yield* told('How did it go?')
      assert.match(heard?.prompt ?? '', /^Since you last spoke, in Althar:\n- something-small \(Something small\): /)
      assert.match(
        heard?.prompt ?? '',
        /The person changed its plan: you proposed .+ leads, no review\. Now Large leads, no review\. It has started\./,
      )
      assert.match(heard?.prompt ?? '', /\n\nHow did it go\?$/)
      yield* say(threadId, 'Thanks.')
      const [after] = yield* told('Thanks.')
      assert.notInclude(after?.prompt, 'Since you last spoke')
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.seconds(30) }))),
  )

  it.live('tells the coordinator of a change recorded after its last turn, by the record’s order, whatever its clock says', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const { projectId, threadId } = yield* opened
      const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
      const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
      yield* say(threadId, 'Something small. [coordinator:plan-no-review] [lead:finish]')
      const [card] = yield* until(cardsOf(projectId), (cards) => cards.length === 1 && cards[0]?.plan != null)
      const planId = card?.plan?.id ?? ''
      yield* plans.hold(planId, actor)
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'held')
      // Wait until its turn is over, so the change comes after it in the record.
      yield* until(
        sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId} AND state IN ('pending', 'delivered')`,
        (rows) => rows.length === 0,
      )
      yield* plans.change(planId, [{ key: 'implement', agentId: 'codex', model: 'large', skipped: false }], actor)
      // Recorded after the turn, but stamped before it: as when a change lands while the turn is being recorded.
      yield* sql`UPDATE record_events SET occurred_at = '2020-01-01T00:00:00.000Z' WHERE type IN ('task_plan.changed', 'task_plan.held')`
      yield* say(threadId, 'Where is it?')
      const [heard] = yield* until(
        sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${threadId} AND prompt LIKE '%Where is it?%'`,
        (rows) => rows.length === 1,
      )
      assert.match(
        heard?.prompt ?? '',
        /The person changed its plan: you proposed .+ leads, no review\. Now Large leads, no review\. The person is holding it/,
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.seconds(30) }))),
  )

  it.live('holds what came due while Althar was closed', () =>
    Effect.gen(function* () {
      const file = join(mkdtempSync(join(tmpdir(), 'althar-plans-')), 'althar.sqlite')
      const projectId = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { projectId: id, threadId } = yield* opened
        yield* say(threadId, 'Later. [coordinator:plan]')
        yield* until(cardsOf(id), (cards) => cards.length === 1 && cards[0]?.plan != null)
        // As if Althar had closed before its time came.
        yield* sql`UPDATE task_plans SET starts_at = '2020-01-01T00:00:00.000Z'`
        return id
      }).pipe(Effect.provide(withQueries(file, undefined, { countdown: Duration.minutes(5) })))
      const card = yield* Effect.gen(function* () {
        return yield* cardsOf(projectId)
      }).pipe(Effect.provide(withQueries(file)))
      assert.strictEqual(card[0]?.phase, 'held')
    }),
  )

  it.live("says when the coordinator's agent isn't signed in", () =>
    Effect.gen(function* () {
      const coordinator = yield* Coordinator
      const { projectId, threadId } = yield* opened
      const suggested = yield* coordinator.suggested(projectId)
      assert.deepStrictEqual(
        { ...suggested },
        { agentId: 'claude-code', agentName: 'Fake claude-code', model: null, effort: null, available: false },
      )
      const refused = yield* Effect.flip(say(threadId, 'Hello'))
      assert.instanceOf(refused, CoordinatorUnavailable)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { signedOut: ['claude-code'] }))),
  )
})

/** A task planned by hand and started: its lead, and a review when given one. */
const planned = (
  title: string,
  description: string,
  steps: ReadonlyArray<{ key: 'implement' | 'review'; agentId: string; model?: string }>,
) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const plans = yield* Plans
    const projects = yield* Projects
    const { projectId } = yield* opened
    const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
    const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId,
      title,
      description: withWork(
        description,
        steps.some((step) => step.key === 'review'),
      ),
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
      taskId: task.taskId,
      steps: steps.map((step) => ({ ...step, model: step.model ?? null, skipped: false })),
      reason: null,
      actorId: actor,
    })
    yield* plans.start(planId, actor)
    return { projectId, task }
  })

/** The task's open call for a step that needs the person, as its payload says. */
const stuckCall = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [call] = yield* until(
      sql<{
        id: string
        payload: string
      }>`SELECT id, payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'`,
      (rows) => rows.length === 1,
    )
    return { id: call?.id ?? '', ...(JSON.parse(call?.payload ?? '{}') as { step: string; why: string; agentId: string | null }) }
  })

const answer = (
  attentionId: string,
  reply:
    | { readonly kind: 'tell'; readonly note: string }
    | { readonly kind: 'retry'; readonly agentId: string }
    | { readonly kind: 'abandon' },
) =>
  Effect.gen(function* () {
    const runs = yield* Runs
    yield* runs.answerStuck({ envelope: yield* Runtime.envelope('attention.answer', {}), attentionId, answer: reply })
  })

describe('what the coordinator hears of its plans', () => {
  it.live('says, once each, what the person changed, held, started or declined, and how each plan stands now', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const projects = yield* Projects
      const tasks = yield* Tasks
      const instance = yield* Instance
      const { projectId, threadId } = yield* opened
      const person = instance.personId
      const coordinator = instance.coordinatorId
      // It has spoken once: what it hears is what came after. Its turn is over, not only not yet begun.
      yield* say(threadId, 'Hello.')
      yield* until(
        sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`,
        (rows) => rows.length > 0 && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
      )
      const draft = (title: string) =>
        Effect.map(
          Effect.flatMap(Runtime.envelope('task.create', { title }), (envelope) =>
            projects.createTask({ envelope, projectId, title, draft: true }),
          ),
          (created) => created.taskId,
        )
      const propose = (taskId: string, input: Partial<Parameters<typeof plans.propose>[0]>) =>
        plans.propose({
          projectId: projectId as Parameters<typeof plans.propose>[0]['projectId'],
          taskId,
          steps: [{ key: 'implement', agentId: 'claude-code', model: 'small', effort: 'high', skipped: false }],
          reason: null,
          actorId: coordinator,
          held: true,
          ...input,
        })

      // Proposed by the coordinator with a review and a draft pull request; the person makes it Codex alone, ready for review, and holds it.
      const retry = yield* draft('Retry the checkout call')
      const retryPlan = yield* propose(retry, {
        steps: [
          { key: 'implement', agentId: 'claude-code', model: 'small', effort: 'high', skipped: false },
          { key: 'review', agentId: 'codex', model: null, skipped: false },
        ],
        end: 'draft',
      })
      yield* plans.change(
        retryPlan,
        [
          { key: 'implement', agentId: 'codex', model: 'large', skipped: false },
          { key: 'review', agentId: 'codex', model: null, skipped: true },
        ],
        person,
        'ready',
      )
      // The person's own plan, its branch pushed, changed to end on its branch, and started.
      const docs = yield* draft('Fix the docs')
      const docsPlan = yield* propose(docs, { actorId: person, end: 'none' })
      yield* plans.change(docsPlan, [{ key: 'implement', agentId: 'claude-code', model: 'small', skipped: false }], person, null)
      yield* plans.start(docsPlan, person)
      // Declined, its task abandoned before it started.
      const bump = yield* draft('Bump the SDK')
      yield* propose(bump, {})
      yield* tasks.abandon({ envelope: yield* Runtime.envelope('task.abandon', { bump }), taskId: bump })
      // Held, then proposed again: the plan it replaced says nothing.
      const tidy = yield* draft('Tidy the logs')
      const replaced = yield* propose(tidy, {})
      yield* plans.change(replaced, [{ key: 'implement', agentId: 'codex', model: null, skipped: false }], person)
      yield* propose(tidy, {})
      // Waiting out its countdown: changed by the coordinator alone, nothing to say; by the person, a model its agent doesn't name, and no word of a hold.
      const quiet = yield* draft('Quiet one')
      const quietPlan = yield* propose(quiet, { held: false, startsIn: Duration.minutes(5) })
      yield* plans.change(quietPlan, [{ key: 'implement', agentId: 'codex', model: 'large', skipped: false }], coordinator)
      const counting = yield* draft('Counting down')
      const countingPlan = yield* propose(counting, { held: false, startsIn: Duration.minutes(5) })
      yield* plans.change(countingPlan, [{ key: 'implement', agentId: 'codex', model: 'mystery-9', skipped: false }], person)
      // Only its effort changed: said, before and now. Only its ending changed: the effort, the same, isn't.
      const harder = yield* draft('Think less')
      const harderPlan = yield* propose(harder, {})
      yield* plans.change(harderPlan, [{ key: 'implement', agentId: 'claude-code', model: 'small', effort: 'low', skipped: false }], person)
      const pushed = yield* draft('Push it')
      const pushedPlan = yield* propose(pushed, { end: 'draft' })
      yield* plans.change(
        pushedPlan,
        [{ key: 'implement', agentId: 'claude-code', model: 'small', effort: 'high', skipped: false }],
        person,
        'none',
      )
      // Started, then abandoned; and started, its work since merged.
      const spike = yield* draft('Spike the cache')
      const spikePlan = yield* propose(spike, {})
      yield* plans.start(spikePlan, person)
      yield* until(sql<{ id: string }>`SELECT id FROM runs WHERE plan_id = ${spikePlan}`, (rows) => rows.length === 1)
      yield* tasks.abandon({ envelope: yield* Runtime.envelope('task.abandon', { spike }), taskId: spike })
      const merged = yield* draft('Ship the banner')
      const mergedPlan = yield* propose(merged, {})
      yield* plans.start(mergedPlan, person)
      yield* sql`UPDATE tasks SET state = 'done' WHERE id = ${merged}`

      const news = (yield* coordinatorNews(threadId, projectId, yield* modelNamer)) ?? ''
      assert.match(news, /^Since you last spoke, in Althar:\n/)
      assert.match(
        news,
        /- retry-the-checkout-call \(Retry the checkout call\): The person changed its plan: you proposed Claude Small \(effort high\) leads, .+ reviews, and it ends as a draft pull request\. Now Large \(default effort\) leads, no review, and it ends as a pull request ready for review\. The person is holding it: it waits until they start it\./,
      )
      assert.match(
        news,
        /- fix-the-docs \(Fix the docs\): The person changed its plan: it was Claude Small \(effort high\) leads, no review, and it ends with its branch pushed\. Now Claude Small \(default effort\) leads, no review, and it ends on its branch, with nothing sent to the host\. It has started\./,
      )
      assert.include(news, '- bump-the-sdk (Bump the SDK): It was declined: it won’t run.')
      assert.notInclude(news, 'Tidy the logs')
      assert.notInclude(news, 'Quiet one')
      assert.match(
        news,
        /- counting-down \(Counting down\): The person changed its plan: you proposed .+\. Now mystery-9 \(default effort\) leads, no review\.\n/,
      )
      assert.include(
        news,
        '- think-less (Think less): The person changed its plan: you proposed Claude Small (effort high) leads, no review. Now Claude Small (effort low) leads, no review. The person is holding it: it waits until they start it.',
      )
      assert.include(
        news,
        '- push-it (Push it): The person changed its plan: you proposed Claude Small leads, no review, and it ends as a draft pull request. Now Claude Small leads, no review, and it ends with its branch pushed.',
      )
      assert.include(news, '- spike-the-cache (Spike the cache): It started, and the person abandoned it.')
      assert.include(news, '- ship-the-banner (Ship the banner): It has started and is done.')
      assert.match(news, /Speak of these plans as they are now, not as they were proposed\.$/)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.seconds(30) }))),
  )

  it.live('has nothing to say before it has spoken, or when nothing changed', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* opened
      const named = yield* modelNamer
      assert.isNull(yield* coordinatorNews(threadId, projectId, named))
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('the coordinator’s edges', () => {
  it.live('has no thread for a project that isn’t there', () =>
    Effect.gen(function* () {
      const coordinator = yield* Coordinator
      assert.instanceOf(yield* Effect.flip(coordinator.thread('prj_none')), NotFound)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('says so where it can’t read how a task’s pull request stands, and reads a step that reported little', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const coordinator = yield* Coordinator
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      yield* coordinator.reading(() => Effect.succeed(undefined))
      yield* callTool(access, 'draft_task', { title: 'Add a retry' })
      assert.strictEqual(yield* callTool(access, 'list_tasks', {}), '- add-a-retry: Add a retry (drafted, no plan yet (call propose_plan))')
      const [thread] = yield* sql<{ id: string }>`
        SELECT t.id FROM threads t JOIN tasks k ON k.id = t.task_id WHERE k.slug = 'add-a-retry' AND t.kind = 'task'`
      yield* addItem({ projectId: projectId as Parameters<typeof addItem>[0]['projectId'], threadId: thread?.id ?? '' }, 'step_result', {})
      const read = yield* callTool(access, 'read_task', { task: 'add-a-retry' })
      assert.include(read, 'Where it stands: drafted, no plan yet (call propose_plan). It has no plan, so nothing starts it.')
      assert.include(read, '\n\nstep: \n\n')
      assert.match(read, /Pull request: Althar could not read its state just now\.$/)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('keeps what Althar tells it quietly while its agent can’t start', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const coordinator = yield* Coordinator
      const { threadId } = yield* opened
      const body = 'The person answered: yes.'
      const envelope = yield* Runtime.envelope('thread.send', { body })
      const refused = yield* Effect.flip(coordinator.say({ envelope, threadId, body, disposition: 'after_current', quiet: true }))
      assert.instanceOf(refused, CoordinatorUnavailable)
      assert.lengthOf(yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body = ${body}`, 1)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { signedOut: ['claude-code'] }))),
  )

  it.live('tells the coordinator, as its turn ends, of a draft it made that has no plan, once, and of none that has one', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      // Each turn's end, and all that follows from it.
      let ends = 0
      const ended = (state: string) => Effect.andThen(endTurn({ threadId, turnId: `turn-${(ends += 1)}`, state }), settle())
      const told = () =>
        sql<{
          body: string
        }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE ${'%has no plan%'} OR body LIKE ${'%have no plan%'}`
      yield* callTool(access, 'draft_task', { title: 'Plan me' })
      yield* callTool(access, 'draft_task', { title: 'Plan me too' })
      yield* callTool(access, 'propose_plan', { task: 'plan-me-too', lead: { agent: 'codex', model: 'large' } })
      // A turn the person stopped tells it nothing, and forgets the drafts.
      yield* ended('interrupted')
      assert.lengthOf(yield* told(), 0)
      yield* callTool(access, 'draft_task', { title: 'Plan me again' })
      yield* callTool(access, 'propose_plan', { task: 'plan-me-again', lead: { agent: 'codex', model: 'large' } })
      yield* callTool(access, 'draft_task', { title: 'Never planned' })
      yield* ended('completed')
      const [news, ...more] = yield* told()
      assert.lengthOf(more, 0)
      assert.include(news?.body ?? '', 'never-planned is a draft that has no plan')
      assert.notInclude(news?.body ?? '', 'plan-me-again')
      assert.include(news?.body ?? '', 'Call propose_plan')
      // Told once: a later turn that drafted nothing says nothing.
      yield* ended('completed')
      assert.lengthOf(yield* told(), 1)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { signedOut: ['claude-code'] }))),
  )

  it.live('tells the coordinator of the drafts its turn made as it ends, not of the next turn’s, though they came first', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const { access, turn } = yield* turnsFor({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null })
      const delivered = Effect.map(
        sql<{ id: string }>`SELECT id FROM turn_deliveries WHERE thread_id = ${threadId} AND state = 'delivered'`,
        ([one]) => one?.id ?? assert.fail('no turn'),
      )
      const told = () => sql<{ body: string }>`SELECT body FROM user_inputs WHERE thread_id = ${threadId} AND body LIKE ${'%no plan, so%'}`
      // A turn drafts a task and never plans it; the next drafts another, and only then does what follows the first's end
      // come, as where it waits behind what came before it.
      yield* turn('Add a retry.')
      const first = yield* delivered
      yield* callTool(access, 'draft_task', { title: 'First draft' })
      yield* turn('And a timeout.')
      const second = yield* delivered
      yield* callTool(access, 'draft_task', { title: 'Second draft' })
      // Its turns played here are over, its session too, though what follows their ends hasn't come: what it is told starts it.
      const now = new Date().toISOString()
      yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${now} WHERE id = ${second}`
      yield* sql`UPDATE provider_sessions SET state = 'completed', ended_at = ${now} WHERE id = ${access.sessionId}`
      yield* endTurn({ threadId, turnId: first, state: 'completed' })
      yield* settle()
      // Told of the first turn's draft alone: the second's plan may still come in its turn.
      const [news, ...more] = yield* told()
      assert.lengthOf(more, 0)
      assert.include(news?.body ?? '', 'first-draft is a draft that has no plan')
      assert.notInclude(news?.body ?? '', 'second-draft')
      // The second turn's end, without its plan: told of its draft then.
      yield* endTurn({ threadId, turnId: second, state: 'completed' })
      yield* settle()
      const all = yield* told()
      assert.lengthOf(all, 2)
      assert.include(all[1]?.body ?? '', 'second-draft is a draft that has no plan')
      assert.notInclude(all[1]?.body ?? '', 'first-draft')
    }).pipe(Effect.provide(withQueries(undefined, undefined, { signedOut: ['claude-code'] }))),
  )

  it.live('tells the coordinator of a draft with no plan, though Althar stopped as its turn ended, once and without starting it', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-unplanned-')), 'althar.sqlite')
    const launch = () => withQueries(file, undefined, { signedOut: ['claude-code'] })
    return Effect.gen(function* () {
      // In a turn on the person's words, the coordinator drafts two tasks and plans one; the turn ends, and Althar stops
      // before what follows from its end.
      const { threadId, turnId } = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const followUps = yield* FollowUps
        const { projectId, threadId } = yield* opened
        const { access, turn } = yield* turnsFor({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null })
        yield* turn('Add a retry, and say what it costs.')
        const [delivery] = yield* sql<{ id: string }>`SELECT id FROM turn_deliveries WHERE thread_id = ${threadId} AND state = 'delivered'`
        const turnId = delivery?.id ?? assert.fail('no turn')
        yield* callTool(access, 'draft_task', { title: 'Plan me' })
        yield* callTool(access, 'propose_plan', { task: 'plan-me', lead: { agent: 'codex', model: 'large' } })
        yield* callTool(access, 'draft_task', { title: 'Never planned' })
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${new Date().toISOString()} WHERE id = ${turnId}`
        yield* followUps.drop(
          yield* sql.withTransaction(followUps.owe(projectId as ProjectId, { _tag: 'TurnEnded', threadId, turnId, state: 'completed' })),
        )
        assert.lengthOf(yield* told(threadId), 0)
        return { threadId, turnId }
      }).pipe(Effect.provide(launch()))
      // Given again, what it drafted in the turn is read from the store: the news waits for its next turn.
      yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        yield* settle()
        const [news, ...more] = yield* told(threadId)
        assert.lengthOf(more, 0)
        assert.include(news?.body ?? '', 'never-planned is a draft that has no plan')
        assert.notInclude(news?.body ?? '', 'plan-me')
        assert.deepStrictEqual(yield* owed(turnId), [{ state: 'done', attempts: 2 }])
        assert.isTrue(Option.isNone(yield* (yield* Sessions).running(threadId)), 'its agent isn’t started to hear it')
        // As a launch that told it and stopped before it was done.
        yield* sql`UPDATE work_items SET state = 'claimed', claimed_by_instance_id = ${(yield* Instance).id}, lease_expires_at = updated_at
          WHERE subject_id = ${turnId}`
      }).pipe(Effect.provide(launch()))
      // Given once more, it is the same message: told once.
      yield* Effect.gen(function* () {
        yield* settle()
        assert.lengthOf(yield* told(threadId), 1)
        assert.deepStrictEqual(yield* owed(turnId), [{ state: 'done', attempts: 3 }])
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('posts the card of a draft with the draft, once, so a restart before its turn’s end is followed keeps it', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-unplanned-')), 'althar.sqlite')
    const launch = () => withQueries(file, undefined, { signedOut: ['claude-code'] })
    /** The cards in the coordinator's thread for a task, as the store keeps them. */
    const cardItems = (taskId: string) =>
      Effect.flatMap(
        SqlClient.SqlClient,
        (sql) => sql<{ id: string }>`SELECT i.id FROM thread_items i JOIN threads t ON t.id = i.thread_id
          WHERE t.kind = 'coordinator' AND i.kind = 'task' AND i.subject_id = ${taskId}`,
      )
    return Effect.gen(function* () {
      // The coordinator drafts a task and never plans it; its turn ends, and Althar stops before what follows from its end.
      const { projectId, taskId } = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const projects = yield* Projects
        const instance = yield* Instance
        const followUps = yield* FollowUps
        const { projectId, threadId } = yield* opened
        const { access, turn } = yield* turnsFor({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null })
        yield* turn('Add a retry.')
        const [delivery] = yield* sql<{ id: string }>`SELECT id FROM turn_deliveries WHERE thread_id = ${threadId} AND state = 'delivered'`
        const turnId = delivery?.id ?? assert.fail('no turn')
        yield* callTool(access, 'draft_task', { title: 'Never planned' })
        const [task] = yield* sql<{ id: string }>`SELECT id FROM tasks WHERE slug = 'never-planned'`
        const taskId = task?.id ?? assert.fail('no draft')
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${new Date().toISOString()} WHERE id = ${turnId}`
        yield* followUps.drop(
          yield* sql.withTransaction(followUps.owe(projectId as ProjectId, { _tag: 'TurnEnded', threadId, turnId, state: 'completed' })),
        )
        // A draft made as the coordinator's is, by a command given twice, has one card: posted with it.
        const envelope = yield* Runtime.envelope('task.create', {}, undefined, instance.coordinatorId)
        const twice = { envelope, projectId, title: 'Asked twice', draft: true, card: true } as const
        const made = yield* projects.createTask(twice)
        yield* projects.createTask(twice)
        assert.lengthOf(yield* cardItems(made.taskId), 1)
        return { projectId, taskId }
      }).pipe(Effect.provide(launch()))
      // Started again, the draft's card is in the thread, once, saying it has no plan.
      yield* Effect.gen(function* () {
        yield* settle()
        assert.lengthOf(yield* cardItems(taskId), 1)
        const card = (yield* cardsOf(projectId)).find((one) => (one as { taskId?: string }).taskId === taskId)
        assert.isDefined(card)
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('tells a lead nothing of a draft it made, though its turn’s end is given again after a restart', () => {
    const file = join(mkdtempSync(join(tmpdir(), 'althar-unplanned-')), 'althar.sqlite')
    const launch = () => withQueries(file, undefined, { signedOut: ['claude-code'] })
    return Effect.gen(function* () {
      // A lead drafts a task of its own in a turn on the person's words; the turn ends, and Althar stops before what follows.
      const { threadId, turnId } = yield* Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const followUps = yield* FollowUps
        const { project, task } = yield* newTask()
        const { access, turn } = yield* turnsFor({
          role: 'lead',
          projectId: project.projectId,
          threadId: task.threadId,
          sessionId: 'none',
          taskId: task.taskId,
        })
        yield* turn('Split the retry out into a task of its own.')
        const [delivery] = yield* sql<{
          id: string
        }>`SELECT id FROM turn_deliveries WHERE thread_id = ${task.threadId} AND state = 'delivered'`
        const turnId = delivery?.id ?? assert.fail('no turn')
        yield* callTool(access, 'draft_task', { title: 'Split the retry' })
        assert.lengthOf(yield* sql`SELECT id FROM tasks WHERE parent_task_id = ${task.taskId} AND state = 'draft'`, 1)
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${new Date().toISOString()} WHERE id = ${turnId}`
        yield* followUps.drop(
          yield* sql.withTransaction(
            followUps.owe(project.projectId as ProjectId, { _tag: 'TurnEnded', threadId: task.threadId, turnId, state: 'completed' }),
          ),
        )
        return { threadId: task.threadId, turnId }
      }).pipe(Effect.provide(launch()))
      // Given again, it is no coordinator's turn: its lead is told nothing of what it drafted.
      yield* Effect.gen(function* () {
        yield* settle()
        assert.lengthOf(yield* told(threadId), 0)
        assert.deepStrictEqual(yield* owed(turnId), [{ state: 'done', attempts: 2 }])
      }).pipe(Effect.provide(launch()))
    })
  })

  it.live('starts on what Althar tells it quietly, once', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const coordinator = yield* Coordinator
      const { threadId } = yield* opened
      const body = 'The person answered: yes.'
      const envelope = yield* Runtime.envelope('thread.send', { body })
      yield* coordinator.say({ envelope, threadId, body, disposition: 'after_current', quiet: true })
      yield* until(sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${threadId}`, (rows) => rows.length === 1)
      assert.lengthOf(yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${threadId} AND body = ${body}`, 1)
    }).pipe(Effect.provide(withQueries())),
  )
})

describe('a step that needs the person', () => {
  it.live(
    'reminds a lead that ends its turn without reporting once, then, with no other agent free, needs the person, and carries on when told',
    () =>
      Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const { projectId, task } = yield* planned('Quietly', 'Nothing to say.', [{ key: 'implement', agentId: 'claude-code' }])
        const call = yield* stuckCall(task.taskId)
        assert.deepStrictEqual([call.step, call.why, call.agentId], ['implement', 'no_report', 'claude-code'])
        const turns = yield* sql<{
          prompt: string
        }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${task.threadId} ORDER BY requested_at`
        assert.match(turns[1]?.prompt ?? '', /isn't done until you call Althar's finish_step tool/)
        assert.strictEqual((yield* cardsOf(projectId))[0]?.phase, 'waiting')
        // Told what to do, the lead reports, and with no review the task is ready.
        yield* answer(call.id, { kind: 'tell', note: 'You are done: report it. [lead:finish]' })
        const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
        assert.strictEqual(card?.summary, 'Did the task.')
        const [answered] = yield* sql<{ state: string }>`SELECT state FROM attention_requests WHERE id = ${call.id}`
        assert.strictEqual(answered?.state, 'answered')
      }).pipe(Effect.provide(withQueries(undefined, undefined, { perUse: ['codex', 'opencode'] }))),
  )

  it.live('needs the person when the lead goes in the middle of its step, and stops when they abandon it', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { projectId, task } = yield* planned('Long one', '[lead:wait]', [{ key: 'implement', agentId: 'codex' }])
      yield* until(
        Effect.map(sessions.running(task.threadId), (running) => (running._tag === 'Some' && running.value.turnRunning ? [running] : [])),
        (rows) => rows.length === 1,
      )
      // Handed to another agent mid-step, the step carries on there: the old one going isn't the lead going.
      yield* sessions.switchAgent({ threadId: task.threadId, agentId: 'claude-code' })
      yield* Effect.sleep('200 millis')
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM attention_requests WHERE kind = 'stuck'`)[0]?.n, 0)
      yield* sessions.stop(task.threadId)
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['implement', 'session_ended'])
      yield* answer(call.id, { kind: 'abandon' })
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'stopped')
      assert.strictEqual(card?.title, 'Long one')
      const [run] = yield* sql<{ state: string }>`SELECT state FROM runs`
      assert.strictEqual(run?.state, 'cancelled')
      // Stopped with no agent on it, the card says what stopped its lead (the turn was cut short) and when.
      assert.strictEqual(card?.stopped?.by, 'interrupted')
      assert.isTrue((card?.stopped?.at ?? '') > '')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('starts a lead that goes on its own mid-step again, once, and asks nothing when it carries on', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task } = yield* planned('Crashes once', '[lead:gone-once] [lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
      ])
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(card?.summary, 'Did the task.')
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests WHERE kind = 'stuck'`, 0)
      const notices = yield* sql<{ title: string }>`
        SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'`
      assert.include(
        notices.map((notice) => notice.title),
        'Started again after its agent stopped on its own.',
      )
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('needs the person when the lead it started again goes on its own again soon after', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task } = yield* planned('Crashes twice', '[lead:gone-twice] [lead:finish]', [{ key: 'implement', agentId: 'claude-code' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['implement', 'session_ended'])
      // Started again once only: two sessions, the second gone too.
      const sessions = yield* sql<{ id: string }>`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}`
      assert.lengthOf(sessions, 2)
      // Gone, it owes no report: neither turn is reminded of one, which would be its one reminder spent.
      const reminded = yield* sql`SELECT id FROM user_inputs WHERE thread_id = ${task.threadId} AND body LIKE ${"Your step isn't done%"}`
      assert.lengthOf(reminded, 0)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('starts a lead that goes on its own mid-turn after its plan again, once, with what the person said in that turn', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { projectId, task } = yield* planned('Talked to after', '[lead:finish]', [{ key: 'implement', agentId: 'claude-code' }])
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      // Its plan is done; the person talks to its lead, which goes on its own in that turn, as a lost worker run does.
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: 'One more thing. [lead:gone-once]',
      })
      const said = (title: string) =>
        sql<{ title: string }>`
          SELECT json_extract(content, '$.title') AS title FROM thread_items
          WHERE thread_id = ${task.threadId} AND kind = 'notice' AND json_extract(content, '$.title') = ${title}`
      yield* until(said('Started again after its agent stopped on its own.'), (rows) => rows.length === 1)
      // The new session has what the person said in the turn that was lost, and answers it.
      yield* until(
        sql<{ state: string }>`
          SELECT d.state FROM turn_deliveries d JOIN turn_delivery_inputs di ON di.delivery_id = d.id
          JOIN user_inputs i ON i.id = di.user_input_id
          WHERE i.thread_id = ${task.threadId} AND i.body LIKE 'One more thing.%' ORDER BY d.requested_at DESC LIMIT 1`,
        (rows) => rows[0]?.state === 'completed',
      )
      assert.lengthOf(yield* sql`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}`, 2)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('leaves a lead that goes on its own again soon after it was started again so to the person', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { projectId, task } = yield* planned('Talked to, crashes twice', '[lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
      ])
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: task.threadId,
        body: 'One more thing. [lead:gone-twice]',
      })
      // Started again once, and gone again: it waits for the person, as its notice says.
      yield* until(
        sql<{ state: string }>`SELECT state FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at`,
        (rows) => rows.length === 2 && rows.every((row) => row.state === 'lost'),
      )
      yield* Effect.sleep('300 millis')
      assert.lengthOf(yield* sql`SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId}`, 2)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("is stopped, not running, when the lead's turn is interrupted and its session stays", () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { projectId, task } = yield* planned('Cut short', '[lead:wait]', [{ key: 'implement', agentId: 'codex' }])
      yield* until(
        Effect.map(sessions.running(task.threadId), (running) => (running._tag === 'Some' && running.value.turnRunning ? [running] : [])),
        (rows) => rows.length === 1,
      )
      assert.strictEqual((yield* cardsOf(projectId))[0]?.phase, 'running')
      // The window's interrupt: no task.stop, so the session stays attached with its turn over.
      yield* sessions.interrupt(task.threadId)
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'stopped')
      assert.strictEqual(card?.stopped?.by, 'interrupted')
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("reminds a reviewer that doesn't report, then, with no other agent free, needs the person, who tells it to", () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, task } = yield* planned('Looked at', '[lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex' },
      ])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why, call.agentId], ['review', 'no_report', 'codex'])
      // Told, it looks again in a new round, and reports.
      yield* answer(call.id, { kind: 'tell', note: 'Report what you found. [review:pass]' })
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      const attempts = yield* sql<{ state: string }>`
        SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.node_key = 'review' ORDER BY a.admitted_at`
      assert.deepStrictEqual(
        attempts.map((attempt) => attempt.state),
        ['failed', 'succeeded'],
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { perUse: ['claude-code', 'opencode'] }))),
  )

  it.live('starts afresh, review and check, a reviewer that says yes to its step’s model but stays on another', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* setPlansAndReviews({ roundsOut: 'ask' })
      const { task } = yield* planned('Tighten the types', '[lead:finish] [review:always]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex', model: 'large' },
      ])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['review', 'round_limit'])
      // Not kept on a model it wasn't asked for: the review's reviewer and the check's are each a new one, told the step's model again.
      const reviewers = yield* sql<{ model: string | null; state: string }>`
        SELECT s.model, s.state FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND t.node_key = 'review' ORDER BY s.started_at`
      assert.strictEqual(reviewers.length, 2)
      assert.deepStrictEqual(
        reviewers.map((reviewer) => reviewer.model),
        ['small', 'small'],
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(50), each: { codex: { staysOn: ['large'] } } }))),
  )

  it.live('hands a review that never reports to another reviewer, whose round starts afresh', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task } = yield* planned('Looked at again', '[lead:finish]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex' },
      ])
      const call = yield* stuckCall(task.taskId)
      yield* answer(call.id, { kind: 'retry', agentId: 'claude-code' })
      const reviewers = yield* until(
        sql<{ agentId: string; state: string }>`
          SELECT s.agent_id, s.state FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
          WHERE t.kind = 'step' ORDER BY s.started_at`,
        (rows) => rows.length === 2 && rows[0]?.state !== 'active',
      )
      assert.deepStrictEqual(
        reviewers.map((reviewer) => reviewer.agentId),
        ['codex', 'claude-code'],
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { perUse: ['claude-code', 'opencode'] }))),
  )

  it.live('hands a settling that never reports to another agent, with the findings still open', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task } = yield* planned('Settled quietly', '[lead:finish] [review:findings] [lead:settle-quietly]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'codex' },
      ])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['settle', 'no_report'])
      yield* answer(call.id, { kind: 'retry', agentId: 'codex' })
      const [told] = yield* until(
        sql<{ prompt: string }>`
          SELECT d.prompt FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
          WHERE s.agent_id = 'codex' AND d.thread_id = ${task.threadId} AND d.prompt LIKE '%Settle each%'`,
        (rows) => rows.length === 1,
      )
      assert.match(told?.prompt ?? '', /find_[0-9a-f]{32} \[major\] README\.md:1: The heading is wrong\./)
      // A call that isn't there can't be answered.
      const runs = yield* Runs
      const missing = yield* Effect.flip(
        runs.answerStuck({
          envelope: yield* Runtime.envelope('attention.answer', {}),
          attentionId: 'attn_missing',
          answer: { kind: 'abandon' },
        }),
      )
      assert.instanceOf(missing, NotFound)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("needs the person when the reviewer can't start, and reviews with the agent they pick", () =>
    Effect.gen(function* () {
      const { projectId, task } = yield* planned('Checked', '[lead:finish] [review:pass]', [
        { key: 'implement', agentId: 'claude-code' },
        { key: 'review', agentId: 'missing' },
      ])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why, call.agentId], ['review', 'not_installed', 'missing'])
      yield* answer(call.id, { kind: 'retry', agentId: 'codex' })
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      const reviews = (yield* results(task.threadId)).filter((step) => step.step === 'review')
      assert.deepStrictEqual(
        reviews.map((step) => step.verdict),
        ['pass'],
      )
    }).pipe(Effect.provide(withQueries())),
  )
})

/** Calls one of Althar's tools as a session with this access would. */
describe('the coordinator', () => {
  it.live('speaks when spoken to and may write in its own disposable copies', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const { threadId } = yield* opened
      const turns = sql<{ prompt: string }>`SELECT prompt FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at`
      yield* say(threadId, 'hello')
      // Its first turn is its brief with what the person said; it said nothing before it was asked.
      const [first] = yield* until(turns, (rows) => rows.length === 1)
      assert.match(first?.prompt ?? '', /^You are the coordinator of the project /)
      assert.match(first?.prompt ?? '', /hello$/)
      yield* until(
        Effect.map(sessions.running(threadId), (running) => (running._tag === 'Some' && !running.value.turnRunning ? [running] : [])),
        (rows) => rows.length === 1,
      )
      // It works in its copy of the repository, detached at the default branch.
      const [session] = yield* sql<{ config: string }>`SELECT config FROM provider_sessions WHERE thread_id = ${threadId}`
      assert.strictEqual(JSON.parse(session?.config ?? '{}').mode, 'ask')
      yield* say(threadId, scenarios.fileEdit)
      const [decision] = yield* until(
        sql<{ outcome: string; reason: string }>`SELECT outcome, reason FROM decisions`,
        (rows) => rows.length === 1,
      )
      assert.deepStrictEqual({ ...decision }, { outcome: 'allow', reason: 'Allowed by the project rules.' })
      // Nothing it asked reached the person.
      const [calls] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM attention_requests`
      assert.strictEqual(calls?.n, 0)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("reads the remote's default branch, and throws away what it wrote there each turn", () =>
    Effect.gen(function* () {
      const projects = yield* Projects
      const coordinator = yield* Coordinator
      const config = yield* RuntimeConfig
      const sql = yield* SqlClient.SqlClient
      const origin = repository()
      const clone = join(mkdtempSync(join(tmpdir(), 'althar-clone-')), 'meridian')
      execFileSync('git', ['clone', '-q', '--', origin, clone])
      // The remote moves on after the clone.
      writeFileSync(join(origin, 'README.md'), '# Meridian, later\n')
      execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', 'commit', '-qam', 'Later'], { cwd: origin })
      const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: clone })
      const threadId = yield* coordinator.thread(project.projectId)
      const turns = sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`
      yield* say(threadId, 'hello')
      yield* until(turns, (rows) => rows.length === 1 && rows[0]?.state === 'completed')
      const copy = join(config.worktreeRoot, project.slug, '.coordinator', basename(clone))
      assert.strictEqual(readFileSync(join(copy, 'README.md'), 'utf8'), '# Meridian, later\n')
      assert.strictEqual(readFileSync(join(clone, 'README.md'), 'utf8'), '# Meridian\n')
      writeFileSync(join(copy, 'scratch.md'), 'notes')
      yield* say(threadId, 'again')
      yield* until(turns, (rows) => rows.length === 2 && rows.every((row) => row.state === 'completed'))
      assert.isFalse(existsSync(join(copy, 'scratch.md')))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live("serves Althar's tools only to the session it granted them", () =>
    Effect.gen(function* () {
      const toolServer = yield* ToolServer
      const { projectId, threadId } = yield* opened
      const granted = yield* toolServer.grant({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null })
      if (granted.server.type !== 'http') return
      const { url } = granted.server
      const post = (authorization: string) =>
        Effect.promise(() =>
          fetch(url, {
            method: 'POST',
            headers: { authorization, 'content-type': 'application/json', accept: 'application/json, text/event-stream' },
            body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/list', params: {} }),
          }).then((response) => response.status),
        )
      assert.strictEqual(yield* post('Bearer made-up'), 401)
      assert.strictEqual(yield* Effect.promise(() => fetch(url, { method: 'POST', body: '{}' }).then((response) => response.status)), 401)
      assert.strictEqual(yield* post(granted.server.headers.Authorization ?? ''), 200)
      yield* granted.revoke
      assert.strictEqual(yield* post(granted.server.headers.Authorization ?? ''), 401)
    }).pipe(Effect.provide(withQueries())),
  )
})

describe("the coordinator's tools", () => {
  it.live('start a mini task at once: one lead, no review, nothing outside the project, no countdown', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      // Without its lead, or with one nobody can run, nothing is made.
      assert.match(yield* callTool(access, 'start_task', { title: 'Try the double jump' }), /couldn't read that/)
      assert.match(yield* callTool(access, 'start_task', { title: 'Try the double jump', lead: { agent: 'gemini' } }), /no agent gemini/)
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM tasks`)[0]?.n, 0)
      const asked = {
        title: 'Try the double jump',
        description: 'Jump twice from the hall stairs and say whether the second jump lands.',
        lead: { agent: 'claude-code', model: 'small' },
      }
      yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
      assert.match(yield* callTool(access, 'start_task', asked), /^Started try-the-double-jump: /)
      // Its card: running at once, its lead the only step, and nothing outside the project when it is done.
      const [card] = yield* until(cardsOf(projectId), (all) => all[0]?.phase === 'running')
      assert.strictEqual(card?.slug, 'try-the-double-jump')
      assert.deepStrictEqual(
        card?.plan?.steps.map((step) => [step.key, step.agentId, step.model]),
        [['implement', 'claude-code', 'small']],
      )
      assert.isNull(card?.plan?.startsAt)
      // Nothing goes up when it is done: its card says it stays on this Mac.
      assert.strictEqual(card?.plan?.end, 'here')
      // Called again, unsure the first worked, it starts nothing more.
      assert.strictEqual(yield* callTool(access, 'start_task', asked), 'try-the-double-jump has started already.')
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM tasks`)[0]?.n, 1)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('start one when the person asks for something to be tried, its lead told what the person said', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* opened
      yield* say(threadId, 'Try the double jump. [coordinator:start]')
      const [card] = yield* until(cardsOf(projectId), (all) => all[0]?.phase === 'running')
      assert.strictEqual(card?.title, 'Try the double jump')
      assert.isNull(card?.plan?.startsAt)
      assert.lengthOf(card?.plan?.steps ?? [], 1)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('calls a draft planned only once a plan is proposed for it, never from the draft alone', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      yield* callTool(access, 'draft_task', { title: 'Plan me' })
      assert.include(yield* callTool(access, 'list_tasks', {}), '(drafted, no plan yet (call propose_plan))')
      assert.notInclude(yield* callTool(access, 'list_tasks', {}), 'planned')
      assert.include(yield* callTool(access, 'read_task', { task: 'plan-me' }), 'drafted, no plan yet (call propose_plan)')
      yield* callTool(access, 'propose_plan', { task: 'plan-me', lead: { agent: 'codex', model: 'large' } })
      assert.include(yield* callTool(access, 'list_tasks', {}), '- plan-me: Plan me (planned)')
      assert.notInclude(yield* callTool(access, 'read_task', { task: 'plan-me' }), 'no plan')
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.minutes(5) }))),
  )

  it.live('says what propose_plan takes when lead or review is given as a name, and plans again without making a second plan', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      yield* callTool(access, 'draft_task', { title: 'Shape it' })
      const refused = yield* callTool(access, 'propose_plan', { task: 'shape-it', lead: 'codex', review: 'claude-code' })
      assert.include(refused, "Althar couldn't read that")
      assert.include(refused, 'lead and review are objects, not strings')
      assert.include(refused, '"lead": { "model"')
      assert.lengthOf(yield* sql`SELECT id FROM task_plans`, 0)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('takes a propose_plan repeated after its answer was lost for the plan it made, held, changed or started since', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const { projectId, threadId } = yield* opened
      const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
      const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const live = () => sql<{ id: string; state: string; startsAt: string | null }>`
        SELECT id, state, starts_at FROM task_plans WHERE state IN ('proposed', 'accepted')`
      yield* callTool(access, 'draft_task', { title: 'Shape it' })
      const plan = { task: 'shape-it', lead: { agent: 'codex', model: 'large' } }
      assert.include(yield* callTool(access, 'propose_plan', plan), 'Planned shape-it.')
      const [first] = yield* live()
      if (first === undefined) return assert.fail('no plan was proposed')
      // Repeated for want of knowing whether it went through (the socket closed): the same plan, the same countdown, no second.
      assert.include(yield* callTool(access, 'propose_plan', plan), 'already proposed')
      assert.deepStrictEqual(yield* live(), [first])
      // The person held it, then it is repeated: still held, still the one plan.
      yield* plans.hold(first?.id ?? '', actor)
      assert.include(yield* callTool(access, 'propose_plan', plan), 'already proposed')
      assert.deepStrictEqual(yield* live(), [{ ...first, startsAt: null }])
      // A different call is a new plan, as an intended re-plan is.
      yield* callTool(access, 'propose_plan', { ...plan, lead: { agent: 'codex', model: 'large', reason: 'faster' } })
      const [second] = yield* live()
      assert.notStrictEqual(second?.id, first?.id)
      // Started before the repeat came: it says so, and a call that differs is refused as it was.
      yield* plans.start(second?.id ?? '', actor)
      assert.include(
        yield* callTool(access, 'propose_plan', { ...plan, lead: { agent: 'codex', model: 'large', reason: 'faster' } }),
        'has started',
      )
      assert.deepStrictEqual(
        (yield* live()).map((one) => one.id),
        [second?.id],
      )
      assert.include(yield* callTool(access, 'propose_plan', plan), 'has started already; message its lead instead')
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.minutes(5) }))),
  )

  it.live('makes one plan when the same propose_plan arrives again while its first is still being handled', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      yield* callTool(access, 'draft_task', { title: 'Shape it' })
      const plan = { task: 'shape-it', lead: { agent: 'codex', model: 'large' } }
      const answers = yield* Effect.all(
        [callTool(access, 'propose_plan', plan), callTool(access, 'propose_plan', plan), callTool(access, 'propose_plan', plan)],
        {
          concurrency: 'unbounded',
        },
      )
      assert.lengthOf(
        answers.filter((answer) => answer.includes('Planned shape-it.')),
        1,
      )
      assert.lengthOf(
        answers.filter((answer) => answer.includes('already proposed')),
        2,
      )
      // Every plan ever made for the task, replaced ones included: one, so the countdown was never restarted.
      assert.lengthOf(yield* sql`SELECT id FROM task_plans`, 1)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.minutes(5) }))),
  )

  it.live('keeps the connection an agent holds for its next call open for minutes, not Node’s five seconds', () =>
    Effect.gen(function* () {
      const { projectId, threadId } = yield* opened
      const granted = yield* (yield* ToolServer).grant({ role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null })
      if (granted.server.type !== 'http') return assert.fail('no http server')
      const { url, headers } = granted.server
      const header = yield* Effect.promise(
        () =>
          new Promise<string | undefined>((resolve, reject) => {
            const sent = request(url, { method: 'GET', headers: headers as Record<string, string> }, (reply) => {
              reply.resume()
              resolve(String(reply.headers['keep-alive']))
            })
            sent.on('error', reject)
            sent.end()
          }),
      )
      assert.include(header ?? '', `timeout=${Math.floor(KEEP_ALIVE_MS / 1000)}`)
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('keeps a held plan held when the coordinator plans the task again', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const plans = yield* Plans
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      const [person] = yield* sql<{ id: string }>`SELECT id FROM actors WHERE kind = 'person'`
      const actor = (person?.id ?? '') as Parameters<typeof plans.hold>[1]
      yield* callTool(access, 'draft_task', { title: 'Hold me' })
      assert.match(
        yield* callTool(access, 'propose_plan', { task: 'hold-me', lead: { agent: 'codex', model: 'large' } }),
        /starts in 25 seconds/,
      )
      const proposed = () =>
        sql<{ id: string; startsAt: string | null; parameters: string }>`
          SELECT id, starts_at, parameters FROM task_plans WHERE state = 'proposed'`
      const [first] = yield* proposed()
      yield* plans.hold(first?.id ?? '', actor)
      const reply = yield* callTool(access, 'propose_plan', {
        task: 'hold-me',
        lead: { agent: 'codex', model: 'large' },
        review: { agent: 'claude-code', model: 'small' },
      })
      assert.match(reply, /stays held until the person starts it/)
      assert.notMatch(reply, /25 seconds/)
      const [again, ...others] = yield* proposed()
      assert.isEmpty(others)
      assert.notStrictEqual(again?.id, first?.id)
      assert.strictEqual(again?.startsAt, null)
      assert.deepStrictEqual(
        (JSON.parse(again?.parameters ?? '{}') as { steps: ReadonlyArray<{ key: string }> }).steps.map((step) => step.key),
        ['implement', 'review'],
      )
      // Past the countdown it would have had, it is still held and has not started.
      yield* Effect.sleep('400 millis')
      assert.strictEqual((yield* proposed())[0]?.id, again?.id)
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM runs`)[0]?.n, 0)
      assert.strictEqual((yield* cardsOf(projectId))[0]?.phase, 'held')
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.millis(100) }))),
  )

  it.live('read the project and its tasks, pass messages on, and refuse what they cannot do', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
      assert.match(yield* callTool(access, 'project_overview', {}), /Tasks: 0 open/)
      assert.match(
        yield* callTool(access, 'project_overview', {}),
        /Rules: Agents may do anything but what can't be undone, which waits for the person: losing work or history/,
      )
      assert.strictEqual(yield* callTool(access, 'list_tasks'), 'The project has no tasks yet.')
      assert.match(yield* callTool(access, 'draft_task', { title: 'Tidy the README', description: 'Short.' }), /^Drafted tidy-the-readme\./)
      assert.match(
        yield* callTool(access, 'list_tasks', {}),
        /tidy-the-readme: Tidy the README \(drafted, no plan yet \(call propose_plan\)\)/,
      )
      assert.match(yield* callTool(access, 'read_task', { task: 'tidy-the-readme' }), /Short\./)
      assert.strictEqual(yield* callTool(access, 'read_thread', { task: 'tidy-the-readme' }), 'The thread is empty.')
      assert.match(yield* callTool(access, 'read_task', { task: 'nothing' }), /no task nothing/)
      assert.match(yield* callTool(access, 'propose_plan', { task: 'tidy-the-readme', lead: { agent: 'gemini' } }), /no agent gemini/)
      assert.match(yield* callTool(access, 'propose_plan', { task: 'tidy-the-readme' }), /couldn't read that/)
      // With no lead running yet, it says the message waits for one.
      assert.match(
        yield* callTool(access, 'message_lead', { task: 'tidy-the-readme', message: 'Keep it short.' }),
        /^No lead is running on tidy-the-readme/,
      )
      // A draft needs only a title; a plan needs only its lead.
      // A title is a few words; the rest of what was asked goes in the description.
      assert.match(
        yield* callTool(access, 'draft_task', { title: 'Bump the version and also update the changelog and the docs to say what changed' }),
        /^That title is 79 characters\. Keep it to 60/,
      )
      assert.match(yield* callTool(access, 'draft_task', { title: 'Bump the version' }), /^Drafted bump-the-version\./)
      // Called again, unsure the first worked, it gets the same task, not a second.
      assert.match(yield* callTool(access, 'draft_task', { title: 'Bump the version ' }), /^Drafted bump-the-version\./)
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM tasks WHERE title LIKE 'Bump%'`)[0]?.n, 1)
      assert.match(
        yield* callTool(access, 'read_task', { task: 'bump-the-version' }),
        /^bump-the-version: Bump the version\n\nWhere it stands: drafted, no plan yet \(call propose_plan\)\. It has no plan, so nothing starts it\.\n\nBranch /,
      )
      assert.match(
        yield* callTool(access, 'propose_plan', {
          task: 'bump-the-version',
          lead: { agent: 'codex', model: 'large' },
          review: { agent: 'claude-code', model: 'small' },
        }),
        /^Planned bump-the-version\./,
      )
      // Its thread says what was passed on once a lead has it, not before (packages/runtime/tests/sessions/turns/asks.test.ts).
      const said = yield* sql<{ content: string }>`
        SELECT i.content FROM thread_items i JOIN threads t ON t.id = i.thread_id WHERE t.kind = 'task' AND i.kind = 'notice'`
      assert.isEmpty(said)
      const [waiting] = yield* sql<{ body: string; state: string }>`SELECT body, state FROM user_inputs WHERE body LIKE '%Keep it short.'`
      assert.deepStrictEqual(waiting, { body: 'The coordinator passes this on:\n\nKeep it short.', state: 'queued' })
      // A lead has the coordinator's tools too (ADR-097), and its own; with no step waiting, its summary is still kept.
      const lead: ToolAccess = { role: 'lead', projectId, threadId, sessionId: 'none', taskId: null }
      assert.match(yield* callTool(lead, 'draft_task', { title: 'x' }), /^Drafted x\./)
      // A reviewer only reads.
      assert.strictEqual(
        yield* callTool({ ...lead, role: 'reviewer' }, 'draft_task', { title: 'y' }),
        'Althar has no tool called draft_task.',
      )
      assert.strictEqual(yield* callTool(lead, 'finish_step', { summary: 'Did it.', built: 'A hello.' }), 'Althar has your summary.')
      const reviewer: ToolAccess = { role: 'reviewer', projectId, threadId, sessionId: 'none', taskId: null }
      assert.strictEqual(yield* callTool(reviewer, 'report_review', { verdict: 'pass', summary: 'Fine.' }), 'No review is waiting on you.')
      // What goes wrong inside Althar is told as such, not as the agent's mistake, in the runtime's own words for it.
      const elsewhere: ToolAccess = { role: 'coordinator', projectId: 'prj_missing', threadId, sessionId: 'none', taskId: null }
      assert.match(
        yield* callTool(elsewhere, 'draft_task', { title: 'x' }),
        /^Althar could not do that: .+\. Try again, or tell the person\.$/su,
      )
      assert.match(
        yield* callTool({ ...lead, threadId: 'thr_missing' }, 'finish_step', { summary: 'Did it.', built: 'A hello.' }),
        /^Althar could not record that(: .+\.|, and what it did is in its log\.) Try again, or tell the person\.$/su,
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { countdown: Duration.minutes(5) }))),
  )
})

/** The thread's session, once it is there with no turn running: its id. */
const idleOn = (threadId: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const [idle] = yield* until(
      Effect.map(sessions.running(threadId), (running) =>
        running._tag === 'Some' && !running.value.turnRunning ? [running.value.sessionId] : [],
      ),
      (rows) => rows.length === 1,
    )
    return idle ?? ''
  })

/** Stalls told in a moment rather than minutes; a stop is waited for long enough to see it come. */
const FAST: StallOptions = {
  every: Duration.millis(50),
  quiet: Duration.millis(400),
  quietInTool: Duration.millis(400),
  cancelGrace: Duration.seconds(2),
}

describe('a step whose agent stalls or goes round in circles', () => {
  it.live('tells a lead that went quiet to carry on, and it finishes', () =>
    Effect.gen(function* () {
      const { projectId, task } = yield* planned('Quiet once', '[lead:hang-once] [lead:finish]', [{ key: 'implement', agentId: 'codex' }])
      const [card] = yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.strictEqual(card?.summary, 'Did the task.')
      // Althar's own housekeeping, kept with the lead's work: it asks nothing of the person.
      assert.deepInclude(
        (yield* notices(task.threadId)).map((notice) => [notice.title, notice.role]),
        ['Fake codex went quiet for a minute. Told it to carry on.', 'aside'],
      )
      const told = (yield* turns(task.threadId)).map((turn) => turn.prompt ?? '')
      assert.isTrue(
        told.some(
          (prompt) => prompt.startsWith('Your last turn showed no sign of work') && prompt.includes('`npm run dev` was still running'),
        ),
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { stalls: FAST }))),
  )

  it.live('starts a lead that went quiet again afresh, then needs the person, with what Althar tried', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { projectId, task } = yield* planned('Never answers', '[lead:hang]', [{ key: 'implement', agentId: 'codex' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why, call.agentId], ['implement', 'stalled', 'codex'])
      assert.deepStrictEqual((call as unknown as { tried: ReadonlyArray<string> }).tried, ['carried_on', 'restarted'])
      assert.include(
        (yield* notices(task.threadId)).map((notice) => notice.title),
        'Fake codex went quiet again. Started it afresh.',
      )
      // Nothing is left running while the call waits.
      yield* until(
        Effect.map(sessions.running(task.threadId), (running) => (running._tag === 'None' ? [running] : [])),
        (rows) => rows.length === 1,
      )
      yield* answer(call.id, { kind: 'abandon' })
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'stopped')
    }).pipe(Effect.provide(withQueries(undefined, undefined, { stalls: FAST }))),
  )

  it.live("starts afresh a lead that doesn't stop its turn when asked, and it finishes", () =>
    Effect.gen(function* () {
      const { projectId, task } = yield* planned('Wedged', '[lead:wedge-once] [lead:finish]', [{ key: 'implement', agentId: 'codex' }])
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      assert.include(
        (yield* notices(task.threadId)).map((notice) => notice.title),
        "Fake codex didn't stop when asked. Started it afresh.",
      )
    }).pipe(
      Effect.provide(
        withQueries(undefined, undefined, { stalls: { ...FAST, cancelGrace: Duration.millis(300) }, stopGrace: Duration.millis(300) }),
      ),
    ),
  )

  it.live('tells a lead going round in circles to try another way, then needs the person', () =>
    Effect.gen(function* () {
      const { task } = yield* planned('Circles', '[lead:loop]', [{ key: 'implement', agentId: 'codex' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual(
        [call.why, (call as unknown as { detail: string }).detail, (call as unknown as { tried: ReadonlyArray<string> }).tried],
        ['looping', 'npm test', ['redirected']],
      )
      assert.deepInclude(
        (yield* notices(task.threadId)).map((notice) => [notice.title, notice.role]),
        ['Fake codex ran the same command 3 times. Told it to try another way.', 'aside'],
      )
      // Only its turn stops: it keeps what it knows for what the person says.
      yield* idleOn(task.threadId)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { stalls: FAST }))),
  )

  it.live('lets a lead told to try another way finish', () =>
    Effect.gen(function* () {
      const { projectId, task } = yield* planned('Circles once', '[lead:loop-once] [lead:finish]', [{ key: 'implement', agentId: 'codex' }])
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      const told = (yield* turns(task.threadId)).map((turn) => turn.prompt ?? '')
      assert.isTrue(told.some((prompt) => prompt.startsWith('You ran `npm test` 3 times in a row')))
    }).pipe(Effect.provide(withQueries(undefined, undefined, { stalls: FAST }))),
  )

  it.live('carries a lead cut off at its output limit on, without a reminder', () =>
    Effect.gen(function* () {
      const { projectId, task } = yield* planned('Long', '[lead:long-once] [lead:finish]', [{ key: 'implement', agentId: 'codex' }])
      yield* until(cardsOf(projectId), (cards) => cards[0]?.phase === 'ready')
      const told = yield* turns(task.threadId)
      assert.deepStrictEqual(
        told.slice(0, 2).map((turn) => turn.stopReason),
        ['max_tokens', 'end_turn'],
      )
      assert.isTrue(told[1]?.prompt?.startsWith("Your last turn stopped at the agent's own limit"))
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('needs the person at once when the lead refuses', () =>
    Effect.gen(function* () {
      const { task } = yield* planned('Refused', '[lead:refuse]', [{ key: 'implement', agentId: 'codex' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why], ['implement', 'refused'])
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('needs the person at once when the lead is signed out, to sign it in again, without reminding it', () =>
    Effect.gen(function* () {
      const { task } = yield* planned('Signed out', '[lead:signed-out]', [{ key: 'implement', agentId: 'codex' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.step, call.why, call.agentId], ['implement', 'signed_out', 'codex'])
      // Reminding it couldn't help: one turn, the one that failed.
      const told = yield* turns(task.threadId)
      assert.lengthOf(told, 1)
      // The thread says so plainly, with the agent's words under it.
      const said = yield* notices(task.threadId)
      assert.deepInclude(said.at(-1), { severity: 'error', title: 'Fake codex is signed out.', failure: 'auth_required' })
    }).pipe(Effect.provide(withQueries())),
  )

  it.live('outside a step, stops an agent that stays quiet after it was started afresh, and says so in the thread', () =>
    Effect.gen(function* () {
      const sessions = yield* Sessions
      const { task } = yield* newTask('Talking')
      yield* sessions.start({ threadId: task.threadId, agentId: 'codex' })
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: task.threadId, body: 'Serve it. [lead:hang]' })
      const [last] = yield* until(
        Effect.map(notices(task.threadId), (said) => said.slice(-1)),
        (said) => said[0]?.title?.endsWith('Stopped.') === true,
      )
      assert.deepStrictEqual(last, {
        source: 'runtime',
        severity: 'warning',
        title: 'Fake codex went quiet again after a fresh start. Stopped.',
        description: 'Start the lead again to carry on.',
        // The workspace reads it as something the loop dealt with.
        about: 'stall',
      })
      yield* until(
        Effect.map(sessions.running(task.threadId), (running) => (running._tag === 'None' ? [running] : [])),
        (rows) => rows.length === 1,
      )
      // Outside a step, nothing asks the person for a call.
      const sql = yield* SqlClient.SqlClient
      assert.strictEqual((yield* sql<{ n: number }>`SELECT count(*) AS n FROM attention_requests WHERE kind = 'stuck'`)[0]?.n, 0)
    }).pipe(Effect.provide(withQueries(undefined, undefined, { stalls: FAST }))),
  )

  it.live('needs the person when a step runs past its budget of turns, and lets it carry on in the same session', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { task } = yield* planned('Many turns', '[lead:hang]', [{ key: 'implement', agentId: 'codex' }])
      const call = yield* stuckCall(task.taskId)
      assert.deepStrictEqual([call.why, (call as unknown as { detail: string }).detail], ['over_budget', 'a turn'])
      const session = yield* idleOn(task.threadId)
      const before = (yield* turns(task.threadId)).length
      yield* answer(call.id, { kind: 'retry', agentId: 'codex' })
      const carried = (yield* until(turns(task.threadId), (all) => all.length > before)).at(-1)
      assert.strictEqual(carried?.prompt?.startsWith('Carry on with the task from where it stands.'), true)
      assert.strictEqual(carried?.providerSessionId, session)
      assert.strictEqual(
        (yield* sql<{ n: number }>`SELECT count(*) AS n FROM provider_sessions WHERE thread_id = ${task.threadId}`)[0]?.n,
        1,
      )
    }).pipe(Effect.provide(withQueries(undefined, undefined, { stalls: { ...FAST, turns: 1 } }))),
  )
})

describe('the coordinator, a trusted reader in its own copies (ADR-058)', () => {
  it.live('is started with its folder as its sandbox’s, and its commands meet the trusted reader’s rules', () =>
    Effect.gen(function* () {
      const config = yield* RuntimeConfig
      const sql = yield* SqlClient.SqlClient
      const { projectId, threadId } = yield* opened
      const [project] = yield* sql<{ slug: string }>`SELECT slug FROM projects WHERE id = ${projectId}`
      // Its first turn carries its brief; the commands come after.
      yield* say(threadId, 'hello')
      yield* until(turns(threadId), (rows) => rows.length === 1 && rows[0]?.state === 'completed')
      const ran = (command: string) =>
        Effect.gen(function* () {
          yield* say(threadId, `${scenarios.run}${command}`)
          const [decided] = yield* until(
            sql<{ outcome: string; reason: string | null }>`
              SELECT d.outcome, d.reason FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
              WHERE json_extract(r.raw_input, '$.command') = ${command}`,
            (rows) => rows.length > 0,
          )
          return decided
        })
      assert.strictEqual((yield* ran('git log --oneline "$(git describe --tags --abbrev=0)..HEAD"'))?.outcome, 'allow')
      assert.strictEqual((yield* ran('uptime'))?.outcome, 'allow')
      const fetched = yield* ran('git fetch origin')
      assert.strictEqual(fetched?.outcome, 'allow')
      assert.strictEqual((yield* ran('diff <(printf a) <(printf b)'))?.outcome, 'allow')
      // Its session's, not the one Althar lists models with.
      const contained = sessionMetas.findLast((meta) => meta.options?.contained !== undefined)?.options?.contained
      const folder = join(config.worktreeRoot, project?.slug ?? '', '.coordinator')
      assert.strictEqual(contained?.folder, folder)
      const real = (path: string) => realpathSync(path)
      const { allowed = [], denied = [] } = contained?.reads ?? {}
      // Ordinary files are readable; only secret paths are denied.
      assert.notInclude(denied, real(homedir()))
      const [checkout] = yield* sql<{ path: string }>`SELECT path FROM repository_locations`
      assert.notInclude(denied, real(checkout?.path ?? ''))
      assert.include(denied, join(homedir(), '.ssh'))
      // Nothing it is given back holds a key: no place of the person's keys is in one, nor one in a place of keys.
      for (const place of SECRET_PLACES) {
        const secret = join(homedir(), place)
        for (const given of allowed) assert.isFalse(secret.startsWith(`${given}/`) || given.startsWith(secret), `${given} and ${secret}`)
      }
    }).pipe(Effect.provide(runtime())),
  )

  it.live('runs a loop that only looks, and answers once where its rules refuse a command, with nothing more in its thread', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { threadId } = yield* opened
      const settled = (count: number) =>
        until(turns(threadId), (rows) => rows.length === count && rows.every((row) => row.state === 'completed'))
      const decided = (command: string) =>
        until(
          sql<{ outcome: string }>`
            SELECT d.outcome FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
            WHERE json_extract(r.raw_input, '$.command') = ${command}`,
          (rows) => rows.length > 0,
        )
      const said = sql<{ kind: string; text: string | null }>`
        SELECT kind, json_extract(content, '$.text') AS text FROM thread_items WHERE thread_id = ${threadId} ORDER BY sequence`
      yield* say(threadId, 'hello')
      yield* settled(1)
      const loop = 'for r in api web docs; do git -C "$r" status -sb; done'
      yield* say(threadId, `${scenarios.run}${loop}`)
      assert.strictEqual((yield* decided(loop))[0]?.outcome, 'allow')
      yield* settled(2)
      // Refused, the agent carries on past it in the same turn, and no turn of its own follows to explain it.
      const before = (yield* said).length
      yield* say(threadId, `${scenarios.run}touch /another-folder/file`)
      assert.strictEqual((yield* decided('touch /another-folder/file'))[0]?.outcome, 'reject')
      yield* settled(3)
      const refused = (yield* said).slice(before)
      assert.deepStrictEqual(
        refused.filter((item) => item.kind === 'agent_message').map((item) => item.text),
        ['chosen=declinecarrying on without it'],
      )
      assert.notInclude(JSON.stringify(refused), 'Carry on without it')
      // Nor does the person's next message carry it: the agent worked around it already.
      yield* say(threadId, 'what next?')
      yield* settled(4)
      // The fake agent says back what it was sent.
      const echoed = (yield* said).findLast((item) => item.kind === 'agent_message')?.text ?? ''
      assert.include(echoed, 'what next?')
      assert.notInclude(echoed, 'From Althar')
      assert.notInclude(JSON.stringify(yield* said), 'Carry on without it')
    }).pipe(Effect.provide(runtime())),
  )

  it.live('fetches its copies in a loop where its sandbox holds every command to them', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { threadId } = yield* opened
      yield* say(threadId, 'hello')
      yield* until(turns(threadId), (rows) => rows.length === 1 && rows[0]?.state === 'completed')
      const loop = 'for r in api web docs; do git -C "$r" fetch -q; git -C "$r" status -sb; done'
      yield* say(threadId, `${scenarios.run}${loop}`)
      const [decided] = yield* until(
        sql<{ outcome: string }>`
          SELECT d.outcome FROM decisions d JOIN permission_requests r ON r.id = d.permission_request_id
          WHERE json_extract(r.raw_input, '$.command') = ${loop}`,
        (rows) => rows.length > 0,
      )
      assert.strictEqual(decided?.outcome, 'allow')
    }).pipe(
      Effect.provide(runtime()),
      // Held so from its session's start, as Claude Code's coordinator is where its sandbox starts.
      (effect) => Effect.sync(() => (fakeSandbox.contains = true)).pipe(Effect.andThen(effect)),
      Effect.ensuring(Effect.sync(() => (fakeSandbox.contains = false))),
    ),
  )
})
