import { execFileSync, spawn } from 'node:child_process'
import { once } from 'node:events'
import { Readable, Writable } from 'node:stream'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId, type ProjectId } from '@althar/domain'
import { AgentStartFailed } from '@althar/provider-adapters'
import { fakeAgentMain, holds, type FakeAgentOptions } from '@althar/provider-adapters/testing'
import { assert, describe, it } from '@effect/vitest'
import { Duration, Effect, Fiber, Layer, Option } from 'effect'
import { SqlClient } from 'effect/sql'

import { Automations } from '../../src/workflow/tasks/automations'
import { Agents, type RuntimeOptions } from '../../src/store/instance/config'
import { Accounts } from '../../src/agents/accounts/accounts'
import { Instance } from '../../src/store/instance/instance'
import { Limits, type ModelChoice } from '../../src/agents/accounts/limits'
import { Models } from '../../src/agents/models/models'
import { Plans } from '../../src/workflow/plans/plans'
import { Policies } from '../../src/policy/policies'
import { Projects } from '../../src/workspace/projects/projects'
import { Queries } from '../../src/read/queries/queries'
import * as Runtime from '../../src/runtime'
import { Sessions } from '../../src/sessions/sessions'
import { applyRules } from '../../src/workflow/changes/rulesChange'
import { SignIns } from '../../src/agents/accounts/signIns'
import { Coordinator } from '../../src/coordinator/coordinator'
import { suggestedCoordinator } from '../../src/agents/models/coordinatorChoice'
import { pauseAccount, turnAgentOff } from '../../src/sessions/turningOff'
import { isBack, type StandIn, standInOf } from '../../src/sessions/standIn'
import { atReset, fakeAgents, items, later, onTestClock, repository, runtime, settle, turns, until, withWork } from '../support/support'

const claude = { id: 'claude-strong', name: 'Claude Strong' }
const weak = { id: 'gpt-weak', name: 'GPT Weak' }
const sol = { id: 'gpt-strong', name: 'GPT Strong' }
const third = { id: 'opencode-go/deepseek-strong', name: 'OpenCode Go/DeepSeek Strong' }
const unscored = { id: 'unknown', name: 'New Model' }
const sameMaker = { id: 'opencode-go/claude-strong', name: 'OpenCode Go/Claude Strong' }
const goSol = { id: 'opencode-go/gpt-strong', name: 'OpenCode Go/GPT Strong' }

// The same cached Artificial Analysis scores list_models reads. The strongest
// route on OpenCode is deliberately the same maker as the lead.
const cache = join(mkdtempSync(join(tmpdir(), 'althar-takeover-')), 'models.json')
writeFileSync(
  cache,
  JSON.stringify({
    data: [
      ['anthropic/claude-strong', 99],
      ['openai/gpt-weak', 20],
      ['openai/gpt-strong', 95],
      ['deepseek/deepseek-strong', 90],
    ].map(([id, score]) => ({
      id,
      benchmarks: { artificial_analysis: { intelligence_index: score, coding_index: score, agentic_index: score } },
    })),
  }),
)

const withAgents = (
  each: Readonly<Record<string, FakeAgentOptions>> = {},
  perUse: ReadonlyArray<string> = [],
  providerPlans = false,
  /** OpenCode Go refused its sign-in, and the agents named are signed out. */
  trouble: { readonly goRefused?: boolean; readonly signedOut?: ReadonlyArray<string> } = {},
  workers?: RuntimeOptions['workers'],
) => {
  const options = {
    'claude-code': { models: [claude], ...each['claude-code'] },
    codex: { models: [weak, sol], ...each.codex },
    opencode: { models: [sameMaker, third], ...each.opencode },
  }
  const agents = Layer.effect(
    Agents,
    Effect.gen(function* () {
      const all = yield* Agents
      const list = all.list.map((entry) =>
        entry.definition.id !== 'opencode'
          ? entry
          : {
              ...entry,
              definition: {
                ...entry.definition,
                signIn: {
                  ...entry.definition.signIn,
                  providers: {
                    read: () => [
                      {
                        id: 'opencode-go',
                        name: 'OpenCode Go',
                        connections: 'subscription',
                        ...(trouble.goRefused === true ? { needsSignIn: true as const } : {}),
                      },
                      { id: 'opencode-zen', name: 'OpenCode Zen', connections: 'key' },
                    ],
                    of: (model: string) => model.split('/')[0],
                    plans: ['opencode-go'],
                  },
                },
              },
            },
      )
      return Agents.of({ list, get: (id) => Effect.succeed(list.find((entry) => entry.definition.id === id)!) })
    }),
  ).pipe(Layer.provide(fakeAgents({}, trouble.signedOut ?? [], options, perUse)))
  return Queries.layer.pipe(
    Layer.provideMerge(
      runtime(
        ':memory:',
        {},
        {
          modelFacts: {
            url: 'https://models.test',
            cache,
            fetch: async () => {
              throw new Error('Use the cached scores')
            },
          },
          perUse,
          // An automation's run is looked at a moment after its task ends, not at the next of its every 30 seconds.
          automations: { tick: Duration.millis(100) },
          ...(workers === undefined ? {} : { workers }),
          each: options,
          ...(trouble.signedOut === undefined ? {} : { signedOut: trouble.signedOut }),
          ...(providerPlans ? { agents } : {}),
        },
      ),
    ),
  )
}

const startTask = (
  title = 'Continue the work [lead:finish]',
  reviewer?: string,
  lead: { readonly agentId: string; readonly model: string } = { agentId: 'claude-code', model: claude.id },
  workerId?: string,
) =>
  Effect.gen(function* () {
    const models = yield* Models
    yield* until(models.catalog, (catalog) => catalog.every((agent) => !agent.probing))
    const projects = yield* Projects
    const instance = yield* Instance
    const plans = yield* Plans
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const task = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title,
      description: withWork(title, reviewer !== undefined),
      draft: true,
    })
    const id = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: task.taskId,
      actorId: instance.personId,
      steps: [
        { key: 'implement', agentId: lead.agentId, model: lead.model, skipped: false },
        ...(reviewer === undefined
          ? []
          : [{ key: 'review' as const, agentId: reviewer, model: reviewer === 'codex' ? sol.id : third.id, skipped: false }]),
      ],
      reason: null,
      startsIn: Duration.minutes(5),
      end: null,
    })
    return { ...task, projectId: project.projectId, start: plans.start(id, instance.personId, workerId) }
  })

const cards = (projectId: string) =>
  Effect.gen(function* () {
    const queries = yield* Queries
    const snapshot = yield* queries.coordinator(projectId)
    return snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))
  })
const ready = (projectId: string) => until(cards(projectId), (all) => all.some((card) => card.phase === 'ready'))
const agentsOn = (threadId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) => sql<{ agentId: string; model: string | null }>`
  SELECT agent_id, model FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`,
  )
const noCall = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  const calls =
    yield* sql`SELECT id FROM attention_requests WHERE state = 'open' OR (kind = 'stuck' AND json_extract(payload, '$.why') = 'usage_limit')`
  assert.lengthOf(calls, 0)
})

const automationFor = (projectId: string, lead: ModelChoice, review: ModelChoice | null = null) =>
  Effect.gen(function* () {
    const instance = yield* Instance
    return yield* (yield* Automations).make({
      projectId: projectId as ProjectId,
      actorId: instance.personId,
      definition: {
        name: 'Subscription run',
        prompt: 'Finish this run [lead:finish] [lead:edit] [review:pass]',
        schedule: { every: 'week', days: [1], at: '09:00' },
        zone: 'Europe/London',
        lead,
        work: { kind: 'task', review, end: null },
        allowEverything: true,
        minutes: 45,
        late: 'once',
      },
    })
  })
const automationRuns = (automationId: string) =>
  Effect.flatMap(
    SqlClient.SqlClient,
    (sql) =>
      sql<{ threadId: string; taskId: string; state: string }>`SELECT h.id AS thread_id, o.task_id, o.state FROM automation_occurrences o
    JOIN threads h ON h.task_id = o.task_id AND h.kind = 'task' WHERE o.automation_id = ${automationId}`,
  )

