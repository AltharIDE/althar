import type { ProjectId } from '@althar/domain'
import { type AgentDefinition, agents as registry } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Plans } from '../../../src/workflow/plans/plans'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import { stuckOf } from '../../../src/read/queries/calls'
import * as Runtime from '../../../src/runtime'
import { askToFix, diagnose, sessionLogs } from '../../../src/agents/installs/startCause'
import { endTurn, items, repository, runtime, until } from '../../support/support'

/*
 * A step whose agent fails for a reason on this computer (DEV-285), as every
 * Codex task in ai-teacher did: `.codex` at the repository's root was a file,
 * Codex's stream said only that it retried and then "Codex encountered an
 * internal error", and its own log said `failed to load folder
 * requirements: not a directory`. The step stops at once with that reason,
 * never backing off as for OpenAI; another task meeting it waits on the first
 * one's card, said once; the coordinator is asked from the card; and once the
 * file is gone, both go on by themselves.
 */

/** The fake Codex fails as in ai-teacher while `state.local` is set; its log goes to a `CODEX_HOME` of the test's own. */
const setUp = () => {
  const state: { local: boolean; server: boolean; answers: boolean; atWork?: () => void } = { local: true, server: false, answers: true }
  process.env['CODEX_HOME'] = mkdtempSync(join(tmpdir(), 'althar-codex-home-'))
  const layer = Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {
          connection: () => {
            state.atWork?.()
            return state.local ? 'local' : state.server ? 'server' : undefined
          },
        },
        {
          connectivity: {
            answers: () => Effect.sync(() => state.answers),
            pauses: [Duration.millis(30), Duration.millis(60), Duration.millis(90)],
            every: Duration.millis(50),
          },
        },
      ),
    ),
  )
  return { state, layer }
}

/** A project whose checkout has a file named `.codex` at its root, where Codex reads a folder. */
const strayProject = () => {
  const path = repository()
  writeFileSync(join(path, '.codex'), 'left here by something else\n')
  return path
}

/** A project whose repository tracks a file named `.codex`: every task's worktree holds its own copy. */
const trackedStray = () => {
  const path = repository()
  writeFileSync(join(path, '.codex'), 'committed by mistake\n')
  const git = (...args: Array<string>) =>
    execFileSync('git', ['-c', 'user.name=Test', '-c', 'user.email=test@althar.test', ...args], { cwd: path })
  git('add', '.codex')
  git('commit', '-q', '-m', 'Add .codex')
  return path
}

/**
 * Git told to wait, in a project's worktrees, as it reads a file named `held.txt`: a turn that leaves one keeps its files
 * for as long as the test says as it ends, as git does on a slow machine. `leave` leaves one in each worktree made since.
 */
const heldFiles = (path: string) => {
  const marks = mkdtempSync(join(tmpdir(), 'althar-held-')).replaceAll('\\', '/')
  const git = (...args: Array<string>) => execFileSync('git', args, { cwd: path, encoding: 'utf8' })
  git('config', 'filter.held.clean', `sh -c 'touch "${marks}/held"; while [ ! -e "${marks}/go" ]; do sleep 0.05; done; cat'`)
  mkdirSync(join(path, '.git', 'info'), { recursive: true })
  writeFileSync(join(path, '.git', 'info', 'attributes'), 'held.txt filter=held\n')
  const worktrees = () =>
    git('worktree', 'list', '--porcelain')
      .split('\n')
      .flatMap((line) => (line.startsWith('worktree ') ? [line.slice('worktree '.length)] : []))
  const before = new Set(worktrees())
  return {
    leave: () => {
      for (const worktree of worktrees()) if (!before.has(worktree)) writeFileSync(join(worktree, 'held.txt'), 'New work\n')
    },
    held: until(
      Effect.sync(() => existsSync(join(marks, 'held'))),
      (held) => held,
    ),
    letGo: Effect.sync(() => writeFileSync(join(marks, 'go'), '')),
  }
}

