import { writeFileSync } from 'node:fs'
import { join } from 'node:path'

import { vectors } from '@althar/testing/vectors'
import type { CredentialsRead, EndpointRead, UsageRead, UsageWindow } from '@althar/provider-adapters'
import { afterAll, describe, it } from '@effect/vitest'
import { Effect, Fiber, Layer, Stream } from 'effect'
import { SqlClient } from 'effect/sql'
import { TestClock } from 'effect/testing'

import { Accounts } from '../../../src/agents/accounts/accounts'
import { Copilot } from '../../../src/agents/accounts/copilot'
import { lowWords, outWords, backWords, goneWords, noReportWords, routeWords, windowWords } from '../../../src/agents/accounts/limits'
import { PlanUsage } from '../../../src/agents/accounts/planUsage'
import { SignIns } from '../../../src/agents/accounts/signIns'
import { setAgentOff } from '../../../src/agents/models/preferences'
import { Secrets } from '../../../src/connections/secrets'
import { Background } from '../../../src/kit/background/background'
import { codeOf } from '../../../src/kit/errors/errorCodes'
import { RuntimeConfig } from '../../../src/store/instance/config'
import { Live } from '../../../src/store/instance/live'
import { type Ground, overGround } from '../../support/agentVectors'

/*
 * What each account's plan has left, step by step, for the Rust to do the same (apps/runtime/crates/place/tests/agents/
 * usage.rs): the agents' own sign-in commands are scripts that say what a file of the case holds, and what each source of
 * usage answers is said by the case.
 */

const { vector, kept } = vectors(new URL('../../../../../apps/runtime/crates/place/tests/vectors/plan-usage.json', import.meta.url))

/** What the sources answer from here on: an agent's channel by its id, an endpoint by its own. */
interface Answers {
  readonly channel?: Readonly<Record<string, UsageRead>>
  readonly endpoint?: Readonly<Record<string, EndpointRead>>
  readonly credentials?: CredentialsRead
  readonly go?: UsageRead
  readonly version?: string
}

/** What is done; an account is named by its agent and its place among that agent's. */
type Which = readonly [agentId: string, place: number]
type Step =
  | readonly ['answers', Answers]
  /** Opened, it tells the view again once the accounts are read, unless they were a moment ago. */
  | readonly ['now', boolean, 'too soon'?]
  | readonly ['refresh', ReadonlyArray<Which>, boolean]
  | readonly ['heard', Which, ReadonlyArray<UsageWindow>]
  | readonly ['dismiss', Which, string, 'soon' | 'last' | 'ended']
  | readonly ['paidBy', Which]
  | readonly ['fault', Which]
  | readonly ['add', string, string]
  | readonly ['off', string, boolean]
  | readonly ['write', string, string]
  | readonly ['forget', Which]
  | readonly ['sql', string]
  | readonly ['advance', number]
  /** A runtime started again over the same store. */
  | readonly ['again']

const services = (asked: Array<string>, answers: { now: Answers }, folder: string) => {
  const homeOf = (home: Readonly<Record<string, string>>) => Object.values(home).join(',').replaceAll(folder, '$FOLDER')
  const config = Layer.effect(
    RuntimeConfig,
    Effect.map(RuntimeConfig, (own) => ({
      ...own,
      usage: {
        readAgent: async (agent, home) => {
          asked.push(`channel ${agent.id} ${homeOf(home)}`)
          return answers.now.channel?.[agent.id] ?? { kind: 'none' }
        },
        readEndpoint: async (source, account, _now, afterLimit) => {
          const home = account.home.replaceAll(folder, '$FOLDER')
          asked.push(
            `endpoint ${source} ${account.agent} ${account.provider} ${home} ${account.named} ${account.agentVersion ?? '-'} ${afterLimit === true}`,
          )
          return answers.now.endpoint?.[source] ?? { kind: 'none' }
        },
        readCredentials: async (agent, home) => {
          asked.push(`credentials ${agent.id} ${homeOf(home)}`)
          return answers.now.credentials ?? { kind: 'credentials', credentials: [] }
        },
        readGoUsage: async (agent, home) => {
          asked.push(`go ${agent.id} ${homeOf(home)}`)
          return answers.now.go ?? { kind: 'none' }
        },
        readVersion: async (agent) => {
          asked.push(`version ${agent.id}`)
          return answers.now.version ?? '2.0.29'
        },
      },
    })),
  )
  return PlanUsage.layer.pipe(
    Layer.provideMerge(SignIns.layer),
    Layer.provideMerge(Accounts.layer),
    Layer.provide(Copilot.layer().pipe(Layer.provide(Secrets.memory()))),
    Layer.provideMerge(Live.layer),
    Layer.provide(config),
  )
}

