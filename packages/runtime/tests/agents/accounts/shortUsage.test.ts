import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId } from '@althar/domain'
import type { UsageWindow } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Effect, Layer } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Coordinator } from '../../../src/coordinator/coordinator'
import { Instance } from '../../../src/store/instance/instance'
import { Models } from '../../../src/agents/models/models'
import { Policies } from '../../../src/policy/policies'
import { Projects } from '../../../src/workspace/projects/projects'
import { Queries } from '../../../src/read/queries/queries'
import * as Runtime from '../../../src/runtime'
import type { ToolAccess } from '../../../src/agents/tools/toolServer'
import { usableModels } from '../../../src/agents/models/usableModels'
import { callTool, repository, runtime, until } from '../../support/support'

/*
 * A plan that names a model short of usage, under a tenth of its tightest window left as last read, says so before it starts:
 * on its card, and in what propose_plan answers the coordinator. Only a warning: where the work goes is steering.test.ts's.
 */

const HOUR = 60 * 60 * 1000

const reading = (accountId: string, agentId: string, windows: ReadonlyArray<UsageWindow>) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    yield* sql`
      INSERT INTO plan_usage_readings ${sql.insert({ accountId, agentId, source: 'agent', plan: null, windows: JSON.stringify(windows), observedAt: new Date().toISOString() })}
      ON CONFLICT (account_id) DO UPDATE SET windows = excluded.windows`
  })

