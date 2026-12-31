import { mkdirSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import { assert, describe, it } from '@effect/vitest'
import type { PlanUsage as PlanUsageView } from '@althar/contracts'
import { Ids, newId } from '@althar/domain'
import type { CredentialsRead, EndpointRead, UsageAccount, UsageRead, UsageWindow } from '@althar/provider-adapters'
import { agents as registry } from '@althar/provider-adapters'
import { isoAfter } from '@althar/testing'
import { readClock } from '@althar/testing/effect'
import { Clock, Duration, Effect, Fiber, Layer, Logger, Option, References, Stream } from 'effect'
import { TestClock } from 'effect/testing'
import { SqlClient } from 'effect/sql'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Agents } from '../../../src/store/instance/config'
import { Instance } from '../../../src/store/instance/instance'
import { Limits } from '../../../src/agents/accounts/limits'
import { Live } from '../../../src/store/instance/live'
import { Models } from '../../../src/agents/models/models'
import { PlanUsage, type Said } from '../../../src/agents/accounts/planUsage'
import { setAgentOff } from '../../../src/agents/models/preferences'
import { Queries } from '../../../src/read/queries/queries'
import { SignIns } from '../../../src/agents/accounts/signIns'
import { usableModels } from '../../../src/agents/models/usableModels'
import { fakeAgents, fakeSignInEnds, onTestClock, runtime, task, until } from '../../support/support'

/*
 * Plan usage (docs/plans/plan-usage.md): where each account's windows come
 * from, the warnings as a plan runs down, and what is shown when an account
 * can't be read. The agents are stand-ins; nothing is asked of a real one.
 */

const NOW = '2026-10-15T12:00:00.000Z'
const RESET = '2026-10-15T17:00:00.000Z'

const used = (usedPercent: number, extra: Partial<UsageWindow> = {}): UsageWindow => ({
  kind: 'five_hour',
  usedPercent,
  resetsAt: RESET,
  ...extra,
})
const read = (...windows: UsageWindow[]): UsageRead => ({
  kind: 'usage',
  usage: { windows, source: 'agent', observedAt: NOW, plan: 'plus' },
})
const credentials = (...list: Array<[string, 'plan' | 'key' | 'unknown']>): CredentialsRead => ({
  kind: 'credentials',
  credentials: list.map(([provider, pays]) => ({ provider, pays })),
})

/** A runtime whose agents answer as the test says; readings are never kept, so each `now` asks again. */
const withUsage = (
  usage: {
    readonly readAgent?: () => Promise<UsageRead>
    readonly readCredentials?: () => Promise<CredentialsRead>
    readonly readGoUsage?: () => Promise<UsageRead>
    readonly readVersion?: () => Promise<string | null>
    readonly readEndpoint?: (sourceId: string, account: UsageAccount, now: () => Date) => Promise<EndpointRead>
  },
  more: {
    readonly perUse?: ReadonlyArray<string>
    readonly signedOut?: ReadonlyArray<string>
    readonly database?: string
    readonly agents?: Layer.Layer<Agents>
    readonly every?: Duration.Duration
  } = {},
) =>
  runtime(
    more.database ?? ':memory:',
    {},
    {
      ...(more.perUse === undefined ? {} : { perUse: more.perUse }),
      ...(more.signedOut === undefined ? {} : { signedOut: more.signedOut }),
      ...(more.agents === undefined ? {} : { agents: more.agents }),
      // Its search index looks for what changed once a minute, not every 300 milliseconds: these tests move their clock on,
      // by hours at a time, and each look in them would run.
      finderEvery: Duration.minutes(1),
      usage: {
        every: more.every ?? Duration.zero,
        kept: Duration.zero,
        ...(usage.readAgent === undefined ? {} : { readAgent: usage.readAgent }),
        ...(usage.readCredentials === undefined ? {} : { readCredentials: usage.readCredentials }),
        // OpenCode Go is never asked of the person's own OpenCode, unless the test says how it answers.
        readGoUsage: usage.readGoUsage ?? (async () => ({ kind: 'none' })),
        ...(usage.readEndpoint === undefined ? {} : { readEndpoint: usage.readEndpoint }),
        // OpenCode 2, whose listing tells plans from keys, unless the test says another.
        readVersion: usage.readVersion ?? (async () => '2.0.29'),
      },
    },
  )

const accountOf = (view: PlanUsageView, agentId: string) => view.accounts.find((account) => account.agentId === agentId)!

/** What was logged: each line's words and what it was annotated with. */
const logged = () => {
  const lines: Array<{ readonly message: unknown; readonly annotations: Readonly<Record<string, unknown>> }> = []
  const logger = Logger.make((options) =>
    lines.push({ message: options.message, annotations: { ...options.fiber.getRef(References.CurrentLogAnnotations) } }),
  )
  return { lines, layer: Logger.layer([logger]) }
}

describe('an agent turned off', () => {
  it.effect('has no row and is never asked, whatever its accounts last said, until it is turned on again', () => {
    let asked = 0
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      const models = yield* Models
      assert.isDefined(accountOf(yield* usage.now(true), 'codex'))
      const before = asked
      yield* models.setAgentOff({ agentId: 'codex', off: true })
      const off = yield* usage.now(true)
      assert.isUndefined(accountOf(off, 'codex'))
      assert.isUndefined(accountOf(yield* usage.now(), 'codex'))
      assert.strictEqual(asked, before)
      yield* models.setAgentOff({ agentId: 'codex', off: false })
      assert.isDefined(accountOf(yield* usage.now(true), 'codex'))
    }).pipe(Effect.provide(withUsage({ readAgent: async () => ((asked += 1), read(used(40))) })))
  })
})

describe('an agent turned off while a read is under way', () => {
  it.effect('is not started once the agents before it have answered', () => {
    let release!: () => void
    const held = new Promise<void>((resolve) => (release = resolve))
    let began!: () => void
    const begun = new Promise<void>((resolve) => (began = resolve))
    let endpoints: string[] = []
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      const reading = yield* Effect.forkChild(usage.now(true))
      yield* Effect.promise(() => begun)
      // Claude Code is read before Codex, and is still answering.
      yield* (yield* Models).setAgentOff({ agentId: 'codex', off: true })
      release()
      yield* Fiber.join(reading)
      assert.deepStrictEqual(endpoints, ['claude'])
    }).pipe(
      Effect.provide(
        withUsage({
          readEndpoint: async () => {
            endpoints.push('claude')
            began()
            await held
            return { kind: 'none' }
          },
          readAgent: async () => (endpoints.push('codex'), read(used(40))),
        }),
      ),
    )
  })
})