describe('automatic usage takeover by model', () => {
  for (const scenario of ['unchecked', 'stale', 'wait'] as const) {
    it.effect(
      {
        unchecked: 'skips the same model on an unready agent and starts the next worker model',
        stale: 'tries the next worker model when a higher-ranked candidate fails to start',
        wait: 'keeps the worker reset recoverable after admission and resumes the planned model',
      }[scenario],
      () => {
        const workerId = 'wrk_' + '3'.repeat(32)
        const large = { id: 'large', name: 'Large' }
        const planned = scenario === 'wait' ? large : claude
        const reset = later()
        const opened: string[] = []
        let refuseReset = true
        const workers: NonNullable<RuntimeOptions['workers']> = {
          list: () => [
            {
              workerId,
              name: 'build-box',
              providers: ['claude-code', 'opencode', 'codex'],
              busy: false,
              readiness: {
                sandbox: { starts: true },
                tools: [{ name: 'git', version: '2.43' }],
                agents: [
                  { providerId: 'claude-code', starts: true },
                  { providerId: 'codex', starts: scenario !== 'wait' },
                  ...(scenario === 'stale' ? [{ providerId: 'opencode', starts: true }] : []),
                ],
                models: [
                  { providerId: 'codex', models: [large] },
                  { providerId: 'claude-code', models: [planned] },
                  { providerId: 'opencode', models: [sameMaker] },
                ],
              },
            },
          ],
          open: (request) =>
            Effect.gen(function* () {
              opened.push(request.providerId)
              if (request.providerId === 'opencode' || (scenario === 'wait' && refuseReset))
                return yield* new AgentStartFailed({ command: request.providerId, reason: 'The agent stopped before opening.' })
              const path = repository()
              const child = spawn('bun', [fakeAgentMain], { cwd: path, stdio: ['pipe', 'pipe', 'ignore'] })
              const exited = once(child, 'exit')
              const stop = Effect.promise(async () => {
                if (child.exitCode === null && child.signalCode === null) child.kill()
                await exited
              })
              yield* Effect.addFinalizer(() => stop)
              return {
                path,
                toolPort: request.toolPort,
                transport: {
                  _tag: 'Remote',
                  stdin: Writable.toWeb(child.stdin),
                  stdout: Readable.toWeb(child.stdout) as ReadableStream<Uint8Array>,
                  exited: Effect.promise(() =>
                    exited.then(([code, signal]) => ({ code: code as number | null, signal: signal as string | null })),
                  ),
                  stop,
                },
                checkpoint: Effect.void,
              }
            }),
        }
        return Effect.gen(function* () {
          const task = yield* startTask(undefined, undefined, { agentId: 'claude-code', model: planned.id }, workerId)
          const sql = yield* SqlClient.SqlClient
          const [account] = yield* (yield* Accounts).of('claude-code')
          yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
            accountId: account!.id,
            agentId: 'claude-code',
            source: 'agent',
            windows: JSON.stringify([{ kind: 'weekly', model: planned.id, usedPercent: 98, resetsAt: new Date(reset).toISOString() }]),
            observedAt: new Date().toISOString(),
          })}`
          yield* task.start
          if (scenario !== 'wait') {
            const live = yield* Sessions
            yield* until(live.running(task.threadId), (one) => Option.isSome(one) && one.value.agentId === 'codex')
            assert.deepStrictEqual([...new Set(opened)], scenario === 'stale' ? ['opencode', 'codex'] : ['codex'])
            const sessions = yield* agentsOn(task.threadId)
            assert.deepStrictEqual(
              sessions.map((one) => one.agentId),
              scenario === 'stale' ? ['opencode', 'codex'] : ['codex'],
            )
            assert.deepStrictEqual(sessions.at(-1), { agentId: 'codex', model: large.id })
          } else {
            yield* until(items(task.threadId), (rows) =>
              rows.some(
                (row) =>
                  row.kind === 'notice' &&
                  typeof row.content.title === 'string' &&
                  row.content.title.includes('No other model is ready on this worker'),
              ),
            )
            assert.isEmpty(opened)
            assert.isEmpty(yield* agentsOn(task.threadId))
            const held = sql<{ state: string; holdReason: string | null; model: string | null }>`
              SELECT state, hold_reason, json_extract(output, '$.model') AS model FROM node_attempts
              WHERE hold_reason = 'usage_limit' OR provider_session_id IS NOT NULL`
            assert.deepStrictEqual(yield* held, [{ state: 'held', holdReason: 'usage_limit', model: large.id }])
            yield* atReset(reset)
            yield* until(
              Effect.sync(() => opened.length),
              (count) => count > 0,
            )
            assert.deepStrictEqual(yield* held, [{ state: 'held', holdReason: 'usage_limit', model: large.id }])
            // Wait for the failed session to be recorded before advancing the retry clock.
            yield* until(sql<{ state: string }>`SELECT state FROM provider_sessions WHERE thread_id = ${task.threadId}`, (rows) =>
              rows.some((row) => row.state === 'failed'),
            )
            refuseReset = false
            yield* atReset(reset + 30_000)
            const live = yield* Sessions
            yield* until(live.running(task.threadId), Option.isSome)
            const sessions = yield* agentsOn(task.threadId)
            assert.deepStrictEqual(
              sessions.map((one) => one.agentId),
              ['claude-code', 'claude-code'],
            )
            assert.deepStrictEqual(sessions.at(-1), { agentId: 'claude-code', model: large.id })
          }
          yield* noCall
        }).pipe(
          Effect.provide(withAgents({ 'claude-code': { models: [planned] }, codex: { models: [sol, large] } }, [], false, {}, workers)),
          onTestClock,
        )
      },
    )
  }

  it.live('continues a turn on the same model on another agent with room, with its brief, commits and unfinished work', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      const task = yield* startTask()
      yield* task.start
      yield* ready(task.projectId)
      // OpenCode Go offers the lead's own model: it goes there, rather than to GPT Strong, which scores nearly as well.
      assert.deepStrictEqual(yield* agentsOn(task.threadId), [
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'opencode', model: sameMaker.id },
      ])
      const prompts = yield* turns(task.threadId)
      const taken = prompts.find((turn) => turn.prompt?.includes('You are taking over a task'))?.prompt ?? ''
      assert.include(taken, 'Task: Continue the work')
      assert.include(taken, 'Commits so far:')
      assert.include(taken, 'Finish the first half')
      assert.include(taken, 'The first half is committed; the second half and its tests remain.')
      assert.include(taken, 'Carry on with the task from where it stands')
      const notices = (yield* items(task.threadId)).filter((item) => item.kind === 'notice' && item.content.about === 'limit')
      assert.lengthOf(notices, 1)
      assert.include(notices[0]?.content.title, 'Claude Strong on Fake opencode takes the work over.')
      assert.notInclude(notices[0]?.content.title, 'a different model')
      yield* noCall
    }).pipe(
      Effect.provide(
        withAgents({
          'claude-code': {
            outOfUsage: {
              until: back,
              message: 'The first half is committed; the second half and its tests remain.',
              beforeLimit: async (cwd) => {
                writeFileSync(join(cwd, 'half.txt'), 'First half\n')
                execFileSync('git', ['add', 'half.txt'], { cwd })
                execFileSync('git', ['-c', 'user.name=Fake', '-c', 'user.email=fake@test', 'commit', '-m', 'Finish the first half'], {
                  cwd,
                })
              },
            },
          },
        }),
      ),
    )
  })

  it.live('moves work planned for an agent out of usage only where the project’s rule is move; under wait it is left to the run', () =>
    Effect.gen(function* () {
      // No task runs: only where work planned for the agent stands.
      const models = yield* Models
      yield* until(models.catalog, (catalog) => catalog.every((agent) => !agent.probing))
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const projectId = project.projectId as ProjectId
      const limits = yield* Limits
      const policies = yield* Policies
      const instance = yield* Instance
      // Claude Code said it ran out of usage a moment ago, until an hour on.
      const [account] = yield* (yield* Accounts).of('claude-code')
      const sql = yield* SqlClient.SqlClient
      const principalId = yield* newId(Ids.principal)
      const at = new Date().toISOString()
      yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId: 'claude-code', accountId: account!.id, deviceId: instance.deviceId, subjectHint: 'Fake sign-in', authMode: 'vendor_cli', observedAt: at })}`
      yield* sql`INSERT INTO account_statuses ${sql.insert({
        id: yield* newId(Ids.accountStatus),
        principalId,
        state: 'limited',
        windows: JSON.stringify([{ kind: 'usage', resetsAt: new Date(Date.now() + 3_600_000).toISOString() }]),
        source: 'error',
        observedAt: at,
      })}`
      const planned = { agentId: 'claude-code', model: null, projectId }
      const moving = yield* limits.standing(planned)
      assert.strictEqual(moving.kind, 'instead')
      assert.strictEqual(moving.kind === 'instead' ? moving.because.why : undefined, 'out')
      yield* policies.setUsageLimit(projectId, 'wait', instance.personId)
      assert.deepStrictEqual(yield* limits.standing(planned), { kind: 'ok' })
    }).pipe(Effect.provide(withAgents({}))),
  )

  it.live('reviews with a third maker even when its agent also offers a stronger model from the lead’s maker', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      const task = yield* startTask('Review independently [lead:finish] [review:pass]', 'codex')
      yield* task.start
      yield* ready(task.projectId)
      const sql = yield* SqlClient.SqlClient
      const review = yield* sql<{
        agentId: string
        model: string
      }>`SELECT s.agent_id, s.model FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.task_id = ${task.taskId} AND t.kind = 'step'`
      assert.deepStrictEqual(review, [
        { agentId: 'codex', model: sol.id },
        { agentId: 'opencode', model: third.id },
      ])
      const notices = (yield* items(task.threadId)).filter((item) => item.kind === 'notice' && item.content.about === 'limit')
      assert.lengthOf(notices, 1)
      // No other agent offers GPT Strong, so the review moves to another model, and the line says so.
      assert.include(
        notices[0]?.content.title,
        'No other agent has room on that model, so DeepSeek Strong on Fake opencode, a different model, takes the review over until then.',
      )
      assert.notInclude(notices[0]?.content.title, 'opencode-go')
      assert.notInclude(notices[0]?.content.title, 'reviews its own work')
      yield* noCall
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back, message: 'I checked the first file; the rest remains.' } } })))
  })

  it.effect('keeps the replacement through the reset, then returns the next lead step to the planned model', () => {
    const back = later()
    const held = holds()
    return Effect.gen(function* () {
      const task = yield* startTask('Continue [lead:slowly] [lead:finish] [review:findings]', 'opencode')
      yield* task.start
      const sessions = yield* Sessions
      yield* until(sessions.running(task.threadId), (live) => Option.isSome(live) && live.value.agentId === 'codex')
      yield* until(turns(task.threadId), (all) =>
        all.some((turn) => turn.prompt?.includes('You are taking over a task') && turn.state === 'delivered'),
      )
      yield* atReset(back)
      yield* Effect.sleep('100 millis')
      assert.strictEqual(Option.getOrThrow(yield* sessions.running(task.threadId)).agentId, 'codex')
      assert.lengthOf(yield* agentsOn(task.threadId), 2)
      held.open('[lead:slowly]')
      yield* ready(task.projectId)
      assert.deepStrictEqual(yield* agentsOn(task.threadId), [
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'codex', model: sol.id },
        { agentId: 'claude-code', model: claude.id },
      ])
      yield* noCall
    }).pipe(
      // OpenCode doesn't offer the lead's model here, so the stand-in is Codex, on another.
      Effect.provide(
        withAgents({ 'claude-code': { outOfUsage: { until: back }, holds: held }, codex: { holds: held }, opencode: { models: [third] } }),
      ),
      onTestClock,
    )
  })

  it.live('ranks strength before recent choices, respects blocked models, and never picks a key', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const models = yield* Models
      assert.strictEqual(
        (yield* limits.free({ besides: ['claude-code'], projectId: task.projectId, planned: { agentId: 'claude-code', model: claude.id } }))
          ?.model,
        sol.id,
      )
      assert.strictEqual(yield* limits.modelFor({ agentId: 'codex', projectId: task.projectId }), sol.id)
      yield* models.setModelBlocked({ agentId: 'codex', model: sol.id, blocked: true })
      assert.strictEqual(
        (yield* limits.free({ besides: ['claude-code'], projectId: task.projectId, planned: { agentId: 'claude-code', model: claude.id } }))
          ?.model,
        weak.id,
      )
      const accounts = yield* Accounts
      const account = (yield* accounts.of('codex'))[0]
      assert.strictEqual((yield* limits.free({ besides: ['claude-code'], projectId: task.projectId }))?.accountId, account?.id)
    }).pipe(Effect.provide(withAgents({}, ['opencode']))),
  )
  it.live('uses a subscribed provider on a key-paid agent, never its stronger per-use route', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      const task = yield* startTask()
      yield* task.start
      yield* ready(task.projectId)
      assert.deepStrictEqual(yield* agentsOn(task.threadId), [
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'opencode', model: sameMaker.id },
      ])
      yield* noCall
    }).pipe(
      Effect.provide(
        withAgents(
          {
            'claude-code': { outOfUsage: { until: back } },
            opencode: { models: [third, sameMaker, { id: 'opencode-zen/gpt-strong', name: 'OpenCode Zen/GPT Strong' }] },
          },
          ['codex', 'opencode'],
          true,
        ),
      ),
    )
  })

  it.live('checks each model’s own window, then uses preferences to break equal scores', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const accounts = yield* Accounts
      const sql = yield* SqlClient.SqlClient
      const [account] = yield* accounts.of('codex')
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
        accountId: account!.id,
        agentId: 'codex',
        source: 'agent',
        windows: JSON.stringify([
          { kind: 'weekly', model: sol.id, usedPercent: 99, resetsAt: new Date(Date.now() + 3_600_000).toISOString() },
        ]),
        observedAt: new Date().toISOString(),
      })}`
      assert.strictEqual(
        (yield* limits.free({
          besides: ['claude-code'],
          projectId: task.projectId,
          withRoom: true,
          planned: { agentId: 'claude-code', model: claude.id },
        }))?.model,
        sameMaker.id,
      )
      const models = yield* Models
      yield* models.setModelBlocked({ agentId: 'codex', model: weak.id, blocked: true })
      yield* models.setModelBlocked({ agentId: 'opencode', model: sameMaker.id, blocked: true })
      yield* models.setModelBlocked({ agentId: 'opencode', model: third.id, blocked: true })
      assert.isUndefined(yield* limits.free({ besides: ['claude-code'], projectId: task.projectId, withRoom: true }))
      yield* sql`UPDATE plan_usage_readings SET windows = ${JSON.stringify([{ kind: 'weekly', model: sol.id, usedPercent: 100, resetsAt: new Date(Date.now() + 3_600_000).toISOString() }])} WHERE account_id = ${account!.id}`
      assert.isUndefined(yield* limits.free({ besides: ['claude-code'], projectId: task.projectId }))
      // Without scores, the last model the person used breaks the tie.
      const sessions = yield* Sessions
      const projects = yield* Projects
      const earlier = yield* projects.createTask({
        envelope: yield* Runtime.envelope('task.create', {}),
        projectId: task.projectId,
        title: 'Preference',
      })
      yield* sessions.start({ threadId: earlier.threadId, agentId: 'claude-code', model: 'unknown-preferred' })
      yield* sessions.stop(earlier.threadId)
      assert.strictEqual(yield* limits.modelFor({ agentId: 'claude-code', projectId: task.projectId }), 'unknown-preferred')
    }).pipe(
      Effect.provide(
        withAgents({
          'claude-code': {
            models: [
              { id: 'unknown-first', name: 'First' },
              { id: 'unknown-preferred', name: 'Preferred' },
            ],
          },
        }),
      ),
    ),
  )
  it.live('keeps the work on its model through another agent before a different, stronger model, and marks the other model', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const models = yield* Models
      // On GPT Strong through OpenCode Go: Codex offers the same model, Claude Code a stronger one.
      const input = { besides: ['opencode'], projectId: task.projectId, planned: { agentId: 'opencode', model: goSol.id } }
      const same = yield* limits.free(input)
      assert.deepInclude(same, { agentId: 'codex', model: sol.id })
      assert.isUndefined(same?.otherModel)
      // Only where none of the model's ways has room does it go to another, which the takeover says.
      yield* models.setModelBlocked({ agentId: 'codex', model: sol.id, blocked: true })
      assert.deepInclude(yield* limits.free(input), { agentId: 'claude-code', model: claude.id, otherModel: true })
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('keeps the model through a route nearly out where the one before is out, before another model with more room', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const accounts = yield* Accounts
      const sql = yield* SqlClient.SqlClient
      // Codex has GPT Strong with 4% left; Claude Code has Claude Strong with plenty.
      const [account] = yield* accounts.of('codex')
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
        accountId: account!.id,
        agentId: 'codex',
        source: 'agent',
        windows: JSON.stringify([{ kind: 'weekly', usedPercent: 96, resetsAt: new Date(Date.now() + 3_600_000).toISOString() }]),
        observedAt: new Date().toISOString(),
      })}`
      const input = { besides: ['opencode'], projectId: task.projectId, planned: { agentId: 'opencode', model: goSol.id } }
      // Out of usage on OpenCode Go: GPT Strong on Codex has some left, so the work stays on its model there.
      const same = yield* limits.free(input)
      assert.deepInclude(same, { agentId: 'codex', model: sol.id })
      assert.isUndefined(same?.otherModel)
      // Nearly out moves only to one with room: there, it goes to another model, and says so.
      assert.deepInclude(yield* limits.free({ ...input, withRoom: true }), { agentId: 'claude-code', model: claude.id, otherModel: true })
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('knows the model by its id where agents name it differently and the model list doesn’t know it', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const input = { besides: ['opencode'], projectId: task.projectId, planned: { agentId: 'opencode', model: 'opencode-go/gpt-fresh' } }
      const same = yield* limits.free(input)
      assert.deepInclude(same, { agentId: 'codex', model: 'gpt-fresh' })
      assert.isUndefined(same?.otherModel)
    }).pipe(
      Effect.provide(
        withAgents({
          codex: { models: [weak, { id: 'gpt-fresh', name: 'GPT Fresh Preview' }] },
          opencode: { models: [{ id: 'opencode-go/gpt-fresh', name: 'OpenCode Go/Fresh' }, third] },
        }),
      ),
    ),
  )

  it.live('reads an agent’s own default as the model it names, for the same model and for the line that it is another', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const models = yield* Models
      // OpenCode is on its own default, which stands for its GPT Strong.
      const input = { besides: ['opencode'], projectId: task.projectId, planned: { agentId: 'opencode', model: 'default' } }
      const same = yield* limits.free(input)
      assert.deepInclude(same, { agentId: 'codex', model: sol.id })
      assert.isUndefined(same?.otherModel)
      yield* models.setModelBlocked({ agentId: 'codex', model: sol.id, blocked: true })
      assert.deepInclude(yield* limits.free(input), { agentId: 'claude-code', model: claude.id, otherModel: true })
    }).pipe(
      Effect.provide(
        withAgents({ opencode: { models: [{ id: 'default', name: 'Default (recommended)', description: goSol.name }, goSol, third] } }),
      ),
    ),
  )

  it.live('keeps comparable strength ahead of a weak or unscored different maker', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const models = yield* Models
      const input = { besides: ['claude-code'], projectId: task.projectId, planned: { agentId: 'claude-code', model: claude.id } }
      assert.strictEqual((yield* limits.free(input))?.model, sameMaker.id)
      yield* models.setModelBlocked({ agentId: 'codex', model: weak.id, blocked: true })
      assert.strictEqual((yield* limits.free(input))?.model, sameMaker.id)
      assert.strictEqual(yield* limits.modelFor({ agentId: 'opencode', projectId: task.projectId }), sameMaker.id)
    }).pipe(Effect.provide(withAgents({ codex: { models: [weak] }, opencode: { models: [unscored, sameMaker] } }))),
  )

  it.live('takes over on a default-only agent, unless its default is blocked', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      const limits = yield* Limits
      const models = yield* Models
      assert.deepInclude(yield* limits.free({ besides: ['claude-code', 'codex'], projectId: task.projectId }), {
        agentId: 'opencode',
        model: null,
      })
      yield* models.setModelBlocked({ agentId: 'opencode', model: 'default', blocked: true })
      assert.isUndefined(yield* limits.free({ besides: ['claude-code', 'codex'], projectId: task.projectId }))
    }).pipe(Effect.provide(withAgents({ opencode: { models: [{ id: 'default', name: 'Default (recommended)' }] } }))),
  )

  it.live('continues an automation on a subscribed provider whose account otherwise pays per use', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      const { projectId } = yield* startTask()
      const instance = yield* Instance
      const automations = yield* Automations
      const automationId = yield* automations.make({
        projectId: projectId as ProjectId,
        actorId: instance.personId,
        definition: {
          name: 'Carry on',
          prompt: 'Finish this run [lead:finish]',
          schedule: { every: 'week', days: [1], at: '09:00' },
          zone: 'Europe/London',
          lead: { agentId: 'claude-code', model: claude.id },
          work: { kind: 'task', review: null, end: null },
          allowEverything: true,
          minutes: 45,
          late: 'once',
        },
      })
      yield* automations.runNow(automationId, instance.personId)
      const sql = yield* SqlClient.SqlClient
      const [run] = yield* until(
        sql<{ threadId: string; state: string }>`SELECT h.id AS thread_id, o.state FROM automation_occurrences o
        JOIN threads h ON h.task_id = o.task_id AND h.kind = 'task' WHERE o.automation_id = ${automationId}`,
        (all) => all[0]?.state === 'made',
      )
      assert.deepStrictEqual(yield* agentsOn(run!.threadId), [
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'opencode', model: third.id },
      ])
      const limits = yield* Limits
      const accounts = yield* Accounts
      const [account] = yield* accounts.of('opencode')
      // Explicit and inferred account selection use the same provider payment rule.
      assert.strictEqual(
        (yield* limits.pick({ agentId: 'opencode', threadId: run!.threadId, model: third.id, accountId: account!.id })).id,
        account!.id,
      )
      assert.strictEqual((yield* limits.pick({ agentId: 'opencode', threadId: run!.threadId, model: third.id })).id, account!.id)
      // A per-use route is picked like any other: nothing refuses it for the run it belongs to.
      assert.strictEqual(
        (yield* limits.pick({ agentId: 'opencode', threadId: run!.threadId, model: 'opencode-zen/gpt-strong' })).id,
        account!.id,
      )
      yield* noCall
    }).pipe(
      Effect.provide(
        withAgents(
          {
            'claude-code': { outOfUsage: { until: back } },
            opencode: { models: [third, { id: 'opencode-zen/gpt-strong', name: 'OpenCode Zen/GPT Strong' }] },
          },
          ['codex', 'opencode'],
          true,
        ),
      ),
    )
  })
  const reasonOf = (automationId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) =>
        sql<{ state: string; reason: string | null; taskId: string | null }>`
          SELECT state, reason, task_id FROM automation_occurrences WHERE automation_id = ${automationId} ORDER BY fired_at, rowid`,
    )
  const agentsOf = (taskId: string) =>
    Effect.flatMap(SqlClient.SqlClient, (sql) =>
      Effect.map(
        sql<{ agentId: string }>`
          SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.task_id = ${taskId} AND t.kind = 'task'`,
        (rows) => rows.map((row) => row.agentId),
      ),
    )

  it.live('moves an automation whose Go sign-in was refused to another agent a plan pays for, saying so', () =>
    Effect.gen(function* () {
      const { projectId } = yield* startTask()
      const instance = yield* Instance
      const automations = yield* Automations
      const id = yield* automationFor(projectId, { agentId: 'opencode', model: third.id })
      yield* automations.runNow(id, instance.personId)
      const [run] = yield* until(reasonOf(id), (all) => all[0]?.state === 'made')
      assert.match(run?.reason ?? '', /^OpenCode Go refused its sign-in, so its lead ran on Fake (claude-code|codex)/)
      const used = yield* agentsOf(run!.taskId!)
      assert.isAbove(used.length, 0)
      assert.notInclude(used, 'opencode')
      yield* noCall
    }).pipe(Effect.provide(withAgents({}, ['opencode'], true, { goRefused: true }))),
  )

  it.live('skips an automation whose Go sign-in was refused when no other plan has room, and says what would make it run', () =>
    Effect.gen(function* () {
      const { projectId } = yield* startTask()
      const instance = yield* Instance
      const automations = yield* Automations
      const id = yield* automationFor(projectId, { agentId: 'opencode', model: third.id })
      const refused = yield* Effect.flip(automations.runNow(id, instance.personId))
      assert.strictEqual(
        (refused as { readonly message?: string }).message,
        'OpenCode Go refused its sign-in, and no other plan had room. Sign in to OpenCode Go in Settings.',
      )
    }).pipe(Effect.provide(withAgents({}, ['opencode'], true, { goRefused: true, signedOut: ['claude-code', 'codex'] }))),
  )

  for (const step of ['lead', 'review'] as const) {
    for (const route of ['subscription-backed', 'per-use'] as const) {
      it.live(`starts an automation with a ${route} ${step}`, () => {
        const model = route === 'per-use' ? 'opencode-zen/gpt-strong' : third.id
        return Effect.gen(function* () {
          const { projectId } = yield* startTask()
          const instance = yield* Instance
          const automations = yield* Automations
          const choice =
            step === 'lead'
              ? { lead: { agentId: 'opencode', model }, review: null }
              : { lead: { agentId: 'claude-code', model: claude.id }, review: { agentId: 'opencode', model } }
          const id = yield* automationFor(projectId, choice.lead, choice.review)
          yield* automations.runNow(id, instance.personId)
          const [run] = yield* until(automationRuns(id), (all) => all[0]?.state === 'made')
          const sql = yield* SqlClient.SqlClient
          const sessions = yield* sql<{ agentId: string; model: string | null }>`
            SELECT s.agent_id, s.model FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
            WHERE t.task_id = ${run!.taskId} AND t.kind = ${step === 'lead' ? 'task' : 'step'}`
          assert.deepInclude(sessions, { agentId: 'opencode', model })
          yield* noCall
        }).pipe(
          Effect.provide(
            withAgents(
              { opencode: { models: [third, { id: 'opencode-zen/gpt-strong', name: 'OpenCode Zen/GPT Strong' }] } },
              ['opencode'],
              true,
            ),
          ),
        )
      })
    }
  }

  for (const fallback of ['move', 'wait'] as const) {
    it.live(
      `does not rotate back onto an exhausted subscription account: ${fallback}s when ${fallback === 'move' ? 'another model is free' : 'nothing is free'}`,
      () => {
        const back = Date.now() + 3_600_000
        let failures = 0
        return Effect.gen(function* () {
          const { projectId } = yield* startTask()
          const instance = yield* Instance
          const automations = yield* Automations
          yield* (yield* Policies).setAccounts(projectId as ProjectId, { rotate: true }, instance.personId)
          const id = yield* automationFor(projectId, { agentId: 'opencode', model: third.id })
          yield* automations.runNow(id, instance.personId)
          const [run] = yield* until(automationRuns(id), (all) => all.length > 0)
          if (fallback === 'move') {
            yield* until(automationRuns(id), (all) => all[0]?.state === 'made')
            assert.deepStrictEqual(yield* agentsOn(run!.threadId), [
              { agentId: 'opencode', model: third.id },
              { agentId: 'claude-code', model: claude.id },
            ])
          } else {
            yield* until(cards(projectId), (all) => all.some((card) => card.taskId === run!.taskId && card.waits?.why === 'nothing_free'))
            // Let the held-step scheduler run: the account must not be retried before reset.
            yield* Effect.sleep('250 millis')
            assert.deepStrictEqual(yield* agentsOn(run!.threadId), [{ agentId: 'opencode', model: third.id }])
          }
          assert.strictEqual(failures, 1)
          const out = yield* (yield* Limits).out('opencode', projectId)
          assert.isTrue(Option.isSome(out))
          const notices = (yield* items(run!.threadId)).filter((item) => item.kind === 'notice' && item.content.about === 'limit')
          assert.lengthOf(notices, 1)
          yield* noCall
        }).pipe(
          Effect.provide(
            withAgents(
              {
                opencode: {
                  models: [third],
                  outOfUsage: {
                    until: back,
                    beforeLimit: async () => {
                      failures++
                    },
                  },
                },
              },
              fallback === 'move' ? ['opencode'] : ['opencode', 'claude-code', 'codex'],
              true,
            ),
          ),
        )
      },
    )
  }
})