const take = (step: Step, folder: string, answers: { now: Answers }) =>
  Effect.gen(function* () {
    const usage = yield* PlanUsage
    const accounts = yield* Accounts
    const which = ([agentId, place]: Which) => Effect.map(accounts.of(agentId), (all) => all[place]?.id ?? 'acc_missing')
    switch (step[0]) {
      case 'answers':
        answers.now = step[1]
        return
      case 'now':
        return yield* usage.now(step[1])
      case 'refresh':
        return yield* usage.refresh(yield* Effect.forEach(step[1], which), step[2])
      case 'heard':
        return yield* usage.heard(yield* which(step[1]), step[1][0], step[2])
      case 'dismiss':
        return yield* usage.dismiss(yield* which(step[1]), step[2], step[3])
      case 'paidBy':
        return yield* usage.paidBy(yield* which(step[1]))
      case 'fault':
        return yield* usage.signInFault(yield* which(step[1]))
      case 'add':
        return void (yield* accounts.add({ agentId: step[1], name: step[2] }))
      case 'off':
        return yield* setAgentOff(step[1], step[2])
      case 'write':
        return writeFileSync(join(folder, step[1]), step[2])
      case 'forget':
        return yield* (yield* SignIns).forget(step[1][0])
      case 'sql': {
        const ids = yield* accounts.of('codex')
        const more = yield* accounts.of('opencode')
        const claude = yield* accounts.of('claude-code')
        const sql = yield* SqlClient.SqlClient
        yield* sql.unsafe('PRAGMA foreign_keys = OFF')
        yield* sql.unsafe(
          step[1]
            .replaceAll('$CODEX', ids[0]?.id ?? '')
            .replaceAll('$OPENCODE', more[0]?.id ?? '')
            .replaceAll('$CLAUDE', claude[0]?.id ?? ''),
        )
        return void (yield* sql.unsafe('PRAGMA foreign_keys = ON'))
      }
      case 'advance':
        return yield* TestClock.adjust(step[1])
    }
  }).pipe(
    Effect.map((gave) => ({ gave: gave ?? null })),
    Effect.catch((error) => Effect.succeed({ refused: codeOf(error) ?? String(error) })),
  )

const rows = Effect.gen(function* () {
  const sql = yield* SqlClient.SqlClient
  return {
    readings: yield* sql.unsafe(
      'SELECT account_id, agent_id, source, plan, windows, observed_at FROM plan_usage_readings ORDER BY (SELECT a.rowid FROM agent_accounts a WHERE a.id = account_id), observed_at, rowid',
    ).values,
    weeks: yield* sql.unsafe(
      'SELECT account_id, used_percent, resets_at, observed_at FROM plan_usage_weeks ORDER BY (SELECT a.rowid FROM agent_accounts a WHERE a.id = account_id), observed_at, rowid',
    ).values,
    settings: yield* sql.unsafe('SELECT key, value, updated_at FROM settings ORDER BY key').values,
  }
})

/** Whether a step tells the view: the test waits until it has, as some of it is told by a fiber of its own. */
const tells = (step: Step) =>
  (step[0] === 'now' && step[2] === undefined) ||
  (step[0] === 'refresh' && step[1].length > 0) ||
  step[0] === 'dismiss' ||
  // The moment what was heard waits for.
  (step[0] === 'advance' && step[1] === 250)