describe('Codex’s plan, asked of its app-server', () => {
  it.effect('shows the windows it reports, by length, with where they came from', () =>
    Effect.gen(function* () {
      const view = yield* (yield* PlanUsage).now(true)
      assert.deepStrictEqual(accountOf(view, 'codex').windows, [
        { kind: 'five_hour', label: null, usedPercent: 40, resetsAt: RESET },
        { kind: 'weekly', label: null, usedPercent: 12, resetsAt: null },
      ])
      assert.strictEqual(accountOf(view, 'codex').source, 'agent')
      assert.strictEqual(accountOf(view, 'codex').plan, 'plus')
      assert.isNull(accountOf(view, 'codex').fault)
    }).pipe(Effect.provide(withUsage({ readAgent: async () => read(used(40), { kind: 'weekly', usedPercent: 12 }) }))),
  )

  it.effect('answers an open at once with what it has, and tells the view again once the accounts are read', () =>
    Effect.gen(function* () {
      let answer!: () => void
      const answered = new Promise<void>((resolve) => (answer = resolve))
      const layer = withUsage({ readAgent: async () => (await answered, read(used(40))) })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const events = yield* (yield* Live).subscribe
        // Codex has not answered, and the view does not wait for it.
        const opened = accountOf(yield* usage.now(), 'codex')
        assert.strictEqual(opened.fault?.kind, 'no_data_yet')
        assert.deepStrictEqual(opened.windows, [])
        answer()
        const [told] = (yield* events.pipe(
          Stream.filter((event) => event._tag === 'PlanUsage'),
          Stream.take(1),
          Stream.runCollect,
        )) as ReadonlyArray<{ _tag: 'PlanUsage'; usage: PlanUsageView }>
        assert.deepStrictEqual(
          accountOf(told!.usage, 'codex').windows.map((window) => window.usedPercent),
          [40],
        )
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('reads its accounts at once, so one slow to answer holds up none of the others', () =>
    Effect.gen(function* () {
      let open = 0
      let most = 0
      let hold = false
      let both!: () => void
      const started = new Promise<void>((resolve) => (both = resolve))
      let release!: () => void
      const answered = new Promise<void>((resolve) => (release = resolve))
      const layer = withUsage({
        readAgent: async () => {
          most = Math.max(most, ++open)
          if (hold) {
            if (open === 2) both()
            await answered
          }
          open--
          return read(used(10))
        },
      })
      yield* Effect.gen(function* () {
        const accounts = yield* Accounts
        yield* accounts.add({ agentId: 'codex', name: 'Work' })
        const usage = yield* PlanUsage
        yield* usage.now(true)
        hold = true
        most = 0
        const reading = yield* Effect.forkChild(usage.now(true))
        yield* Effect.promise(() => started)
        release()
        yield* Fiber.join(reading)
        assert.strictEqual(most, 2)
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('is asked again only after a reading has been kept for its time', () =>
    Effect.gen(function* () {
      let asked = 0
      const layer = runtime(
        ':memory:',
        {},
        {
          usage: { every: Duration.zero, kept: Duration.minutes(1), readAgent: async () => (asked++, read(used(10))) },
        },
      )
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        yield* usage.now(true)
        yield* usage.now(true)
        assert.strictEqual(asked, 1)
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('says sign in again when Codex says it is not signed in, and shows none of the numbers it last had', () =>
    Effect.gen(function* () {
      let answer: UsageRead = read(used(30))
      const layer = withUsage({ readAgent: async () => answer })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        assert.strictEqual(accountOf(yield* usage.now(true), 'codex').windows.length, 1)
        answer = { kind: 'failed', message: 'Not signed in with ChatGPT.' }
        const view = accountOf(yield* usage.now(true), 'codex')
        assert.deepStrictEqual(view.fault, { kind: 'sign_in_again', message: 'Signed out. Sign in again to read usage.' })
        assert.deepStrictEqual([view.windows, view.source, view.plan, view.observedAt, view.lapsed], [[], null, null, null, true])
        // Its sign-in expired, as ChatGPT says it: one short line, never the address, the status or the body it answered.
        answer = {
          kind: 'failed',
          message:
            'failed to fetch codex rate limits: GET https://chatgpt.com/backend-api/wham/usage failed: 401 Unauthorized; content-type=text/plain; body={ "error": { "code": "token_expired" } }',
        }
        assert.deepStrictEqual(accountOf(yield* usage.now(true), 'codex').fault, {
          kind: 'sign_in_again',
          message: 'Signed out. Sign in again to read usage.',
        })
        answer = { kind: 'failed', message: 'Codex stopped before it answered.' }
        assert.deepStrictEqual(accountOf(yield* usage.now(true), 'codex').fault?.kind, 'unreachable')
        // Signed in again, it reads as any other, with nothing left of its having lapsed.
        answer = read(used(5))
        const back = accountOf(yield* usage.now(true), 'codex')
        assert.deepStrictEqual([back.windows.map((window) => window.usedPercent), back.fault, back.lapsed], [[5], null, undefined])
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('reads ChatGPT’s usage endpoint where its app-server can’t answer, but not where it isn’t signed in', () =>
    Effect.gen(function* () {
      let answer: UsageRead = { kind: 'failed', message: 'Codex stopped before it answered.' }
      const asked: string[] = []
      const layer = withUsage({
        readAgent: async () => answer,
        readEndpoint: async (sourceId) =>
          sourceId === 'codex-chatgpt'
            ? (asked.push(sourceId), { kind: 'usage', stale: false, usage: { windows: [used(55)], source: 'endpoint', observedAt: NOW } })
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const view = accountOf(yield* usage.now(true), 'codex')
        assert.deepStrictEqual([view.source, view.windows.map((window) => window.usedPercent), view.fault], ['endpoint', [55], null])
        assert.deepStrictEqual(asked, ['codex-chatgpt'])
        answer = { kind: 'failed', message: 'Not signed in with ChatGPT.' }
        assert.strictEqual(accountOf(yield* usage.now(true), 'codex').fault?.kind, 'sign_in_again')
        assert.deepStrictEqual(asked, ['codex-chatgpt'])
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('is a fault, not an empty row, when Codex reports no window for a plan', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'codex')
      assert.strictEqual(view.fault?.kind, 'no_data_yet')
      assert.deepStrictEqual(view.windows, [])
    }).pipe(Effect.provide(withUsage({ readAgent: async () => ({ kind: 'none' }) }))),
  )

  it.effect('is no fault for an account on an API key, which has no plan window', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'codex')
      assert.strictEqual(view.paidBy, 'key')
      assert.isNull(view.fault)
      assert.deepStrictEqual(view.windows, [])
    }).pipe(Effect.provide(withUsage({ readAgent: async () => assert.fail('a key is never asked') }, { perUse: ['codex'] }))),
  )

  it.effect('is a fault, with nothing asked, when the account is signed out', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'codex')
      assert.strictEqual(view.fault?.kind, 'sign_in_again')
    }).pipe(Effect.provide(withUsage({ readAgent: async () => assert.fail('signed out is never asked') }, { signedOut: ['codex'] }))),
  )
})

describe('Claude Code’s plan, read from its endpoint and heard from its sessions', () => {
  it.effect('is read for an idle account from Anthropic’s endpoint, with the account’s home and the agent’s version', () =>
    Effect.gen(function* () {
      const asked: Array<[string, UsageAccount]> = []
      const layer = withUsage({
        readVersion: async () => '2.1.5 (Claude Code)',
        readEndpoint: async (sourceId, account) =>
          sourceId === 'claude-oauth'
            ? (asked.push([sourceId, account]),
              {
                kind: 'usage',
                stale: false,
                usage: { windows: [used(30), { kind: 'weekly', usedPercent: 70 }], source: 'endpoint', observedAt: NOW },
              })
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const view = accountOf(yield* (yield* PlanUsage).now(true), 'claude-code')
        assert.deepStrictEqual([view.source, view.windows.length, view.fault], ['endpoint', 2, null])
        assert.deepStrictEqual(
          asked.map(([sourceId, account]) => [sourceId, account.agent, account.provider, account.agentVersion]),
          [['claude-oauth', 'claude-code', 'anthropic', '2.1.5 (Claude Code)']],
        )
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('says its sign-in has expired, keeping what it last read, and isn’t asked while a session has just said', () =>
    Effect.gen(function* () {
      let reply: EndpointRead = { kind: 'usage', stale: false, usage: { windows: [used(30)], source: 'endpoint', observedAt: NOW } }
      let asked = 0
      const layer = withUsage({ readEndpoint: async (sourceId) => (sourceId === 'claude-oauth' ? (asked++, reply) : { kind: 'none' }) })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        yield* usage.now(true)
        reply = { kind: 'fault', fault: 'expired', message: 'Its sign-in has expired.' }
        const view = accountOf(yield* usage.now(true), 'claude-code')
        assert.strictEqual(view.fault?.kind, 'expired')
        assert.include(view.fault?.message ?? '', 'renews it on its next run')
        assert.deepStrictEqual(
          view.windows.map((window) => window.usedPercent),
          [30],
        )
        // A session says its windows: the endpoint isn't asked again for a while.
        yield* usage.heard(account!.id, 'claude-code', [used(35)])
        const before = asked
        assert.isNull(accountOf(yield* usage.now(true), 'claude-code').fault)
        assert.strictEqual(asked, before)
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('is a fault until the adapter has reported, then each window it reports, kept as last said', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const accounts = yield* Accounts
      const [account] = yield* accounts.of('claude-code')
      assert.strictEqual(accountOf(yield* usage.now(true), 'claude-code').fault?.kind, 'no_data_yet')
      yield* usage.heard(account!.id, 'claude-code', [used(20)])
      yield* usage.heard(account!.id, 'claude-code', [{ kind: 'weekly', usedPercent: 5, resetsAt: '2026-10-20T00:00:00.000Z' }])
      yield* usage.heard(account!.id, 'claude-code', [used(25)])
      const view = accountOf(yield* usage.now(true), 'claude-code')
      assert.isNull(view.fault)
      assert.strictEqual(view.source, 'acp_extension')
      assert.deepStrictEqual(
        view.windows.map((window) => [window.kind, window.usedPercent]),
        [
          ['weekly', 5],
          ['five_hour', 25],
        ],
      )
    }).pipe(Effect.provide(withUsage({}))),
  )

  it.effect('isn’t asked of its endpoint while sessions say their windows, and is again once they have been quiet a while', () =>
    Effect.gen(function* () {
      let asked = 0
      const layer = withUsage({
        readEndpoint: async (sourceId, _account, now) =>
          sourceId === 'claude-oauth'
            ? (asked++,
              { kind: 'usage', stale: false, usage: { windows: [used(40)], source: 'endpoint', observedAt: now().toISOString() } })
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        yield* usage.heard(account!.id, 'claude-code', [used(35), { kind: 'weekly', usedPercent: 62, resetsAt: RESET }])
        yield* TestClock.adjust(Duration.minutes(14))
        const heard = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual([asked, heard.source, heard.windows.map((window) => window.usedPercent)], [0, 'acp_extension', [35, 62]])
        // A quarter of an hour without a word: no one is working on it, or its windows have barely moved, and the endpoint says.
        yield* TestClock.adjust(Duration.minutes(2))
        const read = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual([asked, read.source, read.windows.map((window) => window.usedPercent)], [1, 'endpoint', [40]])
        // A session says again, and the endpoint waits again.
        yield* usage.heard(account!.id, 'claude-code', [used(45)])
        yield* TestClock.adjust(Duration.minutes(5))
        assert.deepStrictEqual([asked, accountOf(yield* usage.now(true), 'claude-code').source], [1, 'acp_extension'])
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('is asked of its endpoint, though sessions said their windows lately, while its account is out of usage', () =>
    Effect.gen(function* () {
      let asked = 0
      const layer = withUsage({
        readEndpoint: async (sourceId, _account, now) =>
          sourceId === 'claude-oauth'
            ? (asked++, { kind: 'usage', stale: false, usage: { windows: [used(5)], source: 'endpoint', observedAt: now().toISOString() } })
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const sql = yield* SqlClient.SqlClient
        const [account] = yield* (yield* Accounts).of('claude-code')
        // With room, what a session said a minute ago stands.
        yield* usage.heard(account!.id, 'claude-code', [used(35)])
        yield* TestClock.adjust(Duration.minutes(1))
        assert.deepStrictEqual([asked, accountOf(yield* usage.now(true), 'claude-code').source], [0, 'acp_extension'])
        // Its window full: no session works on it to say the person reset it, and only the endpoint says so.
        yield* usage.heard(account!.id, 'claude-code', [used(100)])
        yield* TestClock.adjust(Duration.minutes(1))
        const reset = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual([asked, reset.source, reset.windows.map((window) => window.usedPercent)], [1, 'endpoint', [5]])
        // Said out of usage by a turn's error, its window not yet full as a session last said it: the endpoint too.
        yield* TestClock.adjust(Duration.minutes(1))
        yield* usage.heard(account!.id, 'claude-code', [used(90)])
        const principalId = yield* newId(Ids.principal)
        const at = new Date(yield* Clock.currentTimeMillis).toISOString()
        yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId: 'claude-code', accountId: account!.id, deviceId: (yield* Instance).deviceId, subjectHint: 'Fake', authMode: 'vendor_cli', observedAt: at })}`
        yield* sql`INSERT INTO account_statuses ${sql.insert({ id: yield* newId(Ids.accountStatus), principalId, state: 'limited', windows: JSON.stringify([{ kind: 'usage', resetsAt: RESET }]), source: 'error', observedAt: at })}`
        const limited = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual([asked, limited.source], [2, 'endpoint'])
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('tells what it read when asked again, so what waits for an account’s reset reads it at once', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const events = yield* (yield* Live).subscribe
      const told = yield* Effect.forkChild(
        events.pipe(
          Stream.filter((event) => event._tag === 'PlanUsage'),
          Stream.take(1),
          Stream.runCollect,
          Effect.timeoutOption(Duration.seconds(1)),
        ),
      )
      yield* usage.now(true)
      yield* TestClock.adjust(Duration.seconds(1))
      const heard = yield* Fiber.join(told)
      assert.isTrue(Option.isSome(heard))
      const [plan] = Option.getOrThrow(heard) as unknown as ReadonlyArray<{ _tag: 'PlanUsage'; usage: PlanUsageView }>
      assert.deepStrictEqual(
        accountOf(plan!.usage, 'codex').windows.map((window) => window.usedPercent),
        [40],
      )
    }).pipe(Effect.provide(Layer.fresh(withUsage({ readAgent: async () => read(used(40)) })))),
  )

  it.effect('reads the endpoint again for a window no session says, as a model’s own week, and says how old it is meanwhile', () =>
    Effect.gen(function* () {
      const opus = (usedPercent: number) => used(usedPercent, { kind: 'weekly', label: 'Opus', model: 'opus' })
      let asked = 0
      const layer = withUsage({
        readEndpoint: async (sourceId, _account, now) =>
          sourceId === 'claude-oauth'
            ? (asked++,
              {
                kind: 'usage',
                stale: false,
                usage: { windows: [used(10), opus(20 + asked)], source: 'endpoint', observedAt: now().toISOString() },
              })
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        const first = accountOf(yield* usage.now(true), 'claude-code')
        // Sessions say the plan's own windows every few minutes, never Opus's week.
        for (const minutes of [4, 4, 4, 2]) {
          yield* TestClock.adjust(Duration.minutes(minutes))
          yield* usage.heard(account!.id, 'claude-code', [used(30 + minutes)])
        }
        const heard = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual(
          [asked, heard.source, heard.windows.map((window) => [window.label, window.usedPercent]), heard.observedAt],
          [
            1,
            'acp_extension',
            [
              ['Opus', 21],
              [null, 32],
            ],
            first.observedAt,
          ],
        )
        // Opus's week is a quarter of an hour old, though sessions keep saying theirs: the endpoint is asked again for it.
        yield* TestClock.adjust(Duration.minutes(2))
        yield* usage.heard(account!.id, 'claude-code', [used(40)])
        const read = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual(
          [asked, read.windows.map((window) => [window.label, window.usedPercent]), read.observedAt],
          [
            2,
            [
              [null, 10],
              ['Opus', 22],
            ],
            new Date(Duration.toMillis(Duration.minutes(16))).toISOString(),
          ],
        )
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('reads the endpoint again for a window only it says once that window resets, though sessions keep saying theirs', () =>
    Effect.gen(function* () {
      // Opus's week resets five minutes in; the plan's own windows sessions say much later.
      const opusResets = new Date(Duration.toMillis(Duration.minutes(5))).toISOString()
      let asked = 0
      const layer = withUsage({
        readEndpoint: async (sourceId, _account, now) => {
          if (sourceId !== 'claude-oauth') return { kind: 'none' }
          asked++
          const resetsAt = asked === 1 ? opusResets : '2026-10-25T00:00:00.000Z'
          const opus = used(asked === 1 ? 90 : 0, { kind: 'weekly', label: 'Opus', model: 'opus', resetsAt })
          return { kind: 'usage', stale: false, usage: { windows: [used(10), opus], source: 'endpoint', observedAt: now().toISOString() } }
        },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        yield* usage.now(true)
        const opusOf = (view: PlanUsageView) =>
          accountOf(view, 'claude-code').windows.find((window) => window.label === 'Opus')?.usedPercent
        // A session says the plan's own windows each minute, never Opus's week: it isn't due before its reset.
        for (const _ of [1, 2, 3, 4]) {
          yield* TestClock.adjust(Duration.minutes(1))
          yield* usage.heard(account!.id, 'claude-code', [used(30)])
        }
        const before = opusOf(yield* usage.now(true))
        assert.deepStrictEqual([asked, before], [1, 90])
        // Past it, though the session's windows are a minute old, Opus's week is unknown: the endpoint is asked again for it.
        yield* TestClock.adjust(Duration.minutes(2))
        yield* usage.heard(account!.id, 'claude-code', [used(31)])
        const after = opusOf(yield* usage.now(true))
        assert.deepStrictEqual([asked, after], [2, 0])
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('keeps, of an answer the endpoint gave while a session said its windows, the windows the session didn’t say', () =>
    Effect.gen(function* () {
      let called!: () => void
      const asking = new Promise<void>((resolve) => (called = resolve))
      let reply!: () => void
      const answered = new Promise<void>((resolve) => (reply = resolve))
      const layer = withUsage({
        readEndpoint: async (sourceId, _account, now) => {
          if (sourceId !== 'claude-oauth') return { kind: 'none' }
          const observedAt = now().toISOString()
          called()
          await answered
          const windows = [used(10), used(20, { kind: 'weekly', label: 'Opus', model: 'opus' })]
          return { kind: 'usage', stale: false, usage: { windows, source: 'endpoint', observedAt } }
        },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        const reading = yield* Effect.forkChild(usage.now(true))
        yield* Effect.promise(() => asking)
        yield* TestClock.adjust(Duration.seconds(1))
        yield* usage.heard(account!.id, 'claude-code', [used(35)])
        yield* TestClock.adjust(Duration.seconds(1))
        reply()
        const view = accountOf(yield* Fiber.join(reading), 'claude-code')
        assert.deepStrictEqual(
          [view.source, view.windows.map((window) => [window.label, window.usedPercent])],
          [
            'acp_extension',
            [
              [null, 35],
              ['Opus', 20],
            ],
          ],
        )
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('keeps what a session said while the endpoint was asked, though the endpoint answers after it', () =>
    Effect.gen(function* () {
      const answers: ReadonlyArray<EndpointRead> = [
        { kind: 'usage', stale: false, usage: { windows: [used(10)], source: 'endpoint', observedAt: new Date(1000).toISOString() } },
        { kind: 'fault', fault: 'unreachable', message: 'The provider asked Althar to wait before reading again.' },
      ]
      for (const answer of answers) {
        let called!: () => void
        const asking = new Promise<void>((resolve) => (called = resolve))
        let reply!: (read: EndpointRead) => void
        const answered = new Promise<EndpointRead>((resolve) => (reply = resolve))
        const layer = withUsage({
          readEndpoint: async (sourceId) => (sourceId === 'claude-oauth' ? (called(), answered) : { kind: 'none' }),
        })
        yield* Effect.gen(function* () {
          const usage = yield* PlanUsage
          const [account] = yield* (yield* Accounts).of('claude-code')
          const reading = yield* Effect.forkChild(usage.now(true))
          yield* Effect.promise(() => asking)
          // A session says its windows while the endpoint is asked, and the endpoint answers a second later.
          yield* usage.heard(account!.id, 'claude-code', [used(35)])
          yield* TestClock.adjust(Duration.seconds(1))
          reply(answer)
          const view = accountOf(yield* Fiber.join(reading), 'claude-code')
          assert.deepStrictEqual(
            [view.source, view.windows.map((window) => window.usedPercent), view.fault],
            ['acp_extension', [35], null],
            answer.kind,
          )
        }).pipe(Effect.provide(layer))
      }
    }),
  )

  it.effect('keeps what a session said while the endpoint was asked each time the reader gives that answer again, as after a 429', () =>
    Effect.gen(function* () {
      let called!: () => void
      const asking = new Promise<void>((resolve) => (called = resolve))
      let reply!: () => void
      const answered = new Promise<void>((resolve) => (reply = resolve))
      const answers: Array<EndpointRead> = []
      // As the reader answers: its windows stamped when it asked; then a 429 with them as its last, and them again while it waits.
      const layer = withUsage({
        readEndpoint: async (sourceId, _account, now) => {
          if (sourceId !== 'claude-oauth') return { kind: 'none' }
          const next = answers.shift()
          if (next !== undefined) return next
          const usage = { windows: [used(10)], source: 'endpoint', observedAt: now().toISOString() } as const
          answers.push(
            { kind: 'fault', fault: 'unreachable', message: 'The provider asked Althar to wait before reading again.', last: usage },
            { kind: 'usage', stale: true, usage },
          )
          called()
          await answered
          return { kind: 'usage', stale: false, usage }
        },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        const reading = yield* Effect.forkChild(usage.now(true))
        yield* Effect.promise(() => asking)
        // A session says its windows a second after the endpoint is asked, and the endpoint answers a second after that.
        yield* TestClock.adjust(Duration.seconds(1))
        yield* usage.heard(account!.id, 'claude-code', [used(35)])
        yield* TestClock.adjust(Duration.seconds(1))
        reply()
        const views = [accountOf(yield* Fiber.join(reading), 'claude-code')]
        // No session says more for a quarter hour: the endpoint is asked again, and asks Althar to wait.
        yield* TestClock.adjust(Duration.minutes(16))
        views.push(accountOf(yield* usage.now(true), 'claude-code'))
        // Meanwhile the reader gives its last answer again, the one the session's windows were newer than.
        yield* TestClock.adjust(Duration.minutes(1))
        views.push(accountOf(yield* usage.now(true), 'claude-code'))
        assert.deepStrictEqual(
          views.map((view) => [view.source, view.windows.map((window) => window.usedPercent)]),
          [
            ['acp_extension', [35]],
            ['acp_extension', [35]],
            ['acp_extension', [35]],
          ],
        )
        assert.strictEqual(answers.length, 0)
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('keeps what a session said over an older answer from the endpoint, as the reader’s own from before it was asked to wait', () =>
    Effect.gen(function* () {
      const layer = withUsage({
        readEndpoint: async (sourceId) =>
          sourceId === 'claude-oauth'
            ? { kind: 'usage', stale: true, usage: { windows: [used(10)], source: 'endpoint', observedAt: new Date(0).toISOString() } }
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        yield* TestClock.adjust(Duration.minutes(1))
        yield* usage.heard(account!.id, 'claude-code', [used(35)])
        yield* TestClock.adjust(Duration.minutes(16))
        const view = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual([view.source, view.windows.map((window) => window.usedPercent), view.fault], ['acp_extension', [35], null])
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('names a window of one model apart from the plan’s own', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('claude-code')
      yield* usage.heard(account!.id, 'claude-code', [{ kind: 'weekly', usedPercent: 10 }])
      yield* usage.heard(account!.id, 'claude-code', [{ kind: 'weekly', label: 'Opus', usedPercent: 60 }])
      const windows = accountOf(yield* usage.now(true), 'claude-code').windows
      assert.deepStrictEqual(
        windows.map((window) => window.label),
        [null, 'Opus'],
      )
    }).pipe(Effect.provide(withUsage({}))),
  )
})

describe('a window as it resets, and what a restart reads back', () => {
  it.effect('leaves out a window whose reset has passed, in the view and in an account’s room: unknown, not all of its plan left', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const limits = yield* Limits
      const [account] = yield* (yield* Accounts).of('claude-code')
      // The test clock starts at 0: the five hours reset a second in, the week much later.
      yield* usage.heard(account!.id, 'claude-code', [
        used(95, { resetsAt: new Date(1000).toISOString() }),
        { kind: 'weekly', usedPercent: 46, resetsAt: RESET },
      ])
      const room = () => Effect.map(limits.room(account!.id), (found) => Option.map(found, (one) => [one.kind, one.leftPercent]))
      assert.deepStrictEqual(
        accountOf(yield* usage.now(true), 'claude-code').windows.map((window) => window.usedPercent),
        [95, 46],
      )
      assert.deepStrictEqual(yield* room(), Option.some(['five_hour', 5]))
      yield* TestClock.adjust(Duration.seconds(2))
      const after = accountOf(yield* usage.now(true), 'claude-code')
      assert.deepStrictEqual(after.windows, [{ kind: 'weekly', label: null, usedPercent: 46, resetsAt: RESET }])
      // The five hours reset: not a window to rely on, but said apart as last read, so it is not simply gone.
      assert.deepStrictEqual(
        (after.resetWindows ?? []).map((window) => [window.kind, window.usedPercent]),
        [['five_hour', 95]],
      )
      assert.deepStrictEqual(yield* room(), Option.some(['weekly', 54]))
    }).pipe(Effect.provide(withUsage({}))),
  )

  it.effect('sends each account only its own reset windows, where two accounts of an agent are in different states', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const accounts = yield* Accounts
      const [first] = yield* accounts.of('claude-code')
      const second = yield* accounts.add({ agentId: 'claude-code', name: 'Second' })
      // The first has its five hours reset and its week not; the second has nothing reset.
      yield* usage.heard(first!.id, 'claude-code', [
        used(95, { resetsAt: new Date(1000).toISOString() }),
        { kind: 'weekly', usedPercent: 46, resetsAt: RESET },
      ])
      yield* usage.heard(second.id, 'claude-code', [used(10, { resetsAt: RESET })])
      yield* TestClock.adjust(Duration.seconds(2))
      const view = yield* usage.now(false)
      const own = (id: string) => view.accounts.find((account) => account.accountId === id)!
      assert.deepStrictEqual(
        [
          (own(first!.id).resetWindows ?? []).map((window) => [window.kind, window.usedPercent]),
          own(first!.id).windows.map((window) => window.kind),
        ],
        [[['five_hour', 95]], ['weekly']],
      )
      assert.deepStrictEqual([own(second.id).resetWindows, own(second.id).windows.map((window) => window.kind)], [[], ['five_hour']])
    }).pipe(Effect.provide(withUsage({}))),
  )

  it.effect('says an account all of whose windows have reset since was read, with how old that reading is and why it is no newer', () =>
    Effect.gen(function* () {
      const layer = withUsage({
        readEndpoint: async (sourceId) =>
          sourceId === 'claude-oauth'
            ? { kind: 'fault', fault: 'unreachable', message: 'The provider asked Althar to wait before reading again.' }
            : { kind: 'none' },
      })
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('claude-code')
        yield* usage.heard(account!.id, 'claude-code', [
          used(95, { resetsAt: new Date(1000).toISOString() }),
          { kind: 'weekly', usedPercent: 46, resetsAt: new Date(2000).toISOString() },
        ])
        const before = accountOf(yield* usage.now(false), 'claude-code')
        assert.deepStrictEqual([before.windows.length, before.resetSince], [2, false])
        yield* TestClock.adjust(Duration.seconds(3))
        const view = accountOf(yield* usage.now(true), 'claude-code')
        assert.deepStrictEqual(
          [view.windows, view.resetSince, view.observedAt, view.fault?.message],
          [[], true, new Date(0).toISOString(), 'The provider asked Althar to wait before reading again.'],
        )
        assert.deepStrictEqual(
          [(before.resetWindows ?? []).length, (view.resetWindows ?? []).map((window) => window.kind)],
          [0, ['five_hour', 'weekly']],
        )
      }).pipe(Effect.provide(layer))
    }),
  )

  it.effect('keeps what it last read in the store, which is all a restart reads back', () =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('claude-code')
      yield* usage.heard(account!.id, 'claude-code', [used(80)])
      const [kept] = yield* sql<{
        source: string
        windows: string
      }>`SELECT source, windows FROM plan_usage_readings WHERE account_id = ${account!.id}`
      assert.strictEqual(kept?.source, 'acp_extension')
      // Each window with when it was read, as an account's may be read at different times.
      assert.deepStrictEqual(JSON.parse(kept?.windows ?? '[]'), [{ ...used(80), observedAt: new Date(0).toISOString() }])
    }).pipe(Effect.provide(withUsage({}))),
  )
})

describe('OpenCode’s accounts, by their own sign-ins', () => {
  const openCode = (view: PlanUsageView) => accountOf(view, 'opencode')

  it.effect('does not let a superseded listing replace the newer account classification', () => {
    let release!: () => void
    const waiting = new Promise<void>((resolve) => (release = resolve))
    let listings = 0
    const layer = withUsage({
      readCredentials: async () => {
        if (++listings === 1) {
          await waiting
          return credentials(['openai', 'plan'])
        }
        return credentials(['openai', 'key'])
      },
    })
    return onTestClock(
      Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('opencode')
        const first = yield* Effect.forkChild(usage.refresh([account!.id], true))
        yield* until(
          Effect.sync(() => listings),
          (count) => count === 1,
        )
        yield* usage.refresh([account!.id], true)
        assert.strictEqual((yield* usage.paidBy(account!.id))?.paidBy, 'key')
        release()
        yield* Fiber.join(first)
        assert.strictEqual((yield* usage.paidBy(account!.id))?.paidBy, 'key')
      }).pipe(Effect.ensuring(Effect.sync(() => release())), Effect.provide(layer)),
    )
  })

  it.effect('does not let an older Go limit answer restore a forgotten classification', () => {
    let release!: () => void
    const waiting = new Promise<void>((resolve) => (release = resolve))
    let listings = 0
    let limits = 0
    const layer = withUsage({
      readCredentials: async () => (++listings === 1 ? credentials(['opencode-go', 'plan']) : credentials(['openai', 'key'])),
      readGoUsage: async () => {
        limits++
        await waiting
        return read(used(100))
      },
    })
    return onTestClock(
      Effect.gen(function* () {
        const usage = yield* PlanUsage
        const [account] = yield* (yield* Accounts).of('opencode')
        const first = yield* Effect.forkChild(usage.refresh([account!.id], true))
        yield* until(
          Effect.sync(() => limits),
          (count) => count === 1,
        )
        yield* (yield* SignIns).forget('opencode')
        yield* usage.refresh([account!.id], true)
        assert.strictEqual((yield* usage.paidBy(account!.id))?.paidBy, 'key')
        release()
        yield* Fiber.join(first)
        assert.strictEqual((yield* usage.paidBy(account!.id))?.paidBy, 'key')
      }).pipe(Effect.ensuring(Effect.sync(() => release())), Effect.provide(layer)),
    )
  })

  it.effect('are keys, with no fault, when every sign-in is a key', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.strictEqual(view.paidBy, 'key')
      assert.isNull(view.fault)
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['openai', 'key'], ['openrouter', 'key']) }))),
  )

  it.effect('are a fault, not a key, when the listing fails', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.strictEqual(view.fault?.kind, 'cannot_classify')
    }).pipe(
      Effect.provide(withUsage({ readCredentials: async () => ({ kind: 'failed', message: 'OpenCode would not list its sign-ins.' }) })),
    ),
  )

  it.effect('tries a failed explicit listing again instead of returning to the old cached classification', () => {
    let listings = 0
    const layer = withUsage({
      readCredentials: async () => (++listings === 2 ? { kind: 'failed', message: 'Listing failed.' } : credentials(['openai', 'key'])),
    })
    return onTestClock(
      Effect.gen(function* () {
        const usage = yield* PlanUsage
        yield* usage.now(true)
        yield* TestClock.adjust(Duration.minutes(5))
        assert.strictEqual(openCode(yield* usage.now(true)).fault?.kind, 'cannot_classify')
        yield* TestClock.adjust(Duration.minutes(5))
        yield* usage.now()
        yield* until(
          Effect.sync(() => listings),
          (count) => count === 3,
        )
      }).pipe(Effect.provide(layer)),
    )
  })

  it.effect('are a fault for a sign-in whose method it cannot classify', () =>
    Effect.gen(function* () {
      assert.strictEqual(openCode(yield* (yield* PlanUsage).now(true)).fault?.kind, 'cannot_classify')
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['openai', 'unknown']) }))),
  )

  it.effect('are not listed on OpenCode 1, whose `auth list` has no such flags, and say it can’t tell plans from keys', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.strictEqual(view.fault?.kind, 'cannot_classify')
      assert.include(view.fault?.message ?? '', ' 1 can’t tell plans from API keys')
    }).pipe(
      Effect.provide(
        withUsage({
          readVersion: async () => '1.19.0',
          readCredentials: async () => assert.fail('OpenCode 1 is not asked for its listing'),
        }),
      ),
    ),
  )

  it.effect('are not listed where the agent’s version is not known, and say so', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.strictEqual(view.fault?.kind, 'cannot_classify')
      assert.include(view.fault?.message ?? '', 'couldn’t tell which version')
    }).pipe(
      Effect.provide(
        withUsage({
          readVersion: async () => null,
          readCredentials: async () => assert.fail('an OpenCode of unknown version is not asked for its listing'),
        }),
      ),
    ),
  )

  it.effect('are a plan with no reading for a ChatGPT sign-in, and say why, calmly rather than as a fault', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.strictEqual(view.paidBy, 'plan')
      assert.isNull(view.fault)
      assert.include(view.noReading ?? '', 'its own database')
      assert.deepStrictEqual(view.windows, [])
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['openai', 'plan']) }))),
  )

  it.effect('say why for every plan provider with no reading', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepStrictEqual([view.fault, view.noReading?.includes('GitHub Copilot')], [null, true])
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['github-copilot', 'plan']) }))),
  )

  it.effect('are a fault for a plan provider that has no pair at all', () =>
    Effect.gen(function* () {
      assert.strictEqual(openCode(yield* (yield* PlanUsage).now(true)).fault?.kind, 'cannot_classify')
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['brand-new-plan', 'plan']) }))),
  )
})

describe('OpenCode Go, a plan with limits on an OpenCode account', () => {
  const openCode = (view: PlanUsageView) => accountOf(view, 'opencode')
  const go = (...windows: UsageWindow[]): UsageRead => ({
    kind: 'usage',
    usage: { windows, source: 'agent', observedAt: NOW, plan: 'OpenCode Go' },
  })
  const goAndZen = async () => credentials(['opencode-go', 'plan'], ['opencode', 'key'])

  it.effect('does not list an unclassified idle account on its first timer tick, but reads a reported limit', () => {
    let listings = 0
    let reads = 0
    const layer = withUsage(
      { readCredentials: async () => (listings++, goAndZen()), readGoUsage: async () => (reads++, go(used(20))) },
      { every: Duration.minutes(5) },
    )
    return onTestClock(
      Effect.gen(function* () {
        yield* PlanUsage
        const tick = Effect.gen(function* () {
          const events = yield* (yield* Live).subscribe
          const told = yield* Effect.forkChild(
            events.pipe(
              Stream.filter((event) => event._tag === 'PlanUsage'),
              Stream.take(1),
              Stream.runCollect,
            ),
          )
          yield* TestClock.adjust(Duration.minutes(5))
          yield* Fiber.join(told)
        })
        yield* tick
        assert.deepStrictEqual([listings, reads], [0, 0])
        const sql = yield* SqlClient.SqlClient
        const [account] = yield* (yield* Accounts).of('opencode')
        assert.isUndefined(yield* (yield* SignIns).cached(account!))
        const principalId = yield* newId(Ids.principal)
        const at = new Date(yield* Clock.currentTimeMillis).toISOString()
        yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId: 'opencode', accountId: account!.id, deviceId: (yield* Instance).deviceId, subjectHint: 'Fake', authMode: 'vendor_cli', observedAt: at })}`
        yield* sql`INSERT INTO account_statuses ${sql.insert({ id: yield* newId(Ids.accountStatus), principalId, state: 'limited', windows: JSON.stringify([{ kind: 'usage', resetsAt: RESET }]), source: 'error', observedAt: at })}`
        yield* tick
        assert.deepStrictEqual([listings, reads], [1, 1])
      }).pipe(Effect.provide(layer)),
    )
  })

  it.effect('leaves an idle Go account alone on the timer, but polls it when a limit is waiting', () => {
    let reads = 0
    let listings = 0
    const layer = withUsage(
      { readCredentials: async () => (listings++, goAndZen()), readGoUsage: async () => (reads++, go(used(20))) },
      { every: Duration.minutes(5) },
    )
    return onTestClock(
      Effect.gen(function* () {
        const usage = yield* PlanUsage
        yield* usage.now(true)
        assert.strictEqual(reads, 1)
        const tick = Effect.gen(function* () {
          const events = yield* (yield* Live).subscribe
          const told = yield* Effect.forkChild(
            events.pipe(
              Stream.filter((event) => event._tag === 'PlanUsage'),
              Stream.take(1),
              Stream.runCollect,
            ),
          )
          yield* TestClock.adjust(Duration.minutes(5))
          yield* Fiber.join(told)
        })
        yield* tick
        assert.strictEqual(reads, 1)
        const sql = yield* SqlClient.SqlClient
        const [account] = yield* (yield* Accounts).of('opencode')
        const { project, task: created } = yield* task('OpenCode in use')
        const sessionId = yield* newId(Ids.providerSession)
        const turnId = yield* newId(Ids.turnDelivery)
        const started = new Date(yield* Clock.currentTimeMillis).toISOString()
        yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: project.projectId, threadId: created.threadId, agentId: 'opencode', accountId: account!.id, state: 'active', startedAt: started })}`
        yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: project.projectId, threadId: created.threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'pending', requestedAt: started })}`
        yield* tick
        assert.strictEqual(reads, 2)
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${started} WHERE id = ${turnId}`
        yield* usage.heard(account!.id, 'opencode', [used(100)])
        yield* TestClock.adjust(Duration.seconds(1))
        yield* tick
        assert.strictEqual(reads, 3)
        const principalId = yield* newId(Ids.principal)
        const at = new Date(yield* Clock.currentTimeMillis).toISOString()
        yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId: 'opencode', accountId: account!.id, deviceId: (yield* Instance).deviceId, subjectHint: 'Fake', authMode: 'vendor_cli', observedAt: at })}`
        yield* sql`INSERT INTO account_statuses ${sql.insert({ id: yield* newId(Ids.accountStatus), principalId, state: 'limited', windows: JSON.stringify([{ kind: 'usage', resetsAt: RESET }]), source: 'error', observedAt: at })}`
        yield* tick
        assert.strictEqual(reads, 4)
        yield* sql`UPDATE account_statuses SET state = 'ok' WHERE principal_id = ${principalId}`
        yield* (yield* SignIns).forget('opencode')
        yield* tick
        assert.deepStrictEqual([listings, reads], [1, 4])
        yield* usage.refresh([account!.id], true)
        assert.deepStrictEqual([listings, reads], [2, 5])
      }).pipe(Effect.provide(layer)),
    )
  })

  it.effect('reuses the listing on background reads, still reads Go, and lists again when the connection is forgotten or refreshed', () => {
    let listings = 0
    let limits = 0
    const layer = withUsage({
      readCredentials: async () => (listings++, credentials(['opencode-go', 'plan'], ['opencode', 'key'])),
      readGoUsage: async () => (limits++, go(used(20))),
    })
    return onTestClock(
      Effect.gen(function* () {
        const usage = yield* PlanUsage
        yield* usage.now(true)
        assert.deepStrictEqual([listings, limits], [1, 1])
        yield* TestClock.adjust(Duration.minutes(5))
        yield* usage.now()
        yield* until(
          Effect.sync(() => limits),
          (count) => count === 2,
        )
        assert.strictEqual(listings, 1)
        const [account] = yield* (yield* Accounts).of('opencode')
        yield* usage.refresh([account!.id], true)
        assert.deepStrictEqual([listings, limits], [1, 3])
        yield* (yield* SignIns).forget('opencode')
        yield* TestClock.adjust(Duration.minutes(5))
        yield* usage.now()
        yield* until(
          Effect.sync(() => limits),
          (count) => count === 4,
        )
        assert.strictEqual(listings, 2)
        yield* TestClock.adjust(Duration.minutes(5))
        yield* usage.now(true)
        assert.deepStrictEqual([listings, limits], [3, 5])
      }).pipe(Effect.provide(layer)),
    )
  })

  it.effect('shows Go’s rolling five hours, week and month, read through its OpenCode Console sign-in', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepInclude(view, { paidBy: 'plan', plan: 'OpenCode Go', source: 'agent', fault: null, noReading: null })
      assert.deepStrictEqual(
        view.windows.map((window) => [window.kind, window.usedPercent]),
        [
          ['five_hour', 20],
          ['weekly', 96],
          ['monthly', 40],
        ],
      )
    }).pipe(
      Effect.provide(
        withUsage({
          readCredentials: goAndZen,
          readGoUsage: async () =>
            go(
              used(20),
              used(96, { kind: 'weekly', resetsAt: '2026-10-19T00:00:00.000Z' }),
              used(40, { kind: 'monthly', resetsAt: '2026-11-01T00:00:00.000Z' }),
            ),
        }),
      ),
    ),
  )

  it.effect('steers by Go’s tightest window, so list_models says it is nearly out', () =>
    Effect.gen(function* () {
      yield* (yield* PlanUsage).now(true)
      const [account] = yield* (yield* Accounts).of('opencode')
      const room = yield* (yield* Limits).room(account!.id, 'opencode-go/glm-5.3')
      assert.deepInclude(Option.getOrThrow(room), { leftPercent: 4, kind: 'weekly' })
    }).pipe(
      Effect.provide(
        withUsage({
          readCredentials: goAndZen,
          readGoUsage: async () => go(used(20), used(96, { kind: 'weekly', resetsAt: '2026-10-19T00:00:00.000Z' })),
        }),
      ),
    ),
  )

  it.effect('is connected, unread, with only Go’s key: OpenCode reads its usage through a Console sign-in', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepInclude(view, { paidBy: 'plan', plan: 'OpenCode Go', fault: null })
      assert.include(view.noReading ?? '', 'OpenCode Console')
      assert.deepStrictEqual(view.windows, [])
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['opencode-go', 'plan']) }))),
  )

  it.effect('forgets Go’s reading once it is connected without the Console sign-in it is read through, so it no longer steers', () => {
    let answer = go(used(20), used(96, { kind: 'weekly', resetsAt: '2026-10-19T00:00:00.000Z' }))
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      const limits = yield* Limits
      yield* usage.now(true)
      const [account] = yield* (yield* Accounts).of('opencode')
      assert.deepInclude(Option.getOrThrow(yield* limits.room(account!.id)), { leftPercent: 4 })
      answer = { kind: 'none' }
      const view = openCode(yield* usage.now(true))
      assert.deepInclude(view, { paidBy: 'plan', plan: 'OpenCode Go', fault: null, windows: [] })
      assert.include(view.noReading ?? '', 'OpenCode Console')
      assert.isTrue(Option.isNone(yield* limits.room(account!.id)))
    }).pipe(Effect.provide(withUsage({ readCredentials: goAndZen, readGoUsage: async () => answer })))
  })

  it.effect('says why where OpenCode couldn’t read Go’s usage', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepInclude(view, { paidBy: 'plan', plan: 'OpenCode Go' })
      // In a short line of Althar's own: OpenCode's own words go to the log.
      assert.deepStrictEqual(view.fault, { kind: 'unreachable', message: 'No reply. Tries again soon.' })
      // Never read before: why is all it has to show, so its row still says Go is there.
      assert.strictEqual(view.noReading, 'No reply. Tries again soon.')
    }).pipe(
      Effect.provide(
        withUsage({
          readCredentials: goAndZen,
          readGoUsage: async () => ({ kind: 'failed', message: 'OpenCode couldn’t read Go’s usage: timed out.' }),
        }),
      ),
    ),
  )

  it.effect('leaves Zen per use, and doesn’t ask for Go where nothing could have it', () =>
    Effect.gen(function* () {
      assert.strictEqual(openCode(yield* (yield* PlanUsage).now(true)).paidBy, 'key')
    }).pipe(
      Effect.provide(
        withUsage({
          readCredentials: async () => credentials(['openai', 'key']),
          readGoUsage: async () => assert.fail('an account with neither Go nor Zen is not asked for Go'),
        }),
      ),
    ),
  )

  it.effect('leaves a Zen sign-in with no Go per use', () =>
    Effect.gen(function* () {
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepInclude(view, { paidBy: 'key', fault: null, noReading: null })
    }).pipe(Effect.provide(withUsage({ readCredentials: async () => credentials(['opencode', 'key']) }))),
  )

  /** OpenCode whose models each go through a provider of their own, as the registry has it, and a turn on Go's ended as given. */
  const refusing = (usage: Parameters<typeof withUsage>[0]) => {
    const layer = Queries.layer.pipe(
      Layer.provideMerge(
        withUsage(usage, {
          agents: Layer.effect(
            Agents,
            Effect.gen(function* () {
              const all = yield* Agents
              const opencode = yield* all.get('opencode')
              const providers = {
                read: () => [],
                of: registry.opencode.signIn.providers!.of,
                name: (id: string) => registry.opencode.signIn.providers?.name?.(id),
              }
              const definition = { ...opencode.definition, signIn: { ...opencode.definition.signIn, providers } }
              return Agents.of({ list: [{ ...opencode, definition }], get: (agentId) => all.get(agentId) })
            }).pipe(Effect.orDie),
          ).pipe(Layer.provide(fakeAgents())),
        }),
      ),
    )
    const turnOnGo = Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task('Ask OpenCode Go')
      const [account] = yield* (yield* Accounts).of('opencode')
      const sessionId = yield* newId(Ids.providerSession)
      yield* sql`INSERT INTO provider_sessions ${sql.insert({
        id: sessionId,
        projectId: project.projectId,
        threadId: created.threadId,
        agentId: 'opencode',
        accountId: account!.id,
        state: 'active',
        startedAt: NOW,
      })}`
      return (state: 'completed' | 'failed', errorClass: string | null, endedAt: string) =>
        Effect.gen(function* () {
          yield* sql`INSERT INTO turn_deliveries ${sql.insert({
            id: yield* newId(Ids.turnDelivery),
            projectId: project.projectId,
            threadId: created.threadId,
            providerSessionId: sessionId,
            controllerGeneration: 1,
            state,
            origin: 'person',
            model: 'opencode-go/glm-5.3',
            errorClass,
            endedAt,
            requestedAt: endedAt,
          })}`
        })
    })
    return { layer, turnOnGo }
  }

  it.live('needs signing in again where Go refused its key lately, and not once a later turn on it went through', () => {
    // On the live clock: a reset that hasn't passed.
    const { layer, turnOnGo } = refusing({
      readCredentials: goAndZen,
      readGoUsage: async () => go(used(20, { resetsAt: isoAfter(24 * 3_600_000) })),
    })
    return Effect.gen(function* () {
      const turn = yield* turnOnGo
      yield* turn('failed', 'auth_required', '2026-10-15T11:00:00.000Z')
      const refused = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepStrictEqual(refused.fault, { kind: 'sign_in_again', message: 'OpenCode Go needs signing in again.' })
      // Its numbers stay, as a signed-out account's do; the window says it runs nothing.
      assert.strictEqual(refused.windows.length, 1)
      yield* turn('completed', null, '2026-10-15T11:30:00.000Z')
      assert.isNull(openCode(yield* (yield* PlanUsage).now(true)).fault)
    }).pipe(Effect.provide(layer))
  })

  it.live('needs signing in again where Go refused its key and the key is gone from the listing, Zen alone left', () => {
    const { layer, turnOnGo } = refusing({ readCredentials: async () => credentials(['opencode', 'key']) })
    return Effect.gen(function* () {
      const turn = yield* turnOnGo
      yield* turn('failed', 'auth_required', '2026-10-15T11:00:00.000Z')
      const view = openCode(yield* (yield* PlanUsage).now(true))
      assert.deepInclude(view, { plan: 'OpenCode Go', paidBy: 'plan' })
      assert.deepStrictEqual(view.fault, { kind: 'sign_in_again', message: 'OpenCode Go needs signing in again.' })
      // Settings names it as the person knows it, not by OpenCode's id.
      const [account] = yield* (yield* Accounts).of('opencode')
      const signIns = yield* SignIns
      const rows = yield* signIns.providers(account!, yield* signIns.account(account!))
      assert.deepStrictEqual(
        rows?.map((row) => row.name),
        ['OpenCode Go'],
      )
    }).pipe(Effect.provide(layer))
  })
})

describe('an account whose sign-in ends or changes', () => {
  const kept = (accountId: string) =>
    Effect.flatMap(
      SqlClient.SqlClient,
      (sql) => sql<{ windows: string }>`SELECT windows FROM plan_usage_readings WHERE account_id = ${accountId}`,
    )

  it.effect('drops its numbers here and in the store, and leaves the agent’s other account as it was', () =>
    Effect.gen(function* () {
      const accounts = yield* Accounts
      const work = yield* accounts.add({ agentId: 'codex', name: 'Work' })
      const usage = yield* PlanUsage
      yield* usage.now(true)
      const [first] = yield* accounts.of('codex')
      yield* usage.forget(work.id)
      assert.deepStrictEqual([(yield* kept(work.id)).length, (yield* kept(first!.id)).length], [0, 1])
      // Shown without reading again: the other's are still there.
      const events = yield* (yield* Live).subscribe
      yield* usage.retell
      const [told] = (yield* events.pipe(
        Stream.filter((event) => event._tag === 'PlanUsage'),
        Stream.take(1),
        Stream.runCollect,
      )) as ReadonlyArray<{ _tag: 'PlanUsage'; usage: PlanUsageView }>
      const windows = (id: string) => told!.usage.accounts.find((account) => account.accountId === id)?.windows.length
      assert.deepStrictEqual([windows(work.id), windows(first!.id)], [0, 1])
    }).pipe(Effect.provide(withUsage({ readAgent: async () => read(used(40)) }))),
  )

  it.effect('never shows what a read asked before the change answers after it', () => {
    let release!: () => void
    const answered = new Promise<void>((resolve) => (release = resolve))
    let began!: () => void
    const begun = new Promise<void>((resolve) => (began = resolve))
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('codex')
      const reading = yield* Effect.forkChild(usage.now(true))
      yield* Effect.promise(() => begun)
      yield* usage.forget(account!.id)
      release()
      const view = accountOf(yield* Fiber.join(reading), 'codex')
      assert.deepStrictEqual([view.windows, view.fault?.kind], [[], 'no_data_yet'])
      assert.lengthOf(yield* kept(account!.id), 0)
    }).pipe(Effect.provide(withUsage({ readAgent: async () => (began(), await answered, read(used(40))) })))
  })

  it.effect('drops what a session started on the sign-in before says of it, however late, and takes what one started since says', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('claude-code')
      const windows = Effect.map(usage.now(), (view) => accountOf(view, 'claude-code').windows.map((window) => window.usedPercent))
      const { run: then } = yield* readClock
      const before = yield* usage.signInNow(account!.id)
      const week = [used(70, { kind: 'weekly', resetsAt: isoAfter(3 * 86_400_000) })]
      yield* usage.heard(account!.id, 'claude-code', week, before)
      assert.deepStrictEqual(yield* then(windows), [70])
      // Signed in again, as someone else for all Althar knows: the old session's next answer was on its way.
      yield* usage.forget(account!.id)
      yield* usage.heard(account!.id, 'claude-code', week, before)
      assert.deepStrictEqual([yield* then(windows), yield* kept(account!.id)], [[], []])
      yield* usage.heard(account!.id, 'claude-code', [{ ...week[0]!, usedPercent: 5 }], yield* usage.signInNow(account!.id))
      assert.deepStrictEqual(yield* then(windows), [5])
    }).pipe(Effect.provide(Layer.fresh(withUsage({ readEndpoint: async () => ({ kind: 'none' }) })))),
  )

  it.effect('signed out by itself, keeps after a restart that its plan was read here, and none of its numbers', () =>
    Effect.gen(function* () {
      const database = join(mkdtempSync(join(tmpdir(), 'althar-usage-')), 'althar.sqlite')
      let answer: UsageRead = read(used(30))
      const layer = () => Layer.fresh(withUsage({ readAgent: async () => answer }, { database }))
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        yield* usage.now(true)
        answer = { kind: 'failed', message: 'Not signed in with ChatGPT.' }
        yield* usage.now(true)
        const [account] = yield* (yield* Accounts).of('codex')
        assert.deepStrictEqual(yield* kept(account!.id), [{ windows: '[]' }])
      }).pipe(Effect.provide(layer()))
      const view = yield* Effect.gen(function* () {
        return accountOf(yield* (yield* PlanUsage).now(true), 'codex')
      }).pipe(Effect.provide(layer()))
      assert.deepStrictEqual([view.windows, view.fault?.kind, view.lapsed], [[], 'sign_in_again', true])
    }),
  )

  it.effect('is not said to have lapsed where nothing was ever read of it', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'codex')
      assert.deepStrictEqual([view.fault?.kind, view.lapsed, view.limit], ['sign_in_again', undefined, undefined])
    }).pipe(Effect.provide(withUsage({}, { signedOut: ['codex'] }))),
  )
})