/** What a thread's notices say, in order. */
const lines = (threadId: string) =>
  Effect.map(items(threadId), (all) =>
    all.flatMap((item) => (item.kind === 'notice' ? [(item.content as { title?: string }).title ?? ''] : [])),
  )

describe('a lead whose model the person turned off for its agent', () => {
  it.live('starts on the same model through another agent, as the lead, and the thread says so', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      yield* (yield* Models).setModelBlocked({ agentId: 'opencode', model: goSol.id, blocked: true })
      yield* task.start
      const [on] = yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      assert.deepStrictEqual(on, { agentId: 'codex', model: sol.id })
      assert.include(yield* lines(task.threadId), 'GPT Strong is turned off for Fake opencode: it carries on through Fake codex.')
      // It is the task's lead there, not a stand-in for a way it can't take: nothing gives it back.
      assert.isNull((yield* (yield* Queries).thread(task.threadId)).session?.standsIn ?? null)
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('hands a live thread to the same model through another agent, where the one asked for is turned off', () =>
    Effect.gen(function* () {
      const task = yield* startTask()
      yield* task.start
      yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      yield* (yield* Models).setModelBlocked({ agentId: 'opencode', model: goSol.id, blocked: true })
      // The thread's lead is live on Claude Code as it is handed to GPT Strong on OpenCode Go, turned off there.
      yield* (yield* Sessions).switchAgent({ threadId: task.threadId, agentId: 'opencode', model: goSol.id })
      const on = yield* until(agentsOn(task.threadId), (rows) => rows.length > 1)
      assert.deepStrictEqual(on.at(-1), { agentId: 'codex', model: sol.id })
      assert.include(yield* lines(task.threadId), 'GPT Strong is turned off for Fake opencode: it carries on through Fake codex.')
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('goes on another model only where no agent with room offers it, and says that plainly', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      const models = yield* Models
      yield* models.setModelBlocked({ agentId: 'opencode', model: goSol.id, blocked: true })
      yield* models.setModelBlocked({ agentId: 'codex', model: sol.id, blocked: true })
      yield* task.start
      const [on] = yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      assert.deepStrictEqual(on, { agentId: 'opencode', model: third.id })
      assert.include(
        yield* lines(task.threadId),
        'GPT Strong is turned off for Fake opencode, and no other agent with room offers it, so DeepSeek Strong on Fake opencode, a different model, takes the work over.',
      )
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )
})

describe('an agent the person turned off as a whole', () => {
  it.live('takes no lead planned on it: the same model goes through another agent, and the thread says so', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      yield* (yield* Models).setAgentOff({ agentId: 'opencode', off: true })
      yield* task.start
      const [on] = yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      assert.deepStrictEqual(on, { agentId: 'codex', model: sol.id })
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('is turned off')))
      assert.include(said, 'Fake opencode is turned off: GPT Strong carries on through Fake codex.')
      // Never a word of signing in to it.
      assert.notInclude(said.join('\n'), 'signed out')
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('hands work on a model only it offers to the next fallback, another model, and says so', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: third.id })
      yield* (yield* Models).setAgentOff({ agentId: 'opencode', off: true })
      yield* task.start
      const [on] = yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      assert.notStrictEqual(on?.agentId, 'opencode')
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('is turned off')))
      assert.match(said.find((line) => line.includes('is turned off')) ?? '', /^Fake opencode is turned off, so .+ takes the work over\.$/)
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('is no usage fallback: a lead out of usage goes to Codex, never to it', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      yield* (yield* Models).setAgentOff({ agentId: 'opencode', off: true })
      const task = yield* startTask()
      yield* task.start
      yield* ready(task.projectId)
      // OpenCode Go offers the lead's own model, as tonight, but it is off: GPT Strong on Codex takes the work.
      assert.deepStrictEqual(yield* agentsOn(task.threadId), [
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'codex', model: sol.id },
      ])
      yield* noCall
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back, message: 'Half done.' } } })))
  })

  it.live('is no reviewer either: a review whose agent runs out waits rather than go to it', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      yield* (yield* Models).setAgentOff({ agentId: 'opencode', off: true })
      const task = yield* startTask('Review independently [lead:finish] [review:pass]', 'codex')
      yield* task.start
      // Nothing else is free: Claude Strong on Claude Code is the lead it reviews. The review waits for Codex's reset.
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('No other model is free')))
      assert.isTrue(said.some((line) => line.includes('the review waits until')))
      const sql = yield* SqlClient.SqlClient
      const reviews = yield* sql<{ agentId: string }>`
        SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id WHERE t.task_id = ${task.taskId} AND t.kind = 'step'`
      assert.deepStrictEqual(
        reviews.map((one) => one.agentId),
        ['codex'],
      )
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back, message: 'I checked the first file; the rest remains.' } } })))
  })

  it.live('takes no further review round on a reviewer kept live: the check of the fixes goes to another', () =>
    Effect.gen(function* () {
      const task = yield* startTask('Review twice [lead:finish] [review:findings]', 'opencode')
      yield* task.start
      const sql = yield* SqlClient.SqlClient
      const reviews = sql<{ agentId: string }>`
        SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' ORDER BY s.started_at, s.rowid`
      // Its first round on OpenCode; then the person turns it off, its record alone, the live reviewer not moved first.
      yield* until(reviews, (rows) => rows.length > 0)
      yield* (yield* Models).setAgentOff({ agentId: 'opencode', off: true })
      yield* ready(task.projectId)
      const all = (yield* reviews).map((row) => row.agentId)
      assert.strictEqual(all[0], 'opencode')
      assert.isAbove(all.length, 1)
      assert.notStrictEqual(all.at(-1), 'opencode')
    }).pipe(Effect.provide(withAgents({}))),
  )

  it.live('ends a hold for its reset at once when it is turned off: the step goes where its work goes now', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      const task = yield* startTask('Review independently [lead:finish] [review:pass]', 'codex')
      // The project waits for resets: Codex running out holds the review until its reset.
      yield* (yield* Policies).setUsageLimit(task.projectId as ProjectId, 'wait', (yield* Instance).personId)
      yield* task.start
      const sql = yield* SqlClient.SqlClient
      const held = sql<{ id: string }>`SELECT id FROM node_attempts WHERE state = 'held' AND hold_reason = 'usage_limit'`
      yield* until(held, (rows) => rows.length > 0)
      // Turned off as Settings' switch does: what waited on its reset goes on now, elsewhere.
      yield* turnAgentOff('codex', true)
      yield* ready(task.projectId)
      const reviews = yield* sql<{ agentId: string }>`
        SELECT s.agent_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' ORDER BY s.started_at, s.rowid`
      assert.deepStrictEqual(
        reviews.map((one) => one.agentId),
        ['codex', 'opencode'],
      )
      assert.lengthOf(yield* held, 0)
    }).pipe(Effect.provide(withAgents({ codex: { outOfUsage: { until: back, message: 'I checked the first file; the rest remains.' } } })))
  })

  it.live('is no way to work once its last account is removed: work planned on it goes to the next agent', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      const accounts = yield* Accounts
      for (const account of yield* accounts.of('opencode')) yield* accounts.remove(account.id)
      assert.lengthOf(yield* accounts.of('opencode'), 0)
      // Signed out with nothing to run on: no picker offers it, and where planned work stands says so.
      assert.strictEqual(yield* (yield* SignIns).of('opencode'), 'signed_out')
      const stands = yield* (yield* Limits).standing({ agentId: 'opencode', model: goSol.id, projectId: task.projectId })
      assert.strictEqual(stands.kind === 'instead' ? stands.because.why : stands.kind, 'signed_out')
      yield* task.start
      const [on] = yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      assert.deepStrictEqual(on, { agentId: 'codex', model: sol.id })
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('has no account here')))
      assert.include(said, 'Fake opencode has no account here: GPT Strong carries on through Fake codex.')
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('is never the coordinator’s agent: the next that can run here is, where the last is off', () =>
    Effect.gen(function* () {
      const models = yield* Models
      yield* until(models.catalog, (catalog) => catalog.every((agent) => !agent.probing))
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      yield* (yield* Coordinator).thread(project.projectId)
      // Last used: OpenCode, turned off since; Claude Code, first in the agents' order, is signed out here.
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      yield* task.start
      yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      yield* models.setAgentOff({ agentId: 'opencode', off: true })
      const choice = yield* suggestedCoordinator(project.projectId)
      assert.strictEqual(choice?.agentId, 'codex')
      assert.isTrue(choice?.available)
      // None of the rest can run: the one named is said to be unavailable, so the judge asks the person at once.
      yield* models.setAgentOff({ agentId: 'codex', off: true })
      const none = yield* suggestedCoordinator(project.projectId)
      assert.strictEqual(none?.agentId, 'claude-code')
      assert.isFalse(none?.available)
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }, [], false, { signedOut: ['claude-code'] }))),
  )

  it.live('is left out of where planned work stands, of the person’s choices, and of what could take over', () =>
    Effect.gen(function* () {
      const models = yield* Models
      yield* until(models.catalog, (catalog) => catalog.every((agent) => !agent.probing))
      const project = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
      const projectId = project.projectId as ProjectId
      const limits = yield* Limits
      yield* models.setAgentOff({ agentId: 'opencode', off: true })
      const moving = yield* limits.standing({ agentId: 'opencode', model: goSol.id, projectId })
      assert.strictEqual(moving.kind, 'instead')
      assert.strictEqual(moving.kind === 'instead' ? moving.because.why : undefined, 'off')
      assert.strictEqual(moving.kind === 'instead' ? moving.agentId : undefined, 'codex')
      const choices = yield* limits.choices({ accountId: null, projectId })
      assert.isFalse(choices.some((one) => one.agentId === 'opencode'))
      const [account] = yield* (yield* Accounts).of('opencode')
      assert.isFalse(yield* limits.canTakeOver([{ agentId: 'opencode', accountId: account!.id }]))
      assert.notStrictEqual((yield* limits.free({ besides: ['claude-code', 'codex'], projectId }))?.agentId, 'opencode')
      // On a worker, its work goes only where the worker can start it, and nowhere where it can start none.
      const asked = { agentId: 'opencode', model: goSol.id, projectId }
      const there = yield* limits.route({ ...asked, accepts: (choice) => choice.agentId === 'claude-code' })
      assert.strictEqual(there.kind === 'elsewhere' ? there.to.agentId : there.kind, 'claude-code')
      assert.deepStrictEqual(yield* limits.route({ ...asked, accepts: () => false }), { kind: 'off', why: 'off' })
      // On again, it is one of them as before.
      yield* models.setAgentOff({ agentId: 'opencode', off: false })
      assert.deepStrictEqual(yield* limits.standing({ agentId: 'opencode', model: goSol.id, projectId }), { kind: 'ok' })
      assert.strictEqual((yield* limits.free({ besides: ['claude-code', 'codex'], projectId }))?.agentId, 'opencode')
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )
})

