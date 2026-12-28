import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId } from '@althar/domain'
import type { AgentDefinition, UsageRead, UsageWindow } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Layer, Option } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Limits } from '../../../src/agents/accounts/limits'
import { Models } from '../../../src/agents/models/models'
import { usableModels } from '../../../src/agents/models/usableModels'
import * as Runtime from '../../../src/runtime'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Projects } from '../../../src/workspace/projects/projects'
import { fakeAgents, onTestClock, repository, runtime, task, until } from '../../support/support'

/*
 * A quota that ran out stays out until it resets or is seen to work again, whatever isn't known meanwhile: which provider
 * within the agent it is, every project of the workspace, and a restart. OpenCode here reaches two providers, each with a
 * plan of its own; the accounts, models and limits are made up.
 */

const HOUR = Duration.hours(1)

const GO = 'opencode-go/glm'
const OTHER = 'other-plan/kimi'

/** The fake agents, with an OpenCode that reaches two plans through one account. */
const twoProviders = Layer.effect(
  Agents,
  Effect.gen(function* () {
    const all = yield* Agents
    const reach = (entry: (typeof all.list)[number]) =>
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
                    { id: 'opencode-go', name: 'OpenCode Go', connections: 'one', pays: 'plan' as const },
                    { id: 'other-plan', name: 'Other plan', connections: 'two', pays: 'plan' as const },
                  ],
                  of: (model: string) => (model.includes('/') ? model.slice(0, model.indexOf('/')) : undefined),
                  plans: ['opencode-go', 'other-plan'],
                },
              },
            } satisfies AgentDefinition,
          }
    return Agents.of({ list: all.list.map(reach), get: (agentId) => Effect.map(all.get(agentId), reach) })
  }).pipe(
    Effect.provide(
      fakeAgents({}, [], {
        opencode: {
          models: [
            { id: GO, name: 'GLM' },
            { id: OTHER, name: 'Kimi' },
          ],
        },
      }),
    ),
  ),
)

/** No agent has a reading to give, as an OpenCode Go connected without its Console sign-in. */
const unread = {
  every: Duration.zero,
  kept: Duration.zero,
  readAgent: async (): Promise<UsageRead> => ({ kind: 'failed', message: 'Not asked in this test.' }),
  readVersion: async () => '2.2.5',
  readCredentials: async () => ({ kind: 'credentials' as const, credentials: [{ provider: 'opencode-go', pays: 'plan' as const }] }),
  readGoUsage: async (): Promise<UsageRead> => ({ kind: 'none' }),
}

const live = (database = ':memory:') => runtime(database, {}, { agents: twoProviders, usage: unread })

const iso = (after: Duration.Duration = Duration.zero) =>
  Effect.map(Clock.currentTimeMillis, (now) => new Date(now + Duration.toMillis(after)).toISOString())

const project = Effect.gen(function* () {
  yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
  const opened = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  return opened.projectId
})

const accountOf = (agentId: string) =>
  Effect.map(
    Effect.flatMap(Accounts, (all) => all.of(agentId)),
    ([first]) => first!,
  )

/** A turn on the account that ended on its limit, as Sessions writes one: with what is known of whose limit it was. */
const ranOut = (accountId: string, more: { readonly resetsAt?: string; readonly provider?: string } = {}) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const observedAt = yield* iso()
    const principalId = yield* newId(Ids.principal)
    yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId: 'opencode', accountId, deviceId: (yield* Instance).deviceId, subjectHint: 'Fake sign-in', authMode: 'vendor_cli', observedAt })}`
    yield* sql`INSERT INTO account_statuses ${sql.insert({
      id: yield* newId(Ids.accountStatus),
      principalId,
      state: 'limited',
      windows: JSON.stringify([{ kind: 'usage', ...(more.resetsAt === undefined ? {} : { resetsAt: more.resetsAt }) }]),
      source: 'error',
      provider: more.provider ?? null,
      observedAt,
    })}`
  })

/** A turn on the account and model that completed, delivered and ended when given. */
const completed = (accountId: string, model: string, deliveredAt: string, endedAt: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { project: on, task: made } = yield* task(`A turn on ${model}`)
    const sessionId = yield* newId(Ids.providerSession)
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: on.projectId, threadId: made.threadId, agentId: 'opencode', accountId, state: 'active', startedAt: deliveredAt })}`
    yield* sql`INSERT INTO turn_deliveries ${sql.insert({
      id: yield* newId(Ids.turnDelivery),
      projectId: on.projectId,
      threadId: made.threadId,
      providerSessionId: sessionId,
      controllerGeneration: 1,
      state: 'completed',
      origin: 'person',
      model,
      requestedAt: deliveredAt,
      deliveredAt,
      endedAt,
    })}`
  })