describe('an account a turn found out of usage', () => {
  /** What a turn that reached its account's limit leaves in the record, with the reset it named, or none. */
  const ranOut = (agentId: string, resetsAt?: string, provider?: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const [account] = yield* (yield* Accounts).of(agentId)
      const principalId = yield* newId(Ids.principal)
      const observedAt = new Date(yield* Clock.currentTimeMillis).toISOString()
      yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId, accountId: account!.id, deviceId: (yield* Instance).deviceId, subjectHint: 'test', authMode: 'vendor_cli', observedAt })}`
      yield* sql`INSERT INTO account_statuses ${sql.insert({
        id: yield* newId(Ids.accountStatus),
        principalId,
        state: 'limited',
        windows: JSON.stringify([
          { kind: 'usage', ...(resetsAt === undefined ? {} : { resetsAt }), ...(provider === undefined ? {} : { provider }) },
        ]),
        source: 'error',
        observedAt,
      })}`
      return account!
    })
  const at = (hours: number) => new Date(hours * 3_600_000).toISOString()

  it.effect('says so until its reset, though nothing reads its usage, and no longer once it has passed', () =>
    Effect.gen(function* () {
      yield* ranOut('opencode', at(72))
      const usage = yield* PlanUsage
      const { run: then, advance: pass } = yield* readClock
      const view = accountOf(yield* then(usage.now(true)), 'opencode')
      assert.deepStrictEqual([view.limit, view.windows], [{ resetsAt: at(72), checksAt: at(72) }, []])
      // The agent's others are as they were.
      assert.isUndefined(accountOf(yield* then(usage.now()), 'codex').limit)
      yield* pass(Duration.hours(73))
      assert.isUndefined(accountOf(yield* then(usage.now(true)), 'opencode').limit)
    }).pipe(Effect.provide(Layer.fresh(withUsage({ readCredentials: async () => credentials(['openai', 'key']) })))),
  )

  it.effect('says that its reset isn’t known, and when it is tried again, rather than a reset of Althar’s own making', () =>
    Effect.gen(function* () {
      yield* ranOut('opencode')
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'opencode')
      assert.isNull(view.limit?.resetsAt)
      assert.isAbove(Date.parse(view.limit!.checksAt), 0)
    }).pipe(Effect.provide(Layer.fresh(withUsage({ readCredentials: async () => credentials(['openai', 'key']) })))),
  )

  /** OpenCode as the registry has it: each of its models through a provider, OpenCode Go alone a plan its reading is of. */
  const throughProviders = Layer.effect(
    Agents,
    Effect.gen(function* () {
      const { list } = yield* Agents
      const providers = registry.opencode.signIn.providers!
      const changed = list.map((entry) =>
        entry.definition.id === 'opencode'
          ? {
              ...entry,
              definition: {
                ...entry.definition,
                signIn: {
                  ...entry.definition.signIn,
                  providers: { ...providers, read: () => [{ id: 'openai', name: 'ChatGPT', connections: 'a' }] },
                },
              },
            }
          : entry,
      )
      return Agents.of({ list: changed, get: (id) => Effect.succeed(changed.find((entry) => entry.definition.id === id)!) })
    }),
  ).pipe(Layer.provide(fakeAgents()))
  /** A turn on the account that completed on the model. */
  const completed = (accountId: string, model: string) =>
    Effect.gen(function* () {
      const sql = yield* SqlClient.SqlClient
      const { project, task: created } = yield* task('OpenCode at work')
      const id = yield* newId(Ids.providerSession)
      const now = new Date((yield* Clock.currentTimeMillis) + 1000).toISOString()
      const of = { projectId: project.projectId, threadId: created.threadId }
      yield* sql`INSERT INTO provider_sessions ${sql.insert({ ...of, id, agentId: 'opencode', accountId, state: 'completed', startedAt: now, endedAt: now })}`
      yield* sql`INSERT INTO turn_deliveries ${sql.insert({ ...of, id: yield* newId(Ids.turnDelivery), providerSessionId: id, controllerGeneration: 1, state: 'completed', model, requestedAt: now, endedAt: now })}`
    })
  const goWith = (usedPercent: number, observedAt: string): UsageRead => ({
    kind: 'usage',
    usage: { windows: [used(usedPercent, { resetsAt: at(48) })], source: 'agent', observedAt, plan: 'OpenCode Go' },
  })

  it.effect('says whose limit it is where the agent reaches several: a healthy provider neither hides another’s nor takes it', () => {
    let left = 20
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      const { run: then, advance: pass } = yield* readClock
      const now = Effect.map(then(usage.now(true)), (view) => accountOf(view, 'opencode'))
      const chatGpt = [{ provider: 'ChatGPT', resetsAt: at(72), checksAt: at(72) }]
      const account = yield* ranOut('opencode', at(72), 'openai')
      // Work is placed by the same: until when it is out for each provider's model, and where the model isn't known.
      const limits = yield* Limits
      const outFor = Effect.forEach(['openai/gpt-6.2-sol', 'opencode-go/glm-5.3', 'opencode/zen', null], (model) =>
        Effect.map(then(limits.outAccount(account.id, { model })), (out) => Option.getOrNull(out)?.until ?? null),
      )
      // OpenCode Go read with room since, and a turn on it done: ChatGPT's is still out, and Go isn't.
      yield* then(completed(account.id, 'opencode-go/glm-5.3'))
      const one = yield* now
      assert.deepStrictEqual([one.plan, one.limit, one.otherLimits, one.windows.length], ['OpenCode Go', undefined, chatGpt, 1])
      assert.deepStrictEqual(yield* outFor, [at(72), null, null, at(72)])
      // Go out too, later: each said, neither for the other.
      left = 100
      yield* pass(Duration.hours(1))
      yield* then(ranOut('opencode', at(48), 'opencode-go'))
      const both = yield* now
      assert.deepStrictEqual([both.limit, both.otherLimits], [{ resetsAt: at(48), checksAt: at(48) }, chatGpt])
      assert.deepStrictEqual(yield* outFor, [at(72), at(48), null, at(72)])
      // Seen to work, ChatGPT is back, and Go as it was.
      yield* then(completed(account.id, 'openai/gpt-6.2-sol'))
      const last = yield* now
      assert.deepStrictEqual([last.limit?.resetsAt, last.otherLimits], [at(48), undefined])
      assert.deepStrictEqual(yield* outFor, [null, at(48), null, at(48)])
    }).pipe(
      Effect.provide(
        Layer.fresh(
          withUsage(
            {
              readCredentials: async () => credentials(['opencode-go', 'plan'], ['openai', 'plan']),
              readGoUsage: async () => goWith(left, at(1)),
            },
            { agents: throughProviders },
          ),
        ),
      ),
    )
  })

  it.effect('is out itself where every provider it is signed in to is', () =>
    Effect.gen(function* () {
      yield* ranOut('opencode', at(72), 'openai')
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'opencode')
      assert.deepStrictEqual([view.limit, view.otherLimits], [{ resetsAt: at(72), checksAt: at(72) }, undefined])
    }).pipe(
      Effect.provide(
        Layer.fresh(withUsage({ readCredentials: async () => credentials(['openai', 'plan']) }, { agents: throughProviders })),
      ),
    ),
  )

  /** Junie beside the fakes, its status as it ships: it can't say whether it is signed in. */
  const withJunie = Layer.effect(
    Agents,
    Effect.gen(function* () {
      const all = yield* Agents
      const junie = yield* all.get('junie')
      const unsaid = { ...junie, definition: { ...junie.definition, signIn: { ...junie.definition.signIn, read: () => undefined } } }
      return Agents.of({ list: [...all.list, unsaid], get: (id) => (id === 'junie' ? Effect.succeed(unsaid) : all.get(id)) })
    }).pipe(Effect.orDie),
  ).pipe(Layer.provide(fakeAgents()))

  it.effect('is no longer out once another sign-in takes its place, though nothing reads its usage to say so', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const limits = yield* Limits
      // Junie: no usage read, no reset given, and no status that says whether it is signed in.
      const out = (accountId: string) =>
        Effect.map(Effect.zip(usage.now(true), limits.outAccount(accountId)), ([view, marked]) => [
          accountOf(view, 'junie').limit !== undefined,
          Option.isSome(marked),
        ])
      const account = yield* ranOut('junie')
      assert.deepStrictEqual(yield* out(account.id), [true, true])
      // Signed in again in Terminal, where nothing says it changed: tried on the person's word.
      yield* usage.forget(account.id, 'signing_in')
      assert.deepStrictEqual(yield* out(account.id), [false, false])
      yield* ranOut('junie', at(72))
      yield* usage.forget(account.id)
      assert.deepStrictEqual(yield* out(account.id), [false, false])
      // One its agent says is still signed in stays out while the person only opened Terminal.
      const codex = yield* ranOut('codex', at(72))
      yield* usage.now(true)
      yield* usage.forget(codex.id, 'signing_in')
      assert.isTrue(Option.isSome(yield* limits.outAccount(codex.id)))
    }).pipe(Effect.provide(Layer.fresh(withUsage({ readAgent: async () => read(used(100)) }, { agents: withJunie })))),
  )

  it.effect('says nothing of it for an account that is signed out: that is what to put right', () =>
    Effect.gen(function* () {
      yield* ranOut('codex', at(72))
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'codex')
      assert.deepStrictEqual([view.fault?.kind, view.limit], ['sign_in_again', undefined])
    }).pipe(Effect.provide(Layer.fresh(withUsage({}, { signedOut: ['codex'] })))),
  )
})

describe('the agents run over ACP', () => {
  /* One such agent alone, a fake under its id, paid as the test says. */
  const only = (
    agentId: string,
    perUse: ReadonlyArray<string>,
    readEndpoint?: (sourceId: string, account: UsageAccount) => Promise<EndpointRead>,
  ) =>
    runtime(
      ':memory:',
      {},
      {
        perUse,
        agents: Layer.effect(
          Agents,
          Effect.gen(function* () {
            const all = yield* Agents
            return Agents.of({ list: [yield* all.get(agentId)], get: all.get })
          }).pipe(Effect.orDie),
        ).pipe(Layer.provide(fakeAgents({}, [], {}, perUse))),
        usage: { every: Duration.zero, kept: Duration.zero, ...(readEndpoint === undefined ? {} : { readEndpoint }) },
      },
    )
  const reading: EndpointRead = {
    kind: 'usage',
    stale: false,
    usage: { windows: [{ kind: 'weekly', usedPercent: 72 }], source: 'endpoint', observedAt: NOW },
  }

  it.effect('read Grok Build’s and Kimi Code’s plans from their providers, with the account’s own sign-in', () =>
    Effect.gen(function* () {
      for (const [agentId, sourceId] of [
        ['grok', 'grok-billing'],
        ['kimi', 'kimi-usages'],
      ] as const) {
        const asked: string[] = []
        const view = yield* Effect.gen(function* () {
          return accountOf(yield* (yield* PlanUsage).now(true), agentId)
        }).pipe(Effect.provide(only(agentId, [], async (id) => (asked.push(id), reading))))
        assert.deepStrictEqual([view.source, view.windows.map((window) => window.usedPercent), asked], ['endpoint', [72], [sourceId]])
      }
    }),
  )

  it.live('take Kimi Code read on its plan for one its plan pays for, though its status can’t say, to move work to and to list', () => {
    // Kimi Code's status, as it ships, can't say how it is paid: its plan is told by its sign-in for it being there.
    let answer: EndpointRead = reading
    const asShipped = runtime(
      ':memory:',
      {},
      {
        agents: Layer.effect(
          Agents,
          Effect.gen(function* () {
            const all = yield* Agents
            const kimi = yield* all.get('kimi')
            const shipped = registry.kimi.signIn
            const signIn = { ...kimi.definition.signIn, paidBy: (output: string) => shipped.paidBy?.(output) }
            return Agents.of({ list: [{ ...kimi, definition: { ...kimi.definition, signIn } }], get: (agentId) => all.get(agentId) })
          }).pipe(Effect.orDie),
        ).pipe(Layer.provide(fakeAgents())),
        usage: { every: Duration.zero, kept: Duration.zero, readEndpoint: async () => answer },
      },
    )
    return Effect.gen(function* () {
      const signIns = yield* SignIns
      const limits = yield* Limits
      const [account] = yield* (yield* Accounts).of('kimi')
      assert.strictEqual((yield* signIns.account(account!)).paidBy, 'unknown')
      // Not read yet, it isn't taken for a plan: work moves to it unasked only where a plan pays.
      assert.isUndefined(yield* limits.free({ besides: [] }))
      assert.strictEqual(accountOf(yield* (yield* PlanUsage).now(true), 'kimi').paidBy, 'plan')
      assert.strictEqual((yield* signIns.account(account!)).paidBy, 'plan')
      assert.strictEqual((yield* limits.free({ besides: [] }))?.agentId, 'kimi')
      // The coordinator's list has its models on the plan, with what the plan has left.
      yield* until((yield* Models).catalog, (all) => all.every((agent) => !agent.probing))
      const routes = (yield* usableModels()).flatMap((model) => model.routes)
      assert.isNotEmpty(routes)
      assert.isTrue(routes.every((route) => route.plan && route.room?.leftPercent === 28))
      // Its plan's sign-in gone, read again it is a key, with nothing left of the plan's windows.
      answer = { kind: 'none' }
      yield* (yield* PlanUsage).now(true)
      assert.strictEqual((yield* signIns.account(account!)).paidBy, 'unknown')
      assert.isTrue(Option.isNone(yield* limits.room(account!.id)))
    }).pipe(Effect.provide(asShipped))
  })

  it.effect('take Kimi Code with no plan sign-in for a key, and Grok with none found for a fault to look at', () =>
    Effect.gen(function* () {
      const kimi = yield* Effect.gen(function* () {
        return accountOf(yield* (yield* PlanUsage).now(true), 'kimi')
      }).pipe(Effect.provide(only('kimi', [])))
      assert.deepStrictEqual([kimi.paidBy, kimi.fault], ['key', null])
      const grok = yield* Effect.gen(function* () {
        return accountOf(yield* (yield* PlanUsage).now(true), 'grok')
      }).pipe(Effect.provide(only('grok', [])))
      assert.strictEqual(grok.fault?.kind, 'no_data_yet')
    }),
  )

  it.effect('say calmly why one reports no usage anyone can read, rather than that it has not been read', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'junie')
      assert.strictEqual(view.paidBy, 'plan')
      assert.isNull(view.fault)
      assert.include(view.noReading ?? '', 'JetBrains AI credits')
    }).pipe(Effect.provide(only('junie', [], async () => assert.fail('Junie has no endpoint to read')))),
  )

  it.effect('say calmly that a Qwen Code key’s usage can’t be read, and read a Qwen subscription’s', () =>
    Effect.gen(function* () {
      const of = (answer: EndpointRead) =>
        Effect.gen(function* () {
          return accountOf(yield* (yield* PlanUsage).now(true), 'qwen-code')
        }).pipe(Effect.provide(only('qwen-code', [], async () => answer)))
      const key = yield* of({ kind: 'none' })
      assert.deepStrictEqual([key.paidBy, key.fault, key.windows], ['plan', null, []])
      assert.isNotEmpty(key.noReading ?? '')
      const subscribed = yield* of(reading)
      assert.deepStrictEqual([subscribed.noReading, subscribed.windows.map((window) => window.usedPercent)], [null, [72]])
    }),
  )

  it.effect('say why Mistral Vibe has no reading until a session of it said one, then what it said', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('mistral-vibe')
      const before = accountOf(yield* usage.now(true), 'mistral-vibe')
      assert.deepStrictEqual([before.fault, before.windows], [null, []])
      assert.isNotEmpty(before.noReading ?? '')
      yield* usage.heard(account!.id, 'mistral-vibe', [{ kind: 'monthly', usedPercent: 35 }])
      const heard = accountOf(yield* usage.now(true), 'mistral-vibe')
      assert.deepStrictEqual(
        [heard.noReading, heard.source, heard.windows.map((window) => window.usedPercent)],
        [null, 'acp_extension', [35]],
      )
      // All it has, each time it is asked: a week it no longer names is gone.
      const now = Effect.map(usage.now(true), (view) => accountOf(view, 'mistral-vibe'))
      const vibe = (said: Said) => Effect.andThen(usage.heard(account!.id, 'mistral-vibe', said), now)
      const month: UsageWindow = { kind: 'monthly', usedPercent: 40, resetsAt: '2026-11-01T00:00:00.000Z' }
      const both = yield* vibe({ kind: 'windows', windows: [{ kind: 'weekly', usedPercent: 100, resetsAt: month.resetsAt! }, month] })
      assert.deepStrictEqual(
        both.windows.map((window) => window.kind),
        ['weekly', 'monthly'],
      )
      assert.isTrue(Option.isSome(yield* (yield* Limits).spent({ agentId: 'mistral-vibe', accountId: account!.id, model: null })))
      const one = yield* vibe({ kind: 'windows', windows: [month] })
      assert.deepStrictEqual([one.fault, one.windows.map((window) => window.kind)], [null, ['monthly']])
      assert.isTrue(Option.isNone(yield* (yield* Limits).spent({ agentId: 'mistral-vibe', accountId: account!.id, model: null })))
      // It couldn't say, or didn't say whether it has any: the last figures stay, as old, also once read on the timer.
      for (const [said, words] of [
        [{ kind: 'failed', message: '_account/read didn’t answer in time.' }, 'No reply. Tries again soon.'],
        [{ kind: 'unknown' }, 'Couldn’t read usage.'],
      ] as const) {
        const old = yield* vibe(said)
        assert.deepStrictEqual(
          [old.fault, old.windows.map((window) => window.usedPercent)],
          [{ kind: 'unreachable', message: words }, [40]],
        )
        assert.isNotNull(old.observedAt)
      }
      assert.isNull((yield* vibe({ kind: 'windows', windows: [month] })).fault)
      // A month all used holds work, also once an answer doesn't say; one that says there is no allowance ends it, in the store too.
      const spent = Effect.map(
        Effect.flatMap(Limits, (limits) => limits.spent({ agentId: 'mistral-vibe', accountId: account!.id, model: null })),
        Option.isSome,
      )
      yield* vibe({ kind: 'windows', windows: [{ ...month, usedPercent: 100 }] })
      assert.isTrue(yield* spent)
      yield* vibe({ kind: 'unknown' })
      assert.isTrue(yield* spent)
      const gone = yield* vibe({ kind: 'none' })
      assert.deepStrictEqual([gone.fault, gone.windows, gone.observedAt], [null, [], null])
      assert.isNotEmpty(gone.noReading ?? '')
      assert.isFalse(yield* spent)
      const sql = yield* SqlClient.SqlClient
      assert.deepStrictEqual(yield* sql`SELECT windows FROM plan_usage_readings WHERE account_id = ${account!.id}`, [])
      // Nothing is held any more to call old.
      const after = yield* vibe({ kind: 'unknown' })
      assert.deepStrictEqual([after.fault, after.windows], [null, []])
    }).pipe(Effect.provide(only('mistral-vibe', [], async () => assert.fail('Vibe has no endpoint to read')))),
  )

  it.effect('show a key with no fault', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'grok')
      assert.strictEqual(view.paidBy, 'key')
      assert.isNull(view.fault)
    }).pipe(Effect.provide(only('grok', ['grok']))),
  )
})

describe('Copilot’s premium requests, asked of the server its SDK drives', () => {
  const MONTH_END = '2026-11-01T00:00:00.000Z'
  /** Its month, as its reader gives it: shown, never steering work (`soft`), as Copilot works on past it. */
  const monthAt = (usedPercent: number): UsageRead => ({
    kind: 'usage',
    usage: { windows: [{ kind: 'monthly', usedPercent, resetsAt: MONTH_END, soft: true }], source: 'agent', observedAt: NOW },
  })
  const month = monthAt(40)
  /* Copilot CLI alone, a fake under its id, its SDK's server answering as the test says; it has no endpoint to read. */
  const copilotOnly = (readAgent: () => Promise<UsageRead>, every?: Duration.Duration) =>
    withUsage(
      { readAgent, readEndpoint: async () => assert.fail('Copilot has no endpoint to read') },
      {
        agents: Layer.effect(
          Agents,
          Effect.gen(function* () {
            const all = yield* Agents
            return Agents.of({ list: [yield* all.get('copilot')], get: (id) => all.get(id) })
          }).pipe(Effect.orDie),
        ).pipe(Layer.provide(fakeAgents())),
        ...(every === undefined ? {} : { every }),
      },
    )

  it.effect('shows the month its premium requests reset after, on its plan', () =>
    Effect.gen(function* () {
      const view = accountOf(yield* (yield* PlanUsage).now(true), 'copilot')
      assert.deepInclude(view, { paidBy: 'plan', source: 'agent', fault: null, noReading: null })
      assert.deepStrictEqual(view.windows, [{ kind: 'monthly', label: null, usedPercent: 40, resetsAt: MONTH_END }])
    }).pipe(Effect.provide(copilotOnly(async () => month))),
  )

  it.effect('shows its month used up, and never steers work by it: Copilot works on past its premium requests', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const limits = yield* Limits
      const sql = yield* SqlClient.SqlClient
      const [account] = yield* (yield* Accounts).of('copilot')
      assert.strictEqual(accountOf(yield* usage.now(true), 'copilot').windows[0]?.usedPercent, 100)
      // No room is read of it, so no step moves off it, and it is still offered for every model.
      assert.isTrue(Option.isNone(yield* limits.room(account!.id)))
      assert.isTrue(Option.isNone(yield* limits.nearlyOut('copilot')))
      assert.isTrue(Option.isNone(yield* limits.spent({ agentId: 'copilot', accountId: account!.id, model: null })))
      // A limit its CLI says with no reset holds it for the hour any such limit is held, never until its month ends.
      const principalId = yield* newId(Ids.principal)
      const at = new Date(yield* Clock.currentTimeMillis).toISOString()
      yield* sql`INSERT INTO principals ${sql.insert({ id: principalId, agentId: 'copilot', accountId: account!.id, deviceId: (yield* Instance).deviceId, subjectHint: 'Fake', authMode: 'vendor_cli', observedAt: at })}`
      yield* sql`INSERT INTO account_statuses ${sql.insert({ id: yield* newId(Ids.accountStatus), principalId, state: 'limited', windows: JSON.stringify([{ kind: 'usage' }]), source: 'error', observedAt: at })}`
      assert.deepInclude(Option.getOrThrow(yield* limits.outAccount(account!.id)), {
        resetsAt: null,
        until: isoAfter(Duration.toMillis(Duration.hours(1)), Date.parse(at)),
      })
    }).pipe(Effect.provide(copilotOnly(async () => monthAt(100)))),
  )

  it.effect('says calmly why it has no reading only where it answered with no quota', () =>
    Effect.gen(function* () {
      const none = accountOf(yield* (yield* PlanUsage).now(true), 'copilot')
      assert.deepInclude(none, { paidBy: 'plan', source: null, fault: null, windows: [] })
      assert.include(none.noReading ?? '', 'premium requests')
    }).pipe(Effect.provide(copilotOnly(async () => ({ kind: 'none' })))),
  )

  it.effect('keeps the month it read, as old, where its server can’t answer or says what Althar doesn’t know', () =>
    Effect.gen(function* () {
      let answer: UsageRead = month
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const sql = yield* SqlClient.SqlClient
        const kept = sql`SELECT 1 FROM plan_usage_readings`
        for (const [message, words] of [
          ['GitHub Copilot CLI didn’t answer in time.', 'No reply. Tries again soon.'],
          ['GitHub Copilot CLI stopped before it answered.', 'No reply. Tries again soon.'],
          ['Copilot answered with something Althar does not know (a quota without a use).', 'Couldn’t read usage.'],
        ] as const) {
          answer = month
          assert.isNull(accountOf(yield* usage.now(true), 'copilot').fault)
          answer = { kind: 'failed', message }
          const view = accountOf(yield* usage.now(true), 'copilot')
          assert.deepInclude(view, { fault: { kind: 'unreachable', message: words }, noReading: null, observedAt: NOW }, message)
          assert.deepStrictEqual(
            view.windows.map((window) => window.usedPercent),
            [40],
          )
          assert.lengthOf(yield* kept, 1)
        }
      }).pipe(Effect.provide(copilotOnly(async () => answer)))
    }),
  )

  it.effect('logs why its server couldn’t say once, not each round it says the same, and again once that changes', () => {
    const log = logged()
    let answer: UsageRead = { kind: 'failed', message: 'Not signed in – run “copilot login”.' }
    const failures = () =>
      log.lines.filter((line) => String(line.message).includes('A usage reading failed')).map((line) => line.annotations.error)
    return Effect.gen(function* () {
      const usage = yield* PlanUsage
      yield* usage.now(true)
      yield* usage.now(true)
      assert.deepStrictEqual(failures(), ['Not signed in – run “copilot login”.'])
      answer = { kind: 'failed', message: 'GitHub Copilot CLI didn’t answer in time.' }
      yield* usage.now(true)
      yield* usage.now(true)
      // Read once more, its next failure is a change, though it says what it said before.
      answer = month
      yield* usage.now(true)
      answer = { kind: 'failed', message: 'GitHub Copilot CLI didn’t answer in time.' }
      yield* usage.now(true)
      assert.deepStrictEqual(failures(), [
        'Not signed in – run “copilot login”.',
        'GitHub Copilot CLI didn’t answer in time.',
        'GitHub Copilot CLI didn’t answer in time.',
      ])
    }).pipe(Effect.provide(copilotOnly(async () => answer)), Effect.provide(log.layer))
  })

  it.effect('forgets the month it read once it says it is signed out, or answers with no quota', () =>
    Effect.gen(function* () {
      let answer: UsageRead = month
      yield* Effect.gen(function* () {
        const usage = yield* PlanUsage
        const sql = yield* SqlClient.SqlClient
        const windows = sql<{ windows: string }>`SELECT windows FROM plan_usage_readings`
        assert.strictEqual(accountOf(yield* usage.now(true), 'copilot').windows.length, 1)
        answer = { kind: 'none' }
        assert.deepInclude(accountOf(yield* usage.now(true), 'copilot'), { fault: null, windows: [] })
        assert.deepStrictEqual(yield* windows, [])
        answer = month
        yield* usage.now(true)
        answer = { kind: 'failed', message: 'Not signed in – run “copilot login”.' }
        const out = accountOf(yield* usage.now(true), 'copilot')
        assert.deepInclude(out, { windows: [], noReading: null, lapsed: true })
        assert.strictEqual(out.fault?.kind, 'sign_in_again')
        assert.deepStrictEqual(yield* windows, [{ windows: '[]' }])
      }).pipe(Effect.provide(copilotOnly(async () => answer)))
    }),
  )

  it.effect('leaves an idle account alone on the timer, as its server is large and signs in each time, but reads it while it works', () => {
    let reads = 0
    let answer = month
    const layer = copilotOnly(async () => (reads++, answer), Duration.minutes(5))
    return onTestClock(
      Effect.gen(function* () {
        const usage = yield* PlanUsage
        yield* usage.now(true)
        assert.strictEqual(reads, 1)
        const tick = Effect.gen(function* () {
          const events = yield* (yield* Live).subscribe
          const told = yield* Effect.forkChild(
            events.pipe(
              Stream.filter((event) => event._tag === 'PlanUsage'),
              Stream.take(1),
              Stream.runCollect,
            ),
          )
          yield* TestClock.adjust(Duration.minutes(5))
          yield* Fiber.join(told)
        })
        yield* tick
        assert.strictEqual(reads, 1)
        const sql = yield* SqlClient.SqlClient
        const [account] = yield* (yield* Accounts).of('copilot')
        const { project, task: created } = yield* task('Copilot in use')
        const sessionId = yield* newId(Ids.providerSession)
        const turnId = yield* newId(Ids.turnDelivery)
        const started = new Date(yield* Clock.currentTimeMillis).toISOString()
        yield* sql`INSERT INTO provider_sessions ${sql.insert({ id: sessionId, projectId: project.projectId, threadId: created.threadId, agentId: 'copilot', accountId: account!.id, state: 'active', startedAt: started })}`
        yield* sql`INSERT INTO turn_deliveries ${sql.insert({ id: turnId, projectId: project.projectId, threadId: created.threadId, providerSessionId: sessionId, controllerGeneration: 1, state: 'pending', requestedAt: started })}`
        answer = monthAt(100)
        yield* tick
        assert.strictEqual(reads, 2)
        // Its month used up holds no work, so an idle account isn't read for it.
        yield* sql`UPDATE turn_deliveries SET state = 'completed', ended_at = ${started} WHERE id = ${turnId}`
        yield* tick
        assert.strictEqual(reads, 2)
        // The window still reads it as it opens.
        yield* usage.now(true)
        assert.strictEqual(reads, 3)
      }).pipe(Effect.provide(layer)),
    )
  })
})

describe('telling the window', () => {
  const plans = (events: Stream.Stream<{ readonly _tag: string }>) =>
    events.pipe(
      Stream.filter((event) => event._tag === 'PlanUsage'),
      Stream.take(1),
      Stream.runCollect,
      Effect.map((told) => (told as unknown as ReadonlyArray<{ _tag: 'PlanUsage'; usage: PlanUsageView }>)[0]!.usage),
    )

  it.effect('publishes the usage whole a moment after windows are heard, once for them all', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('claude-code')
      const events = yield* (yield* Live).subscribe
      // What heard them goes on at once: the clock has not moved, so nothing waited for the telling.
      yield* usage.heard(account!.id, 'claude-code', [used(80)])
      yield* usage.heard(account!.id, 'claude-code', [{ kind: 'weekly', usedPercent: 30 }])
      yield* TestClock.adjust(Duration.millis(250))
      const heard = yield* plans(events)
      assert.strictEqual(accountOf(heard, 'claude-code').windows.length, 2)
    }).pipe(Effect.provide(Layer.fresh(withUsage({})))),
  )
})

describe('a sign-in that ends soon (DEV-196)', () => {
  const at = (hours: number) => new Date(hours * 3_600_000).toISOString()
  const ending = (endsAt: string) =>
    Effect.acquireRelease(
      Effect.sync(() => fakeSignInEnds.set('claude-code', endsAt)),
      () => Effect.sync(() => fakeSignInEnds.delete('claude-code')),
    )

  it.effect('says nothing while the end is days off, and shows the end on its account', () =>
    Effect.gen(function* () {
      yield* ending(at(24 * 10))
      const view = yield* (yield* PlanUsage).now(true)
      assert.isUndefined(view.endings)
      const [account] = yield* (yield* Accounts).of('claude-code')
      assert.strictEqual((yield* (yield* SignIns).account(account!, true)).endsAt, at(24 * 10))
    }).pipe(Effect.scoped, Effect.provide(Layer.fresh(withUsage({})))),
  )

  it.effect('is never raised for an agent the person turned off: they aren’t asked to sign in to it', () =>
    Effect.gen(function* () {
      yield* ending(at(24 * 5))
      const usage = yield* PlanUsage
      const { run: then } = yield* readClock
      assert.lengthOf((yield* then(usage.now(true))).endings ?? [], 1)
      yield* setAgentOff('claude-code', true)
      assert.isUndefined((yield* then(usage.now(true))).endings)
      yield* setAgentOff('claude-code', false)
      assert.lengthOf((yield* then(usage.now(true))).endings ?? [], 1)
    }).pipe(Effect.scoped, Effect.provide(Layer.fresh(withUsage({})))),
  )

  it.effect('is raised within its last days, for that agent alone, and put aside, raised once more at each later stage', () =>
    Effect.gen(function* () {
      yield* ending(at(24 * 5))
      const usage = yield* PlanUsage
      const [account] = yield* (yield* Accounts).of('claude-code')
      // Days pass for what the test asks, not for the runtime's own clock: moved on by days, every loop it runs on a timer
      // wakes at each of its steps on the way, some hundred thousand times, which took this test past its minute.
      const { run: then, advance: pass } = yield* readClock
      const raised = (yield* then(usage.now(true))).endings ?? []
      assert.deepStrictEqual(raised, [
        {
          agentId: 'claude-code',
          agentName: 'Fake claude-code',
          accountId: account!.id,
          accountName: account!.name,
          several: false,
          endsAt: at(24 * 5),
          stage: 'soon',
        },
      ])
      const stage = () => then(usage.now(true)).pipe(Effect.map((view) => view.endings?.[0]?.stage))
      const dismiss = (stage: 'soon' | 'last' | 'ended') => then(usage.dismiss(account!.id, at(24 * 5), stage))
      // Put aside five days out, meaning later: it stays aside while it is only soon.
      yield* dismiss('soon')
      assert.isUndefined(yield* stage())
      yield* pass(Duration.hours(24))
      assert.isUndefined(yield* stage())
      // Past the earliest it can end, it is raised once more; put aside then, it stays aside until the end.
      yield* pass(Duration.hours(24 + 1))
      assert.strictEqual(yield* stage(), 'last')
      yield* dismiss('last')
      assert.isUndefined(yield* stage())
      // Ended: raised one last time, and put aside, gone for this sign-in.
      yield* pass(Duration.hours(24 * 3))
      assert.strictEqual(yield* stage(), 'ended')
      yield* dismiss('ended')
      assert.isUndefined(yield* stage())
      // Signed in again, with an end of its own: its last days raise it once more.
      const next = at(24 * 5 + 1 + 24 * 5)
      fakeSignInEnds.set('claude-code', next)
      // Read again once its last check is older than a minute, as the five-minute reading does.
      yield* pass(Duration.minutes(2))
      assert.strictEqual((yield* then(usage.now(true))).endings?.[0]?.endsAt, next)
    }).pipe(Effect.scoped, Effect.provide(Layer.fresh(withUsage({})))),
  )

  it.effect('has ended once its check says signed out, though its date is days off: the real end can come first', () =>
    Effect.gen(function* () {
      yield* ending(at(24 * 4))
      assert.strictEqual((yield* (yield* PlanUsage).now(true)).endings?.[0]?.stage, 'ended')
    }).pipe(Effect.scoped, Effect.provide(Layer.fresh(withUsage({}, { signedOut: ['claude-code'] })))),
  )

  it.effect('is put aside only for an account there is, and what was kept of it goes with the account', () =>
    Effect.gen(function* () {
      const usage = yield* PlanUsage
      const accounts = yield* Accounts
      const sql = yield* SqlClient.SqlClient
      const kept = (accountId: string) => sql<{ key: string }>`SELECT key FROM settings WHERE key = ${`sign_in_ending:${accountId}`}`
      const refused = yield* Effect.flip(usage.dismiss('acc_nobody', at(30), 'soon'))
      assert.strictEqual(refused._tag, 'NotFound')
      assert.lengthOf(yield* kept('acc_nobody'), 0)
      // An account another tool's folder holds, so removing it signs nothing out.
      const home = join(mkdtempSync(join(tmpdir(), 'althar-home-')), 'claude-work')
      mkdirSync(home)
      const work = yield* accounts.add({ agentId: 'claude-code', name: 'work', folder: home })
      yield* usage.dismiss(work.id, at(30), 'soon')
      assert.lengthOf(yield* kept(work.id), 1)
      yield* accounts.remove(work.id)
      assert.lengthOf(yield* kept(work.id), 0)
    }).pipe(Effect.provide(Layer.fresh(withUsage({})))),
  )
})