describe('an account the person paused', () => {
  const sessionsOn = (threadId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ agentId: string; model: string | null; accountId: string | null }>`
        SELECT agent_id, model, account_id FROM provider_sessions WHERE thread_id = ${threadId} ORDER BY started_at, rowid`,
    )
  const another = (agentId: string, name: string) =>
    Effect.flatMap(Accounts, (accounts) => accounts.add({ agentId, name, folder: mkdtempSync(join(tmpdir(), 'althar-pause-')) }))

  it.live('lets a conversation on it finish its turn, then moves it to the agent’s next account, naming both', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask()
      yield* task.start
      yield* ready(task.projectId)
      const first = yield* sessionsOn(task.threadId)
      assert.deepStrictEqual(
        first.map((one) => [one.agentId, one.accountId]),
        [['claude-code', main!.id]],
      )
      // Paused after its turn: nothing is stopped, the session stays live on it until something is said to it.
      yield* accounts.pause(main!.id, true)
      assert.lengthOf(yield* sessionsOn(task.threadId), 1)
      yield* (yield* Sessions).send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: task.threadId, body: 'Go on.' })
      const on = yield* until(sessionsOn(task.threadId), (rows) => rows.length > 1)
      // The same agent and model, on the next allowed account.
      assert.deepStrictEqual(on.at(-1), { agentId: 'claude-code', model: claude.id, accountId: work.id })
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('is paused')))
      const line = said.find((one) => one.includes('is paused')) ?? ''
      assert.include(line, '(main)')
      assert.include(line, '(Work)')
    }).pipe(Effect.provide(withAgents({}))),
  )

  it.live('starts a project that stays on the first account on the next one allowed, saying why', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask()
      yield* applyRules(task.projectId as ProjectId, { accountStrategy: 'first' }, (yield* Instance).personId)
      yield* accounts.pause(main!.id, true)
      yield* task.start
      const on = yield* until(sessionsOn(task.threadId), (rows) => rows.length > 0)
      assert.strictEqual(on[0]?.accountId, work.id)
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('as the first account')))
      assert.match(
        said.find((line) => line.includes('is paused')) ?? '',
        /\(main\) is paused, so .*\(Work\) takes the work as the first account\.$/,
      )
    }).pipe(Effect.provide(withAgents({}))),
  )

  const delivered = (threadId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ accountId: string | null; state: string }>`
        SELECT s.account_id, d.state FROM turn_deliveries d JOIN provider_sessions s ON s.id = d.provider_session_id
        WHERE d.thread_id = ${threadId} ORDER BY d.requested_at, d.rowid`,
    )
  const say = (threadId: string, body: string) =>
    Effect.gen(function* () {
      yield* (yield* Sessions).send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId, body })
    })
  const paused = (all: ReadonlyArray<string>) => all.filter((line) => line.includes('is paused'))
  const standsInOf = (sessionId: string) =>
    Effect.gen(function* () {
      return Option.getOrUndefined(yield* standInOf(sessionId, (yield* Limits).sameModel))
    })

  const turnUnderWay = holds()
  it.live('lets the turn under way finish on it when paused during it, and gives what waits to the next account', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask('Take a while [lead:slowly] [lead:finish]')
      yield* task.start
      yield* until(delivered(task.threadId), (rows) => rows.some((row) => row.state === 'delivered'))
      yield* pauseAccount(main!.id, true)
      yield* say(task.threadId, 'And then this.')
      // The turn under way goes on where it is.
      assert.deepStrictEqual(
        (yield* sessionsOn(task.threadId)).map((one) => one.accountId),
        [main!.id],
      )
      turnUnderWay.open('[lead:slowly]')
      const turns = yield* until(delivered(task.threadId), (rows) => rows.some((row) => row.accountId === work.id))
      assert.deepStrictEqual(turns[0], { accountId: main!.id, state: 'completed' })
      assert.isTrue(turns.slice(1).every((turn) => turn.accountId === work.id))
    }).pipe(Effect.provide(withAgents({ 'claude-code': { holds: turnUnderWay } }))),
  )

  it.live('sends a message held for its reset on the next account once it is paused', () => {
    const back = Date.now() + 3_600_000
    // The agent is out only while the test says so, so the account it moves to answers.
    const limit = { out: false }
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask()
      const person = (yield* Instance).personId
      yield* applyRules(task.projectId as ProjectId, { accountStrategy: 'first' }, person)
      yield* (yield* Policies).setUsageLimit(task.projectId as ProjectId, 'wait', person)
      yield* task.start
      yield* ready(task.projectId)
      limit.out = true
      yield* say(task.threadId, 'Go on.')
      yield* until(delivered(task.threadId), (rows) => rows.some((row) => row.state === 'failed'))
      yield* say(task.threadId, 'And this too.')
      assert.deepStrictEqual(
        (yield* sessionsOn(task.threadId)).map((one) => one.accountId),
        [main!.id],
      )
      limit.out = false
      yield* pauseAccount(main!.id, true)
      const turns = yield* until(delivered(task.threadId), (rows) =>
        rows.some((row) => row.accountId === work.id && row.state === 'completed'),
      )
      assert.isTrue(turns.some((turn) => turn.accountId === work.id))
      const [waiting] = yield* (yield* SqlClient.SqlClient)<{ count: number }>`
        SELECT count(*) AS count FROM user_inputs WHERE thread_id = ${task.threadId} AND state = 'queued'`
      assert.strictEqual(waiting?.count, 0)
    }).pipe(
      Effect.provide(
        withAgents({
          // Past its reset by the agent's own clock while the test says it isn't out.
          'claude-code': { outOfUsage: { until: back }, now: () => (limit.out ? Date.now() : back + 1) },
        }),
      ),
    )
  })

  it.live('moves a review held for its reset to the next account once its account is paused', () => {
    const back = Date.now() + 3_600_000
    const limit = { out: true }
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('codex')
      const work = yield* another('codex', 'Work')
      const task = yield* startTask('Review independently [lead:finish] [review:pass]', 'codex')
      const person = (yield* Instance).personId
      yield* applyRules(task.projectId as ProjectId, { accountStrategy: 'first' }, person)
      yield* (yield* Policies).setUsageLimit(task.projectId as ProjectId, 'wait', person)
      yield* task.start
      const sql = yield* SqlClient.SqlClient
      const held = sql<{ id: string }>`SELECT id FROM node_attempts WHERE state = 'held' AND hold_reason = 'usage_limit'`
      yield* until(held, (rows) => rows.length > 0)
      limit.out = false
      yield* pauseAccount(main!.id, true)
      yield* ready(task.projectId)
      const reviews = yield* sql<{ accountId: string | null }>`
        SELECT s.account_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' ORDER BY s.started_at, s.rowid`
      assert.deepStrictEqual(
        reviews.map((one) => one.accountId),
        [main!.id, work.id],
      )
    }).pipe(
      Effect.provide(
        withAgents({
          codex: { outOfUsage: { until: back, message: 'Half read.' }, now: () => (limit.out ? Date.now() : back + 1) },
        }),
      ),
    )
  })

  it.live('sends no turn to a paused account while no other can run the model, and goes on once it is resumed', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask()
      yield* task.start
      yield* ready(task.projectId)
      const before = (yield* delivered(task.threadId)).length
      // The only other account is known not to offer the model: nothing can take the work, so it waits where it is.
      yield* (yield* Models).gone(work.id, claude.id)
      yield* pauseAccount(main!.id, true)
      yield* say(task.threadId, 'Go on.')
      yield* settle()
      assert.lengthOf(yield* delivered(task.threadId), before)
      assert.lengthOf(yield* sessionsOn(task.threadId), 1)
      const [waiting] = yield* (yield* SqlClient.SqlClient)<{ count: number }>`
        SELECT count(*) AS count FROM user_inputs WHERE thread_id = ${task.threadId} AND state = 'queued'`
      assert.strictEqual(waiting?.count, 1)
      // Resumed, it takes it up again on the same account.
      yield* pauseAccount(main!.id, false)
      const turns = yield* until(delivered(task.threadId), (rows) => rows.length > before)
      assert.isTrue(turns.slice(before).every((turn) => turn.accountId === main!.id))
    }).pipe(Effect.provide(withAgents({}))),
  )

  /** The first agent session started after `arm` waits to connect until `release`, as a slow start does. */
  const connecting = (() => {
    let release = () => {}
    let armed = false
    let waiting = false
    let gate = Promise.resolve()
    return {
      // A fresh gate for each run of the test, which the stress run repeats in one process.
      arm: () => {
        armed = true
        waiting = false
        gate = new Promise<void>((resolve) => (release = resolve))
      },
      waiting: () => waiting,
      release: () => release(),
      hold: async () => {
        if (!armed) return
        armed = false
        waiting = true
        await gate
      },
    }
  })()
  it.live('moves a session whose account is paused while it connects, before its brief starts a turn on it', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask()
      connecting.arm()
      // Its start waits on the connection, so it goes on beside the test.
      const started = yield* Effect.forkDetach(task.start)
      // Chosen, and not yet connected: the pause lands between choosing the account and the first delivery.
      yield* until(Effect.sync(connecting.waiting), (held) => held)
      yield* pauseAccount(main!.id, true)
      connecting.release()
      yield* Fiber.join(started)
      const turns = yield* until(delivered(task.threadId), (rows) => rows.length > 0)
      assert.isTrue(turns.every((turn) => turn.accountId === work.id))
      const on = yield* until(sessionsOn(task.threadId), (rows) => rows.length > 1)
      assert.strictEqual(on.at(-1)?.accountId, work.id)
    }).pipe(Effect.provide(withAgents({ 'claude-code': { beforeNewSession: connecting.hold } }))),
  )

  it.live('keeps who a stand-in stands in for as it moves to the agent’s next account', () => {
    const back = Date.now() + 3_600_000
    return Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('codex')
      const work = yield* another('codex', 'Work')
      const task = yield* startTask()
      yield* task.start
      yield* until(agentsOn(task.threadId), (rows) => rows.some((row) => row.agentId === 'codex'))
      yield* ready(task.projectId)
      const sql = yield* SqlClient.SqlClient
      const standIn = (agentId: string) =>
        sql<{ id: string; effort: string | null }>`
          SELECT id, effort FROM provider_sessions WHERE thread_id = ${task.threadId} AND agent_id = ${agentId}
          ORDER BY started_at DESC, rowid DESC LIMIT 1`
      const [old] = yield* standIn('codex')
      const given = yield* standsInOf(old!.id)
      assert.strictEqual(given?.agentId, 'claude-code')
      yield* pauseAccount(main!.id, true)
      yield* say(task.threadId, 'Go on.')
      yield* until(delivered(task.threadId), (rows) => rows.some((row) => row.accountId === work.id && row.state === 'completed'))
      const [fresh] = yield* standIn('codex')
      assert.notStrictEqual(fresh?.id, old?.id)
      assert.deepStrictEqual(yield* standsInOf(fresh!.id), given)
    }).pipe(Effect.provide(withAgents({ 'claude-code': { outOfUsage: { until: back } }, opencode: { models: [third] } })))
  })

  it.live('keeps the effort the person chose as it moves to the agent’s next account', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const task = yield* startTask()
      yield* task.start
      yield* ready(task.projectId)
      yield* (yield* Sessions).chooseLead({ threadId: task.threadId, effort: 'high' })
      const sql = yield* SqlClient.SqlClient
      const efforts = sql<{ effort: string | null; accountId: string | null }>`
        SELECT effort, account_id FROM provider_sessions WHERE thread_id = ${task.threadId} ORDER BY started_at DESC, rowid DESC LIMIT 1`
      // The choice is taken up by the next turn, on the account it runs on.
      yield* say(task.threadId, 'Take it up.')
      yield* until(delivered(task.threadId), (rows) => rows.filter((row) => row.state === 'completed').length > 1)
      assert.deepStrictEqual((yield* efforts)[0], { effort: 'high', accountId: main!.id })
      yield* pauseAccount(main!.id, true)
      yield* say(task.threadId, 'Go on.')
      yield* until(delivered(task.threadId), (rows) => rows.some((row) => row.accountId === work.id && row.state === 'completed'))
      assert.deepStrictEqual((yield* efforts)[0], { effort: 'high', accountId: work.id })
    }).pipe(Effect.provide(withAgents({}))),
  )

  it.live('keeps one reviewer across rounds while the agent has an account paused', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('codex')
      const work = yield* another('codex', 'Work')
      yield* accounts.pause(main!.id, true)
      const task = yield* startTask('Review twice [lead:finish] [review:findings]', 'codex')
      yield* task.start
      yield* ready(task.projectId)
      const sql = yield* SqlClient.SqlClient
      const reviews = yield* sql<{ accountId: string | null }>`
        SELECT s.account_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step'`
      const rounds = yield* sql<{ id: string }>`
        SELECT n.id FROM nodes n JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ${task.taskId} AND n.node_key = 'review'`
      assert.isAbove(rounds.length, 1)
      assert.deepStrictEqual(
        reviews.map((one) => one.accountId),
        [work.id],
      )
    }).pipe(Effect.provide(withAgents({}))),
  )

  it.live('says a paused first account was skipped once a thread, and not at all where the project never used it', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [main] = yield* accounts.of('claude-code')
      const work = yield* another('claude-code', 'Work')
      const instance = yield* Instance
      const sessions = yield* Sessions
      const startAgain = (threadId: string) =>
        sessions.stop(threadId).pipe(Effect.andThen(sessions.start({ threadId, agentId: 'claude-code' })))
      const using = (projectId: string, rules: Parameters<typeof applyRules>[1]) =>
        applyRules(projectId as ProjectId, rules, instance.personId)

      // A project narrowed to Work never used main: main paused changes nothing there, and its thread says nothing.
      const other = yield* startTask()
      yield* using(other.projectId, { accountStrategy: 'first', onlyAccounts: { 'claude-code': [work.id] } })
      const task = yield* startTask()
      yield* using(task.projectId, { accountStrategy: 'first' })
      yield* accounts.pause(main!.id, true)
      yield* sessions.start({ threadId: other.threadId, agentId: 'claude-code' })
      assert.deepStrictEqual(paused(yield* lines(other.threadId)), [])

      yield* sessions.start({ threadId: task.threadId, agentId: 'claude-code' })
      yield* until(lines(task.threadId), (all) => paused(all).length > 0)
      yield* startAgain(task.threadId)
      assert.lengthOf(paused(yield* lines(task.threadId)), 1)
    }).pipe(Effect.provide(withAgents({}))),
  )

  it.live('treats an agent with every account paused as off: planned work takes a fallback and nobody is asked to sign in', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      const accounts = yield* Accounts
      const second = yield* another('opencode', 'Work')
      for (const account of yield* accounts.of('opencode')) yield* accounts.pause(account.id, true)
      assert.isTrue((yield* accounts.of('opencode')).every((one) => one.paused))
      assert.isDefined(second)
      // Every account paused: work planned on it goes where a fallback would send it, and the thread says why.
      yield* task.start
      const [on] = yield* until(agentsOn(task.threadId), (rows) => rows.length > 0)
      assert.deepStrictEqual(on, { agentId: 'codex', model: sol.id })
      const said = yield* until(lines(task.threadId), (all) => all.some((line) => line.includes('paused')))
      assert.include(said, 'Every Fake opencode account is paused: GPT Strong carries on through Fake codex.')
      // Never asked to sign in to an account it paused.
      assert.notInclude(said.join('\n'), 'signed out')
      assert.strictEqual(yield* (yield* SignIns).of('opencode'), 'signed_in')
      // The agent isn't turned off: its switch is on, and its accounts stay signed in.
      assert.isFalse((yield* (yield* Models).catalog).find((agent) => agent.agentId === 'opencode')?.off ?? true)
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('is no reviewer, takeover or stand-in: work goes to the agent’s other accounts, or to another agent', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const task = yield* startTask('Review independently [lead:finish] [review:pass]', 'codex')
      const [main] = yield* accounts.of('codex')
      const work = yield* another('codex', 'Work')
      yield* accounts.pause(main!.id, true)
      yield* task.start
      yield* ready(task.projectId)
      const sql = yield* SqlClient.SqlClient
      const reviews = yield* sql<{ agentId: string; accountId: string | null }>`
        SELECT s.agent_id, s.account_id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
        WHERE t.task_id = ${task.taskId} AND t.kind = 'step' ORDER BY s.started_at, s.rowid`
      // The review runs on the account that is allowed, never the paused one.
      assert.isAbove(reviews.length, 0)
      assert.isTrue(reviews.every((one) => one.accountId !== main!.id))
      assert.strictEqual(reviews[0]?.accountId, work.id)
    }).pipe(Effect.provide(withAgents({}))),
  )
})

