import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type { AccountStrategy } from '@althar/contracts'
import { Ids, newId, type ProjectId } from '@althar/domain'
import { assert, it } from '@effect/vitest'
import { Clock, Effect, Random } from 'effect'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Instance } from '../../../src/store/instance/instance'
import { Limits } from '../../../src/agents/accounts/limits'
import { Models } from '../../../src/agents/models/models'
import { agentsPaused, isAgentPaused } from '../../../src/agents/models/preferences'
import { Projects } from '../../../src/workspace/projects/projects'
import { applyRules } from '../../../src/workflow/changes/rulesChange'
import * as Runtime from '../../../src/runtime'
import { repository, runtime, task, until } from '../../support/support'

/*
 * An account the person paused (DEV-327) takes no new work in any project, whatever the strategy, and an agent whose every
 * account is paused takes none, as when turned off.
 */

const folder = () => mkdtempSync(join(tmpdir(), 'althar-paused-'))

const opened = Effect.gen(function* () {
  const { projectId } = yield* (yield* Projects).open({ envelope: yield* Runtime.envelope('project.open', {}), path: repository() })
  yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
  return projectId as ProjectId
})

it.live('keeps a paused account out of every strategy, the first account too, and takes it back once resumed', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const instance = yield* Instance
    const { project, task: created } = yield* task('A conversation on a paused account')
    const projectId = project.projectId as ProjectId
    const { threadId } = created
    yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
    const [main] = yield* accounts.of('codex')
    const work = yield* accounts.add({ agentId: 'codex', name: 'Work', folder: folder() })
    const pick = Effect.map(limits.pick({ agentId: 'codex', projectId }), (account) => account.id)
    const strategies = ['first', 'in_order', 'most_room', 'least_room'] as const
    const using = (accountStrategy: AccountStrategy) => applyRules(projectId, { accountStrategy }, instance.personId)

    yield* accounts.pause(main!.id, true)
    for (const strategy of strategies) {
      yield* using(strategy)
      // "Stay on the first account": the next one allowed counts as the first.
      assert.strictEqual(yield* pick, work.id, strategy)
    }
    yield* using('random')
    const random = yield* Effect.all(Array.from({ length: 12 }, () => pick)).pipe(Random.withSeed('paused'))
    assert.deepStrictEqual([...new Set(random)], [work.id])

    // A step that names the paused account, and a thread already on it, go to the next one allowed.
    assert.strictEqual((yield* limits.pick({ agentId: 'codex', projectId, accountId: main!.id })).id, work.id)
    // A thread whose last session ran on the paused account, as a conversation already running on it.
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO provider_sessions ${sql.insert({
      id: yield* newId(Ids.providerSession),
      projectId,
      threadId,
      agentId: 'codex',
      accountId: main!.id,
      state: 'active',
      startedAt: new Date(yield* Clock.currentTimeMillis).toISOString(),
    })}`
    yield* using('in_order')
    assert.strictEqual((yield* limits.pick({ agentId: 'codex', projectId, threadId })).id, work.id)
    assert.strictEqual((yield* limits.pick({ agentId: 'codex', projectId, threadId, preferAccountId: main!.id })).id, work.id)

    // A project that names only the paused account is left with the agent's others, as when the one it named was removed.
    yield* applyRules(projectId, { accountStrategy: 'first', onlyAccounts: { codex: [main!.id] } }, instance.personId)
    assert.strictEqual(yield* pick, work.id)

    // Still the person's, in its place and signed in: kept, named and ordered as it was, only paused.
    const kept = yield* accounts.of('codex')
    assert.deepStrictEqual(
      kept.map((one) => [one.name, one.paused]),
      [
        [main!.name, true],
        ['Work', false],
      ],
    )

    yield* accounts.pause(main!.id, false)
    yield* using('first')
    assert.strictEqual(yield* pick, main!.id)
    assert.isFalse((yield* accounts.get(main!.id)).paused)
  }).pipe(Effect.provide(runtime())),
)

it.live('offers a paused account to no choice, takeover or fallback, and an agent with every account paused acts as off', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const models = yield* Models
    const projectId = yield* opened
    const [claude] = yield* accounts.of('claude-code')
    const [main] = yield* accounts.of('codex')
    const work = yield* accounts.add({ agentId: 'codex', name: 'Work', folder: folder() })
    const codexChoices = () =>
      Effect.map(limits.choices({ accountId: null, projectId }), (all) =>
        all.filter((one) => one.agentId === 'codex').map((one) => one.accountId),
      )

    assert.sameMembers(yield* codexChoices(), [main!.id, work.id])
    yield* accounts.pause(main!.id, true)
    // Not a choice the person is offered, nor one that could take work over.
    assert.deepStrictEqual(yield* codexChoices(), [work.id])
    assert.isFalse(yield* limits.canTakeOver([{ agentId: 'codex', accountId: main!.id }]))
    assert.isTrue(yield* limits.canTakeOver([{ agentId: 'codex', accountId: work.id }]))
    assert.strictEqual((yield* limits.free({ besides: ['claude-code', 'opencode'], projectId }))?.accountId, work.id)
    assert.deepStrictEqual(yield* limits.standing({ agentId: 'codex', model: null, projectId }), { kind: 'ok' })
    assert.deepStrictEqual(yield* limits.route({ agentId: 'codex', model: null, projectId }), { kind: 'here' })

    // Pausing the last free account: the agent takes no work, but is not asked to sign in, and is not turned off.
    yield* accounts.pause(work.id, true)
    assert.deepStrictEqual(yield* codexChoices(), [])
    assert.isFalse(yield* limits.canTakeOver([{ agentId: 'codex', accountId: work.id }]))
    assert.notStrictEqual((yield* limits.free({ besides: ['claude-code'], projectId }))?.agentId, 'codex')
    const standing = yield* limits.standing({ agentId: 'codex', model: null, projectId })
    assert.strictEqual(standing.kind === 'instead' ? standing.because.why : standing.kind, 'off')
    const route = yield* limits.route({ agentId: 'codex', model: null, projectId })
    assert.strictEqual(route.kind === 'elsewhere' ? route.off : route.kind, 'paused')
    assert.deepStrictEqual(yield* limits.route({ agentId: 'codex', model: null, projectId, accepts: () => false }), {
      kind: 'off',
      why: 'paused',
    })
    const codex = (yield* models.catalog).find((one) => one.agentId === 'codex')
    assert.deepInclude({ off: codex?.off, paused: codex?.paused }, { off: false, paused: true })
    // Another agent is untouched.
    assert.isFalse((yield* models.catalog).find((one) => one.agentId === 'claude-code')?.paused ?? true)
    assert.isTrue((yield* accounts.of('claude-code')).every((one) => !one.paused))
    assert.isDefined(claude)

    // Resumed, one account is enough for it to take work again.
    yield* accounts.pause(work.id, false)
    assert.deepStrictEqual(yield* limits.route({ agentId: 'codex', model: null, projectId }), { kind: 'here' })
    assert.deepStrictEqual(yield* codexChoices(), [work.id])
  }).pipe(Effect.provide(runtime())),
)

it.live('keeps a paused account signed in and reads its usage, and a lead on it isn’t back', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const projectId = yield* opened
    const [main] = yield* accounts.of('codex')
    const sql = yield* SqlClient.SqlClient
    yield* sql`INSERT INTO plan_usage_readings ${sql.insert({
      accountId: main!.id,
      agentId: 'codex',
      source: 'agent',
      plan: null,
      windows: JSON.stringify([{ kind: 'five_hour', usedPercent: 40, resetsAt: new Date(Date.now() + 3_600_000).toISOString() }]),
      observedAt: new Date(yield* Clock.currentTimeMillis).toISOString(),
    })}`
    yield* accounts.pause(main!.id, true)
    // Its reading stays, and its room can be asked for.
    const room = yield* limits.room(main!.id)
    assert.strictEqual(room._tag === 'Some' ? room.value.leftPercent : undefined, 60)
    assert.isTrue(yield* limits.pausedAccount(main!.id))
    // A lead on it isn't back: no work goes to it until it is resumed.
    const lead = { agentId: 'codex', accountId: main!.id, model: null }
    assert.strictEqual((yield* limits.spent(lead, projectId))._tag, 'Some')
    yield* accounts.pause(main!.id, false)
    assert.strictEqual((yield* limits.spent(lead, projectId))._tag, 'None')
  }).pipe(Effect.provide(runtime())),
)

it.live('reads only this computer’s accounts where it asks whether every one is paused', () =>
  Effect.gen(function* () {
    const accounts = yield* Accounts
    const limits = yield* Limits
    const projectId = yield* opened
    const sql = yield* SqlClient.SqlClient
    const [main] = yield* accounts.of('codex')
    const deviceId = yield* newId(Ids.device)
    const createdAt = new Date(yield* Clock.currentTimeMillis).toISOString()
    yield* sql`INSERT INTO devices ${sql.insert({ id: deviceId, name: 'Another', createdAt })}`
    yield* sql`INSERT INTO agent_accounts ${sql.insert({
      id: yield* newId(Ids.agentAccount),
      agentId: 'codex',
      deviceId,
      name: 'Elsewhere',
      home: folder(),
      position: 1,
      createdAt,
    })}`
    yield* accounts.pause(main!.id, true)
    assert.isTrue(yield* isAgentPaused('codex'))
    assert.include(yield* agentsPaused, 'codex')
    const route = yield* limits.route({ agentId: 'codex', model: null, projectId })
    assert.strictEqual(route.kind === 'elsewhere' ? route.off : route.kind, 'paused')
  }).pipe(Effect.provide(runtime())),
)