/** A Codex task planned on its lead alone, started now. */
const planned = (path: string, title: string, description = 'Fix the heading. [lead:finish]') =>
  Effect.gen(function* () {
    const plans = yield* Plans
    const projects = yield* Projects
    const instance = yield* Instance
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title,
      description,
      draft: true,
    })
    const planId = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: null, skipped: false }],
      reason: null,
      actorId: instance.personId,
      held: true,
    })
    yield* plans.start(planId, instance.personId)
    return { projectId: project.projectId, ...task }
  })

const implementOf = (taskId: string, stands: (attempt: { state: string; holdReason: string | null; output: string | null }) => boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const [attempt] = yield* until(
      sql<{ state: string; holdReason: string | null; output: string | null }>`
        SELECT a.state, a.hold_reason, a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${taskId} AND n.node_key = 'implement' ORDER BY a.admitted_at DESC LIMIT 1`,
      (rows) => rows[0] !== undefined && stands(rows[0]),
    )
    return attempt ?? { state: '', holdReason: null, output: null }
  })

const openCalls = (taskId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{ id: string; payload: string }>`
      SELECT id, payload FROM attention_requests WHERE task_id = ${taskId} AND kind = 'stuck' AND state = 'open'`
  })

const notices = (threadId: string) =>
  Effect.map(items(threadId), (all) => all.flatMap((item) => (item.kind === 'notice' ? [(item.content as { title: string }).title] : [])))

/** Held after its next turn failed, rather than still waiting on the cause. */
const turnsSettled = (attempt: { output?: string | null }) =>
  (JSON.parse(attempt.output ?? '{}') as { local?: unknown }).local === undefined

/** The agent sessions a thread had. */
const sessionsOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return (yield* sql<{ id: string }>`SELECT external_session_id AS id FROM provider_sessions WHERE thread_id = ${threadId}`).map(
      (row) => row.id,
    )
  })

const turnsOf = (threadId: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    return yield* sql<{
      id: string
      state: string
    }>`SELECT id, state FROM turn_deliveries WHERE thread_id = ${threadId} ORDER BY requested_at, rowid`
  })