/** A session started standing in for `given` (as `kept` says), read against the task's lead (`lead`). */
const standingIn = (
  on: ModelChoice & { readonly model: string },
  given: ModelChoice,
  kept: Partial<StandIn> = {},
  lead: { readonly agentId: string; readonly model: string } = { agentId: 'opencode', model: goSol.id },
) =>
  Effect.gen(function* () {
    // The agents' models read, as they are where a stand-in is read against the task's lead.
    yield* until((yield* Models).catalog, (catalog) => catalog.every((agent) => !agent.probing))
    const task = yield* startTask(undefined, undefined, lead)
    const sessionId = yield* (yield* Sessions).start({
      threadId: task.threadId,
      agentId: on.agentId,
      model: on.model,
      standsIn: { ...given, effort: null, accountId: null, until: new Date(Date.now() + 3_600_000).toISOString(), ...kept },
    })
    return Option.getOrUndefined(yield* standInOf(sessionId, (yield* Limits).sameModel))
  })

describe('a stand-in read against the task’s lead', () => {
  it.live('isn’t one on the task’s own model, whoever it was started standing in for', () =>
    Effect.gen(function* () {
      // GPT Strong on Codex, kept as standing in for another model, while the task's lead is GPT Strong on OpenCode Go.
      assert.isUndefined(yield* standingIn({ agentId: 'codex', model: sol.id }, { agentId: 'opencode', model: third.id }))
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('stands in for the task’s lead where it was kept standing in for another model, so that lead comes back', () =>
    Effect.gen(function* () {
      const standsIn = yield* standingIn({ agentId: 'claude-code', model: claude.id }, { agentId: 'codex', model: weak.id })
      assert.deepInclude(standsIn, { agentId: 'opencode', model: goSol.id, accountId: null })
      // One standing in for the task's lead stays as it was.
      assert.deepInclude(yield* standingIn({ agentId: 'claude-code', model: claude.id }, { agentId: 'opencode', model: goSol.id }), {
        agentId: 'opencode',
        model: goSol.id,
      })
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )
})

describe('a stand-in read against the task’s lead, its model under other ids', () => {
  // Codex offers GPT Strong under an id of its own; OpenCode Go's Default stands for its GPT Strong.
  const codexSol = { id: 'gpt-strong-2026', name: 'GPT Strong' }
  const goDefault = { id: 'default', name: 'Default (recommended)', description: 'OpenCode Go/GPT Strong' }

  it.live('isn’t one where its model has the task’s model’s name under another id', () =>
    Effect.gen(function* () {
      assert.isUndefined(yield* standingIn({ agentId: 'codex', model: codexSol.id }, { agentId: 'opencode', model: third.id }))
    }).pipe(Effect.provide(withAgents({ codex: { models: [codexSol] }, opencode: { models: [goSol, third] } }))),
  )

  it.live('isn’t one where the task’s lead is on its agent’s Default, which names its model', () =>
    Effect.gen(function* () {
      assert.isUndefined(
        yield* standingIn(
          { agentId: 'codex', model: sol.id },
          { agentId: 'opencode', model: third.id },
          {},
          {
            agentId: 'opencode',
            model: goDefault.id,
          },
        ),
      )
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goDefault, goSol, third] } }))),
  )
})

describe('a stand-in kept for another model than the task’s lead', () => {
  it.live('gives the thread back once the task’s lead has room, not at the other model’s reset', () =>
    Effect.gen(function* () {
      // Kept nearly out on DeepSeek Strong until its weekly reset; the task's lead is GPT Strong on OpenCode Go.
      const week = new Date(Date.now() + 7 * 24 * 3_600_000).toISOString()
      const standsIn = yield* standingIn(
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'opencode', model: third.id },
        { why: 'low', until: week, attemptId: 'att_other' },
      )
      assert.deepInclude(standsIn, { agentId: 'opencode', model: goSol.id, until: null, why: 'limit' })
      assert.notProperty(standsIn, 'attemptId')
      const limits = yield* Limits
      assert.isTrue(yield* isBack(standsIn!, (one) => limits.spent(one)))
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )

  it.live('keeps the thread while the task’s lead has no room left on its model, though no limit was hit', () =>
    Effect.gen(function* () {
      const standsIn = yield* standingIn(
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'opencode', model: third.id },
        { why: 'low', until: new Date(Date.now() + 7 * 24 * 3_600_000).toISOString() },
      )
      // OpenCode Go's plan, read a moment ago, has nothing left: it was never marked out.
      const [account] = yield* (yield* Accounts).of('opencode')
      const sql = yield* SqlClient.SqlClient
      const resetsAt = new Date(Date.now() + 3_600_000).toISOString()
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
        accountId: account!.id,
        agentId: 'opencode',
        source: 'agent',
        windows: JSON.stringify([{ kind: 'weekly', usedPercent: 100, resetsAt }]),
        observedAt: new Date().toISOString(),
      })}`
      const limits = yield* Limits
      assert.isFalse(yield* isBack(standsIn!, (one) => limits.spent(one)))
      assert.deepInclude(Option.getOrUndefined(yield* limits.spent(standsIn!)) ?? {}, { agentId: 'opencode', until: resetsAt })
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )
})

describe('whether a lead is spent', () => {
  it.live('reads its own account where it names one: spent with no room left, until an hour on where no reset is read', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const [account] = yield* (yield* Accounts).of('opencode')
      const lead = { agentId: 'opencode', accountId: account!.id, model: goSol.id }
      // Not read yet: not spent.
      assert.isTrue(Option.isNone(yield* limits.spent(lead)))
      const sql = yield* SqlClient.SqlClient
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
        accountId: account!.id,
        agentId: 'opencode',
        source: 'agent',
        windows: JSON.stringify([{ kind: 'weekly', usedPercent: 100 }]),
        observedAt: new Date().toISOString(),
      })}`
      const spent = Option.getOrUndefined(yield* limits.spent(lead))
      assert.deepInclude(spent ?? {}, { agentId: 'opencode', accountId: account!.id, resetsAt: null })
      assert.isAbove(Date.parse(spent?.until ?? ''), Date.now() + 50 * 60_000)
      // An account no longer kept is never spent.
      assert.isTrue(Option.isNone(yield* limits.spent({ ...lead, accountId: 'acc_gone' })))
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )
})

