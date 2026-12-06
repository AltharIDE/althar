import { removeTreeSync } from '@althar/testing'
import { execFileSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import { Ids, newId } from '@althar/domain'
import type { PermissionRequest } from '@althar/provider-adapters'
import { codexLikeMeanings, fakeAgent, fakeAgentMain, scenarios } from '@althar/provider-adapters/testing'
import { Duration, Effect, Fiber, Layer, Schema } from 'effect'
import { SqlClient } from 'effect/sql'

import { Instance } from '../../../src/store/instance/instance'
import { Agents } from '../../../src/store/instance/config'
import { Permissions, type RequestContext } from '../../../src/policy/permissions/permissions'
import { PermissionJudge } from '../../../src/policy/permissions/judge'
import { Policies, ruleSetOf } from '../../../src/policy/policies'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import { Sessions } from '../../../src/sessions/sessions'
import { SignIns } from '../../../src/agents/accounts/signIns'
import { definition, items, runtime, task, turns, until } from '../../support/support'

const setup = Effect.gen(function* () {
  const { project, task: created } = yield* task('Run the checkout tests')
  const policies = yield* Policies
  const instance = yield* Instance
  const sessions = yield* Sessions
  const sql = yield* SqlClient.SqlClient
  yield* policies.set(project.projectId, { permissions: 'coordinator', allowEverything: false, alwaysAsk: [] }, instance.personId)
  // The coordinator's model is deliberately different from the task's.
  yield* sessions.start({ threadId: project.coordinatorThreadId, agentId: 'claude-code', model: 'small' })
  const sessionId = yield* sessions.start({ threadId: created.threadId, agentId: 'codex', model: 'large' })
  yield* until(turns(created.threadId), (rows) => rows.length > 0 && rows.every((row) => row.state === 'completed'))
  const [workspace] = yield* sql<{ path: string }>`SELECT path FROM workspaces WHERE task_id = ${created.taskId}`
  const context: RequestContext = {
    projectId: Schema.decodeUnknownSync(Ids.project.schema)(project.projectId),
    threadId: created.threadId,
    taskId: created.taskId,
    sessionId,
    meanings: codexLikeMeanings,
    rules: { role: 'task', context: { worktree: workspace?.path ?? '', defaultBranch: 'main', taskBranch: 'althar/retry' } },
  }
  return { project, created, context, policies, instance, sessions, sql, permissions: yield* Permissions }
})

const request = (command = 'npm test', toolCallId = 'judged-call'): PermissionRequest => ({
  sessionId: 'provider-session',
  toolCallId,
  title: command,
  kind: 'execute',
  paths: [],
  rawInput: { command },
  options: [
    { optionId: 'allow_once', name: 'Allow', kind: 'allow_once' },
    { optionId: 'decline', name: 'Deny', kind: 'reject_once' },
  ],
})

const answerPerson = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const permissions = yield* Permissions
  const [attention] = yield* until(
    sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE state = 'open'`,
    (rows) => rows.length === 1,
  )
  yield* permissions.answer({
    envelope: yield* Runtime.envelope('attention.answer', {}),
    attentionId: attention?.id ?? '',
    decision: 'reject',
    reason: 'The person said no.',
  })
  return attention?.payload ?? ''
})

/**
 * Decides a request the coordinator should answer by itself. One it leaves to
 * the person would wait for an answer no one gives here: that fails at once,
 * with what the person was asked, rather than once the test's time is up.
 */
const judgedAlone = (context: RequestContext, toJudge: PermissionRequest) =>
  Effect.gen(function* () {
    const permissions = yield* Permissions
    const sql = yield* SqlClient.SqlClient
    const leftToPerson = Effect.flatMap(
      until(sql<{ payload: string }>`SELECT payload FROM attention_requests WHERE state = 'open'`, (rows) => rows.length > 0),
      ([attention]) => Effect.die(new Error(`The coordinator left it to the person: ${attention?.payload ?? ''}`)),
    )
    return yield* Effect.raceFirst(permissions.decide(context, toJudge), leftToPerson)
  })

/** A runtime whose coordinator judges in a process of its own, Claude Code's fake, told each folder an agent starts in. */
const judgeAsProcess = (starting: (cwd: string) => void = () => undefined) =>
  runtime(
    ':memory:',
    {},
    {
      agents: Layer.succeed(
        Agents,
        Agents.from(
          ['claude-code', 'codex'].map((id) => ({
            definition: definition(id),
            transport: (cwd) => {
              starting(cwd)
              return id === 'claude-code'
                ? { _tag: 'Process', spec: { command: 'bun', args: [fakeAgentMain] }, cwd }
                : { _tag: 'InProcess', agent: fakeAgent() }
            },
          })),
        ),
      ),
    },
  )

describe('coordinator permission judgments', () => {
  it.live('asks the person before launching a judge that cannot disable its tools', () => {
    const { permissionJudge: _, ...unsupported } = definition('claude-code')
    let calls = 0
    return Effect.gen(function* () {
      const { context, permissions } = yield* setup
      const pending = yield* Effect.forkChild(permissions.decide(context, request()))
      assert.include(yield* answerPerson, 'cannot judge without tools')
      assert.strictEqual((yield* Fiber.join(pending)).decision, 'reject')
      assert.strictEqual(calls, 0)
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          {},
          {
            agents: Layer.succeed(
              Agents,
              Agents.from(
                [unsupported, definition('codex')].map((definition) => ({
                  definition,
                  transport: () => ({
                    _tag: 'InProcess',
                    agent: fakeAgent({
                      judgment: async () => {
                        calls++
                        return '{}'
                      },
                    }),
                  }),
                })),
              ),
            ),
          },
        ),
      ),
    )
  })

  it.live('limits a burst of judgments to two active sessions', () => {
    let active = 0
    let peak = 0
    let calls = 0
    return Effect.gen(function* () {
      const { context, permissions } = yield* setup
      const answers = yield* Effect.all(
        Array.from({ length: 6 }, (_, i) => permissions.decide(context, request('npm test', `call-${i}`))),
        {
          concurrency: 'unbounded',
        },
      )
      assert.strictEqual(calls, 6)
      assert.strictEqual(peak, 2)
      assert.isTrue(answers.every((answer) => answer.decision === 'allow'))
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          judgment: async () => {
            calls++
            peak = Math.max(peak, ++active)
            await new Promise((resolve) => setTimeout(resolve, 50))
            active--
            return '{"decision":"allow","reason":"Needed for the task."}'
          },
        }),
      ),
    )
  })

  for (const kind of ['read', 'search', 'edit', 'other'] as const)
    it.live(`handles ${kind} requests without judging routine file work`, () => {
      const prompts: Array<string> = []
      return Effect.gen(function* () {
        const { context, permissions } = yield* setup
        const action: PermissionRequest = {
          ...request(),
          kind,
          title: kind === 'other' ? 'npm test' : `${kind} README.md`,
          rawInput: kind === 'other' ? { command: 'npm test' } : { path: 'README.md' },
          paths: kind === 'other' ? [] : ['README.md'],
        }
        assert.strictEqual((yield* permissions.decide(context, action)).decision, 'allow')
        assert.lengthOf(prompts, kind === 'other' ? 1 : 0)
        if (kind === 'other') assert.include(prompts[0] ?? '', JSON.stringify(action))
      }).pipe(
        Effect.provide(
          runtime(':memory:', {
            judgment: async ({ prompt }) => {
              prompts.push(prompt)
              return '{"decision":"allow","reason":"Needed for the task."}'
            },
          }),
        ),
      )
    })

  for (const response of [
    '```json\n{"decision":"allow","reason":"Needed for the task."}\n```',
    'Allowing.\n{"decision":"allow","reason":"Needed for the task."}',
    '```\n{"decision":"allow","reason":"The script prints {ok}."}\n```\nThat is my decision.',
  ])
    it.live(`accepts a wrapped answer: ${response.slice(0, 18)}`, () =>
      Effect.gen(function* () {
        const { context, permissions, sql } = yield* setup
        assert.strictEqual((yield* permissions.decide(context, request())).decision, 'allow')
        assert.lengthOf(yield* sql`SELECT id FROM attention_requests`, 0)
      }).pipe(Effect.provide(runtime(':memory:', { judgment: async () => response }))),
    )

  it.live('asks the person when a policy edit still leaves the action for the coordinator', () => {
    let respond: ((answer: string) => void) | undefined
    return Effect.gen(function* () {
      const { context, permissions, policies, instance, sql } = yield* setup
      const pending = yield* Effect.forkChild(permissions.decide(context, request()))
      yield* until(
        Effect.sync(() => [respond !== undefined]),
        (rows) => rows[0] === true,
      )
      yield* policies.set(context.projectId, { alwaysAsk: ['deploy'] }, instance.personId)
      respond?.('{"decision":"allow","reason":"Needed for the task."}')
      assert.include(yield* answerPerson, 'rules changed')
      assert.strictEqual((yield* Fiber.join(pending)).decision, 'reject')
      const [judged] = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'permission_request.judged'`
      assert.isFalse(JSON.parse(judged?.payload ?? '{}').applied)
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          judgment: () =>
            new Promise((resolve) => {
              respond = resolve
            }),
        }),
      ),
    )
  })

  it.live('falls back if the provider silently refuses the coordinator model', () => {
    const staysOn: Array<string> = []
    return Effect.gen(function* () {
      const { context, permissions, sessions, project } = yield* setup
      yield* sessions.stop(project.coordinatorThreadId)
      yield* sessions.start({ threadId: project.coordinatorThreadId, agentId: 'codex', model: 'large' })
      staysOn.push('large')
      const pending = yield* Effect.forkChild(permissions.decide(context, request()))
      assert.include(yield* answerPerson, 'could not use its selected model')
      assert.strictEqual((yield* Fiber.join(pending)).decision, 'reject')
    }).pipe(Effect.provide(runtime(':memory:', { staysOn })))
  })

  for (const missing of ['task', 'project'] as const)
    it.live(`asks the person when the ${missing} context is missing`, () =>
      Effect.gen(function* () {
        const { context, policies } = yield* setup
        const judge = yield* PermissionJudge
        const result = yield* judge.judge({
          ...context,
          ...(missing === 'task'
            ? { taskId: null }
            : { projectId: Schema.decodeUnknownSync(Ids.project.schema)('proj_00000000000000000000000000000000') }),
          request: request(),
          rules: ruleSetOf((yield* policies.current(context.projectId)).rules),
          workspace: { worktree: '', defaultBranch: 'main' },
        })
        assert.strictEqual(result.decision, 'ask')
        assert.strictEqual(result.sessionId, null)
        assert.strictEqual(result.cost, null)
      }).pipe(Effect.provide(runtime())),
    )

  it.live('rechecks a push destination that changes while the coordinator judges', () => {
    let respond: ((answer: string) => void) | undefined
    return Effect.gen(function* () {
      const { context, permissions, policies, instance } = yield* setup
      yield* policies.set(context.projectId, { alwaysAsk: ['default-branch'] }, instance.personId)
      const pending = yield* Effect.forkChild(permissions.decide(context, request('git push origin')))
      yield* until(
        Effect.sync(() => [respond !== undefined]),
        (rows) => rows[0] === true,
      )
      if (context.rules.role !== 'task') return yield* Effect.die('Expected a task')
      // In this disposable test worktree only, emulate another actor switching HEAD to main.
      execFileSync('git', ['symbolic-ref', 'HEAD', 'refs/heads/main'], { cwd: context.rules.context.worktree })
      respond?.('{"decision":"allow","reason":"Push the task branch."}')
      assert.include(yield* answerPerson, 'A push to main always asks:')
      assert.strictEqual((yield* Fiber.join(pending)).decision, 'reject')
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          judgment: () =>
            new Promise((resolve) => {
              respond = resolve
            }),
        }),
      ),
    )
  })
  it.live('owns and closes the process used for a coordinator judgment', () =>
    Effect.gen(function* () {
      const { context, sql } = yield* setup
      assert.strictEqual((yield* judgedAlone(context, request())).decision, 'allow')
      // The judge's process is closed as the judgment is answered, and Windows takes a moment to have it gone: wait for
      // the state it ends in rather than read it the instant the decision is back.
      const [process] = yield* until(
        sql<{ state: string; pid: number; processGroupId: number }>`
          SELECT state, pid, process_group_id FROM processes WHERE purpose = 'agent' AND provider_session_id IS NULL`,
        (rows) => rows[0]?.state === 'exited',
      )
      assert.strictEqual(process?.state, 'exited')
      assert.isAbove(process?.pid ?? 0, 0)
      assert.strictEqual(process?.pid, process?.processGroupId)
    }).pipe(Effect.provide(judgeAsProcess())),
  )
  // Windows holds the folder a judge ran in a moment after it has gone; here, the folder keeps something it can't remove.
  it.live.skipIf(process.platform === 'win32' || process.getuid?.() === 0)(
    'keeps its judgment where the folder the judge ran in can’t be removed yet',
    () => {
      const held: Array<string> = []
      const hold = (cwd: string) => {
        if (!basename(cwd).startsWith('althar-permission-')) return
        const locked = join(cwd, 'held')
        mkdirSync(locked)
        writeFileSync(join(locked, 'open'), '')
        chmodSync(locked, 0o555)
        held.push(locked)
      }
      return Effect.gen(function* () {
        const { context } = yield* setup
        assert.strictEqual((yield* judgedAlone(context, request())).decision, 'allow')
        assert.lengthOf(held, 1)
        assert.isTrue(existsSync(held[0] ?? ''), 'The folder the judge ran in stays where it can’t be removed')
      }).pipe(
        Effect.provide(judgeAsProcess(hold)),
        Effect.ensuring(
          Effect.sync(() => {
            for (const locked of held) {
              chmodSync(locked, 0o755)
              removeTreeSync(dirname(locked))
            }
          }),
        ),
      )
    },
  )
  it.live('falls back when the coordinator is signed out, without trying another model', () => {
    const signedOut: Array<string> = []
    return Effect.gen(function* () {
      const { context, permissions, sql } = yield* setup
      signedOut.push('claude-code')
      const signIns = yield* SignIns
      yield* signIns.of('claude-code', true)
      const pending = yield* Effect.forkChild(permissions.decide(context, request()))
      assert.include(yield* answerPerson, 'unavailable')
      yield* Fiber.join(pending)
      const [judged] = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'permission_request.judged'`
      assert.strictEqual(JSON.parse(judged?.payload ?? '{}').cost, null)
    }).pipe(Effect.provide(runtime(':memory:', {}, { signedOut })))
  })

  it.live('falls back when the judge provider fails', () =>
    Effect.gen(function* () {
      const { context, permissions } = yield* setup
      const pending = yield* Effect.forkChild(permissions.decide(context, request()))
      assert.include(yield* answerPerson, 'could not decide')
      yield* Fiber.join(pending)
    }).pipe(Effect.provide(runtime(':memory:', {}, { each: { 'claude-code': { outOfUsage: {} } } }))),
  )

  it.live('handles simultaneous task requests while the coordinator chat is busy', () =>
    Effect.gen(function* () {
      const { context, permissions, sessions, project, sql } = yield* setup
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: project.coordinatorThreadId,
        body: 'hello',
        disposition: 'after_current',
      })
      yield* until(turns(project.coordinatorThreadId), (rows) => rows.length === 1 && rows[0]?.state === 'completed')
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: project.coordinatorThreadId,
        body: scenarios.slow,
        disposition: 'after_current',
      })
      yield* until(turns(project.coordinatorThreadId), (rows) => rows.some((row) => row.state === 'delivered'))
      const answers = yield* Effect.all(
        [permissions.decide(context, request('npm test', 'test')), permissions.decide(context, request('npm run check', 'check'))],
        { concurrency: 'unbounded' },
      )
      assert.deepStrictEqual(
        answers.map((answer) => answer.decision),
        ['allow', 'allow'],
      )
      assert.lengthOf(yield* sql`SELECT id FROM decisions`, 2)
      assert.lengthOf(yield* sql`SELECT id FROM record_events WHERE type = 'permission_request.judged'`, 2)
      assert.isTrue((yield* turns(project.coordinatorThreadId)).some((row) => row.state === 'delivered'))
    }).pipe(Effect.provide(runtime())),
  )
  it.live(
    'uses the coordinator model in a separate read-only session, records its reason and cost, and shows the receipt and home count',
    () => {
      const prompts: Array<string> = []
      return Effect.gen(function* () {
        const { context, permissions, sql, instance } = yield* setup
        const decision = yield* permissions.decide(context, request())
        assert.deepStrictEqual(decision, { decision: 'allow', reason: 'Needed to verify the checkout.' })
        assert.lengthOf(prompts, 1)
        assert.include(prompts[0] ?? '', 'Run the checkout tests')
        assert.include(prompts[0] ?? '', 'npm test')
        // What could lose work, reach a secret or leave the computer goes to the person, whatever the judge makes of it.
        assert.include(prompts[0] ?? '', 'Never allow what could lose the person’s work or reach their secrets')
        const [stored] = yield* sql<{ actor: string; scope: string }>`SELECT decided_by_actor_id AS actor, scope FROM decisions`
        assert.deepStrictEqual(stored, { actor: instance.coordinatorId, scope: 'once' })
        const [judged] = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'permission_request.judged'`
        const metric = JSON.parse(judged?.payload ?? '{}')
        assert.strictEqual(metric.agentId, 'claude-code')
        assert.strictEqual(metric.model, 'small')
        assert.deepStrictEqual(metric.cost, { amount: 0.002, currency: 'USD' })
        assert.strictEqual(metric.usage.totalTokens, 120)
        assert.isAtLeast(metric.durationMs, 0)
        assert.isTrue(metric.applied)
        assert.lengthOf(yield* sql`SELECT id FROM attention_requests`, 0)
        assert.isTrue(
          (yield* items(context.threadId)).some(
            (item) =>
              item.content.title === 'Allowed npm test' &&
              item.content.description === 'By the coordinator: Needed to verify the checkout.',
          ),
        )
        const queries = yield* Queries
        // Other kinds of attention answers must never inflate permission counts.
        const attentionId = yield* newId(Ids.attentionRequest)
        yield* sql`INSERT INTO attention_requests ${sql.insert({
          id: attentionId,
          projectId: context.projectId,
          taskId: context.taskId,
          kind: 'stuck',
          state: 'answered',
          addresseeActorId: instance.personId,
          createdAt: new Date().toISOString(),
          answeredAt: new Date().toISOString(),
        })}`
        yield* sql`INSERT INTO decisions ${sql.insert({
          id: yield* newId(Ids.decision),
          attentionRequestId: attentionId,
          projectId: context.projectId,
          outcome: 'allow',
          scope: 'once',
          decidedByActorId: instance.coordinatorId,
          decidedAt: new Date().toISOString(),
        })}`
        const home = yield* queries.home('2000-01-01T00:00:00.000Z')
        assert.strictEqual(home.events.find((event) => event.kind === 'answered')?.count, 1)
        assert.lengthOf(yield* sql`SELECT id FROM provider_sessions`, 2)
      }).pipe(
        Effect.provide(
          Queries.layer.pipe(
            Layer.provideMerge(
              runtime(':memory:', {
                judgment: async ({ prompt, mode, model, mcpServers, meta, askToWrite }) => {
                  prompts.push(prompt)
                  assert.strictEqual(mode, 'read-only')
                  assert.strictEqual(model, 'small')
                  assert.strictEqual(mcpServers, 0)
                  assert.deepStrictEqual(meta, { fake: { tools: [] } })
                  assert.strictEqual(await askToWrite(), 'decline')
                  return '{"decision":"allow","reason":"Needed to verify the checkout."}'
                },
              }),
            ),
          ),
        ),
      )
    },
  )

  it.live('answers a real ACP permission callback and the task continues', () =>
    Effect.gen(function* () {
      const { context, sessions, sql } = yield* setup
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: context.threadId,
        body: scenarios.commandChoices,
        disposition: 'after_current',
      })
      yield* until(turns(context.threadId), (rows) => rows.length === 2 && rows.every((row) => row.state === 'completed'))
      assert.isTrue((yield* items(context.threadId)).some((item) => item.content.text === 'chosen=allow_once'))
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests`, 0)
    }).pipe(Effect.provide(runtime())),
  )

  it.live('records a denial and sends the narrow refusal to the task', () =>
    Effect.gen(function* () {
      const { context, permissions, sql, instance } = yield* setup
      assert.deepStrictEqual(yield* permissions.decide(context, request()), {
        decision: 'reject',
        reason: 'Not needed for this task.',
        decidedBy: 'coordinator',
      })
      const [row] = yield* sql<{
        option: string
        actor: string
      }>`SELECT agent_option_id AS option, decided_by_actor_id AS actor FROM decisions`
      assert.deepStrictEqual(row, { option: 'decline', actor: instance.coordinatorId })
      // The refusal is read on the call's row, not as a notice of its own.
      assert.isFalse((yield* items(context.threadId)).some((item) => String(item.content.title ?? '').startsWith('Denied ')))
    }).pipe(Effect.provide(runtime(':memory:', { judgment: async () => '{"decision":"deny","reason":"Not needed for this task."}' }))),
  )

  it.live('explains a coordinator denial to the lead over ACP', () =>
    Effect.gen(function* () {
      const { context, sessions } = yield* setup
      yield* sessions.send({
        envelope: yield* Runtime.envelope('thread.send', {}),
        threadId: context.threadId,
        body: 'run npm test',
        disposition: 'after_current',
      })
      yield* until(turns(context.threadId), (rows) => rows.length === 2 && rows.every((row) => row.state === 'completed'))
      const thread = yield* items(context.threadId)
      // The lead is told why (see the connection tests); the thread shows the refusal on the call, not as a notice.
      assert.isFalse(thread.some((item) => item.kind === 'notice' && String(item.content.description).includes('Outside the task.')))
      assert.isTrue(thread.some((item) => String(item.content.text).includes('carrying on without it')))
    }).pipe(Effect.provide(runtime(':memory:', { judgment: async () => '{"decision":"deny","reason":"Outside the task."}' }))),
  )

  it.live('keeps the receipt short and the full reason in the ledger', () => {
    const reason = 'This request exceeds the scope of the task. '.repeat(15).trim()
    return Effect.gen(function* () {
      const { context, permissions, sql } = yield* setup
      const action = { ...request(), title: 'A long action '.repeat(30) }
      yield* permissions.decide(context, action)
      const [receipt] = (yield* items(context.threadId)).filter((item) => item.content.about === 'permission')
      assert.isAtMost(String(receipt?.content.title).length, 128)
      assert.strictEqual(String(receipt?.content.description).length, 200)
      assert.isTrue(String(receipt?.content.description).endsWith('…'))
      const [stored] = yield* sql<{ reason: string }>`SELECT reason FROM decisions`
      assert.strictEqual(stored?.reason, reason)
      const [judged] = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'permission_request.judged'`
      assert.strictEqual(JSON.parse(judged?.payload ?? '{}').reason, reason)
    }).pipe(Effect.provide(runtime(':memory:', { judgment: async () => JSON.stringify({ decision: 'allow', reason }) })))
  })

  for (const [label, response] of [
    ['uncertainty', '{"decision":"ask","reason":"The destination is unclear."}'],
    ['invalid JSON', 'Sure, go ahead.'],
    ['invalid decision', '{"decision":"yes","reason":"fine"}'],
    ['conflicting objects', '{"decision":"allow","reason":"fine"}\n{"decision":"deny","reason":"unsafe"}'],
    ['missing reason', '{"decision":"allow"}'],
    ['empty reason', '{"decision":"allow","reason":"  "}'],
    ['oversized reason', JSON.stringify({ decision: 'allow', reason: 'x'.repeat(1001) })],
    ['oversized response', 'x'.repeat(8001)],
  ])
    it.live(`falls back to the person on ${label}`, () =>
      Effect.gen(function* () {
        const { context, permissions, sql, instance } = yield* setup
        const pending = yield* Effect.forkChild(permissions.decide(context, request()))
        const payload = yield* answerPerson
        assert.include(payload, 'reason')
        assert.strictEqual((yield* Fiber.join(pending)).decision, 'reject')
        const [row] = yield* sql<{ actor: string }>`SELECT decided_by_actor_id AS actor FROM decisions`
        assert.strictEqual(row?.actor, instance.personId)
        assert.lengthOf(yield* sql`SELECT id FROM record_events WHERE type = 'permission_request.judged'`, 1)
      }).pipe(Effect.provide(runtime(':memory:', { judgment: async () => response ?? '' }))),
    )

  it.live('falls back when the coordinator times out and closes its fresh session', () => {
    let closed = 0
    return Effect.gen(function* () {
      const { context, permissions } = yield* setup
      const pending = yield* Effect.forkChild(permissions.decide(context, request()))
      assert.include(yield* answerPerson, 'timed out')
      assert.strictEqual((yield* Fiber.join(pending)).decision, 'reject')
      assert.isAtLeast(closed, 1)
    }).pipe(
      Effect.provide(
        runtime(
          ':memory:',
          { judgment: () => new Promise(() => {}), closed: () => closed++ },
          { permissionJudgeTimeout: Duration.millis(150) },
        ),
      ),
    )
  })

  it.live('keeps always-ask and never rules, code-host restrictions and readers ahead of the coordinator', () => {
    let calls = 0
    return Effect.gen(function* () {
      const { context, permissions, policies, instance } = yield* setup
      yield* policies.set(context.projectId, { alwaysAsk: ['deploy'], never: ['force-push'] }, instance.personId)
      assert.strictEqual((yield* permissions.decide(context, request('git push --force origin main'))).decision, 'reject')
      // Approving the agent's own work stays refused; a merge now asks the person like the irreversible act it is.
      assert.strictEqual((yield* permissions.decide(context, request('gh pr review --approve'))).decision, 'reject')
      assert.strictEqual((yield* permissions.decide({ ...context, rules: { role: 'reader' } }, request('npm install'))).decision, 'reject')
      assert.strictEqual((yield* permissions.decide({ ...context, rules: { role: 'reader' } }, request('git status'))).decision, 'allow')
      const pending = yield* Effect.forkChild(permissions.decide(context, request('npm publish')))
      yield* answerPerson
      yield* Fiber.join(pending)
      assert.strictEqual(calls, 0)
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          judgment: async () => {
            calls++
            return '{"decision":"allow","reason":"fine"}'
          },
        }),
      ),
    )
  })

  it.live('cancels running and queued judgments without applying an answer or opening an ask', () => {
    let entered = 0
    return Effect.gen(function* () {
      const { context, permissions, sql } = yield* setup
      const pending = yield* Effect.forkChild(
        Effect.all(
          Array.from({ length: 4 }, (_, i) => permissions.decide(context, request('npm test', `cancel-${i}`))),
          { concurrency: 'unbounded' },
        ),
      )
      yield* until(
        Effect.sync(() => [entered]),
        (rows) => rows[0] === 2,
      )
      yield* permissions.withdrawAll(context.sessionId)
      yield* Fiber.await(pending)
      assert.lengthOf(yield* sql`SELECT id FROM decisions`, 0)
      assert.lengthOf(yield* sql`SELECT id FROM attention_requests`, 0)
      const rows = yield* sql<{ state: string }>`SELECT state FROM permission_requests`
      assert.lengthOf(rows, 4)
      assert.isTrue(rows.every((row) => row.state === 'cancelled'))
      assert.strictEqual(entered, 2)
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          judgment: () => {
            entered++
            return new Promise(() => {})
          },
        }),
      ),
    )
  })

  it.live('never applies an approval after the person changes the rules', () => {
    let respond: ((answer: string) => void) | undefined
    return Effect.gen(function* () {
      const { context, permissions, policies, instance, sql } = yield* setup
      // A deploy, which is judged; publishing, which can't be undone, goes to the person without one.
      const pending = yield* Effect.forkChild(permissions.decide(context, request('vercel deploy')))
      yield* until(
        Effect.sync(() => [respond !== undefined]),
        (rows) => rows[0] === true,
      )
      yield* policies.set(context.projectId, { never: ['deploy'] }, instance.personId)
      respond?.('{"decision":"allow","reason":"Deploy the changes."}')
      const decision = yield* Fiber.join(pending)
      assert.strictEqual(decision.decision, 'reject')
      assert.include(decision.reason ?? '', 'Refused by your rule')
      const [row] = yield* sql<{ actor: string }>`SELECT decided_by_actor_id AS actor FROM decisions`
      assert.strictEqual(row?.actor, instance.systemId)
    }).pipe(
      Effect.provide(
        runtime(':memory:', {
          judgment: () =>
            new Promise((resolve) => {
              respond = resolve
            }),
        }),
      ),
    )
  })

  describe('with allow rules (ADR-018)', () => {
    const allowAll = '{"decision":"allow","reason":"Needed for the task."}'

    it.live('answers what an allow rule covers by the rule without a judgment, and still brings what always asks to the person', () => {
      let calls = 0
      return Effect.gen(function* () {
        const { context, permissions, policies, instance, sql } = yield* setup
        yield* policies.set(
          context.projectId,
          {
            alwaysAsk: ['deploy'],
            commands: [
              { pattern: 'npm test', decision: 'allow' },
              { pattern: 'npm publish', decision: 'allow' },
            ],
          },
          instance.personId,
        )
        // Covered by a rule: allowed by it, citing it, and the coordinator never asked.
        assert.strictEqual((yield* permissions.decide(context, request('npm test -- --run', 'ruled'))).decision, 'allow')
        assert.strictEqual(calls, 0)
        const [ruled] = yield* sql<{ rule: string | null; actor: string }>`SELECT rule, decided_by_actor_id AS actor FROM decisions`
        assert.deepStrictEqual(JSON.parse(ruled?.rule ?? 'null'), [{ pattern: 'npm test', match: 'prefix' }])
        assert.strictEqual(ruled?.actor, instance.systemId)
        assert.lengthOf(yield* sql`SELECT id FROM record_events WHERE type = 'permission_request.judged'`, 0)
        // What always asks reaches the person, held for them, though an allow rule names it; still no judgment.
        const held = yield* Effect.forkChild(permissions.decide(context, request('npm publish', 'held')))
        assert.include(yield* answerPerson, '"held":true')
        assert.strictEqual((yield* Fiber.join(held)).decision, 'reject')
        assert.strictEqual(calls, 0)
        // What no rule answers is judged.
        assert.strictEqual((yield* permissions.decide(context, request('npm run build', 'judged'))).decision, 'allow')
        assert.strictEqual(calls, 1)
      }).pipe(
        Effect.provide(
          runtime(':memory:', {
            judgment: async () => {
              calls++
              return allowAll
            },
          }),
        ),
      )
    })

    it.live('lets an allow rule kept while the coordinator judges answer, rather than its judgment', () => {
      let respond: ((answer: string) => void) | undefined
      return Effect.gen(function* () {
        const { context, permissions, policies, instance, sql } = yield* setup
        const pending = yield* Effect.forkChild(permissions.decide(context, request('npm test')))
        yield* until(
          Effect.sync(() => [respond !== undefined]),
          (rows) => rows[0] === true,
        )
        yield* policies.set(context.projectId, { commands: [{ pattern: 'npm test', decision: 'allow' }] }, instance.personId)
        respond?.('{"decision":"deny","reason":"Not needed."}')
        const decision = yield* Fiber.join(pending)
        assert.strictEqual(decision.decision, 'allow')
        const [row] = yield* sql<{ rule: string | null; actor: string }>`SELECT rule, decided_by_actor_id AS actor FROM decisions`
        assert.deepStrictEqual(JSON.parse(row?.rule ?? 'null'), [{ pattern: 'npm test', match: 'prefix' }])
        assert.strictEqual(row?.actor, instance.systemId)
        const [judged] = yield* sql<{ payload: string }>`SELECT payload FROM record_events WHERE type = 'permission_request.judged'`
        assert.isFalse(JSON.parse(judged?.payload ?? '{}').applied)
      }).pipe(
        Effect.provide(
          runtime(':memory:', {
            judgment: () =>
              new Promise((resolve) => {
                respond = resolve
              }),
          }),
        ),
      )
    })

    it.live('offers Allow always on a call the coordinator leaves to the person, and the rule kept answers the next one unjudged', () => {
      let calls = 0
      return Effect.gen(function* () {
        const { context, permissions, policies, sql } = yield* setup
        const pending = yield* Effect.forkChild(permissions.decide(context, request('npm test', 'left')))
        const [attention] = yield* until(
          sql<{ id: string; payload: string }>`SELECT id, payload FROM attention_requests WHERE state = 'open'`,
          (rows) => rows.length === 1,
        )
        const payload = JSON.parse(attention?.payload ?? '{}')
        assert.isFalse(payload.held)
        assert.include(payload.always.allow, 'prefix')
        yield* permissions.answer({
          envelope: yield* Runtime.envelope('attention.answer', {}),
          attentionId: attention?.id ?? '',
          decision: 'allow',
          always: 'prefix',
        })
        assert.strictEqual((yield* Fiber.join(pending)).decision, 'allow')
        assert.deepStrictEqual(
          ((yield* policies.current(context.projectId)).rules.commands ?? []).filter((rule) => rule.decision === 'allow'),
          [{ pattern: 'npm test', decision: 'allow' }],
        )
        assert.strictEqual((yield* permissions.decide(context, request('npm test -- --run', 'next'))).decision, 'allow')
        assert.strictEqual(calls, 1)
      }).pipe(
        Effect.provide(
          runtime(':memory:', {
            judgment: async () => {
              calls++
              return '{"decision":"ask","reason":"The person should decide."}'
            },
          }),
        ),
      )
    })
  })

  it.live('does not truncate a large action into an unsafe approval', () =>
    Effect.gen(function* () {
      const { context, policies } = yield* setup
      const judge = yield* PermissionJudge
      const result = yield* judge.judge({
        ...context,
        request: request('x'.repeat(25000)),
        rules: ruleSetOf((yield* policies.current(context.projectId)).rules),
        workspace: context.rules.role === 'task' ? context.rules.context : { worktree: '', defaultBranch: 'main' },
      })
      assert.strictEqual(result.decision, 'ask')
      assert.include(result.reason, 'too large')
      assert.strictEqual(result.cost, null)
    }).pipe(Effect.provide(runtime())),
  )
})