describe('a step whose agent fails for a reason on this computer', () => {
  it.live('stops at once, naming the file in the way, rather than backing off as for OpenAI (ai-teacher)', () => {
    const { layer } = setUp()
    const path = strayProject()
    return Effect.gen(function* () {
      const task = yield* planned(path, 'Retry the checkout')
      const [call] = yield* until(openCalls(task.taskId), (calls) => calls.length > 0)
      const info = JSON.parse(call?.payload ?? '{}') as { why: string; detail: string; cause: { path: string } }
      assert.strictEqual(info.why, 'local_cause')
      assert.match(info.detail, /^`[^`]*\.codex` is a file, not a folder\.$/)
      assert.match(info.cause.path, /\.codex$/)
      // Never held to back off for the provider: one turn, and the step needs the person.
      const attempt = yield* implementOf(task.taskId, (one) => one.state !== 'running')
      assert.notStrictEqual(attempt.holdReason, 'agent_unavailable')
      assert.lengthOf(yield* turnsOf(task.threadId), 1)
      // The window's call says it in those words, with the path.
      const stuck = stuckOf(JSON.parse(call?.payload ?? '{}'))
      assert.strictEqual(stuck.why, 'local_cause')
      assert.match(stuck.cause?.path ?? '', /\.codex$/)
      // Said once for the project, in the coordinator's thread.
      const home = yield* (yield* Coordinator).thread(task.projectId as ProjectId)
      const said = (yield* notices(home)).filter((title) => /codex can't start: /i.test(title))
      assert.lengthOf(said, 1)
      assert.match(said[0] ?? '', /\.codex` is a file, not a folder\.$/)
    }).pipe(Effect.provide(layer))
  })

  it.live('says it once for the project: another task waits on the first card, and both go on once the file is gone', () => {
    const { state, layer } = setUp()
    const path = strayProject()
    return Effect.gen(function* () {
      const first = yield* planned(path, 'Retry the checkout')
      yield* until(openCalls(first.taskId), (calls) => calls.length > 0)
      const second = yield* planned(path, 'Tidy the header')
      const held = yield* implementOf(second.taskId, (one) => one.state === 'held')
      assert.strictEqual(held.holdReason, 'agent_unavailable')
      assert.match((JSON.parse(held.output ?? '{}') as { local: { words: string } }).local.words, /\.codex` is a file, not a folder\./)
      assert.lengthOf(yield* openCalls(second.taskId), 0)
      const home = yield* (yield* Coordinator).thread(first.projectId as ProjectId)
      assert.lengthOf(
        (yield* notices(home)).filter((title) => /codex can't start: /i.test(title)),
        1,
      )
      // The file goes, and a folder takes its place: Codex works again, and both steps carry on with no one pressing anything.
      // Codex works again as the file goes: it fails for nothing else.
      state.local = false
      rmSync(join(path, '.codex'))
      mkdirSync(join(path, '.codex'))
      yield* implementOf(first.taskId, (one) => one.state === 'succeeded')
      yield* implementOf(second.taskId, (one) => one.state === 'succeeded')
      assert.lengthOf(yield* openCalls(first.taskId), 0)
    }).pipe(Effect.provide(layer))
  })

  it.live('asks the coordinator from the card, with the cause, the checkout and how to go on in its news', () => {
    const { layer } = setUp()
    const path = strayProject()
    return Effect.gen(function* () {
      const task = yield* planned(path, 'Retry the checkout')
      const [call] = yield* until(openCalls(task.taskId), (calls) => calls.length > 0)
      const asked = yield* askToFix(call?.id ?? '', yield* Runtime.envelope('attention.fix_with_coordinator', {}))
      assert.isDefined(asked)
      assert.include(asked?.body ?? '', "can't start on")
      assert.match(asked?.body ?? '', /\.codex` is a file, not a folder\./)
      assert.include(asked?.body ?? '', 'ask the person first')
      assert.include(asked?.body ?? '', 'plan a small fix task')
      assert.include(asked?.body ?? '', 'answer_stuck_step')
      // The card says it was asked, and stays open meanwhile; the thread says so.
      const [still] = yield* openCalls(task.taskId)
      assert.isString((JSON.parse(still?.payload ?? '{}') as { cause: { askedAt?: string } }).cause.askedAt)
      assert.include(yield* notices(task.threadId), 'Asked the coordinator to fix it.')
      // A call that isn't there fails out loud, so the card offers it again.
      const missing = yield* Effect.flip(askToFix('att_missing', yield* Runtime.envelope('attention.fix_with_coordinator', {})))
      assert.strictEqual(missing._tag, 'NotFound')
      // One that kept no cause, detail or agent is still asked about, in plainer words.
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE attention_requests SET payload = ${JSON.stringify({ step: 'implement', why: 'local_cause', round: 1, open: 0 })} WHERE id = ${call?.id ?? ''}`
      const plain = yield* askToFix(call?.id ?? '', yield* Runtime.envelope('attention.fix_with_coordinator', {}))
      assert.include(plain?.body ?? '', "its agent can't start on")
      // And one that isn't for a local cause isn't, so the card offers it again.
      yield* sql`UPDATE attention_requests SET payload = ${JSON.stringify({ step: 'implement', why: 'transient', round: 1, open: 0 })} WHERE id = ${call?.id ?? ''}`
      const closed = yield* Effect.flip(askToFix(call?.id ?? '', yield* Runtime.envelope('attention.fix_with_coordinator', {})))
      assert.strictEqual(closed._tag, 'AttentionClosed')
      // Another agent's own words are read without Codex's log, and a task with no checkout here keeps the path it said.
      const logOf = () => Effect.succeed('')
      const said = "Error: ENOTDIR: not a directory, open '/elsewhere/.claude/settings.json'"
      const claude = yield* diagnose({ taskId: task.taskId, agentId: 'claude-code', deviceId: 'dev_elsewhere', said, logOf })
      assert.isDefined(claude)
      assert.isUndefined(yield* diagnose({ taskId: 'task_none', agentId: 'codex', deviceId: 'dev_elsewhere', said: 'boom', logOf }))
    }).pipe(Effect.provide(layer))
  })

  it.live('says it once for a tracked file every worktree holds: the tasks share one card, keyed by its path in the repository', () => {
    const { layer } = setUp()
    const path = trackedStray()
    return Effect.gen(function* () {
      const first = yield* planned(path, 'Retry the checkout')
      const [call] = yield* until(openCalls(first.taskId), (calls) => calls.length > 0)
      // The file in the task's own worktree, not the checkout's.
      const cause = (JSON.parse(call?.payload ?? '{}') as { cause: { key: string; path: string } }).cause
      assert.strictEqual(cause.key, 'not_a_folder:.codex')
      const second = yield* planned(path, 'Tidy the header')
      const held = yield* implementOf(second.taskId, (one) => one.state === 'held')
      assert.strictEqual((JSON.parse(held.output ?? '{}') as { local: { key: string } }).local.key, 'not_a_folder:.codex')
      assert.lengthOf(yield* openCalls(second.taskId), 0)
      // The coordinator is told to fix it on an agent the file doesn't stop, and to bring main into the tasks after.
      const asked = yield* askToFix(call?.id ?? '', yield* Runtime.envelope('attention.fix_with_coordinator', {}))
      assert.include(asked.body, 'update_branch')
      assert.include(asked.body, 'not codex')
    }).pipe(Effect.provide(layer))
  })

  it.live(
    'still backs off for a provider that fails on a later turn of the same session, its log’s earlier local error put right since',
    () => {
      const { state, layer } = setUp()
      const path = strayProject()
      return Effect.gen(function* () {
        const first = yield* planned(path, 'Retry the checkout')
        yield* until(openCalls(first.taskId), (calls) => calls.length > 0)
        // The second waits on the first's card, in its own session, whose log now holds the local error.
        const second = yield* planned(path, 'Tidy the header')
        yield* implementOf(second.taskId, (one) => one.state === 'held')
        const sessions = yield* sessionsOf(second.threadId)
        // The file is put right, and OpenAI fails the next turn: the second carries on in the same session, and backs off.
        state.local = false
        state.server = true
        rmSync(join(path, '.codex'))
        mkdirSync(join(path, '.codex'))
        yield* until(turnsOf(second.threadId), (turns) => turns.length >= 2)
        // Backing off for OpenAI, or, its tries spent on a slow machine, stopped for OpenAI: never for the old local cause.
        yield* implementOf(second.taskId, (one) => (one.state === 'held' && turnsSettled(one)) || one.state === 'waiting_attention')
        assert.isTrue((yield* notices(second.threadId)).some((title) => title.startsWith('OpenAI failed. Trying again')))
        const calls = (yield* openCalls(second.taskId)).map((call) => (JSON.parse(call.payload) as { why: string }).why)
        assert.notInclude(calls, 'local_cause')
        assert.deepStrictEqual(yield* sessionsOf(second.threadId), sessions)
      }).pipe(Effect.provide(layer))
    },
  )
})

describe('a step held while the turn it failed in still ends', () => {
  it.live('goes on only once that turn is over, though what stopped it is gone before', () => {
    const { state, layer } = setUp()
    const path = strayProject()
    return Effect.gen(function* () {
      const first = yield* planned(path, 'Retry the checkout')
      yield* until(openCalls(first.taskId), (calls) => calls.length > 0)
      yield* until(turnsOf(first.threadId), (turns) => turns.every((turn) => turn.state === 'failed' || turn.state === 'interrupted'))
      // The second waits on the first's card as its agent says it is trying again, its turn's files still being kept.
      const files = heldFiles(path)
      state.atWork = files.leave
      const second = yield* planned(path, 'Tidy the header')
      yield* files.held
      yield* implementOf(second.taskId, (one) => one.state === 'held')
      state.atWork = () => {}
      state.local = false
      rmSync(join(path, '.codex'))
      mkdirSync(join(path, '.codex'))
      // The first goes on, so the cause was looked at and is gone; the second waits for its turn to be over.
      yield* implementOf(first.taskId, (one) => one.state === 'succeeded')
      assert.strictEqual((yield* implementOf(second.taskId, () => true)).state, 'held')
      yield* files.letGo
      yield* implementOf(second.taskId, (one) => one.state === 'succeeded')
      assert.lengthOf(yield* openCalls(second.taskId), 0)
    }).pipe(Effect.provide(layer))
  })

  it.live('isn’t held again for that turn where its end is heard only after the step went on, but for the next one’s', () => {
    const { state, layer } = setUp()
    state.local = false
    state.server = true
    const path = repository()
    return Effect.gen(function* () {
      const task = yield* planned(path, 'Retry the checkout', 'Fix the heading. [lead:wait]')
      yield* until(turnsOf(task.threadId), (turns) => turns[0]?.state === 'failed')
      state.server = false
      const [failed, next] = yield* until(turnsOf(task.threadId), (turns) => turns.at(-1)?.state === 'delivered')
      // Ends are followed in the order they came: once the later one's is said, the earlier one's was looked at.
      const ended = (turnId: string | undefined, failure: string) =>
        endTurn({ threadId: task.threadId, turnId: turnId ?? '', state: 'failed', errorClass: 'transient', failure })
      yield* ended(failed?.id, 'The turn before failed.')
      yield* ended(next?.id, 'The turn it went on with failed.')
      const said = Effect.map(items(task.threadId), (all) =>
        all.flatMap((item) => (item.kind === 'notice' ? [(item.content as { description?: string }).description] : [])),
      )
      const all = yield* until(said, (each) => each.includes('The turn it went on with failed.'))
      assert.notInclude(all, 'The turn before failed.')
    }).pipe(Effect.provide(layer))
  })
})

describe('the log a cause is read from', () => {
  it.effect('is its agent’s own, read with the account’s environment as its sessions run, else none, and only where it keeps one', () =>
    Effect.gen(function* () {
      const account = { id: 'acc_work', agentId: 'codex', name: 'Work', home: null, position: 1 } as never
      const read: Array<Readonly<Record<string, string>>> = []
      // Codex's strategy, its log read where the test can see what it was given.
      const codex: AgentDefinition = {
        ...registry.codex,
        strategy: { ...registry.codex.strategy, sessionLog: async (env) => (read.push(env), 'logged') },
      }
      const logOf = sessionLogs(
        {
          get: (id) => (id === 'acc_work' ? Effect.succeed(account) : Effect.fail('missing')),
          env: () => ({ CODEX_HOME: '/accounts/codex-work' }),
        },
        { list: [{ definition: codex }, { definition: registry['claude-code'] }] },
      )
      const turn = { id: 'thread_1', since: 0 }
      assert.strictEqual(yield* logOf('codex', 'acc_work', turn), 'logged')
      assert.strictEqual(yield* logOf('codex', null, turn), 'logged')
      assert.strictEqual(yield* logOf('codex', 'acc_gone', turn), 'logged')
      // Its usual account, and one gone, run with nothing of their own: the agent's own usual home.
      assert.deepStrictEqual(read, [{ CODEX_HOME: '/accounts/codex-work' }, {}, {}])
      // Claude Code keeps no such log, and an agent the runtime doesn't know has none.
      assert.strictEqual(yield* logOf('claude-code', 'acc_work', turn), '')
      assert.strictEqual(yield* logOf('acp-mine', null, turn), '')
      assert.strictEqual(read.length, 3)
    }),
  )
})