describe('whether a lead with no account named is spent', () => {
  it.live('is until the earliest reset read of its accounts, a reading without one last', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const [first] = yield* accounts.of('codex')
      const work = yield* accounts.add({ agentId: 'codex', name: 'Work', folder: mkdtempSync(join(tmpdir(), 'althar-spent-')) })
      const resetsAt = new Date(Date.now() + 2 * 60 * 60_000).toISOString()
      const sql = yield* SqlClient.SqlClient
      const read = (accountId: string, window: Record<string, unknown>) =>
        sql`INSERT INTO plan_usage_readings ${sql.insert({
          accountId,
          agentId: 'codex',
          source: 'agent',
          windows: JSON.stringify([{ kind: 'weekly', usedPercent: 100, ...window }]),
          observedAt: new Date().toISOString(),
        })}`
      // Both out of room: the first read with no reset, the second with one in two hours.
      yield* read(first!.id, {})
      yield* read(work.id, { resetsAt })
      const spent = Option.getOrUndefined(yield* (yield* Limits).spent({ agentId: 'codex', accountId: null, model: sol.id }))
      assert.deepInclude(spent ?? {}, { agentId: 'codex', accountId: work.id, resetsAt, until: resetsAt })
    }).pipe(Effect.provide(withAgents({}))),
  )
})

