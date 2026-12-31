import { mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AccountStrategy } from '@althar/contracts'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { isoAfter } from '@althar/testing'
import { assert, it } from '@effect/vitest'
import { Clock, Effect, Random } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Instance } from '../../../src/store/instance/instance'
import { Limits } from '../../../src/agents/accounts/limits'
import { keepRanOut } from '../../../src/agents/accounts/quotaBlocks'
import { AutoModels } from '../../../src/agents/models/modelMoves'
import { Models } from '../../../src/agents/models/models'
import { accountStrategyOf, Policies } from '../../../src/policy/policies'
import { newProjectDefaultsOf, setNewProjectDefaults } from '../../../src/policy/plansAndReviews'
import { Projects } from '../../../src/workspace/projects/projects'
import { Plans } from '../../../src/workflow/plans/plans'
import { Sessions } from '../../../src/sessions/sessions'
import { applyRules } from '../../../src/workflow/changes/rulesChange'
import * as Runtime from '../../../src/runtime'
import { repository, runtime, task, until } from '../../support/support'

const reading = (accountId: string, left: number) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const windows = [{ kind: 'five_hour', usedPercent: 100 - left, resetsAt: isoAfter(3_600_000) }]
    yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
      accountId,
      agentId: 'codex',
      source: 'agent',
      plan: null,
      windows: JSON.stringify(windows),
      observedAt: new Date(yield* Clock.currentTimeMillis).toISOString(),
    })} ON CONFLICT (account_id) DO UPDATE SET windows = excluded.windows`
  })

it.live('chooses accounts by the saved strategy, keeps project restrictions, and switches away from low usage', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const instance = yield* Instance
    const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const [main] = yield* accounts.of('codex')
    const add = (name: string) => accounts.add({ agentId: 'codex', name, folder: mkdtempSync(join(tmpdir(), 'althar-strategy-')) })
    const work = yield* add('Work')
    const excluded = yield* add('Another client')
    yield* reading(main!.id, 6)
    yield* reading(work.id, 80)
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    yield* reading(excluded.id, 99)
    const pick = Effect.map(limits.pick({ agentId: 'codex', projectId }), (account) => account.id)
    const strategy = (accountStrategy: AccountStrategy) =>
      applyRules(projectId, { accountStrategy, onlyAccounts: { codex: [main!.id, work.id] } }, instance.personId)

    for (const [chosen, expected] of [
      ['most_room', work.id],
      ['least_room', main!.id],
      ['in_order', main!.id],
      ['first', main!.id],
    ] as const) {
      yield* strategy(chosen)
      assert.strictEqual(yield* pick, expected)
    }

    yield* strategy('random')
    const random = yield* Effect.all(Array.from({ length: 20 }, () => pick)).pipe(Random.withSeed('account-strategy'))
    assert.sameMembers([...new Set(random)], [main!.id, work.id])

    yield* reading(main!.id, 3)
    for (const chosen of ['most_room', 'least_room', 'in_order', 'random'] as const) {
      yield* strategy(chosen)
      assert.strictEqual(yield* pick, work.id)
    }
    // Fixed-account mode retains the person's choice, even as its quota runs low.
    yield* strategy('first')
    assert.strictEqual(yield* pick, main!.id)
  }).pipe(Effect.provide(runtime())),
)

it.live('keeps a conversation on its account across strategy changes and random choices', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const instance = yield* Instance
    const { project, task: created } = yield* task('Keep the conversation account')
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    const [main] = yield* accounts.of('codex')
    const work = yield* accounts.add({ agentId: 'codex', name: 'Work', folder: mkdtempSync(join(tmpdir(), 'althar-sticky-')) })
    yield* reading(main!.id, 6)
    yield* reading(work.id, 80)
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO provider_sessions ${sql.insert({
      id: yield* newId(Ids.providerSession),
      projectId: project.projectId,
      threadId: created.threadId,
      agentId: 'codex',
      accountId: main!.id,
      state: 'active',
      startedAt: new Date(yield* Clock.currentTimeMillis).toISOString(),
    })}`
    for (const accountStrategy of ['most_room', 'least_room', 'random', 'in_order'] as const) {
      yield* applyRules(project.projectId, { accountStrategy }, instance.personId)
      const picked = yield* limits.pick({ agentId: 'codex', projectId: project.projectId, threadId: created.threadId })
      assert.strictEqual(picked.id, main!.id)
      const preferred = yield* limits.pick({ agentId: 'codex', projectId: project.projectId, threadId: created.threadId, reserve: 10 })
      assert.strictEqual(preferred.id, work.id)
      const auto = yield* (yield* AutoModels).lighter({
        taskId: created.taskId,
        projectId: project.projectId as ProjectId,
        threadId: created.threadId,
        agentId: 'codex',
        model: 'large',
      })
      assert.deepStrictEqual(auto, { agentId: 'codex', model: 'large', accountId: work.id })
    }
  }).pipe(Effect.provide(runtime())),
)

