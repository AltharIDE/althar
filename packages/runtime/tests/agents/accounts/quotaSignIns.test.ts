import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { Ids, newId } from '@althar/domain'
import type { UsageWindow } from '@althar/provider-adapters'
import { assert, describe, it } from '@effect/vitest'
import { Clock, Duration, Effect, Option } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { type Account, Accounts } from '../../../src/agents/accounts/accounts'
import { Limits } from '../../../src/agents/accounts/limits'
import { type AgentQuotas, keepRanOut, keepRead, type QuotaUse, signInSeen } from '../../../src/agents/accounts/quotaBlocks'
import { onTestClock, runtime, task } from '../../support/support'

/*
 * Whose a quota that ran out is: the subscription's, wherever it is signed in, where that is known; else the one sign-in's it
 * was seen on. And what ends it: its reset, or being seen to work, which is kept, never time alone or a reading that went.
 */

const RESET = Duration.days(3)

const iso = (after: Duration.Duration = Duration.zero) =>
  Effect.map(Clock.currentTimeMillis, (now) => new Date(now + Duration.toMillis(after)).toISOString())

const whose = (account: Account) => ({ agentId: account.agentId, agentName: 'An agent', accountId: account.id })

/** Codex with two accounts, one the person's own and one beside it. */
const two = Effect.gen(function* () {
  const accounts = yield* Accounts
  const [one] = yield* accounts.of('codex')
  const other = yield* accounts.add({ agentId: 'codex', name: 'Work', folder: mkdtempSync(join(tmpdir(), 'althar-quota-')) })
  return { one: one!, other }
})

const ranOut = (
  account: Account,
  more: { readonly provider?: string; readonly workerId?: string; readonly resetsAt?: string | null } = {},
) =>
  Effect.gen(function* () {
    const resetsAt = more.resetsAt === undefined ? yield* iso(RESET) : more.resetsAt
    const quota = { provider: more.provider ?? null, pool: null, workerId: more.workerId ?? null, resetsAt, refused: true }
    yield* keepRanOut({ ...whose(account), quota })
  })

/** The moment after: no two things in these happen at the same one. */
const next = TestClock.adjust(Duration.minutes(1))

const isOut = (account: Account, use?: QuotaUse) =>
  Effect.gen(function* () {
    return Option.isSome(yield* (yield* Limits).exhaustedAccount(account.id, use))
  })