/** The account's agent said it ran out of usage, until `resetsAt` where it said one. */
const ranOut = (accountId: string, agentId: string, resetsAt?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { deviceId } = yield* Instance
    const principalId = yield* newId(Ids.principal)
    const observedAt = new Date().toISOString()
    yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId, accountId, deviceId, subjectHint: 'Fake sign-in', authMode: 'vendor_cli', observedAt })}`
    const windows = JSON.stringify([{ kind: 'usage', ...(resetsAt === undefined ? {} : { resetsAt }) }])
    yield* sql`INSERT INTO account_statuses ${sql.insert({ id: yield* newId(Ids.accountStatus), principalId, state: 'limited', windows, source: 'error', observedAt })}`
  })

/** This much of the five hours left, until then, and plenty of the week. */
const left = (percent: number, resetsAt: string): ReadonlyArray<UsageWindow> => [
  { kind: 'five_hour', usedPercent: 100 - percent, resetsAt },
  { kind: 'weekly', usedPercent: 20, resetsAt: new Date(Date.now() + 100 * HOUR).toISOString() },
]

const first = (agentId: string) =>
  Effect.map(
    Effect.flatMap(Accounts, (accounts) => accounts.of(agentId)),
    ([one]) => one?.id ?? '',
  )

/** A project whose rule at a usage limit is `rule`, with a task drafted, and its coordinator's tools. */
const drafted = (rule: 'wait' | 'ask' | 'move') =>
  Effect.gen(function* () {
    const instance = yield* Instance
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
    yield* (yield* Policies).setUsageLimit(projectId, rule, instance.personId)
    const threadId = yield* (yield* Coordinator).thread(projectId)
    const access: ToolAccess = { role: 'coordinator', projectId, threadId, sessionId: 'none', taskId: null }
    yield* callTool(access, 'draft_task', { title: 'Add a retry' })
    /** Plans the task on these two, and gives what the coordinator is told and what the card then says is short. */
    const plan = (lead: string, review: string) =>
      Effect.gen(function* () {
        const told = yield* callTool(access, 'propose_plan', {
          task: 'add-a-retry',
          lead: { agent: lead, model: 'large' },
          review: { agent: review, model: 'large' },
        })
        assert.match(told, /^Planned/)
        const snapshot = yield* Effect.orDie((yield* Queries).coordinator(projectId))
        const card = snapshot.items.flatMap((item) => (item.kind === 'task' ? [item.content] : []))[0]
        return { told, short: card?.plan?.short }
      })
    return { projectId, plan }
  })

const layer = Queries.layer.pipe(Layer.provideMerge(runtime()))

describe('a plan on a model short of usage', () => {
  it.live('says its lead is, with what the project then does, from the first percent under a tenth', () =>
    Effect.gen(function* () {
      const { plan } = yield* drafted('wait')
      const resetsAt = new Date(Date.now() + HOUR).toISOString()
      const codex = yield* first('codex')
      yield* reading(codex, 'codex', left(9, resetsAt))
      const { told, short } = yield* plan('codex', 'claude-code')
      const warned = { step: 'implement', agentId: 'codex', model: 'large', leftPercent: 9, resetsAt, kind: 'five_hour', label: null }
      // Not nearly out yet, so the plan starts as it would: it waits only once it runs out.
      assert.deepStrictEqual(short, [{ ...warned, rule: 'wait', atStart: false }] as never)
      assert.match(told, /Short of usage: .*Fake codex has 9% of its five-hour limit left, until .*\. Once it runs out, .* for the reset/)
      assert.include(told, 'ask whether to keep it or choose another model')
      // Nearly out, its first step is held as it starts; and nothing left is the most to say of all.
      yield* reading(codex, 'codex', left(4, resetsAt))
      assert.deepStrictEqual((yield* plan('codex', 'claude-code')).short, [
        { ...warned, leftPercent: 4, rule: 'wait', atStart: true },
      ] as never)
      yield* reading(codex, 'codex', left(0, resetsAt))
      assert.deepStrictEqual((yield* plan('codex', 'claude-code')).short?.[0]?.leftPercent, 0)
      // A tenth is room enough.
      yield* reading(codex, 'codex', left(10, resetsAt))
      const roomy = yield* plan('codex', 'claude-code')
      assert.isUndefined(roomy.short)
      assert.notInclude(roomy.told, 'Short of usage')
    }).pipe(Effect.provide(layer)),
  )

  it.live('says its reviewer is, and asks the person where the project asks', () =>
    Effect.gen(function* () {
      const { plan } = yield* drafted('ask')
      yield* reading(yield* first('codex'), 'codex', left(3, new Date(Date.now() + HOUR).toISOString()))
      const { told, short } = yield* plan('claude-code', 'codex')
      assert.deepStrictEqual(
        short?.map((one) => [one.step, one.agentId, one.rule, one.atStart]),
        [['review', 'codex', 'ask', true]],
      )
      assert.match(told, /Fake codex has 3% .* the person is asked where the review goes, as this project's rule says\./)
    }).pipe(Effect.provide(layer)),
  )

  it.live('says nothing where another account of the agent has room, or nothing is read of it', () =>
    Effect.gen(function* () {
      const { projectId, plan } = yield* drafted('wait')
      const instance = yield* Instance
      const resetsAt = new Date(Date.now() + HOUR).toISOString()
      const work = yield* (yield* Accounts).add({ agentId: 'codex', name: 'work', folder: mkdtempSync(join(tmpdir(), 'althar-short-')) })
      // Nothing read of either.
      assert.isUndefined((yield* plan('codex', 'claude-code')).short)
      yield* reading(yield* first('codex'), 'codex', left(2, resetsAt))
      // Nothing read of the second, which may have room.
      assert.isUndefined((yield* plan('codex', 'claude-code')).short)
      yield* reading(work.id, 'codex', left(60, resetsAt))
      yield* (yield* Policies).setAccounts(projectId, { rotate: true }, instance.personId)
      const roomy = yield* plan('codex', 'claude-code')
      assert.isUndefined(roomy.short)
      assert.notInclude(roomy.told, 'Short of usage')
      // Kept to its first account, the other's room is no use to it.
      yield* (yield* Policies).setAccounts(projectId, { rotate: false }, instance.personId)
      assert.strictEqual((yield* plan('codex', 'claude-code')).short?.[0]?.leftPercent, 2)
    }).pipe(Effect.provide(layer)),
  )

  it.live('says an agent that ran out has nothing left until it is back, though nothing was read of it', () =>
    Effect.gen(function* () {
      const { plan } = yield* drafted('wait')
      const resetsAt = new Date(Date.now() + HOUR).toISOString()
      yield* ranOut(yield* first('codex'), 'codex', resetsAt)
      const { told, short } = yield* plan('claude-code', 'codex')
      assert.deepStrictEqual(short, [
        {
          step: 'review',
          agentId: 'codex',
          model: 'large',
          leftPercent: 0,
          resetsAt,
          kind: 'other',
          label: null,
          rule: 'wait',
          atStart: true,
        },
      ] as never)
      assert.match(told, /Fake codex has 0% of its limit left, until .*\. Started before then, the review waits for the reset/)
    }).pipe(Effect.provide(layer)),
  )

  it.live('names the limit an agent ran out of only where the one read is that one, by its reset', () =>
    Effect.gen(function* () {
      const { plan } = yield* drafted('wait')
      const codex = yield* first('codex')
      const back = Date.now() + HOUR
      const week = new Date(back + 100 * HOUR).toISOString()
      // The week was the tightest read, and it is the five hours that ran out since.
      yield* reading(codex, 'codex', [{ kind: 'weekly', usedPercent: 85, resetsAt: week }])
      yield* ranOut(codex, 'codex', new Date(back).toISOString())
      const other = (yield* plan('codex', 'claude-code')).short?.[0]
      assert.deepStrictEqual([other?.leftPercent, other?.kind, other?.resetsAt], [0, 'other', new Date(back).toISOString()])
      // Read as the tightest, a moment off the error's own reset: it is that one.
      yield* reading(codex, 'codex', left(12, new Date(back - 400).toISOString()))
      const same = (yield* plan('codex', 'claude-code')).short?.[0]
      assert.deepStrictEqual([same?.leftPercent, same?.kind], [0, 'five_hour'])
    }).pipe(Effect.provide(layer)),
  )

  it.live('asks the person rather than waits for a reset nobody knows', () =>
    Effect.gen(function* () {
      const { plan } = yield* drafted('wait')
      yield* ranOut(yield* first('codex'), 'codex')
      const { told, short } = yield* plan('codex', 'claude-code')
      assert.deepStrictEqual(
        short?.map((one) => [one.leftPercent, one.resetsAt, one.rule]),
        [[0, null, 'ask']],
      )
      assert.match(told, /has 0% of its limit left\. As it starts, the person is asked/)
    }).pipe(Effect.provide(layer)),
  )

  it.live('says the work goes to another model where the project moves it on, and goes by the account back first', () =>
    Effect.gen(function* () {
      const { projectId, plan } = yield* drafted('move')
      const soon = new Date(Date.now() + HOUR).toISOString()
      const work = yield* (yield* Accounts).add({ agentId: 'codex', name: 'work', folder: mkdtempSync(join(tmpdir(), 'althar-short-')) })
      yield* (yield* Policies).setAccounts(projectId, { rotate: true }, (yield* Instance).personId)
      yield* ranOut(yield* first('codex'), 'codex', new Date(Date.now() + 5 * HOUR).toISOString())
      yield* ranOut(work.id, 'codex', soon)
      const { told, short } = yield* plan('codex', 'claude-code')
      assert.deepStrictEqual(
        short?.map((one) => [one.leftPercent, one.resetsAt, one.rule]),
        [[0, soon, 'move']],
      )
      assert.match(told, /goes to another model with room, where there is one, as this project's rule says\./)
    }).pipe(Effect.provide(layer)),
  )

  it.live('leaves a model with nothing left out of the models work can be given to, and keeps one nearly out', () =>
    Effect.gen(function* () {
      const { projectId } = yield* drafted('wait')
      const codex = yield* first('codex')
      const resetsAt = new Date(Date.now() + HOUR).toISOString()
      const offered = Effect.map(usableModels(projectId), (all) => all.some((one) => one.routes.some((way) => way.agentId === 'codex')))
      yield* reading(codex, 'codex', left(1, resetsAt))
      assert.isTrue(yield* offered)
      yield* reading(codex, 'codex', left(0, resetsAt))
      assert.isFalse(yield* offered)
    }).pipe(Effect.provide(layer)),
  )
})