/** A view with only the accounts a case is about, as the others always say the same. */
const about = (shown: ReadonlyArray<string>, value: unknown) => {
  if (typeof value !== 'object' || value === null || !('accounts' in value)) return value
  const accounts = value.accounts as ReadonlyArray<{ readonly agentId: string }>
  return { ...value, accounts: accounts.filter((account) => shown.includes(account.agentId)) }
}

const says = (file: string) => `#!/bin/sh\ncat "$HOME/${file}" 2>/dev/null\n`
/** The agents' commands, each saying its sign-in as a file of the person's home has it. */
const COMMANDS = {
  'bin/codex': says('codex-says'),
  'bin/claude': says('claude-says'),
  'bin/opencode': says('opencode-says'),
  'bin/grok': says('grok-says'),
  'bin/kimi': says('kimi-says'),
  'home/codex-says': 'Logged in using ChatGPT\n',
  'home/claude-says': '{"loggedIn":true,"authMethod":"claude.ai"}',
  'home/opencode-says': '[]',
  'home/grok-says': 'Logged in with SuperGrok',
  'home/kimi-says': 'kimi',
}

const case_ = (name: string, shown: ReadonlyArray<string>, steps: ReadonlyArray<Step>, files: Readonly<Record<string, string>> = {}) => {
  const ground: Ground = { files: { ...COMMANDS, ...files } }
  return it.effect(name, () =>
    Effect.gen(function* () {
      const output = yield* overGround(ground, (folder) =>
        Effect.gen(function* () {
          const asked: Array<string> = []
          const answers = { now: {} as Answers }
          const told: Array<unknown> = []
          const each: Array<unknown> = []
          const runs: Array<ReadonlyArray<Step>> = [[]]
          for (const step of steps) {
            if (step[0] === 'again') runs.push([])
            else runs[runs.length - 1] = [...runs[runs.length - 1]!, step]
          }
          for (const run of runs)
            yield* Effect.gen(function* () {
              const background = yield* Background
              const live = yield* Live
              const events = yield* live.subscribe
              const hearing = yield* events.pipe(
                Stream.runForEach((event) => Effect.sync(() => (event._tag === 'PlanUsage' ? told.push(event.usage) : 0))),
                Effect.forkChild({ startImmediately: true }),
              )
              for (const step of run) {
                const result = yield* take(step, folder, answers)
                yield* background.settled
                if (tells(step) && 'gave' in result)
                  while (told.length === 0) yield* Effect.promise(() => new Promise((resolve) => setTimeout(resolve, 5)))
                for (let turn = 0; turn < 20; turn++) yield* Effect.yieldNow
                const gave = 'gave' in result ? { gave: about(shown, result.gave) } : result
                const mine = asked.splice(0).filter((one) => shown.includes(one.split(' ')[one.startsWith('endpoint') ? 2 : 1]!))
                const heard = told.splice(0).map((one) => about(shown, one))
                each.push({ ...gave, asked: mine.toSorted(), told: heard })
              }
              yield* Fiber.interrupt(hearing)
            }).pipe(Effect.scoped, Effect.provide(services(asked, answers, folder)))
          return { steps: each, rows: yield* rows }
        }),
      )
      vector(name, { ground, shown, steps }, output)
    }),
  )
}

const RESET = '2026-11-02T14:00:00.000Z'
const WEEK = '2026-11-06T09:00:00.000Z'
const five = (usedPercent: number, extra: Partial<UsageWindow> = {}): UsageWindow => ({
  kind: 'five_hour',
  usedPercent,
  resetsAt: RESET,
  ...extra,
})
const week = (usedPercent: number, extra: Partial<UsageWindow> = {}): UsageWindow => ({
  kind: 'weekly',
  usedPercent,
  resetsAt: WEEK,
  ...extra,
})
const AT = '2026-11-02T09:00:00.000Z'
const read = (at: string, ...windows: ReadonlyArray<UsageWindow>) =>
  ({ kind: 'usage', usage: { windows, source: 'agent', observedAt: at, plan: 'plus' } }) as const