/** A session on the account, with a turn on it that completed where `worked`. */
const session = (account: Account, state: 'starting' | 'completed', worked: boolean) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const { project, task: made } = yield* task('A turn')
    const [id, at] = [yield* newId(Ids.providerSession), yield* iso()]
    const on = { projectId: project.projectId, threadId: made.threadId }
    yield* sql`INSERT INTO provider_sessions ${sql.insert({ id, ...on, agentId: account.agentId, accountId: account.id, state, startedAt: at })}`
    if (worked)
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: yield* newId(Ids.turnDelivery), ...on, providerSessionId: id, controllerGeneration: 1, state: 'completed', origin: 'person', requestedAt: at, deliveredAt: at, endedAt: at })}`
    return id
  })

const reading = (account: Account, usedPercent: number, resetsAt?: string) =>
  Effect.gen(function* () {
    const sql = yield* SqlClient.SqlClient
    const windows: ReadonlyArray<UsageWindow> = [{ kind: 'weekly', usedPercent, ...(resetsAt === undefined ? {} : { resetsAt }) }]
    const row = { accountId: account.id, agentId: account.agentId, source: 'agent', plan: 'Plus', windows: JSON.stringify(windows) }
    yield* sql`DELETE FROM plan_usage_readings WHERE account_id = ${account.id}`
    yield* sql`INSERT INTO plan_usage_readings ${sql.insert({ ...row, observedAt: yield* iso() })}`
    yield* keepRead(whose(account), { accountId: account.id, now: yield* Clock.currentTimeMillis, quotas: whole })
  })

const forgetReading = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  yield* sql`DELETE FROM plan_usage_readings`
})

/** An agent with one plan for all its models. */
const whole: AgentQuotas = { providerOf: () => undefined, reads: () => true, read: [null] }

describe('two accounts on one subscription', () => {
  it.effect('run out together, and are back together', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one, other } = yield* two
      for (const account of [one, other]) yield* limits.signedInAgain(account.id, 'openai:same')
      yield* next
      yield* ranOut(one)
      assert.isTrue(yield* isOut(other))
      yield* next
      yield* session(other, 'completed', true)
      assert.isFalse(yield* isOut(one))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )

  it.effect('are told apart where they are on another, or where nothing says', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one, other } = yield* two
      yield* ranOut(one)
      assert.isFalse(yield* isOut(other))
      yield* limits.signedInAgain(one.id, 'openai:first')
      yield* limits.signedInAgain(other.id, 'openai:second')
      yield* next
      yield* ranOut(one)
      assert.isTrue(yield* isOut(one))
      assert.isFalse(yield* isOut(other))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})

describe('an account signed in again', () => {
  it.effect('is out still on the same subscription, not on another, and again back on the first', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one } = yield* two
      yield* limits.signedInAgain(one.id, 'openai:first')
      yield* ranOut(one)
      yield* next
      yield* limits.signedInAgain(one.id, 'openai:first')
      assert.isTrue(yield* isOut(one))
      yield* next
      yield* limits.signedInAgain(one.id, 'openai:second')
      assert.isFalse(yield* isOut(one))
      yield* next
      yield* limits.signedInAgain(one.id, 'openai:first')
      assert.isTrue(yield* isOut(one))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )

  it.effect('starts afresh where nothing says which it is on, and a check that names another does the same', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one } = yield* two
      const seen = (subscription: string) =>
        Effect.gen(function* () {
          const asked = { accountId: one.id, now: yield* Clock.currentTimeMillis, quotas: whole }
          yield* signInSeen(whose(one), asked, { subscription, providers: [] })
        })
      yield* ranOut(one)
      yield* limits.signedInAgain(one.id)
      assert.isFalse(yield* isOut(one))
      yield* next
      yield* ranOut(one)
      // The first check that says so names the sign-in it is on already.
      yield* seen('openai:first')
      assert.isTrue(yield* isOut(one))
      yield* next
      yield* seen('openai:second')
      assert.isFalse(yield* isOut(one))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )

  it.effect('lets go only the provider signed in to anew, within an agent that reaches several', () =>
    Effect.gen(function* () {
      const { one } = yield* two
      const quotas: AgentQuotas = { providerOf: (model) => model.split('/')[0], reads: () => true, read: ['first', 'second'] }
      for (const provider of ['first', 'second']) yield* ranOut(one, { provider })
      yield* next
      yield* signInSeen(
        whose(one),
        { accountId: one.id, now: yield* Clock.currentTimeMillis, quotas },
        { subscription: undefined, providers: ['first'] },
      )
      const blocks = yield* (yield* Limits).blocks(one.id)
      assert.deepStrictEqual(
        blocks.map((block) => block.provider),
        ['second'],
      )
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})

describe('a worker’s own sign-in', () => {
  it.effect('is out apart from this computer’s, for every account of the agent here', () =>
    Effect.gen(function* () {
      const { one, other } = yield* two
      const there = { workerId: 'worker-one' }
      yield* ranOut(one)
      assert.isFalse(yield* isOut(one, there))
      yield* ranOut(one, there)
      for (const account of [one, other]) assert.isTrue(yield* isOut(account, there))
      assert.isFalse(yield* isOut(other))
      assert.isFalse(yield* isOut(one, { workerId: 'worker-two' }))
      const pick = (workerId?: string) =>
        Effect.gen(function* () {
          return (yield* (yield* Limits).pick({ agentId: 'codex', ...(workerId === undefined ? {} : { workerId }) })).id
        })
      assert.strictEqual(yield* pick(), other.id)
      assert.strictEqual(yield* pick('worker-two'), one.id)
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})

describe('what a reading shows', () => {
  it.effect('is kept: a quota with room again stays back once the reading is gone', () =>
    Effect.gen(function* () {
      const { one } = yield* two
      yield* ranOut(one)
      yield* next
      yield* reading(one, 30)
      yield* forgetReading
      assert.isFalse(yield* isOut(one))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )

  it.effect('keeps one with nothing left out, with no reset known and the reading gone, and says no turn was refused', () =>
    Effect.gen(function* () {
      const { one } = yield* two
      yield* reading(one, 100)
      yield* next
      yield* reading(one, 100)
      yield* forgetReading
      assert.isTrue(yield* isOut(one))
      const limits = yield* Limits
      assert.deepInclude((yield* limits.blocks(one.id))[0], { resetsAt: null, refused: false })
      assert.isTrue(Option.isSome(yield* limits.outAccount(one.id)))
      assert.isTrue(Option.isNone(yield* limits.outAccount(one.id, { refused: true })))
      // Kept once, not once a reading.
      const sql = yield* SqlClient.SqlClient
      assert.lengthOf(yield* sql`SELECT id FROM account_statuses WHERE state = 'limited'`, 1)
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})

describe('a quota read with nothing left after its last reset passed', () => {
  it.effect('is kept as out anew, though the reading gives no reset', () =>
    Effect.gen(function* () {
      const { one } = yield* two
      yield* reading(one, 100, yield* iso(Duration.minutes(1)))
      yield* TestClock.adjust(Duration.minutes(2))
      yield* reading(one, 100)
      yield* forgetReading
      assert.isTrue(yield* isOut(one))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})

describe('a quota with no known reset, a week on', () => {
  it.effect('is out still, open to one new step at a time as a try, and picked after an account known to work', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one, other } = yield* two
      const sql = yield* SqlClient.SqlClient
      yield* ranOut(one, { resetsAt: null })
      // Kept a week ago and a day, rather than a clock run through it with all the runtime does on one.
      yield* sql`UPDATE account_statuses SET observed_at = ${yield* iso(Duration.days(-8))}`
      assert.isTrue(Option.isSome(yield* limits.blockedAccount(one.id)))
      assert.isFalse(yield* isOut(one))
      assert.strictEqual((yield* limits.pick({ agentId: 'codex' })).id, other.id)
      yield* session(one, 'starting', false)
      assert.isTrue(yield* isOut(one))
      yield* next
      // The try was refused: no other goes there for another week.
      yield* ranOut(one, { resetsAt: null })
      yield* sql`UPDATE provider_sessions SET state = 'failed'`
      assert.isTrue(yield* isOut(one))
      yield* next
      yield* session(one, 'completed', true)
      assert.isTrue(Option.isNone(yield* limits.blockedAccount(one.id)))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})

describe('a quota with no known reset, longer ago than any plan’s window', () => {
  /** Puts what is kept that long ago, rather than running a clock through it with all the runtime does on one. */
  const ago = (days: number) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      yield* sql`UPDATE account_statuses SET observed_at = ${yield* iso(Duration.days(-days))} WHERE rowid = (SELECT max(rowid) FROM account_statuses)`
    })

  it.effect('is out still, in every project, with one step at a time to try it', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one } = yield* two
      yield* ranOut(one, { resetsAt: null })
      const now = yield* Clock.currentTimeMillis
      for (const days of [39, 40, 41, 400]) {
        yield* ago(days)
        const known = Option.getOrThrow(yield* limits.blockedAccount(one.id))
        assert.isNull(known.resetsAt)
        assert.isAbove(Date.parse(known.until), now)
        assert.lengthOf(yield* limits.blocks(one.id), 1)
        assert.isFalse(yield* isOut(one))
      }
      // The account known to work goes first, whichever project asks.
      for (const name of ['One', 'Two']) {
        const { projectId } = (yield* task(name)).project
        assert.notStrictEqual((yield* limits.pick({ agentId: 'codex', projectId })).id, one.id)
      }
      yield* session(one, 'starting', false)
      assert.isTrue(yield* isOut(one))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )

  it.effect('is back once a turn on it completed since, that one long ago too', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one } = yield* two
      const sql = yield* SqlClient.SqlClient
      yield* ranOut(one, { resetsAt: null })
      yield* ago(90)
      yield* session(one, 'completed', true)
      const worked = yield* iso(Duration.days(-60))
      yield* sql`UPDATE turn_deliveries SET requested_at = ${worked}, delivered_at = ${worked}, ended_at = ${worked}`
      assert.isTrue(Option.isNone(yield* limits.blockedAccount(one.id)))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )

  it.effect('is over by the reset an earlier refusal gave, or by being seen back, however old both are', () =>
    Effect.gen(function* () {
      const limits = yield* Limits
      const { one } = yield* two
      yield* ranOut(one, { resetsAt: yield* iso(Duration.days(-80)) })
      yield* ago(90)
      yield* ranOut(one, { resetsAt: null })
      yield* ago(85)
      assert.isTrue(Option.isNone(yield* limits.blockedAccount(one.id)))
      yield* ranOut(one, { resetsAt: null })
      yield* ago(70)
      assert.isTrue(Option.isSome(yield* limits.blockedAccount(one.id)))
      yield* reading(one, 10)
      yield* forgetReading
      yield* ago(60)
      assert.isTrue(Option.isNone(yield* limits.blockedAccount(one.id)))
    }).pipe(Effect.provide(runtime(':memory:', {})), onTestClock),
  )
})