/** The OpenCode models a team can be gathered from in the project. */
const offered = (projectId: string) =>
  Effect.map(usableModels(projectId), (all) =>
    all
      .flatMap((model) => model.routes)
      .filter((route) => route.agentId === 'opencode')
      .map((route) => route.model)
      .toSorted(),
  )

describe('a quota that ran out', () => {
  it.effect('stays out past its first recheck where its reset isn’t known, in every project', () =>
    Effect.gen(function* () {
      const [one, two] = [yield* project, yield* project]
      const account = yield* accountOf('opencode')
      yield* ranOut(account.id)
      yield* TestClock.adjust(Duration.hours(6))
      for (const projectId of [one, two]) assert.notInclude(yield* offered(projectId), GO)
    }).pipe(Effect.provide(live()), onTestClock),
  )

  it.effect('isn’t cleared by a turn that was under way when it ran out', () =>
    Effect.gen(function* () {
      yield* project
      const account = yield* accountOf('opencode')
      const before = yield* iso(Duration.minutes(-5))
      yield* ranOut(account.id, { resetsAt: yield* iso(Duration.days(3)) })
      yield* TestClock.adjust(Duration.minutes(1))
      yield* completed(account.id, GO, before, yield* iso())
      assert.isTrue(Option.isSome(yield* (yield* Limits).outAccount(account.id)))
    }).pipe(Effect.provide(live()), onTestClock),
  )

  it.effect('keeps the reset a reading gave once the reading is gone', () =>
    Effect.gen(function* () {
      yield* project
      const sql = yield* SqlClient.SqlClient
      const account = yield* accountOf('opencode')
      const resetsAt = yield* iso(Duration.days(3))
      const observedAt = yield* iso()
      const windows: ReadonlyArray<UsageWindow> = [{ kind: 'weekly', usedPercent: 100, resetsAt }]
      yield* sql`INSERT INTO plan_usage_readings ${sql.insert({ accountId: account.id, agentId: 'opencode', source: 'agent', plan: 'OpenCode Go', windows: JSON.stringify(windows), observedAt })}`
      yield* ranOut(account.id)
      yield* sql`DELETE FROM plan_usage_readings`
      yield* TestClock.adjust(HOUR)
      yield* TestClock.adjust(HOUR)
      assert.isTrue(Option.isSome(yield* (yield* Limits).exhaustedAccount(account.id)))
    }).pipe(Effect.provide(live()), onTestClock),
  )

  it.effect('leaves the agent’s other provider free, whose turns don’t clear it', () =>
    Effect.gen(function* () {
      const projectId = yield* project
      const account = yield* accountOf('opencode')
      yield* ranOut(account.id, { provider: 'opencode-go', resetsAt: yield* iso(Duration.days(3)) })
      assert.deepStrictEqual(yield* offered(projectId), [OTHER])
      yield* TestClock.adjust(Duration.minutes(1))
      yield* completed(account.id, OTHER, yield* iso(), yield* iso())
      assert.deepStrictEqual(yield* offered(projectId), [OTHER])
    }).pipe(Effect.provide(live()), onTestClock),
  )

  it.effect('is still out after a restart, days before its reset', () => {
    const database = join(mkdtempSync(join(tmpdir(), 'althar-quota-')), 'profile.sqlite')
    return Effect.gen(function* () {
      const projectId = yield* Effect.gen(function* () {
        const opened = yield* project
        yield* ranOut((yield* accountOf('opencode')).id)
        return opened
      }).pipe(Effect.provide(live(database)))
      yield* TestClock.adjust(Duration.days(2))
      yield* Effect.gen(function* () {
        yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
        assert.notInclude(yield* offered(projectId), GO)
      }).pipe(Effect.provide(live(database)))
    }).pipe(onTestClock)
  })
})