describe('a stand-in on its lead’s own agent, giving the thread back to a model turned off there', () => {
  it.live('gives it to the same model through another agent, and says so', () =>
    Effect.gen(function* () {
      // GPT Weak on Codex stands in for the task's lead, GPT Strong on Codex; then GPT Strong is turned off for Codex.
      const task = yield* startTask(undefined, undefined, { agentId: 'codex', model: sol.id })
      const sessions = yield* Sessions
      const sessionId = yield* sessions.start({
        threadId: task.threadId,
        agentId: 'codex',
        model: weak.id,
        standsIn: { agentId: 'codex', model: sol.id, effort: 'high', accountId: null, until: null, why: 'limit' },
      })
      yield* (yield* Models).setModelBlocked({ agentId: 'codex', model: sol.id, blocked: true })
      assert.isTrue(yield* sessions.giveBack({ threadId: task.threadId, sessionId }))
      assert.include(yield* lines(task.threadId), 'GPT Strong is turned off for Fake codex: it carries on through Fake opencode.')
      // It takes the thread over from the next turn, as any lead given back to another agent does.
      const live = yield* sessions.running(task.threadId)
      // With the effort it was given.
      assert.deepStrictEqual(Option.getOrUndefined(live)?.nextLead, { agentId: 'opencode', model: goSol.id, effort: 'high' })
      yield* sessions.send({ envelope: yield* Runtime.envelope('thread.send', {}), threadId: task.threadId, body: 'Go on.' })
      const on = yield* until(agentsOn(task.threadId), (rows) => rows.length > 1)
      assert.deepStrictEqual(on.at(-1), { agentId: 'opencode', model: goSol.id })
    }).pipe(Effect.provide(withAgents({ opencode: { models: [goSol, third] } }))),
  )
})

