import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, renameSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { type FakeService, makeFakeService } from '@althar/connectors/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Exit, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { snapshotColumns } from '../../../src/store/records/linkSnapshots'
import { Changes } from '../../../src/workflow/changes/changes'
import { Connections } from '../../../src/connections/connections'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { ChangedSinceSeen, ShipRefused } from '../../../src/kit/errors/errors'
import { Instance } from '../../../src/store/instance/instance'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { Runs } from '../../../src/workflow/runs/runs'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { Tasks } from '../../../src/workflow/tasks/tasks'
import { callTool, callToolWhole, fakeConnectors, HOST, hosted, items, runtime, until } from '../../support/support'
import { identify } from '@althar/testing'
import { type Holds, played, type Script, script } from '@althar/provider-adapters/testing'

/*
 * Talking to a lead once its plan is done (a task is a conversation plus
 * parts, "Talking to a lead, and shipping"): what the person says is a turn,
 * not a round, with no step, no report and no review. What the turn commits
 * stays on the task's branch, held for Ship: nothing pushes it, Althar's own
 * course included, until the person ships it. Ship runs the plan's reviewer
 * first, one pass over everything since the last review, then sends the
 * commits up: to the open pull request, or a new one after the last merged.
 */

const runtimeWith = (github: FakeService, agent?: Script) =>
  Queries.layer.pipe(
    Layer.provideMerge(
      runtime(':memory:', agent === undefined ? {} : { script: agent }, {
        connectors: fakeConnectors({ github }),
        listenEvery: Duration.hours(1),
      }),
    ),
  )

/** As `runtimeWith`, its agents holding at what `held` names until the test lets them go on. */
const runtimeWithHolds = (github: FakeService, held: Holds) =>
  Queries.layer.pipe(
    Layer.provideMerge(runtime(':memory:', { holds: held }, { connectors: fakeConnectors({ github }), listenEvery: Duration.hours(1) })),
  )

const git = (cwd: string, ...args: Array<string>) => execFileSync('git', args, { cwd }).toString().trim()

/** The host merges a pull request by squashing it: main gets one commit with its branch's change, and the branch stays as it was. */
const squashMerge = (bare: string, branch: string) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-merge-'))
  execFileSync('git', ['clone', '-q', bare, clone])
  const as = ['-c', 'user.name=Host', '-c', 'user.email=host@althar.test']
  git(clone, ...as, 'merge', '-q', '--squash', `origin/${branch}`)
  git(clone, ...as, 'commit', '-q', '-m', `Squashed ${branch}`)
  git(clone, 'push', '-q', 'origin', 'main')
}

/** A repository on the fake GitHub, its lead committing as the person does. */
const onGitHub = (more: Omit<Parameters<typeof makeFakeService>[0] & object, 'pushUrl'> = {}) => {
  const { working, bare } = hosted()
  const github: FakeService = makeFakeService({
    pushUrl: () => bare,
    // A pull request is at what its branch has on the host.
    headOf: (number) => {
      const source = github.changes[number - 1]?.source
      return source === undefined ? null : git(bare, 'rev-parse', source)
    },
    ...more,
  })
  github.addRepository(['meridian', 'api'])
  identify(working, 'Fake', 'fake@althar.test')
  return { working, bare, github }
}

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* Effect.orDie(queries.coordinator(projectId))
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })

const runsOf = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ state: string; planId: string | null; parameters: string }>`
      SELECT state, plan_id, parameters FROM runs WHERE task_id = ${taskId} ORDER BY created_at, rowid`
  })

const heldAt = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ heldAt: string | null }>`SELECT held_at FROM folders WHERE task_id = ${taskId}`
    return row?.heldAt ?? null
  })

const otherDeviceHold = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const device = `dev_${'e'.repeat(32)}`
    const folder = `ws_${'e'.repeat(32)}`
    const held = '2020-01-01T00:00:00.000Z'
    yield* sql`INSERT INTO devices (id, name, created_at) VALUES (${device}, 'Other device', ${held})`
    yield* sql`
      INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, held_at)
      SELECT ${folder}, project_id, task_id, binding_id, ${device}, access, path, base_ref, base_commit, branch, state, created_at, ${held}
      FROM folders WHERE task_id = ${taskId} LIMIT 1`
    return { folder, held }
  })

const holdOn = (folder: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [row] = yield* sql<{ heldAt: string | null }>`SELECT held_at FROM folders WHERE id = ${folder}`
    return row?.heldAt
  })

const results = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.filter((item) => item.kind === 'step_result').map((item) => item.content))

/** What the person says to the task's lead, as the task's screen says it; a lead stopped since, as by settling, starts again. */
const say = (threadId: string, body: string) =>
  Effect.gen(function* () {
    const sessions = yield* Sessions
    const live = Option.isSome(yield* sessions.running(threadId))
    yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', { threadId, body }), threadId, body })
    if (!live) yield* Effect.ignore(sessions.startLast(threadId))
  })

/** Waits until the lead's turn is over, nothing of it at work. */
const idle = (threadId: string) =>
  until(
    Effect.flatMap(Sessions, (sessions) => sessions.busy(threadId)),
    (busy) => !busy,
  )

/** Waits until the thread's turns are all over, `count` of them. */
const answered = (threadId: string, count: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* until(
      sql<{ state: string }>`SELECT state FROM turn_deliveries WHERE thread_id = ${threadId}`,
      (rows) => rows.length >= count && rows.every((row) => row.state !== 'pending' && row.state !== 'delivered'),
    )
    yield* idle(threadId)
  })

/**
 * A planned task whose lead did its part and whose draft pull request opened, reviewed as `markers` say: ready. In a project
 * that ends its tasks on their branch (`ends`), it opens none.
 */
const opened = (working: string, markers = '[review:pass]', ends?: 'none') =>
  Effect.gen(function* () {
    const connections = yield* Connections
    const instance = yield* Instance
    yield* connections.connectToken({ product: 'github', token: 't', actorId: instance.personId, webUrl: HOST })
    const projects = yield* Projects
    const coordinator = yield* Coordinator
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: working })
    if (ends !== undefined) yield* (yield* Policies).set(project.projectId, { end: ends }, instance.personId)
    const threadId = yield* coordinator.thread(project.projectId)
    const body = `Add a retry. [coordinator:plan] [lead:finish] [lead:edit] ${markers}`
    yield* coordinator.say({ envelope: yield* Runtime.envelope('thread.send', { body }), threadId, body, disposition: 'after_current' })
    const [ready] = yield* until(
      cards(project.projectId),
      (all) => all[0]?.phase === 'ready' && (ends !== undefined || all[0].change !== null),
    )
    const card = ready ?? assert.fail('no card')
    yield* idle(card.threadId)
    const sql = yield* SqlClient.SqlClient
    const [folder] = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${card.taskId}`
    const [turns] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM turn_deliveries WHERE thread_id = ${card.threadId}`
    return { projectId: project.projectId, taskId: card.taskId, threadId: card.threadId, path: folder?.path ?? '', turns: turns?.n ?? 0 }
  })

const BRANCH = 'althar/add-a-retry'