const endpoint = (at: string, ...windows: ReadonlyArray<UsageWindow>) =>
  ({ kind: 'usage', usage: { windows, source: 'endpoint', observedAt: at }, stale: false }) as const
const CLAUDE: Which = ['claude-code', 0]
const CODEX: Which = ['codex', 0]
const OPENCODE: Which = ['opencode', 0]
const MINUTE = 60_000
const one = (prefix: string) => `${prefix}_${'1'.padStart(32, '0')}`
/** A session on OpenCode's account with a turn at work on it. */
const WORKING: ReadonlyArray<Step> = [
  [
    'sql',
    `INSERT INTO provider_sessions (id, project_id, thread_id, agent_id, account_id, state, started_at)
     VALUES ('${one('sess')}', '${one('prj')}', '${one('thr')}', 'opencode', '$OPENCODE', 'running', '${AT}')`,
  ],
  [
    'sql',
    `INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at)
     VALUES ('${one('turn')}', '${one('prj')}', '${one('thr')}', '${one('sess')}', 1, 'delivered', '${AT}')`,
  ],
]
/** An account said to be out of usage. */
const OUT: ReadonlyArray<Step> = [
  [
    'sql',
    `INSERT OR IGNORE INTO principals (id, agent_id, device_id, subject_hint, auth_mode, observed_at, account_id)
     VALUES ('${one('prin')}', 'claude-code', '${one('dev')}', '', 'unknown', '${AT}', '$CLAUDE')`,
  ],
  [
    'sql',
    `INSERT INTO account_statuses (id, principal_id, state, source, observed_at) VALUES ('${one('acct')}', '${one('prin')}', 'limited', 'error', '${AT}')`,
  ],
]