it.live('persists the strategy for new projects and leaves existing projects on their own choice', () =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const policies = yield* Policies
    const before = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    yield* setNewProjectDefaults({ accountStrategy: 'least_room' })
    assert.deepInclude(yield* newProjectDefaultsOf, { accountStrategy: 'least_room', rotateAccounts: true })
    const after = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    assert.strictEqual(accountStrategyOf((yield* policies.current(before.projectId as ProjectId)).rules), 'most_room')
    assert.strictEqual(accountStrategyOf((yield* policies.current(after.projectId as ProjectId)).rules), 'least_room')
    yield* setNewProjectDefaults({ accountStrategy: 'first' })
    assert.deepInclude(yield* newProjectDefaultsOf, { accountStrategy: 'first', rotateAccounts: false })
    // An older client can still toggle rotation without leaving a contradictory strategy behind.
    yield* setNewProjectDefaults({ rotateAccounts: true })
    assert.deepInclude(yield* newProjectDefaultsOf, { accountStrategy: 'most_room', rotateAccounts: true })
  }).pipe(Effect.provide(runtime())),
)

it.live('starts a held task on another account before lowering its selected model, preserving effort', () =>
  Effect.gen(function* () {
    const projects = yield* Projects
    const accounts = yield* Accounts
    const sessions = yield* Sessions
    const plans = yield* Plans
    const instance = yield* Instance
    const sql = yield* SqlClient.SqlClient
    const project = yield* projects.open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    const created = yield* projects.createTask({
      envelope: yield* Runtime.envelope('task.create', {}),
      projectId: project.projectId,
      title: 'Keep the requested model',
      draft: true,
    })
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    const [main] = yield* accounts.of('codex')
    const work = yield* accounts.add({ agentId: 'codex', name: 'Pro', folder: mkdtempSync(join(tmpdir(), 'althar-pro-')) })
    const plan = yield* plans.propose({
      projectId: project.projectId as ProjectId,
      taskId: created.taskId,
      steps: [{ key: 'implement', agentId: 'codex', model: 'large', effort: 'high', skipped: false }],
      reason: null,
      actorId: instance.personId,
      held: true,
      end: null,
    })
    yield* sessions.start({ threadId: created.threadId, agentId: 'codex', model: 'large', effort: 'high', accountId: main!.id })
    yield* reading(main!.id, 6)
    yield* reading(work.id, 50)
    yield* plans.start(plan, instance.personId)
    const [running] = yield* until(
      sql<{
        accountId: string
        model: string
        effort: string
      }>`SELECT account_id, model, effort FROM provider_sessions WHERE thread_id = ${created.threadId} AND state = 'active' ORDER BY started_at DESC, rowid DESC LIMIT 1`,
      (rows) => rows[0]?.accountId === work.id,
    )
    assert.deepStrictEqual(running, { accountId: work.id, model: 'large', effort: 'high' })
    const moves = yield* sql`SELECT id FROM thread_items WHERE thread_id = ${created.threadId} AND kind = 'model_move'`
    assert.lengthOf(moves, 0)
  }).pipe(Effect.provide(runtime())),
)

it.live('moves to a lighter model only where that one’s own quota isn’t out on the account it would run on', () => {
  const scored = (id: string, index: number) => ({
    id: `fake/${id}`,
    benchmarks: { artificial_analysis: { intelligence_index: index, coding_index: index, agentic_index: index } },
  })
  const cache = join(mkdtempSync(join(tmpdir(), 'althar-lighter-')), 'models.json')
  writeFileSync(cache, JSON.stringify({ data: [scored('large', 60), scored('medium', 50), scored('small', 40)] }))
  const modelFacts = { url: 'https://openrouter.test/models', cache, fetch: async () => new Response('', { status: 503 }) }
  const models = ['Large', 'Medium', 'Small'].map((name) => ({ id: name.toLowerCase(), name }))
  return Effect.gen(function* () {
    const { project, task: created } = yield* task('Move to a lighter model')
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    const [account] = yield* (yield* Accounts).of('codex')
    yield* reading(account!.id, 5)
    const lighter = (workerId: string | null = null) =>
      Effect.gen(function* () {
        const auto = yield* AutoModels
        const step = { taskId: created.taskId, projectId: project.projectId as ProjectId, threadId: created.threadId }
        return (yield* auto.lighter({ ...step, agentId: 'codex', model: 'large', workerId }))?.model
      })
    assert.strictEqual(yield* lighter(), 'medium')
    const out = { provider: null, pool: 'medium', workerId: null, resetsAt: isoAfter(3_600_000), refused: true }
    yield* keepRanOut({ agentId: 'codex', agentName: 'Codex', accountId: account!.id, quota: out })
    assert.strictEqual(yield* lighter(), 'small')
    // A worker's own sign-in ran out of nothing.
    assert.strictEqual(yield* lighter(`wrk_${'5'.repeat(32)}`), 'medium')
    yield* keepRanOut({ agentId: 'codex', agentName: 'Codex', accountId: account!.id, quota: { ...out, pool: 'small' } })
    assert.isUndefined(yield* lighter())
  }).pipe(Effect.provide(runtime(':memory:', {}, { signedOut: ['claude-code', 'opencode'], modelFacts, each: { codex: { models } } })))
})