describe('a stand-in on another model that ends twice without its report', () => {
  it.live('hands the step to the task’s own model, before another with more room', () =>
    Effect.gen(function* () {
      const task = yield* startTask(undefined, undefined, { agentId: 'opencode', model: goSol.id })
      const accounts = yield* Accounts
      const sql = yield* SqlClient.SqlClient
      // OpenCode Go nearly out as the step starts: Claude Strong stands in, the only model with room but GPT Weak.
      const [account] = yield* accounts.of('opencode')
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
        accountId: account!.id,
        agentId: 'opencode',
        source: 'agent',
        windows: JSON.stringify([{ kind: 'weekly', usedPercent: 96, resetsAt: new Date(Date.now() + 3_600_000).toISOString() }]),
        observedAt: new Date().toISOString(),
      })}`
      yield* task.start
      // Claude Strong ends twice without a report: the step goes back to GPT Strong, nearly out as it is, not to GPT Weak.
      const on = yield* until(agentsOn(task.threadId), (rows) => rows.length > 1)
      assert.deepStrictEqual(on.slice(0, 2), [
        { agentId: 'claude-code', model: claude.id },
        { agentId: 'opencode', model: goSol.id },
      ])
    }).pipe(
      Effect.provide(withAgents({ 'claude-code': { noReport: true }, codex: { models: [weak] }, opencode: { models: [goSol, third] } })),
    ),
  )
})