describe.skipIf(process.platform === 'win32')('plan usage, as vectors', () => {
  afterAll(kept)

  case_(
    'Codex’s windows, read from its app-server, kept, and read again in their time',
    ['codex'],
    [
      ['now', false],
      ['answers', { channel: { codex: read(AT, five(40.5), week(12)) } }],
      ['now', false, 'too soon'],
      ['now', true],
      ['advance', 5_000],
      ['now', true],
      ['paidBy', CODEX],
      ['fault', CODEX],
      ['answers', { channel: { codex: read('2026-11-02T09:05:05.000Z', five(41), week(12)) } }],
      ['advance', 5 * MINUTE],
      ['answers', { channel: { codex: read('2026-11-02T09:10:05.000Z', five(42), week(12)) } }],
      ['advance', 5 * MINUTE],
      ['answers', { channel: { codex: read('2026-11-02T09:15:05.000Z', five(43), week(13)) } }],
      ['advance', 5 * MINUTE],
      ['again'],
      ['paidBy', CODEX],
      ['off', 'codex', true],
      ['now', true],
      ['off', 'codex', false],
      ['now', false],
    ],
  )

  case_(
    'Codex signed out, on a key, failing, and read from ChatGPT’s endpoint instead',
    ['codex'],
    [
      ['answers', { channel: { codex: read(AT, five(40)) } }],
      ['now', true],
      ['write', 'home/codex-says', 'Not logged in\n'],
      ['advance', MINUTE],
      ['now', true],
      ['fault', CODEX],
      ['write', 'home/codex-says', 'Logged in using an API key\n'],
      ['advance', MINUTE],
      ['now', true],
      ['paidBy', CODEX],
      ['write', 'home/codex-says', 'Logged in using ChatGPT\n'],
      ['advance', MINUTE],
      ['answers', { channel: { codex: { kind: 'failed', message: 'the server never answered' } } }],
      ['now', true],
      ['advance', MINUTE],
      ['answers', { channel: { codex: { kind: 'failed', message: '401 Unauthorized' } } }],
      ['now', true],
      ['advance', MINUTE],
      ['answers', { channel: { codex: { kind: 'none' } } }],
      ['now', true],
    ],
  )

  case_(
    'several accounts, each only its own windows, and one all of whose windows have reset',
    ['codex'],
    [
      ['add', 'codex', 'Work'],
      [
        'answers',
        {
          channel: {
            codex: read(AT, five(100, { resetsAt: '2026-11-02T09:06:00.000Z' }), week(3, { label: 'Large' }), {
              kind: 'other',
              label: 'Extra usage',
              usedPercent: 30,
              spend: true,
            }),
          },
        },
      ],
      ['now', true],
      ['refresh', [], false],
      ['refresh', [['codex', 1]], false],
      ['refresh', [['codex', 1]], true],
      ['answers', { channel: { codex: { kind: 'failed', message: 'timed out' } } }],
      ['advance', 5 * MINUTE],
      ['advance', 2 * MINUTE],
      ['now', false],
    ],
  )

  case_(
    'Claude Code’s windows, as its sessions say them and its endpoint does',
    ['claude-code'],
    [
      ['now', true],
      ['heard', CLAUDE, [five(20)]],
      ['advance', 100],
      ['heard', CLAUDE, [week(7)]],
      ['advance', 250],
      ['advance', MINUTE],
      ['answers', { endpoint: { 'claude-oauth': endpoint(AT, five(18), week(9), week(50, { label: 'Opus', model: 'opus' })) } }],
      ['now', true],
      ['refresh', [CLAUDE], false],
      ['heard', CLAUDE, [five(100)]],
      ['advance', 250],
      ['advance', MINUTE],
      ['now', true],
      ['advance', MINUTE],
      [
        'answers',
        {
          endpoint: {
            'claude-oauth': { kind: 'fault', fault: 'expired', message: 'expired', detail: '401' },
          },
        },
      ],
      ['now', true],
      ['fault', CLAUDE],
      ['paidBy', CLAUDE],
    ],
  )

  case_(
    'Claude Code out of usage, asked of its endpoint though its sessions said lately',
    ['claude-code'],
    [
      // Its sign-in is checked first, so what is heard is told with no program to wait for.
      ['now', true],
      ['heard', CLAUDE, [five(20)]],
      ['advance', 250],
      ['answers', { endpoint: { 'claude-oauth': endpoint('2026-11-02T09:05:00.000Z', five(1)) } }],
      ['advance', 5 * MINUTE],
      ...OUT,
      ['advance', 5 * MINUTE],
      ['advance', 5 * MINUTE],
    ],
  )

  case_(
    'Claude Code read of its endpoint where no session said',
    ['claude-code'],
    [
      ['answers', { endpoint: { 'claude-oauth': endpoint(AT, five(18), week(9)) }, version: '3.1.4' }],
      ['now', true],
      ['advance', MINUTE],
      [
        'answers',
        {
          endpoint: {
            'claude-oauth': { kind: 'fault', fault: 'unreachable', message: 'Anthropic could not be reached.' },
          },
        },
      ],
      ['now', true],
      ['write', 'home/claude-says', '{"loggedIn":true,"authMethod":"api_key"}'],
      ['advance', MINUTE],
      ['now', true],
    ],
  )

  case_(
    'OpenCode’s sign-ins: keys, plans, one it can’t classify, and a listing that fails',
    ['opencode'],
    [
      ['now', true],
      ['answers', { credentials: { kind: 'credentials', credentials: [{ provider: 'openrouter', pays: 'key' }] } }],
      ['advance', 5_000],
      ['now', true],
      ['paidBy', OPENCODE],
      [
        'answers',
        {
          credentials: {
            kind: 'credentials',
            credentials: [
              { provider: 'openai', pays: 'plan' },
              { provider: 'openai', pays: 'key' },
            ],
          },
        },
      ],
      ['advance', 5_000],
      ['now', true],
      ['paidBy', OPENCODE],
      ['answers', { credentials: { kind: 'credentials', credentials: [{ provider: 'mystery', pays: 'plan' }] } }],
      ['advance', 5_000],
      ['now', true],
      ['answers', { credentials: { kind: 'failed', message: 'OpenCode did not list its sign-ins.', detail: 'boom' } }],
      ['advance', 5_000],
      ['now', true],
      ['advance', 5 * MINUTE],
      ['now', false],
    ],
  )

  case_(
    'OpenCode of a version that can’t list its sign-ins',
    ['opencode'],
    [
      ['answers', { version: '1.18.31' }],
      ['now', true],
    ],
  )

  const goKey = { kind: 'credentials', credentials: [{ provider: 'opencode-go', pays: 'plan' }] } as const
  case_(
    'OpenCode Go: read, unread, failing, and polled on the timer only while it works',
    ['opencode'],
    [
      ['answers', { credentials: goKey }],
      ['now', true],
      ['paidBy', OPENCODE],
      ['answers', { credentials: goKey, go: read(AT, five(30), week(97), { kind: 'monthly', usedPercent: 50 }) }],
      ['advance', 5_000],
      ['now', true],
      ['paidBy', OPENCODE],
      ['advance', 5 * MINUTE],
      ...WORKING,
      ['advance', 5 * MINUTE],
      ['answers', { credentials: goKey, go: { kind: 'failed', message: '403 forbidden' } }],
      ['advance', 5 * MINUTE],
      ['forget', OPENCODE],
      ['answers', { credentials: goKey }],
      ['now', true],
      ['paidBy', OPENCODE],
      ['advance', 5 * MINUTE],
    ],
  )

  case_(
    'the others: their endpoints, their keys and those that say why not',
    ['grok', 'kimi', 'copilot', 'junie', 'mistral-vibe'],
    [
      ['now', true],
      ['answers', { endpoint: { 'grok-billing': endpoint(AT, week(4)), 'kimi-usages': endpoint(AT, five(6)) } }],
      ['advance', 5_000],
      ['now', true],
      ['paidBy', ['grok', 0]],
      ['paidBy', ['kimi', 0]],
      ['paidBy', ['junie', 0]],
    ],
  )

  case_(
    'Copilot’s month, read by its own channel',
    ['copilot'],
    [
      ['answers', { channel: { copilot: read(AT, { kind: 'monthly', usedPercent: 100, soft: true } as UsageWindow) } }],
      ['now', true],
      ['paidBy', ['copilot', 0]],
      ['answers', { channel: { copilot: { kind: 'failed', message: 'no server' } } }],
      ['advance', 5_000],
      ['now', true],
      ['paidBy', ['copilot', 0]],
    ],
  )

  const ends = (at: string) => ({ 'home/claude-says': `{"loggedIn":true,"authMethod":"claude.ai","loginExpiresAt":"${at}"}` })
  case_(
    'the end of a sign-in, warned of and put aside',
    ['claude-code'],
    [
      ['now', false],
      ['dismiss', CLAUDE, '2026-11-03T09:03:00.000Z', 'soon'],
      ['now', false, 'too soon'],
      ['advance', 4 * MINUTE],
      ['now', false],
      ['write', 'home/claude-says', '{"loggedIn":false}'],
      ['advance', MINUTE],
      ['now', false],
      ['dismiss', ['claude-code', 4], '2026-11-03T09:03:00.000Z', 'soon'],
    ],
    ends('2026-11-03T09:03:00.000Z'),
  )

  const now = Date.parse(AT)
  const later = '2026-11-02T14:05:00.000Z'
  const words = [
    { how: 'window', input: { kind: 'five_hour' } },
    { how: 'window', input: { kind: 'weekly', label: 'Opus' } },
    { how: 'window', input: { kind: 'other', label: 'Extra Limit' } },
    { how: 'window', input: { kind: 'other', label: 'Unlimit' } },
    { how: 'window', input: { kind: 'other' } },
    ...(['implement', 'settle', 'review', undefined] as const).flatMap((step) => [
      ...[null, later, '2026-11-05T07:30:00.000Z', '2026-12-01T00:00:00.000Z'].flatMap((resetsAt) => [
        { how: 'out', input: { from: 'Codex', resetsAt, now, ...(step === undefined ? {} : { step }) } },
        { how: 'out', input: { from: 'Codex', resetsAt, now, ...(step === undefined ? {} : { step }), waits: 'step' } },
        { how: 'out', input: { from: 'Codex', resetsAt, now, ...(step === undefined ? {} : { step }), waits: 'step', nothingFree: true } },
        {
          how: 'out',
          input: {
            from: 'Codex',
            resetsAt,
            now,
            ...(step === undefined ? {} : { step }),
            to: { agent: 'Claude Code', model: 'Strong', ownWork: true, standsIn: true },
          },
        },
        {
          how: 'low',
          input: {
            from: 'Codex',
            now,
            ...(step === undefined ? {} : { step }),
            room: { agentId: 'codex', accountId: 'a', leftPercent: 3.9, resetsAt, kind: 'weekly', label: null },
          },
        },
      ]),
      { how: 'out', input: { from: 'Codex', resetsAt: later, now, ...(step === undefined ? {} : { step }), waits: 'message' } },
      {
        how: 'low',
        input: {
          from: 'Codex',
          now,
          ...(step === undefined ? {} : { step }),
          to: { agent: 'Claude Code', model: null, otherModel: true, ownWork: true },
          room: { agentId: 'codex', accountId: 'a', leftPercent: 3.9, resetsAt: later, kind: 'five_hour', label: null },
        },
      },
      {
        how: 'noReport',
        input: {
          from: { agent: 'Codex', model: 'Strong' },
          to: { agent: 'OpenCode', model: 'Strong' },
          ...(step === undefined ? {} : { step }),
        },
      },
      {
        how: 'noReport',
        input: {
          from: { agent: 'Codex', model: 'Strong' },
          to: { agent: 'OpenCode', model: null },
          ...(step === undefined ? {} : { step }),
          did: 'It last ran the tests.',
        },
      },
    ]),
    {
      how: 'out',
      input: { from: 'Codex', resetsAt: null, now, to: { agent: 'Claude Code', model: null, standsIn: true, otherModel: true } },
    },
    { how: 'back', input: { given: { agent: 'Codex', model: null }, standIn: { agent: 'Claude Code', model: 'Strong' } } },
    { how: 'back', input: { given: { agent: 'Codex', model: null }, standIn: { agent: 'Claude Code', model: 'Strong' }, why: 'stall' } },
    { how: 'gone', input: { from: { agent: 'Codex', model: null }, to: { agent: 'OpenCode' } } },
    { how: 'gone', input: { from: { agent: 'Codex', model: 'Strong' }, to: { agent: 'OpenCode' } } },
    ...[false, true, 'no_account'].flatMap((agentOff) =>
      [
        undefined,
        { agent: 'OpenCode', model: 'Strong' },
        { agent: 'OpenCode', model: null },
        { agent: 'OpenCode', model: 'Weak', otherModel: true },
      ].map((to) => ({
        how: 'route',
        input: { from: { agent: 'Codex', model: agentOff === false ? null : 'Strong' }, agentOff, ...(to === undefined ? {} : { to }) },
      })),
    ),
  ]
  it('says what a thread does of an agent out of usage', () => {
    const say: Readonly<Record<string, (input: never) => string>> = {
      window: windowWords,
      out: outWords,
      low: lowWords,
      noReport: noReportWords,
      back: backWords,
      gone: goneWords,
      route: routeWords,
    }
    const zone = Intl.DateTimeFormat().resolvedOptions().timeZone
    if (zone !== 'UTC') return
    for (const [n, { how, input }] of words.entries()) vector(`words ${n}: ${how}`, { how, input }, say[how]!(input as never))
  })
})