describe('talking to a lead once its plan is done', () => {
  it.live('is a turn: no round, no report, no review, and what it commits waits on the branch for Ship', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const changes = yield* Changes
      const task = yield* opened(working)
      const pushed = git(bare, 'rev-parse', BRANCH)
      const reviewed = git(task.path, 'rev-parse', 'HEAD')

      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      // It commits just after its turn, as a lead may: what it committed then is the turn's too.
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const tweak = git(task.path, 'rev-parse', 'HEAD')
      assert.notStrictEqual(tweak, reviewed)

      // No round opened: the plan's run is the task's only one, no step reported, and the lead wasn't asked to.
      assert.deepStrictEqual(
        (yield* runsOf(task.taskId)).map((run) => [run.state, run.planId === null]),
        [['succeeded', false]],
      )
      assert.deepStrictEqual(
        (yield* results(task.threadId)).map((result) => result.step),
        ['implement', 'review', 'publish'],
      )
      const reminded = yield* sql<{ id: string }>`SELECT id FROM user_inputs WHERE body LIKE 'Your step isn''t done%'`
      assert.lengthOf(reminded, 0)

      // Held for Ship: nothing went up, the card says how much waits and the task is the person's, in Needs you.
      const [held] = yield* until(cards(task.projectId), (all) => all[0]?.held !== undefined)
      assert.strictEqual(held?.held?.commits, 1)
      assert.strictEqual(held?.phase, 'ready')
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      const header = yield* (yield* Queries).thread(task.threadId)
      assert.strictEqual(header.task.held?.commits, 1)

      // The person's Push, or the lead's, doesn't go past it: only Ship sends it up.
      const refused = yield* Effect.exit(changes.push(task.taskId, tweak))
      assert.isTrue(Exit.isFailure(refused))
      if (Exit.isFailure(refused)) assert.include(String(refused.cause), 'ShipRefused')
      const [lead] = yield* sql<{ id: string }>`
        SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at DESC LIMIT 1`
      const told = yield* callTool(
        { role: 'lead', projectId: task.projectId, threadId: task.threadId, sessionId: lead?.id ?? '', taskId: task.taskId },
        'push_to_pull_request',
        {},
      )
      assert.match(told, /^What's committed on the branch waits for the person's Ship \(1 commit for PR #1\)/)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.strictEqual(github.changes[0]?.number, 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('holds what the first turn commits though its lead pushes before the turn ends, until Ship sends it', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      // A project that pushes what a lead commits by itself, as by default.
      const task = yield* opened(working)
      const pushed = git(bare, 'rev-parse', BRANCH)
      // Within the turn, before it ends, it commits and calls push_to_pull_request.
      yield* say(task.threadId, 'Push it now. push pls [lead:push]')
      yield* answered(task.threadId, task.turns + 1)
      const tweak = git(task.path, 'rev-parse', 'HEAD')
      assert.strictEqual(git(task.path, 'log', '-1', '--format=%s', tweak), 'Tidy up before pushing')
      // Its tool held it then and there, and said so: nothing went up, and no one is asked to push it.
      const [answer] = yield* sql<{ text: string }>`
        SELECT json_extract(content, '$.text') AS text FROM thread_items
        WHERE thread_id = ${task.threadId} AND kind = 'agent_message' AND json_extract(content, '$.text') LIKE '%waits for the person''s Ship%'`
      assert.match(answer?.text ?? '', /^What's committed on the branch waits for the person's Ship \(1 commit for PR #1\)/)
      assert.isNotNull(yield* heldAt(task.taskId))
      yield* Effect.sleep(Duration.seconds(1))
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      const asked = yield* sql<{ id: string }>`SELECT id FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'push_request'`
      assert.lengthOf(asked, 0)

      // Ship sends it, after its review: up to the branch's head here, as pushing credits it.
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'Tidy up before pushing')
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('ships with one review of only what came since the last, then sends the commits up and lets go of the hold', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working)
      const reviewed = git(task.path, 'rev-parse', 'HEAD')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const other = yield* otherDeviceHold(task.taskId)
      const tweak = git(task.path, 'rev-parse', 'HEAD')

      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      // Its reviewer reads what came after the last review, and only that.
      const [brief] = yield* until(
        sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%'`,
        (rows) => rows.length === 1,
      )
      assert.include(brief?.body, `git diff ${reviewed.slice(0, 12)}`)
      assert.include(brief?.body, `- ${git(task.path, 'log', '-1', '--format=%s', tweak)}`)

      // Passed, the commits go up to the open pull request, the hold goes, and the thread says what shipped where.
      // Up to the branch's head here, as pushing credits it: the tweak with it, and nothing left ahead.
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), git(task.path, 'log', '-1', '--format=%s', tweak))
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.strictEqual(yield* holdOn(other.folder), other.held)
      const all = yield* runsOf(task.taskId)
      assert.deepStrictEqual(
        all.map((run) => [run.state, run.planId === null, JSON.parse(run.parameters).ships !== undefined]),
        [
          ['succeeded', false, false],
          ['succeeded', true, true],
        ],
      )
      const said = yield* results(task.threadId)
      assert.deepStrictEqual(
        said.map((result) => result.step),
        ['implement', 'review', 'publish', 'review', 'publish'],
      )
      assert.strictEqual(said.at(-1)?.summary, 'Shipped 1 commit to PR #1.')
      const [card] = yield* until(cards(task.projectId), (cards) => cards[0]?.held === undefined && cards[0]?.phase === 'ready')
      assert.strictEqual(card?.change?.number, 1)
      assert.lengthOf(github.changes, 1)
      // Nothing waits now: Ship has nothing to send.
      const again = yield* Effect.flip(
        runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId }),
      )
      assert.instanceOf(again, ShipRefused)
      assert.strictEqual((again as ShipRefused).why, 'nothing')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('ships at once where the plan has no reviewer', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const tweak = git(task.path, 'rev-parse', 'HEAD')
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      // Up to the branch's head here, as pushing credits it: the tweak with it, and nothing left ahead.
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), git(task.path, 'log', '-1', '--format=%s', tweak))
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.deepStrictEqual(
        (yield* results(task.threadId)).map((result) => result.step),
        ['implement', 'publish', 'publish'],
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('lets the person skip a Ship’s review: what waits goes up without it', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      // Its reviewer passes the plan's review, and reads a later one until it is stopped.
      const task = yield* opened(working, '[review:pass] [review:wait-later]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} AND r.plan_id IS NULL AND n.node_key = 'review'`,
        (rows) => rows[0]?.state === 'running',
      )
      yield* runs.skipReview({ envelope: yield* Runtime.envelope('task.skip_review', {}), taskId: task.taskId })
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      yield* until(heldAt(task.taskId), (at) => at === null)
      // No review result for it: the plan's own, then what Ship sent up.
      assert.deepStrictEqual(
        (yield* results(task.threadId)).map((result) => result.step),
        ['implement', 'review', 'publish', 'publish'],
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('sends nothing where its task becomes a chat while its Ship’s review runs: what waited waits for the next Ship', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working, '[review:pass] [review:wait-later]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} AND r.plan_id IS NULL AND n.node_key = 'review'`,
        (rows) => rows[0]?.state === 'running',
      )
      // "Make it a chat", on the person's word to its lead: its review stops, and the Ship it was in ends as a chat does.
      const said = yield* callTool(yield* leadOf(task), 'change_part', { part: 'preset', preset: 'Chat', why: 'the person asked' })
      assert.match(said, /made it a Chat: no review, nothing going up until it ships, PR #1 stays open as it is/)
      yield* until(runsOf(task.taskId), (all) => all.every((run) => run.state !== 'running'))
      // Nothing went up: not the commit that waited, nor a pull request; the one it had stays open as it was, and what waited
      // still waits.
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.deepStrictEqual(
        github.changes.map((one) => one.state),
        ['open'],
      )
      assert.isNotNull(yield* heldAt(task.taskId))
      assert.strictEqual((yield* results(task.threadId)).at(-1)?.summary, 'Kept here: nothing went up.')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('holds nothing where the turn only answered', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* say(task.threadId, 'What did you change?')
      yield* answered(task.threadId, task.turns + 1)
      assert.isNull(yield* heldAt(task.taskId))
      assert.isUndefined((yield* cards(task.projectId))[0]?.held)
      assert.lengthOf(yield* runsOf(task.taskId), 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('keeps a summary the lead gives in a turn, and opens nothing for it', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const [lead] = yield* sql<{ id: string }>`
        SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at DESC LIMIT 1`
      const said = yield* callTool(
        { role: 'lead', projectId: task.projectId, threadId: task.threadId, sessionId: lead?.id ?? '', taskId: task.taskId },
        'finish_step',
        { summary: 'Retries twice now.', built: 'Checkout retries twice when the payment call fails.' },
      )
      assert.strictEqual(
        said,
        'Althar has your summary. What you committed waits on the branch for the person’s Ship, which reviews it and then pushes it.',
      )
      assert.strictEqual((yield* results(task.threadId)).at(-1)?.summary, 'Retries twice now.')
      assert.lengthOf(yield* runsOf(task.taskId), 1)
      assert.isNotNull(yield* heldAt(task.taskId))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('after the pull request merged, ships the tweak as the next one, with its review', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* opened(working)
      squashMerge(bare, BRANCH)
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(cards(task.projectId), (all) => all[0]?.phase === 'settled')

      // Written to again, settled, its lead's tweak waits: the task is the person's again, not settled.
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const [held] = yield* until(cards(task.projectId), (all) => all[0]?.held !== undefined)
      assert.strictEqual(held?.held?.commits, 1)
      assert.strictEqual(held?.phase, 'ready')
      assert.lengthOf(yield* runsOf(task.taskId), 1)

      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      const second = github.changes[1]
      assert.deepStrictEqual([second?.source, second?.target, second?.draft], [`${BRANCH}-2`, 'main', true])
      assert.strictEqual(git(bare, 'rev-list', '--count', `main..${BRANCH}-2`), '1')
      yield* until(heldAt(task.taskId), (at) => at === null)
      const [shipped] = yield* until(cards(task.projectId), (all) => all[0]?.change?.number === 2)
      assert.isUndefined(shipped?.held)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live(
    'steps a change with an open pull request back into prototyping and on into a change again, on one task, branch and pull request',
    () => {
      const { working, bare, github } = onGitHub()
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const runs = yield* Runs
        const task = yield* opened(working)
        const lead = yield* leadOf(task)
        const pushed = git(bare, 'rev-parse', BRANCH)
        const reviewed = git(task.path, 'rev-parse', 'HEAD')
        const reviews = () =>
          Effect.map(
            sql<{ n: number }>`
            SELECT count(*) AS n FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
            JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} AND n.node_key = 'review' AND a.state <> 'cancelled'`,
            ([row]) => row?.n ?? 0,
          )
        const before = yield* reviews()

        // "Let's step back and prototype this": the same task, in place. No review, so its card's track drops the step; its pull
        // request stays open as it is, and nothing more goes to it.
        const back = yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
        assert.match(back, /made it a Prototype: no review, ending with its branch, PR #1 stays open as it is, and nothing more goes to it/)
        assert.notInclude(back, 'closed')
        assert.deepStrictEqual(
          github.changes.map((one) => one.state),
          ['open'],
        )
        const [prototyping] = yield* until(cards(task.projectId), (all) =>
          (all[0]?.plan?.steps ?? []).every((step) => step.key !== 'review' || step.skipped),
        )
        assert.strictEqual(prototyping?.change?.number, 1)
        assert.lengthOf(yield* runsOf(task.taskId), 1)

        // Prototyping on the same branch: what the lead commits stays here, and the person's Ship sends nothing to the pull request.
        // Its lab page, the directions' switcher, stays out of the commits, in a folder git ignores.
        mkdirSync(join(task.path, 'lab'), { recursive: true })
        writeFileSync(join(task.path, 'lab', '.gitignore'), '*\n')
        writeFileSync(join(task.path, 'lab', 'directions.html'), '<p>A · B · C</p>')
        yield* say(task.threadId, 'Try a flatter panel. [lead:commit]')
        yield* answered(task.threadId, task.turns + 1)
        yield* until(heldAt(task.taskId), (at) => at !== null)
        const prototyped = git(task.path, 'rev-parse', 'HEAD')
        assert.notStrictEqual(prototyped, reviewed)
        // Its lead's own push sends nothing either: the pull request stays as it is.
        assert.match(yield* callTool(lead, 'push_to_pull_request', {}), /^Nothing pushed: this task ends on its branch now/)
        assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
        yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
        yield* until(runsOf(task.taskId), (all) => all.length === 2 && all.every((run) => run.state !== 'running'))
        const kept = (yield* results(task.threadId)).at(-1)?.summary
        assert.match(typeof kept === 'string' ? kept : '', /PR #1 stays as it is, and nothing more goes to it/)
        assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
        assert.strictEqual(yield* reviews(), before)

        // The person picks a direction: a change again, on the same task. Its review comes back, to read what its lead builds at
        // Ship rather than the pull request's old head now, and the same pull request carries on.
        const on = yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Change', why: 'the person picked a direction' })
        assert.match(on, /made it a Change: reviewer set to .+, ending in a draft pull request, its work goes on in PR #1 again/)
        const [changed] = yield* until(cards(task.projectId), (all) =>
          (all[0]?.plan?.steps ?? []).some((step) => step.key === 'review' && !step.skipped),
        )
        assert.strictEqual(changed?.change?.number, 1)
        assert.strictEqual(yield* reviews(), before)

        yield* say(task.threadId, 'Build direction A. [lead:commit]')
        yield* answered(task.threadId, task.turns + 2)
        yield* until(heldAt(task.taskId), (at) => at !== null)
        yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
        // One review, over the whole change: from where it started, not from what a review read before it stepped back.
        const [brief] = yield* until(
          sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'The person ships this change, back from prototyping%'`,
          (rows) => rows.length === 1,
        )
        const [{ base } = { base: '' }] = yield* sql<{
          base: string
        }>`SELECT base_commit AS base FROM folders WHERE task_id = ${task.taskId}`
        assert.include(brief?.body, 'Review all of it')
        assert.include(brief?.body, `git diff ${base.slice(0, 12)}`)
        assert.notInclude(brief?.body, `git diff ${reviewed.slice(0, 12)}`)
        // Then up to the same pull request: no other opens.
        yield* until(
          Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
          ([there, here]) => there === here && there !== pushed,
        )
        assert.deepStrictEqual(
          github.changes.map((one) => [one.number, one.state]),
          [[1, 'open']],
        )
        const [card] = yield* until(cards(task.projectId), (all) => all[0]?.held === undefined && all[0]?.phase === 'ready')
        assert.strictEqual(card?.change?.number, 1)
        // All along in the one worktree, where the lab page still is, and none of it in what went up.
        const worktrees = yield* sql<{ path: string }>`SELECT path FROM folders WHERE task_id = ${task.taskId} AND access = 'write'`
        assert.deepStrictEqual(
          worktrees.map((one) => one.path),
          [task.path],
        )
        assert.isTrue(existsSync(join(task.path, 'lab', 'directions.html')))
        assert.notInclude(git(bare, 'ls-tree', '-r', '--name-only', BRANCH), 'lab/')
      }).pipe(Effect.provide(runtimeWith(github)))
    },
  )

  it.live('stepped back into prototyping, a push of its own task by its lead sends nothing to its pull request, held or not', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const lead = yield* leadOf(task)
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
      // A prototype's commit with nothing holding it, as while its first run is still at work: push_task, the card's Push, has it.
      writeFileSync(join(task.path, 'flat.md'), 'A flatter panel.\n')
      git(task.path, 'add', '-A')
      git(task.path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Try a flatter panel')
      yield* sql`UPDATE folders SET held_at = NULL WHERE task_id = ${task.taskId}`
      const head = git(task.path, 'rev-parse', 'HEAD')
      assert.match(
        yield* callTool(lead, 'push_task', { head, why: 'trying it' }),
        /Nothing pushed: this task ends on its branch now, stepped back from its pull request/,
      )
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.deepStrictEqual(
        github.changes.map((one) => [one.state, one.draft]),
        [['open', true]],
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('stepped back into prototyping, a Ship of only a merge of main sends nothing to its pull request', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* opened(working)
      const lead = yield* leadOf(task)
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
      // Only main's commits wait: the fast lane that sends a merge of the base up at once doesn't run while it prototypes.
      mainMovesOn(bare, task.path)
      git(task.path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'merge', '-q', '--no-edit', 'origin/main')
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(runsOf(task.taskId), (all) => all.length === 2 && all.every((run) => run.state !== 'running'))
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.deepStrictEqual(
        github.changes.map((one) => [one.state, one.draft]),
        [['open', true]],
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('stepped back into prototyping, a Ship sends nothing to a pull request that stands open and can’t be read', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const lead = yield* leadOf(task)
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
      writeFileSync(join(task.path, 'flat.md'), 'A flatter panel.\n')
      git(task.path, 'add', '-A')
      git(task.path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'commit', '-q', '-m', 'Try a flatter panel')
      // As its Ship begins, what was last seen of it is in a shape this Althar doesn't know, as a newer one keeps it.
      yield* sql.unsafe(
        `CREATE TRIGGER unread AFTER INSERT ON runs BEGIN UPDATE external_links SET snapshot = json_remove(snapshot, '$.words') WHERE kind = 'change'; END`,
      )
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(runsOf(task.taskId), (all) => all.length === 2 && all.every((run) => run.state !== 'running'))
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('a review stopped as its change stepped back into prototyping counts for nothing once it is a change again', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[review:pass] [review:wait-later]')
      const lead = yield* leadOf(task)
      yield* say(task.threadId, 'Tighten it. [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      // Ship's review starts, reading the branch, and is stopped when the person steps back.
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        sql<{ n: number }>`
          SELECT count(*) AS n FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%'`,
        ([row]) => (row?.n ?? 0) === 1,
      )
      yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Prototype', why: 'the person asked' })
      yield* until(runsOf(task.taskId), (all) => all.every((run) => run.state !== 'running'))
      yield* callTool(lead, 'change_part', { part: 'preset', preset: 'Change', why: 'the person picked a direction' })
      // The next Ship's review reads all of it: what the stopped one began on, too.
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      const [brief] = yield* until(
        sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'The person ships this change, back from prototyping%'`,
        (rows) => rows.length === 1,
      )
      const [{ base } = { base: '' }] = yield* sql<{
        base: string
      }>`SELECT base_commit AS base FROM folders WHERE task_id = ${task.taskId}`
      assert.include(brief?.body, `git diff ${base.slice(0, 12)}`)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

/** The lead of a task's thread, as its tools are called. */
const leadOf = (task: { readonly projectId: string; readonly threadId: string; readonly taskId: string }) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [lead] = yield* sql<{ id: string }>`
      SELECT id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at DESC LIMIT 1`
    return { role: 'lead' as const, projectId: task.projectId, threadId: task.threadId, sessionId: lead?.id ?? '', taskId: task.taskId }
  })

/** What needs the person on the task, once something does. */
const attentionOf = (threadId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const [call] = yield* until(
      Effect.map(queries.thread(threadId), (snapshot) => snapshot.attention),
      (attention) => attention.length === 1,
    )
    return call ?? assert.fail('nothing needs the person')
  })

describe('a Ship', () => {
  it.live('is refused for a task it can’t find, and while the lead is at work; the lead’s own waits for its turn to end', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const sessions = yield* Sessions
      const unknown = yield* Effect.flip(runs.ship({ envelope: yield* Runtime.envelope('task.ship', {}), taskId: 'task_none' }))
      assert.strictEqual((unknown as { readonly _tag: string })._tag, 'NotFound')

      const task = yield* opened(working, '[coordinator:plan-no-review]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      // Within a turn that takes a while, the lead commits and asks to push.
      yield* say(task.threadId, 'Push it now. push pls [lead:push] [lead:slowly]')
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      // The person's Ship while it works is refused: it ships with what the turn does, once that's done.
      const refused = yield* Effect.flip(
        runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId }),
      )
      assert.instanceOf(refused, ShipRefused)
      assert.strictEqual((refused as ShipRefused).why, 'working')
      // Its lead's own Ship, asked in that turn, waits for the turn to end, then sends up what it committed.
      const told = yield* callTool(yield* leadOf(task), 'ship_task', {})
      assert.match(told, /^Althar ships this task once your turn ends: /)
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'Tidy up before pushing')
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.strictEqual((yield* results(task.threadId)).at(-1)?.summary, 'Shipped 1 commit to PR #1.')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('its lead asked for in its turn is kept while the task is still at work after it, and runs once it isn’t', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Push it now. push pls [lead:push] [lead:slowly]')
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      const told = yield* callTool(yield* leadOf(task), 'ship_task', { far: 'ready' })
      assert.match(told, /^Althar ships this task once your turn ends: /)
      // Asked again in the same turn, as the person said otherwise, it is the same Ship, going as said last.
      assert.match(yield* callTool(yield* leadOf(task), 'ship_task', { far: 'push' }), /^Althar ships this task once your turn ends: /)
      // Something of the task is still at work once the turn is over, as a review reading or a turn Althar sends next is.
      yield* sql`UPDATE threads SET waits_for_place = ${new Date().toISOString()} WHERE id = ${task.threadId}`
      yield* until(sessions.busy(task.threadId), (busy) => !busy)
      yield* Effect.sleep(Duration.seconds(2))
      // Kept, not refused: nothing went up, and the task says nothing of a Ship that couldn't start.
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      const notices = yield* sql<{ title: string }>`
        SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'`
      assert.notInclude(
        notices.map((notice) => notice.title),
        'Shipping could not start. The task is still at work. Ship again once its turn ends.',
      )
      // Once nothing is, it ships what the turn committed, once.
      yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${task.threadId}`
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'Tidy up before pushing')
      yield* until(results(task.threadId), (said) => said.at(-1)?.summary === 'Shipped 1 commit to PR #1.')
      const shipped = yield* sql<{ far: string | null }>`
        SELECT json_extract(parameters, '$.ships.route.far') AS far FROM runs WHERE task_id = ${task.taskId} AND plan_id IS NULL`
      assert.deepStrictEqual(
        shipped.map((one) => one.far),
        ['push'],
      )
      yield* Effect.sleep(Duration.seconds(1))
      assert.lengthOf(
        (yield* results(task.threadId)).filter((said) => said.summary === 'Shipped 1 commit to PR #1.'),
        1,
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('its lead asked for in its turn while a Ship’s review reads waits for that review, then sends what the turn made', () => {
    const { working, bare, github } = onGitHub()
    // The review reads until the test lets it go on; the lead's slow turn keeps its own pace.
    let reading = false
    const review: Holds = {
      has: (marker) => marker === '[review:slowly]',
      open: () => {
        reading = false
      },
      opened: () => !reading,
    }
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const sessions = yield* Sessions
      const task = yield* opened(working, '[review:pass] [review:slowly]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      // The person ships it, and its review reads.
      reading = true
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      const reviewOf = sql<{ state: string }>`
        SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} AND r.plan_id IS NULL AND n.node_key = 'review'
        ORDER BY r.created_at, r.rowid`
      yield* until(reviewOf, (rows) => rows[0]?.state === 'running')
      // Meanwhile the person asks its lead for more, and to push it: its lead ships its own task in that turn.
      yield* say(task.threadId, 'And log each retry, then push it. push pls [lead:push] [lead:slowly]')
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      assert.match(yield* callTool(yield* leadOf(task), 'ship_task', {}), /^Althar ships this task once your turn ends: /)
      yield* until(sessions.busy(task.threadId), (busy) => !busy)
      // The turn is over and the review still reads: kept, nothing refused, nothing up yet.
      assert.strictEqual((yield* reviewOf)[0]?.state, 'running')
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      const warned = sql<{ title: string }>`
        SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'
          AND json_extract(content, '$.severity') = 'warning'`
      assert.lengthOf(yield* warned, 0)
      // The review reports: what it read goes up, then the kept Ship sends what the turn made, its own review first.
      review.open('[review:slowly]')
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), 'Tidy up before pushing')
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.lengthOf(yield* warned, 0)
    }).pipe(Effect.provide(runtimeWithHolds(github, review)))
  })

  it.live('its lead asked for, once under way, takes a correction as the Ship under way does, and another ask is another Ship', () => {
    const { working, bare, github } = onGitHub()
    let reading = false
    const review: Holds = {
      has: (marker) => marker === '[review:slowly]',
      open: () => {
        reading = false
      },
      opened: () => !reading,
    }
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const task = yield* opened(working, '[review:pass] [review:slowly]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Push it now. push pls [lead:push] [lead:slowly]')
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      reading = true
      assert.match(yield* callTool(yield* leadOf(task), 'ship_task', { far: 'ready' }), /^Althar ships this task once your turn ends: /)
      yield* until(sessions.busy(task.threadId), (busy) => !busy)
      // Its turn over, the kept Ship is under way: its run admitted, its review reading.
      const ships = sql<{ far: string | null; state: string }>`
        SELECT json_extract(parameters, '$.ships.route.far') AS far, state FROM runs WHERE task_id = ${task.taskId} AND plan_id IS NULL
        ORDER BY created_at, rowid`
      yield* until(ships, (rows) => rows.length === 1 && rows[0]?.state === 'running')
      // The person says to leave it a draft: the Ship under way takes it, as their own change of its route does.
      assert.match(yield* callTool(yield* leadOf(task), 'ship_task', { far: 'push' }), /’s Ship: it now goes as far as /)
      // Asked again without a route, it is another Ship, kept for after this one: not refused.
      assert.match(yield* callTool(yield* leadOf(task), 'ship_task', {}), /^Althar ships this task once your turn ends: /)
      review.open('[review:slowly]')
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      yield* until(ships, (rows) => rows.every((row) => row.state !== 'running'))
      assert.strictEqual((yield* ships)[0]?.far, 'push')
      // Nothing more waited for the second: it says so, and nothing failed.
      yield* until(
        sql<{ title: string }>`
          SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'`,
        (rows) => rows.some((row) => row.title === 'Nothing was waiting to ship.'),
      )
      assert.lengthOf(
        yield* sql`SELECT id FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'
          AND json_extract(content, '$.severity') = 'warning'`,
        0,
      )
    }).pipe(Effect.provide(runtimeWithHolds(github, review)))
  })

  it.live('its lead asked for in its turn is let go by the person’s Stop after that turn, and never starts', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const sessions = yield* Sessions
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Push it now. push pls [lead:push] [lead:slowly]')
      yield* until(sessions.busy(task.threadId), (busy) => busy)
      assert.match(yield* callTool(yield* leadOf(task), 'ship_task', {}), /^Althar ships this task once your turn ends: /)
      yield* sql`UPDATE threads SET waits_for_place = ${new Date().toISOString()} WHERE id = ${task.threadId}`
      // The turn ends as it should, then the person stops the task while the Ship is still kept.
      yield* until(sessions.busy(task.threadId), (busy) => !busy)
      yield* (yield* Tasks).stop({ envelope: yield* Runtime.envelope('task.stop', {}), taskId: task.taskId })
      yield* sql`UPDATE threads SET waits_for_place = NULL WHERE id = ${task.threadId}`
      yield* until(
        sql<{ title: string }>`
          SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'`,
        (rows) => rows.some((row) => row.title === 'The Ship its lead asked for won’t run: the task was stopped.'),
      )
      yield* Effect.sleep(Duration.seconds(3))
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.lengthOf(yield* sql`SELECT id FROM runs WHERE task_id = ${task.taskId} AND plan_id IS NULL`, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('its lead asks for where it could never ship fails the call, so the lead doesn’t say it’s on its way', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const unknown = yield* Effect.flip(
        runs.ship({ envelope: yield* Runtime.envelope('task.ship', {}), taskId: 'task_none', afterTurn: true }),
      )
      assert.strictEqual((unknown as { readonly _tag: string })._tag, 'NotFound')
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      // A change it doesn't have: refused as it is asked, not later on the task.
      const unnamed = yield* callToolWhole(yield* leadOf(task), 'ship_task', { change: 'No such change' })
      assert.isTrue(unnamed.isError)
      assert.match(JSON.stringify(unnamed.content), /no change “No such change”/)
      // Settled as abandoned under its lead: nothing of it ships any more.
      yield* sql`UPDATE tasks SET state = 'abandoned' WHERE id = ${task.taskId}`
      const refused = yield* Effect.flip(
        runs.ship({ envelope: yield* Runtime.envelope('task.ship', {}), taskId: task.taskId, afterTurn: true }),
      )
      assert.instanceOf(refused, ShipRefused)
      const whole = yield* callToolWhole(yield* leadOf(task), 'ship_task', {})
      assert.isTrue(whole.isError)
      assert.notMatch(JSON.stringify(whole.content), /once your turn ends/)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('that can’t reach the host needs the person, and ships what two turns committed once they answer', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      // Two turns, each committing: both wait for one Ship.
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      yield* say(task.threadId, 'And log each retry. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 2)
      yield* until(cards(task.projectId), (all) => all[0]?.held?.commits === 2)

      // The remote can't be reached: what Ship sends can't go, and the person is asked.
      renameSync(bare, `${bare}-away`)
      // The coordinator ships it, as the person asked it to.
      const threadId = yield* (yield* Coordinator).thread(task.projectId)
      const coordinator = { role: 'coordinator' as const, projectId: task.projectId, threadId, sessionId: 'none', taskId: null }
      const slug = (yield* sql<{ slug: string }>`SELECT slug FROM tasks WHERE id = ${task.taskId}`)[0]?.slug ?? ''
      assert.match(yield* callTool(coordinator, 'ship_task', { task: slug }), new RegExp(`^Shipping ${slug}: `))
      const call = yield* attentionOf(task.threadId)
      assert.deepInclude(call.stuck, { step: 'publish', why: 'failed_to_start' })
      renameSync(`${bare}-away`, bare)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.isNotNull(yield* heldAt(task.taskId))

      // Back, and asked to try again, both commits go up at once.
      yield* runs.answerStuck({
        envelope: yield* Runtime.envelope('attention.answer_stuck', {}),
        attentionId: call.id,
        answer: { kind: 'retry', agentId: 'claude-code' },
      })
      yield* until(
        Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD')] as const),
        ([there, here]) => there === here && there !== pushed,
      )
      assert.strictEqual(git(bare, 'rev-list', '--count', `${pushed}..${BRANCH}`), '2')
      yield* until(heldAt(task.taskId), (at) => at === null)
      yield* until(results(task.threadId), (said) => said.at(-1)?.summary === 'Shipped 2 commits to PR #1.')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('leaves its lead nothing to wait on the person for in a turn, nor while its review reads', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[review:pass] [review:wait-later]')
      const lead = yield* leadOf(task)
      // In a turn, with no step open: its question is its answer.
      assert.match(
        yield* callTool(lead, 'wait_for_person', { question: 'Retry twice or three times?' }),
        /^No step is open, so there is nothing to hold: /,
      )
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(
        sql<{ state: string }>`
          SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
          JOIN runs r ON r.id = e.run_id WHERE r.task_id = ${task.taskId} AND r.plan_id IS NULL AND n.node_key = 'review'`,
        (rows) => rows[0]?.state === 'running',
      )
      // While the Ship's review reads, no step of the lead's is open: nothing waits on the person for it.
      assert.strictEqual(
        yield* callTool(lead, 'wait_for_person', { question: 'Retry twice or three times?' }),
        'No step is waiting on you, so there is nothing to wait on the person for.',
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('pushes the branch of a task that ends with it, opening nothing, and Open pull request opens its first, a draft', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const queries = yield* Queries
      const tasks = yield* Tasks
      const task = yield* opened(working, '[coordinator:plan-no-review]', 'none')
      const keep = Effect.gen(function* () {
        return yield* tasks.keep({ envelope: yield* Runtime.envelope('task.keep', { taskId: task.taskId }), taskId: task.taskId })
      })
      assert.lengthOf(github.changes, 0)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const board = yield* queries.board(task.projectId)
      const held = board.tasks.find((card) => card.taskId === task.taskId)
      assert.strictEqual(held?.phase, 'ready')
      assert.isAbove(held?.held?.commits ?? 0, 0)
      // Kept for later while its commits wait for Ship: out of Needs you, its commits held still, and Ship there.
      assert.isTrue(yield* keep)
      const kept = (yield* queries.board(task.projectId)).tasks.find((card) => card.taskId === task.taskId)
      assert.strictEqual(kept?.phase, 'kept')
      assert.isAbove(kept?.held?.commits ?? 0, 0)
      // Ship sends it up as the task ends: its branch, and no pull request (a task is a conversation plus parts: one that
      // ends with its branch, as a prototype does or a change that dropped its pull request, stays a branch).
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD'))
      assert.lengthOf(github.changes, 0)
      // Shipped, it stays kept: nothing waits on the person now.
      yield* until(
        Effect.map(queries.board(task.projectId), (board) => board.tasks.find((card) => card.taskId === task.taskId)),
        (card) => card?.phase === 'kept' && card.held === undefined,
      )
      // The person opens its pull request on purpose, from its Change card: a draft.
      yield* runs.publish(task.taskId, 'person')
      assert.deepStrictEqual([github.changes[0]?.source, github.changes[0]?.draft], [BRANCH, true])
      const [card] = yield* until(cards(task.projectId), (all) => all[0]?.change?.number === 1)
      assert.isUndefined(card?.held)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('reads a stopped task held for Ship kept at its first board read after Keep, before its card is worked out again', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const queries = yield* Queries
      const tasks = yield* Tasks
      const task = yield* opened(working, '[coordinator:plan-no-review]', 'none')
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      // Stopped, its hold surviving: it waits on Ship, ready, and Keep for later keeps it.
      yield* sql`UPDATE runs SET state = 'suspended' WHERE task_id = ${task.taskId}`
      const card = Effect.map(queries.board(task.projectId, true), (board) => board.tasks.find((one) => one.taskId === task.taskId))
      yield* until(card, (one) => one?.phase === 'ready' && one.held !== undefined)
      assert.isTrue(yield* tasks.keep({ envelope: yield* Runtime.envelope('task.keep', { taskId: task.taskId }), taskId: task.taskId }))
      // The window's read right after the answer, with no card of it saved since: worked out without its worktrees, it is
      // kept still, never stopped.
      yield* sql`DELETE FROM board_card_views WHERE task_id = ${task.taskId}`
      assert.strictEqual((yield* card)?.phase, 'kept')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live(
    'keeps a task held for Ship, and its pull request opening after reads ready with Ship on the board as the window reads it',
    () => {
      const { working, github } = onGitHub()
      return Effect.gen(function* () {
        const sql = yield* SqlClient.SqlClient
        const queries = yield* Queries
        const tasks = yield* Tasks
        const task = yield* opened(working, '[coordinator:plan-no-review]', 'none')
        yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
        yield* answered(task.threadId, task.turns + 1)
        yield* until(heldAt(task.taskId), (at) => at !== null)
        assert.isTrue(yield* tasks.keep({ envelope: yield* Runtime.envelope('task.keep', { taskId: task.taskId }), taskId: task.taskId }))
        // As the window reads the board, from what is saved of each card: kept, its commits held still.
        const cached = Effect.map(queries.board(task.projectId, true), (board) => board.tasks.find((card) => card.taskId === task.taskId))
        const kept = yield* until(cached, (card) => card?.phase === 'kept' && card.held !== undefined)
        assert.isAbove(kept?.held?.commits ?? 0, 0)
        // A pull request of its own opening after it was kept, its row kept still: ready, to accept, and Ship there for what waits.
        const at = new Date().toISOString()
        yield* sql`INSERT INTO external_links ${sql.insert({
          id: `xlink_${'6'.repeat(32)}`,
          projectId: task.projectId,
          taskId: task.taskId,
          connectionId: null,
          product: 'github',
          kind: 'change',
          externalId: '9',
          ref: '9',
          key: '9',
          url: 'https://github.com/meridian/api/pull/9',
          ...snapshotColumns({
            number: 9,
            title: 'Retry',
            url: 'https://github.com/meridian/api/pull/9',
            state: 'open',
            draft: false,
          }),
          createdAt: at,
          updatedAt: at,
        })}`
        const ready = yield* until(cached, (card) => card?.phase === 'ready' && card.held !== undefined)
        assert.isNotNull((yield* sql<{ keptAt: string | null }>`SELECT kept_at FROM tasks WHERE id = ${task.taskId}`)[0]?.keptAt)
        assert.isAbove(ready?.held?.commits ?? 0, 0)
      }).pipe(Effect.provide(runtimeWith(github)))
    },
  )

  it.live('leaves a round opened before talking became turns to end as it did: reviewed, then in the next pull request', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working)
      squashMerge(bare, BRANCH)
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(cards(task.projectId), (all) => all[0]?.phase === 'settled')
      // A round a person's words opened before the update, on the lead's session, still under way after it: one that doesn't
      // publish itself, but ends as such a round did.
      const lead = yield* leadOf(task)
      assert.isTrue(yield* runs.madeRound(task.taskId, lead.sessionId))
      yield* sql`UPDATE runs SET parameters = json_remove(parameters, '$.publishes') WHERE task_id = ${task.taskId} AND plan_id IS NULL`
      // Its lead commits after the merge, then reports.
      writeFileSync(join(task.path, 'retry.md'), 'Twice.\n')
      git(task.path, 'add', 'retry.md')
      git(task.path, 'commit', '-q', '-m', 'Retry twice')
      yield* callTool(lead, 'finish_step', {
        summary: 'Retries twice now.',
        built: 'Checkout retries twice.',
        descriptions: [{ text: 'Retries twice.' }],
      })
      // Reviewed for what it changed since the round began, it opens the next pull request, a draft, with that commit.
      yield* until(
        sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The task''s earlier work%'`,
        (rows) => rows.length === 1,
      )
      yield* until(
        Effect.sync(() => github.changes.length),
        (count) => count === 2,
      )
      assert.deepStrictEqual([github.changes[1]?.source, github.changes[1]?.draft], [`${BRANCH}-2`, true])
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', `${BRANCH}-2`), 'Retry twice')
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('stopped as such a round ends, opens nothing by itself, while the person’s own press still does', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      squashMerge(bare, BRANCH)
      github.mergeByHand(1)
      yield* (yield* Changes).refresh(task.taskId)
      yield* until(cards(task.projectId), (all) => all[0]?.phase === 'settled')
      const lead = yield* leadOf(task)
      assert.isTrue(yield* runs.madeRound(task.taskId, lead.sessionId))
      yield* sql`UPDATE runs SET parameters = json_remove(parameters, '$.publishes') WHERE task_id = ${task.taskId} AND plan_id IS NULL`
      writeFileSync(join(task.path, 'retry.md'), 'Twice.\n')
      git(task.path, 'add', 'retry.md')
      git(task.path, 'commit', '-q', '-m', 'Retry twice')
      // The stop comes once the step is over and before the run is, as git or the host is asked in between.
      yield* sql`CREATE TRIGGER stopped_as_it_ends AFTER UPDATE OF state ON node_attempts WHEN new.state = 'succeeded' BEGIN
        UPDATE runs SET state = 'suspended' WHERE plan_id IS NULL AND state = 'running'; END`
      yield* callTool(lead, 'finish_step', {
        summary: 'Retries twice now.',
        built: 'Checkout retries twice.',
        descriptions: [{ text: 'Retries twice.' }],
      })
      const [round] = yield* sql<{ state: string }>`SELECT state FROM runs WHERE task_id = ${task.taskId} AND plan_id IS NULL`
      assert.strictEqual(round?.state, 'suspended')
      assert.lengthOf(github.changes, 1)
      // Theirs to open all the same: had the round opened one, this would be refused.
      yield* until((yield* Sessions).busy(task.threadId), (busy) => !busy)
      yield* runs.publish(task.taskId, 'person')
      assert.deepStrictEqual(
        github.changes.map((change) => change.source),
        [BRANCH, `${BRANCH}-2`],
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('with no host connected says so, and keeps holding what waits', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[coordinator:plan-no-review]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      // The connection its pull request was opened through is gone meanwhile.
      yield* sql`UPDATE external_links SET connection_id = NULL WHERE task_id = ${task.taskId}`
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      const call = yield* attentionOf(task.threadId)
      assert.deepInclude(call.stuck, { step: 'publish', why: 'not_connected' })
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      assert.isNotNull(yield* heldAt(task.taskId))
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('commits the person makes by hand', () => {
  it.live('hold the branch for Ship as the next turn begins, and nothing pushes them first', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      const pushed = git(bare, 'rev-parse', BRANCH)
      assert.isNull(yield* heldAt(task.taskId))
      // The person commits by hand in the task's folder, a while after the lead's last turn, then says something to its lead.
      writeFileSync(join(task.path, 'by-hand.txt'), 'mine\n')
      git(task.path, 'add', 'by-hand.txt')
      const later = new Date(Date.now() + 10 * 60_000).toISOString()
      execFileSync('git', ['commit', '-q', '-m', 'By hand'], { cwd: task.path, env: { ...process.env, GIT_AUTHOR_DATE: later } })
      yield* say(task.threadId, 'What do you think of it?')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      yield* answered(task.threadId, task.turns + 1)
      // Held: nothing pushed it, and its card says it waits for Ship.
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      const [card] = yield* until(cards(task.projectId), (all) => all[0]?.held !== undefined)
      assert.strictEqual(card?.held?.commits, 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

/**
 * Main moves on while the task's pull request waits: other people's merged work, written an hour before, on the host, and
 * fetched here as origin/main. With `clash`, one of them writes the file the task's lead wrote, so merging it conflicts.
 */
const mainMovesOn = (bare: string, path: string, clash = false) => {
  const clone = mkdtempSync(join(tmpdir(), 'althar-main-'))
  execFileSync('git', ['clone', '-q', bare, clone])
  const earlier = new Date(Date.now() - 60 * 60_000).toISOString()
  const env = { ...process.env, GIT_AUTHOR_DATE: earlier, GIT_COMMITTER_DATE: earlier }
  const commit = (file: string, text: string, message: string) => {
    writeFileSync(join(clone, file), text)
    git(clone, 'add', '-A')
    execFileSync('git', ['-c', 'user.name=Other', '-c', 'user.email=other@althar.test', 'commit', '-q', '-m', message], {
      cwd: clone,
      env,
    })
  }
  commit('usage.ts', 'usage\n', 'Usage card drops the time breakdown (#763)')
  commit('timing.ts', 'timing\n', 'Stop summing task timing (#767)')
  if (clash) commit('change.txt', 'theirs\n', 'Change it on main too (#770)')
  git(clone, 'push', '-q', 'origin', 'main')
  git(path, 'fetch', '-q', bare, '+main:refs/remotes/origin/main')
}

const stepsSaid = (threadId: string) => Effect.map(results(threadId), (said) => said.map((result) => result.step))

/** Its branch here and on the host are the same, and moved on from `pushed`: what waited went up. */
const wentUp = (bare: string, path: string, pushed: string) =>
  until(
    Effect.sync(() => [git(bare, 'rev-parse', BRANCH), git(path, 'rev-parse', 'HEAD')] as const),
    ([there, here]) => there === here && there !== pushed,
  )

describe('a merge of main into the task’s branch after its pull request opened', () => {
  it.live('that only brings main in pushes nothing for a Ship let go once it has read what goes', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const changes = yield* Changes
      const task = yield* opened(working, '[review:pass]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      mainMovesOn(bare, task.path)
      // Merged here, outside a turn: nothing pushes it but a Ship.
      git(task.path, '-c', 'user.name=Lead', '-c', 'user.email=lead@althar.test', 'merge', '-q', '--no-edit', 'origin/main')
      assert.isTrue(yield* changes.onlyBaseWaits(task.taskId))
      // Let go between its first look and its push (the person's Stop): asked again there, it pushes nothing.
      const refused = yield* Effect.flip(changes.sendBaseOnly(task.taskId, Effect.succeed(false)))
      assert.instanceOf(refused, ShipRefused)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      // Still wanted there, it goes up.
      yield* changes.sendBaseOnly(task.taskId, Effect.succeed(true))
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), git(task.path, 'rev-parse', 'HEAD'))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('with no conflict starts no review and no round: it goes up to the pull request, and the task stays where it was', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working, '[review:pass] [lead:merge-main]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      mainMovesOn(bare, task.path)
      // As #773's lead did once the queue sent it back: it merges main, two merged pull requests and the merge.
      yield* say(task.threadId, 'The queue sent it back. bring main in pls')
      yield* answered(task.threadId, task.turns + 1)
      assert.strictEqual(git(task.path, 'rev-list', '--count', `${pushed}..HEAD`), '3')

      // Pushed to the pull request as the turn ended, with nothing held for Ship.
      yield* wentUp(bare, task.path, pushed)
      assert.strictEqual(git(bare, 'rev-list', '--count', `${pushed}..${BRANCH}`), '3')
      assert.isNull(yield* heldAt(task.taskId))
      // No round: the plan's run is the task's only one, and its steps are the plan's.
      assert.deepStrictEqual(
        (yield* runsOf(task.taskId)).map((run) => [run.state, run.planId === null]),
        [['succeeded', false]],
      )
      assert.deepStrictEqual(yield* stepsSaid(task.threadId), ['implement', 'review', 'publish'])
      const [card] = yield* cards(task.projectId)
      assert.isUndefined(card?.held)
      assert.strictEqual(card?.phase, 'ready')
      assert.lengthOf(github.changes, 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('that settled a conflict is the task’s work: it waits for Ship, whose review reads how the merge settled it', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[review:pass] [lead:merge-main]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      mainMovesOn(bare, task.path, true)
      yield* say(task.threadId, 'Main moved. bring main in pls')
      yield* answered(task.threadId, task.turns + 1)
      const merge = git(task.path, 'rev-parse', 'HEAD')
      // Held for Ship, as a turn's own work is: nothing went up.
      yield* until(heldAt(task.taskId), (at) => at !== null)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)

      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      const [brief] = yield* until(
        sql<{ body: string }>`
          SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
          WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%'`,
        (rows) => rows.length === 1,
      )
      // It lists the merge, not main's commits as the task's, and says how to read what the merge settled.
      assert.include(brief?.body, `git show --remerge-diff ${merge.slice(0, 12)}`)
      assert.include(brief?.body, "- Merge remote-tracking branch 'origin/main'")
      assert.notInclude(brief?.body, 'Usage card')
      yield* wentUp(bare, task.path, pushed)
      yield* until(stepsSaid(task.threadId), (steps) => steps.length === 5)
      assert.deepStrictEqual(yield* stepsSaid(task.threadId), ['implement', 'review', 'publish', 'review', 'publish'])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('with a commit of the task’s own after it, ships as today: held, reviewed, then sent up', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* opened(working, '[review:pass] [lead:merge-main]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      mainMovesOn(bare, task.path)
      yield* say(task.threadId, 'bring main in pls and tidy')
      yield* answered(task.threadId, task.turns + 1)
      yield* until(heldAt(task.taskId), (at) => at !== null)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), pushed)
      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* wentUp(bare, task.path, pushed)
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.deepStrictEqual(yield* stepsSaid(task.threadId), ['implement', 'review', 'publish', 'review', 'publish'])
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('sent back by the merge queue for its checks, its lead brings main in with update_branch: no new steps, no round', () => {
    // As #773 was: the queue's build failed a job main passes, so the send-back is the pull request's own and wakes its lead.
    const { working, bare, github } = onGitHub({
      checksOn: (sha) =>
        sha === 'group-sha'
          ? [{ name: 'test', state: 'failed', log: 'FAIL retry.test.ts' }]
          : sha.startsWith('main')
            ? [{ name: 'test', state: 'passed' }]
            : undefined,
    })
    const agent = script()
    return Effect.gen(function* () {
      const changes = yield* Changes
      github.mergeQueue()
      const task = yield* opened(working, '[review:pass]')
      // Sent back, told an update from main is update_branch's, it calls that, and nothing of its plan again.
      agent.lead.push([{ call: 'update_branch', input: { pull_request: '#1' } }])
      const pushed = git(bare, 'rev-parse', BRANCH)
      const [card] = yield* cards(task.projectId)
      yield* changes.merge(task.taskId, card?.change?.head ?? '')
      yield* changes.refresh(task.taskId)
      // As #773 was: behind main, and out of the queue for its checks, not for a conflict.
      github.fallBehind(1)
      github.queueCommit(1, 'group-sha')
      github.dequeue(1, 'checks')
      yield* changes.refresh(task.taskId)
      yield* until(
        Effect.sync(() => github.branchesUpdated.length),
        (count) => count === 1,
      )
      yield* answered(task.threadId, task.turns + 1)
      // The host merged main into the pull request's branch; the lead redid nothing, and Althar started nothing.
      assert.deepStrictEqual(
        github.branchesUpdated.map((one) => one.number),
        [1],
      )
      assert.deepStrictEqual(
        agent.answered.flatMap((one) => (one.call === 'update_branch' ? [one.refused] : [])),
        [false],
      )
      // As it was told in the turn it called it: out of the queue for its checks, and an update from main is update_branch's.
      played(agent)
      const [told] = agent.given
      assert.include(told?.prompt, 'The merge queue took PR #1 out')
      assert.include(told?.prompt, 'call update_branch')
      assert.strictEqual(git(task.path, 'rev-parse', 'HEAD'), pushed)
      assert.isNull(yield* heldAt(task.taskId))
      assert.deepStrictEqual(
        (yield* runsOf(task.taskId)).map((run) => [run.state, run.planId === null]),
        [['succeeded', false]],
      )
      assert.deepStrictEqual(yield* stepsSaid(task.threadId), ['implement', 'review', 'publish'])
    }).pipe(Effect.provide(runtimeWith(github, agent)))
  })

  it.live('held for Ship before, as #773 was, Ship sends it up with no review and no round', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working, '[review:pass]')
      const pushed = git(bare, 'rev-parse', BRANCH)
      mainMovesOn(bare, task.path)
      git(task.path, '-c', 'user.name=Fake', '-c', 'user.email=fake@althar.test', 'merge', '-q', '--no-edit', 'origin/main')
      // Held as Althar held #773's merge: main's commits taken for the person's by hand.
      const at = new Date().toISOString()
      yield* sql`UPDATE folders SET held_at = ${at} WHERE task_id = ${task.taskId}`
      const [held] = yield* until(cards(task.projectId), (all) => all[0]?.held !== undefined)
      assert.strictEqual(held?.held?.commits, 3)

      yield* runs.ship({ envelope: yield* Runtime.envelope('task.ship', { taskId: task.taskId }), taskId: task.taskId })
      yield* wentUp(bare, task.path, pushed)
      yield* until(heldAt(task.taskId), (at) => at === null)
      assert.lengthOf(yield* runsOf(task.taskId), 1)
      assert.deepStrictEqual(yield* stepsSaid(task.threadId), ['implement', 'review', 'publish'])
      const notices = yield* sql<{ title: string }>`
        SELECT json_extract(content, '$.title') AS title FROM thread_items WHERE thread_id = ${task.threadId} AND kind = 'notice'`
      assert.include(
        notices.map((one) => one.title),
        'Pushed 3 commits to PR #1. They only bring its base branch in, so they start no review.',
      )
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('releasing holds', () => {
  it.live('releases only the selected local writable folder', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const [local] = yield* sql<{ id: string; heldAt: string }>`SELECT id, held_at FROM folders WHERE task_id = ${task.taskId}`
      const other = yield* otherDeviceHold(task.taskId)
      const selected = `ws_${'a'.repeat(32)}`
      const readOnly = `ws_${'b'.repeat(32)}`
      yield* sql`
        INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, held_at, reviewing)
        SELECT ${selected}, project_id, task_id, binding_id, device_id, 'write', path, base_ref, base_commit, branch || '-other', state, created_at, held_at, NULL
        FROM folders WHERE id = ${local!.id}`
      yield* sql`
        INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, held_at, reviewing)
        SELECT ${readOnly}, project_id, task_id, binding_id, device_id, 'read', path, base_ref, base_commit, branch, state, created_at, held_at, 'https://example.test/review/1'
        FROM folders WHERE id = ${local!.id}`

      yield* (yield* Changes).releaseHolds(task.taskId, 'shipped', [selected, other.folder, readOnly])
      assert.isNull(yield* holdOn(selected))
      assert.strictEqual(yield* holdOn(local!.id), local!.heldAt)
      assert.strictEqual(yield* holdOn(other.folder), other.held)
      assert.strictEqual(yield* holdOn(readOnly), local!.heldAt)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('holds commits beyond the accepted head until that head is included', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const task = yield* opened(working)
      const [local] = yield* sql<{ id: string }>`SELECT id FROM folders WHERE task_id = ${task.taskId}`
      const accepted = git(task.path, 'rev-parse', 'HEAD')
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const current = git(task.path, 'rev-parse', 'HEAD')
      const changes = yield* Changes
      // Simulate a hold released before the accepted boundary is reconciled.
      yield* sql`UPDATE folders SET held_at = NULL WHERE id = ${local!.id}`
      yield* changes.releaseHolds(task.taskId, 'shipped', [local!.id], { [local!.id]: accepted })
      const held = yield* holdOn(local!.id)
      assert.isNotNull(held)
      yield* changes.releaseHolds(task.taskId, 'shipped', [local!.id], { [local!.id]: accepted })
      assert.strictEqual(yield* holdOn(local!.id), held)
      yield* changes.releaseHolds(task.taskId, 'shipped', [local!.id], { [local!.id]: current })
      assert.isNull(yield* holdOn(local!.id))
      yield* changes.releaseHolds(task.taskId, 'shipped', [local!.id], { [local!.id]: current })
      assert.isNull(yield* holdOn(local!.id))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('leaves another device’s hold alone when no heads are supplied', () => {
    const { working, github } = onGitHub()
    return Effect.gen(function* () {
      const task = yield* opened(working)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const other = yield* otherDeviceHold(task.taskId)
      yield* (yield* Changes).releaseHolds(task.taskId, 'left')
      assert.isNull(yield* heldAt(task.taskId))
      assert.strictEqual(yield* holdOn(other.folder), other.held)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})

describe('Merge, with commits not shipped', () => {
  it.live('Merge now sends what waits up and merges at once, and its review after the merge reads only that', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working)
      const reviewed = git(task.path, 'rev-parse', 'HEAD')
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const other = yield* otherDeviceHold(task.taskId)
      const tweak = git(task.path, 'rev-parse', 'HEAD')

      yield* runs.mergeWaiting({
        envelope: yield* Runtime.envelope('task.merge', { taskId: task.taskId, how: 'now' }),
        taskId: task.taskId,
        how: 'now',
        head: git(bare, 'rev-parse', BRANCH),
      })
      // Up and merged at once: no review before it, no Ship run.
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), git(task.path, 'log', '-1', '--format=%s', tweak))
      assert.deepStrictEqual(
        github.merged.map((one) => [one.number, one.how]),
        [[1, 'merge']],
      )
      assert.isNull(yield* heldAt(task.taskId))
      assert.strictEqual(yield* holdOn(other.folder), other.held)
      assert.lengthOf(yield* runsOf(task.taskId), 1)
      // Reviewed after the merge, in the task, from what the plan's review read: only the tweak.
      const [owed] = yield* until(
        sql<{ state: string; base: string | null }>`SELECT state, base FROM merge_reviews WHERE task_id = ${task.taskId}`,
        (rows) => rows[0]?.state === 'clear' || rows[0]?.state === 'found',
      )
      assert.strictEqual(owed?.base, reviewed)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('Merge now is refused where its pull request moved on since the person saw it, and sends nothing', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* opened(working)
      const there = git(bare, 'rev-parse', BRANCH)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const refused = yield* Effect.flip(
        runs.mergeWaiting({
          envelope: yield* Runtime.envelope('task.merge', { taskId: task.taskId, how: 'now' }),
          taskId: task.taskId,
          how: 'now',
          head: git(bare, 'rev-parse', `${BRANCH}^`),
        }),
      )
      assert.instanceOf(refused, ChangedSinceSeen)
      assert.lengthOf(github.merged, 0)
      assert.strictEqual(git(bare, 'rev-parse', BRANCH), there)
      assert.isNotNull(yield* heldAt(task.taskId))
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('Review and merge ships what waits with one review, then merges it', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const runs = yield* Runs
      const task = yield* opened(working)
      yield* say(task.threadId, 'Make it retry twice. tidy pls [lead:commit]')
      yield* until(heldAt(task.taskId), (at) => at !== null)
      const tweak = git(task.path, 'rev-parse', 'HEAD')

      yield* runs.mergeWaiting({
        envelope: yield* Runtime.envelope('task.merge', { taskId: task.taskId, how: 'review' }),
        taskId: task.taskId,
        how: 'review',
        head: git(bare, 'rev-parse', BRANCH),
      })
      // A Ship's run that merges: its review reads what waited, then it goes up and merges.
      yield* until(
        Effect.sync(() => github.merged.length),
        (count) => count === 1,
      )
      assert.strictEqual(git(bare, 'log', '-1', '--format=%s', BRANCH), git(task.path, 'log', '-1', '--format=%s', tweak))
      const runs_ = yield* runsOf(task.taskId)
      assert.lengthOf(runs_, 2)
      // A Ship all the way: its route goes to merge.
      assert.deepStrictEqual(JSON.parse(runs_[1]?.parameters ?? '{}').ships?.route, { review: true, far: 'merge' })
      const asked = yield* sql<{ body: string }>`
        SELECT i.body FROM user_inputs i JOIN threads t ON t.id = i.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' AND i.body LIKE 'More to review. The person ships%'`
      assert.lengthOf(asked, 1)
      // Reviewed before it merged: nothing is owed after.
      const [after] = yield* sql<{ n: number }>`SELECT count(*) AS n FROM merge_reviews WHERE task_id = ${task.taskId}`
      assert.strictEqual(after?.n, 0)
    }).pipe(Effect.provide(runtimeWith(github)))
  })

  it.live('with nothing waiting, either merges it as it stands', () => {
    const { working, bare, github } = onGitHub()
    return Effect.gen(function* () {
      const runs = yield* Runs
      const task = yield* opened(working)
      yield* runs.mergeWaiting({
        envelope: yield* Runtime.envelope('task.merge', { taskId: task.taskId, how: 'review' }),
        taskId: task.taskId,
        how: 'review',
        head: git(bare, 'rev-parse', BRANCH),
      })
      assert.deepStrictEqual(
        github.merged.map((one) => one.number),
        [1],
      )
      assert.lengthOf(yield* runsOf(task.taskId), 1)
    }).pipe(Effect.provide(runtimeWith(github)))
  })
})
